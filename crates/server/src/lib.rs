//! Serveur de jeu dédié : il écoute les connexions TCP, fait autorité sur les blocs de la planète
//! (validés, appliqués, enregistrés puis diffusés à tous) et sur les créatures (qu'il fait vivre et
//! montre à chaque joueur proche), et relaie les positions des joueurs.
//!
//! Le terrain est procédural : le serveur n'envoie que la graine et les chunks modifiés, chaque
//! client génère le reste lui-même.

use std::collections::{HashMap, HashSet};
use std::io;
use std::net::{SocketAddr, TcpListener};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use glam::Vec3;
use herocraft_common::lan::{LanAnnounce, LanAnnouncer};
use herocraft_common::net::{Connection, encode_frame};
use herocraft_common::{
    BlockId, BlockInteractionAction, CharacterStats, ClientPacket, CreatureId, CreatureRegistry, CreatureState, DamageKind, GameRules,
    ItemId, PROTOCOL_VERSION, PlayerClass, PlayerId, PlayerState, ServerPacket, SkillWheel, fall_damage,
};
use herocraft_voxel_engine::ChunkStorage;
use herocraft_world::{
    BlockGeometry, BlockPos, CREATURE_RANGE_BLOCKS, CreatureWorld, Culture, Epoch, Fields, PlanetDescriptor, PlanetWorldGenerator,
    SkillPlayers, SkillRunner, TempleSite, TerrainEdits,
};
use log::{info, warn};

/// Ticks de simulation par seconde
pub const TICK_RATE: u32 = 60;
/// Temps moyen entre deux coups de foudre près d'un joueur, sous un orage à pleine force, en secondes
const LIGHTNING_STRIKE_SECONDS: f32 = 40.0;
/// Les positions des joueurs sont diffusées tous les N ticks (30 fois par seconde)
const STATE_BROADCAST_TICKS: u64 = 2;
/// Ticks entre deux envois des feux en cours
const FIRES_BROADCAST_TICKS: u64 = 15;
/// Les positions des créatures sont diffusées tous les N ticks (10 fois par seconde : elles vont
/// au pas, le client interpole entre deux positions)
const CREATURE_BROADCAST_TICKS: u64 = 6;
/// Les statistiques RPG sont envoyées tous les N ticks (une fois par seconde)
const STATS_TICKS: u64 = TICK_RATE as u64;
/// Les blocs modifiés sont enregistrés tous les N ticks (toutes les 5 secondes)
const AUTOSAVE_TICKS: u64 = 5 * TICK_RATE as u64;
/// La partie est annoncée sur le réseau local tous les N ticks (toutes les secondes)
const LAN_ANNOUNCE_TICKS: u64 = TICK_RATE as u64;
/// Horloge du ciel envoyée à tous toutes les 5 secondes
const CLOCK_TICKS: u64 = 5 * TICK_RATE as u64;
/// Délai pour envoyer `Connect` après l'ouverture de la connexion
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// Distance maximale entre les pieds d'un joueur et le centre d'un bloc qu'il modifie, en blocs
/// (6 blocs de portée depuis la tête, plus la marge de la caméra à la 3e personne et du décalage
/// entre deux envois de position)
const MAX_REACH_BLOCKS: f64 = 12.0;
/// Longueur maximale d'un nom de joueur et d'un message de chat, en caractères
const MAX_NAME_CHARS: usize = 24;
const MAX_CHAT_CHARS: usize = 256;
/// Pièces portées au plus : les huit cases d'équipement
const MAX_WORN: usize = 8;
/// `/summon` : créatures au plus par commande, et distance maximale au joueur, en blocs
const MAX_SUMMON: u32 = 20;
const MAX_SUMMON_BLOCKS: f64 = 32.0;
/// `/xp` : points au plus par commande
const MAX_EXPERIENCE: u64 = 1_000_000;
/// Une vision s'ouvre au temple le plus proche à moins de tant de blocs
const VISION_TEMPLE_BLOCKS: i32 = 2048;

type ClientConnection = Connection<ServerPacket, ClientPacket>;

/// Pourquoi un joueur ne peut pas entrer dans une vision (dit au joueur tel quel)
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum VisionError {
    #[error("joueur inconnu")]
    UnknownPlayer,
    #[error("Déjà dans une vision")]
    AlreadyInVision,
    #[error("position encore inconnue")]
    UnknownPosition,
    #[error("position hors de la planète")]
    OffPlanet,
    #[error("Aucun temple à proximité")]
    NoTemple,
}

pub struct ServerConfig {
    /// Adresse d'écoute (ex. `0.0.0.0:7777`)
    pub bind: String,
    pub seed: u64,
    /// Dossier de la sauvegarde du monde, ou `None` pour ne rien enregistrer (tests)
    pub save_dir: Option<PathBuf>,
    /// Mode de jeu et triches de la partie
    pub rules: GameRules,
}

impl ServerConfig {
    pub fn new(bind: impl Into<String>, seed: u64) -> Self {
        Self {
            bind: bind.into(),
            seed,
            save_dir: Some(herocraft_common::paths::data_path(herocraft_world::save_dir_name("serveur_monde", seed))),
            rules: GameRules::default(),
        }
    }
}

pub struct ConnectedPlayer {
    pub id: PlayerId,
    pub name: String,
    pub stats: CharacterStats,
    /// Pieds du joueur, `None` tant qu'il n'a pas envoyé sa première position
    pub position: Option<Vec3>,
    pub yaw: f32,
    pub pitch: f32,
    /// Sprint en cours, d'après le dernier `PlayerMove`
    pub sprinting: bool,
    /// Accroupi, d'après le dernier `PlayerMove`
    pub crouching: bool,
    /// Ce qu'il tient en main : sa nourriture attire les bêtes
    pub holding: Option<ItemId>,
    /// Protection des pièces d'armure qu'il porte (`ClientPacket::Equipment`)
    pub protection: f32,
    /// Allure de son héros, une fois sa légende reçue
    pub appearance: Option<Box<herocraft_common::hero::Appearance>>,
    /// Créatures que son client affiche (celles qui lui ont été annoncées)
    known_creatures: HashSet<CreatureId>,
    /// Tampon réutilisé par `send_creatures` pour éviter les allocations par tick
    visible_scratch: HashSet<CreatureId>,
    /// Vision de temple qu'il vit en ce moment, seul dans le passé
    pub vision: Option<Box<Vision>>,
    connection: ClientConnection,
}

/// Vision d'un temple vécue par un joueur : seul dans le passé de la ville-souvenir, avec ses
/// propres blocs modifiés, que personne d'autre ne voit et qui s'effacent à la sortie
pub struct Vision {
    pub site: TempleSite,
    pub holder: Culture,
    generator: PlanetWorldGenerator,
    edits: TerrainEdits,
    /// Là où le joueur se tenait avant la vision : il y revient en sortant
    back: Vec3,
    /// Ses compétences du présent, rendues au retour (il vit la vision en simple soldat)
    present_skills: herocraft_common::vision::PresentSkills,
    /// L'éclat du tutoriel a déjà éveillé ses compétences
    awakened: bool,
}

/// Connexion ouverte qui n'a pas encore envoyé `Connect`
struct PendingClient {
    connection: ClientConnection,
    opened: Instant,
}

pub struct Server {
    listener: TcpListener,
    seed: u64,
    generator: PlanetWorldGenerator,
    geometry: BlockGeometry,
    edits: TerrainEdits,
    creatures: CreatureWorld,
    /// Plantes semées par les joueurs, qui poussent
    fields: Fields,
    /// Feux en cours (briquets, et les flammes qui gagnent leurs voisins)
    fires: herocraft_world::Fires,
    /// Il y avait des feux au dernier envoi : il faut dire aux clients qu'il n'y en a plus
    fires_shown: bool,
    /// Horloge du ciel (heure, saison) et temps imposé, enregistrés avec le monde
    clock: herocraft_world::SkyClock,
    weather: herocraft_world::WeatherModel,
    save_dir: Option<PathBuf>,
    pending: Vec<PendingClient>,
    players: HashMap<PlayerId, ConnectedPlayer>,
    /// Dernière position connue de chaque joueur passé sur le serveur (par nom), pour le replacer
    last_positions: HashMap<String, Vec3>,
    /// Statistiques (niveau, points et compétences) de chaque joueur parti, par nom, rendues s'il
    /// revient pendant la vie du serveur
    last_stats: HashMap<String, CharacterStats>,
    /// Roue des compétences, juge des points que les joueurs investissent
    skill_wheel: SkillWheel,
    /// Compétences lancées : recharges, frappes en attente, effets qui durent
    skill_runner: SkillRunner,
    /// Tirage du butin des bêtes tuées
    loot_rng: herocraft_common::LootRng,
    /// Combien de fois on a parlé à chaque habitant (il enchaîne ses répliques)
    talks: herocraft_world::VillagerTalks,
    next_player_id: u64,
    tick_counter: u64,
    /// Annonce de la partie sur le réseau local, avec son nom
    lan: Option<(LanAnnouncer, String)>,
    /// Identifiant de cette partie dans les annonces
    instance: u64,
    /// Lignes tapées dans la console du serveur dédié (`set_console`)
    console: Option<Receiver<String>>,
    /// Mode de jeu et triches : les paquets de triche sont refusés sans elles
    rules: GameRules,
}

impl Server {
    pub fn bind(config: ServerConfig) -> io::Result<Self> {
        let listener = TcpListener::bind(&config.bind)?;
        listener.set_nonblocking(true)?;

        let planet = PlanetDescriptor { seed: config.seed, ..Default::default() };
        let generator = PlanetWorldGenerator::new(planet);
        let geometry = BlockGeometry::new(generator.base_radius());
        let storage = match &config.save_dir {
            Some(dir) => Some(ChunkStorage::new(dir)?),
            None => None,
        };
        let edits = TerrainEdits::new(storage);
        let instance = random_instance();
        // La population des zones vient de la graine du monde, et reprend la sauvegarde
        let registry = Arc::new(CreatureRegistry::load_default());
        let creatures = match &config.save_dir {
            Some(dir) => CreatureWorld::with_save_dir(generator.base_radius(), config.seed, registry, dir),
            None => CreatureWorld::new(generator.base_radius(), config.seed, registry),
        };

        let fields = match &config.save_dir {
            Some(dir) => Fields::with_save_dir(dir),
            None => Fields::new(),
        };
        let fires = match &config.save_dir {
            Some(dir) => herocraft_world::Fires::with_save_dir(dir),
            None => herocraft_world::Fires::new(),
        };
        let clock = config.save_dir.as_ref().map(herocraft_world::SkyClock::load).unwrap_or_default();
        let mut weather = herocraft_world::WeatherModel::new(config.seed);
        weather.forced = clock.forced;

        Ok(Self {
            listener,
            clock,
            weather,
            save_dir: config.save_dir.clone(),
            seed: config.seed,
            generator,
            geometry,
            edits,
            creatures,
            fields,
            fires,
            fires_shown: false,
            pending: Vec::new(),
            players: HashMap::new(),
            last_positions: HashMap::new(),
            last_stats: HashMap::new(),
            skill_wheel: SkillWheel::standard(),
            skill_runner: SkillRunner::new(),
            loot_rng: herocraft_common::LootRng::from_clock(),
            talks: herocraft_world::VillagerTalks::new(),
            next_player_id: 1,
            tick_counter: 0,
            lan: None,
            instance,
            console: None,
            rules: config.rules,
        })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    /// Annonce la partie sous ce nom aux clients du réseau local qui cherchent des parties
    pub fn enable_lan(&mut self, name: impl Into<String>) -> io::Result<()> {
        self.lan = Some((LanAnnouncer::new()?, name.into()));
        self.announce_lan();
        Ok(())
    }

    fn announce_lan(&self) {
        let (Some((announcer, name)), Ok(addr)) = (&self.lan, self.listener.local_addr()) else { return };
        announcer.announce(&LanAnnounce::new(self.instance, name.clone(), addr.port(), self.players.len() as u32, self.seed));
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    pub fn players(&self) -> impl Iterator<Item = &ConnectedPlayer> {
        self.players.values()
    }

    /// Les créatures en vie
    pub fn creatures(&self) -> &CreatureWorld {
        &self.creatures
    }

    /// Fait apparaître une créature de l'espèce `species` (nom de son fichier) aux pieds `feet` ;
    /// elle s'endormira avec sa zone si aucun joueur n'est près. `None` si l'espèce est inconnue.
    pub fn spawn_creature(&mut self, species: &str, feet: Vec3) -> Option<CreatureId> {
        let species = self.creatures.registry().find(species)?;
        Some(self.creatures.spawn(species, feet))
    }

    /// Le bloc à cette position, modifications des joueurs comprises
    pub fn block(&self, pos: BlockPos) -> BlockId {
        self.edits.block(&self.generator, pos)
    }

    /// Boucle de jeu à `TICK_RATE` ticks par seconde, jusqu'à ce que `running` passe à `false`
    pub fn run(&mut self, running: &AtomicBool) {
        let tick_duration = Duration::from_secs_f64(1.0 / TICK_RATE as f64);
        let mut next_tick = Instant::now();
        while running.load(Ordering::Relaxed) {
            self.tick(1.0 / TICK_RATE as f32);
            next_tick += tick_duration;
            let now = Instant::now();
            if next_tick > now {
                std::thread::sleep(next_tick - now);
            } else if now - next_tick > tick_duration * 30 {
                // Plus d'une demi-seconde de retard : on ne rattrape pas les ticks perdus
                warn!("Serveur en retard de {:.0} ms, ticks sautés.", (now - next_tick).as_secs_f32() * 1000.0);
                next_tick = now;
            }
        }
        self.shutdown("Arrêt du serveur");
    }

    /// Les lignes reçues sur `console` sont exécutées comme des commandes de la console (`console_command`)
    pub fn set_console(&mut self, console: Receiver<String>) {
        self.console = Some(console);
    }

    /// Commande tapée dans la console du serveur : renvoie ce qu'elle affiche
    pub fn console_command(&mut self, line: &str) -> Vec<String> {
        let line = line.trim();
        let (name, rest) = line.split_once(' ').map_or((line, ""), |(n, r)| (n, r.trim()));
        match name.to_lowercase().as_str() {
            "help" | "?" => vec![
                "Commands: help, list, seed, say <message>, weather [clear|cloudy|rain|storm|snow|auto], season [spring|summer|autumn|winter], vision <player> [end], stop".to_string(),
            ],
            "list" | "who" => {
                let mut names: Vec<&str> = self.players.values().map(|p| p.name.as_str()).collect();
                names.sort_unstable();
                vec![format!("{} player(s) online: {}", names.len(), names.join(", "))]
            }
            "seed" => vec![format!("Seed: {}", self.seed)],
            "say" if !rest.is_empty() => {
                let text: String = rest.chars().filter(|c| !c.is_control()).take(MAX_CHAT_CHARS).collect();
                self.broadcast(&ServerPacket::ChatMessage { sender: "Server".to_string(), message: text.clone() });
                vec![format!("<Server> {text}")]
            }
            "say" => vec!["Usage: say <message>".to_string()],
            "weather" if rest.is_empty() => {
                let season = herocraft_world::weather::season_at(self.clock.time, 0.8).0;
                let forced = self.clock.forced.map_or("natural".to_string(), |k| format!("forced to {}", k.command_word()));
                vec![format!("Weather {forced}, northern {:?}, day {:.0}", season, self.clock.time / herocraft_world::sky::SUN_PERIOD as f64 + 1.0)]
            }
            "weather" if rest.eq_ignore_ascii_case("auto") => {
                self.set_sky(None, Some(None));
                vec!["Natural weather is back".to_string()]
            }
            "weather" => match herocraft_common::WeatherKind::parse(rest) {
                Some(kind) => {
                    self.set_sky(None, Some(Some(kind)));
                    vec![format!("Weather forced to {}", kind.command_word())]
                }
                None => vec!["Usage: weather [clear|cloudy|rain|storm|snow|auto]".to_string()],
            },
            "season" => match herocraft_world::Season::parse(rest) {
                Some(season) => {
                    self.set_sky(Some(herocraft_world::weather::time_for_season(self.clock.time, season)), None);
                    vec![format!("Northern hemisphere: {:?} begins", season)]
                }
                None => vec!["Usage: season <spring|summer|autumn|winter>".to_string()],
            },
            "vision" if !rest.is_empty() => {
                let (who, end) = rest.split_once(' ').map_or((rest, false), |(w, e)| (w, e.trim().eq_ignore_ascii_case("end")));
                let Some(id) = self.players.values().find(|p| p.name.eq_ignore_ascii_case(who)).map(|p| p.id) else {
                    return vec![format!("No player named {who}")];
                };
                if end {
                    self.leave_vision(id);
                    return vec![format!("{who} is back from the vision")];
                }
                match self.enter_vision(id) {
                    Ok(()) => vec![format!("{who} enters the vision")],
                    Err(reason) => vec![reason.to_string()],
                }
            }
            "vision" => vec!["Usage: vision <player> [end]".to_string()],
            "" => Vec::new(),
            other => vec![format!("Unknown command: {other} (type help)")],
        }
    }

    /// Tirage de 0 à 1
    fn unit_random(&mut self) -> f32 {
        (self.loot_rng.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn tick(&mut self, dt: f32) {
        self.tick_counter += 1;
        let lines: Vec<String> = self.console.as_ref().map(|c| c.try_iter().collect()).unwrap_or_default();
        for line in lines {
            for reply in self.console_command(&line) {
                info!("{reply}");
            }
        }
        self.accept_connections();
        self.process_handshakes();
        self.process_players();

        for player in self.players.values_mut() {
            player.stats.regenerate(dt, player.sprinting);
        }
        self.tick_skills(dt);

        // Le ciel avance pour tous : sommeil des bêtes, saisons et météo
        self.clock.time += dt as f64;
        self.creatures.set_sun_dir(herocraft_world::sky::compute_sun_dir(self.clock.time as f32));
        self.creatures.set_climate(&self.weather, self.clock.time);

        let (ids, presences): (Vec<PlayerId>, Vec<herocraft_world::PlayerPresence>) = self
            .players
            .values()
            .filter_map(|p| {
                p.position.map(|feet| {
                    (
                        p.id,
                        herocraft_world::PlayerPresence {
                            feet,
                            crouching: p.crouching,
                            holding: p.holding,
                            hidden: p.stats.is_invisible() || p.stats.fallen,
                        },
                    )
                })
            })
            .unzip();
        for hit in self.creatures.tick_players(dt, &self.generator, &self.edits, &presences, &ids) {
            let id = ids[hit.player];
            let (facing, protection) = self
                .players
                .get(&id)
                .map_or((None, 0.0), |p| (p.position.map(|feet| herocraft_common::yaw_direction(feet, p.yaw)), p.protection));
            let outcome = herocraft_world::resolve_creature_hit(
                id,
                facing,
                protection,
                true,
                &hit,
                &mut self.creatures,
                &mut self.skill_runner,
                &mut PlayersView(&mut self.players),
            );
            if let Some(impact) = outcome.parry_impact {
                self.announce_impact(impact);
            }
            if let Some((direction, speed)) = outcome.push
                && let Some(player) = self.players.get(&id)
            {
                player.connection.send(&ServerPacket::PlayerPushed { direction, speed });
            }
            if outcome.damage > 0.0 {
                self.creature_attack(id, hit.species, outcome.damage, hit.kind);
            } else if let Some(player) = self.players.get(&id) {
                player.connection.send(&ServerPacket::StatsUpdate(player.stats.clone()));
            }
        }
        let shots = self.creatures.take_shots();
        if !shots.is_empty() {
            self.broadcast(&ServerPacket::CreatureShots(shots));
        }
        let projectiles = self.creatures.take_projectile_events();
        if !projectiles.is_empty() {
            self.broadcast(&ServerPacket::Projectiles(projectiles));
        }
        // Œufs pondus, à la place de la bête : montrés au joueur le plus proche (les objets au sol
        // sont propres à chaque client, un seul peut le ramasser)
        for (feet, item) in self.creatures.take_laid() {
            let nearest =
                presences.iter().zip(&ids).min_by(|a, b| a.0.feet.distance_squared(feet).total_cmp(&b.0.feet.distance_squared(feet)));
            if let Some(player) = nearest.and_then(|(_, id)| self.players.get(id)) {
                player.connection.send(&ServerPacket::Laid { position: feet, item: item.0 });
            }
        }

        // Foudre : sous l'orage, elle tombe de temps en temps près des joueurs et met le feu à ce
        // qu'elle frappe (un arbre, de l'herbe sèche)
        let geometry = BlockGeometry::new(self.generator.base_radius());
        for presence in &presences {
            let storm = self.weather.sample(presence.feet.as_dvec3(), 0.0, self.clock.time).storm;
            if storm < 0.3 || self.unit_random() >= dt * storm / LIGHTNING_STRIKE_SECONDS {
                continue;
            }
            let up = presence.feet.normalize_or_zero();
            let (east, north) = herocraft_common::tangent_frame(up);
            let angle = self.unit_random() * std::f32::consts::TAU;
            let blocks = 30.0 + 170.0 * self.unit_random();
            let offset = (east * angle.cos() + north * angle.sin()) * (blocks * geometry.block_height as f32);
            if let Some(at) = geometry.block_at_point((presence.feet + offset).as_dvec3()) {
                self.fires.lightning_strike(&self.generator, &self.edits, at.face, at.x, at.z);
            }
        }

        // Les feux brûlent : chaque bloc consumé est un bloc changé, diffusé à tous ; les flammes
        // elles-mêmes sont envoyées quatre fois par seconde
        for (pos, block) in self.fires.tick(dt, &self.generator, &self.edits, Some((&self.weather, self.clock.time))) {
            if self.edits.set_block(&self.generator, pos, block) {
                self.fields.observe(pos, block);
                self.broadcast(&ServerPacket::VoxelUpdate { block: pos.into(), block_id: block.0 });
            }
        }
        if self.tick_counter.is_multiple_of(FIRES_BROADCAST_TICKS) && (self.fires_shown || !self.fires.is_empty()) {
            self.fires_shown = !self.fires.is_empty();
            self.broadcast(&ServerPacket::Fires(self.fires.states()));
        }

        // Les plantes semées poussent : chaque stade est un bloc changé, diffusé à tous
        for (pos, block) in self.fields.tick_in_weather(dt, &self.generator, &self.edits, &self.weather, self.clock.time) {
            if self.edits.set_block(&self.generator, pos, block) {
                self.broadcast(&ServerPacket::VoxelUpdate { block: pos.into(), block_id: block.0 });
            }
        }

        if self.tick_counter.is_multiple_of(STATE_BROADCAST_TICKS) {
            self.broadcast_player_states();
        }
        if self.tick_counter.is_multiple_of(CREATURE_BROADCAST_TICKS) {
            self.send_creatures();
        }
        if self.tick_counter.is_multiple_of(LAN_ANNOUNCE_TICKS) {
            self.announce_lan();
        }
        if self.tick_counter.is_multiple_of(CLOCK_TICKS) {
            self.broadcast(&self.clock_packet());
        }
        if self.tick_counter.is_multiple_of(STATS_TICKS) {
            for player in self.players.values() {
                player.connection.send(&ServerPacket::StatsUpdate(player.stats.clone()));
            }
        }
        if self.tick_counter.is_multiple_of(AUTOSAVE_TICKS) {
            self.save();
        }
        if self.tick_counter.is_multiple_of(TICK_RATE as u64 * 60) {
            info!(
                "Tick #{} : {} joueur(s) en ligne, {} créature(s), {} chunks modifiés.",
                self.tick_counter,
                self.players.len(),
                self.creatures.creatures().len(),
                self.edits.len()
            );
        }
    }

    /// Enregistre les chunks modifiés depuis le dernier enregistrement, et la population de créatures
    pub fn save(&self) {
        match self.edits.flush() {
            Ok(0) => {}
            Ok(n) => info!("{n} chunks modifiés enregistrés."),
            Err(e) => warn!("Échec de l'enregistrement des blocs modifiés : {e}"),
        }
        if let Err(e) = self.creatures.save() {
            warn!("Échec de l'enregistrement des créatures : {e}");
        }
        if let Err(e) = self.fields.save() {
            warn!("Échec de l'enregistrement des cultures : {e}");
        }
        if let Err(e) = self.fires.save() {
            warn!("Échec de l'enregistrement des feux : {e}");
        }
        if let Some(dir) = &self.save_dir
            && let Err(e) = self.clock.save(dir)
        {
            warn!("Échec de l'enregistrement de l'horloge du ciel : {e}");
        }
    }

    fn clock_packet(&self) -> ServerPacket {
        ServerPacket::Clock { time: self.clock.time, forced: self.clock.forced }
    }

    /// Horloge du ciel du serveur : temps, en secondes
    pub fn sky_time(&self) -> f64 {
        self.clock.time
    }

    /// Change l'heure ou le temps imposé pour tous (`/time set`, `/season`, `/weather`), et le
    /// fait savoir à chacun
    pub(crate) fn set_sky(&mut self, time: Option<f64>, forced: Option<Option<herocraft_common::WeatherKind>>) {
        if let Some(time) = time.filter(|t| t.is_finite() && *t >= 0.0) {
            self.clock.time = time;
        }
        if let Some(forced) = forced {
            self.clock.forced = forced;
            self.weather.forced = forced;
        }
        self.broadcast(&self.clock_packet());
    }

    /// Prévient les joueurs, les déconnecte et enregistre le monde
    pub fn shutdown(&mut self, reason: &str) {
        let frame = encode_frame(&ServerPacket::Disconnect(reason.to_string()));
        for player in self.players.values() {
            player.connection.send_frame(frame.clone());
        }
        self.players.clear();
        self.pending.clear();
        self.save();
    }

    fn accept_connections(&mut self) {
        loop {
            match self.listener.accept() {
                Ok((stream, addr)) => match ClientConnection::from_stream(stream) {
                    Ok(connection) => {
                        info!("Connexion entrante de {addr}.");
                        self.pending.push(PendingClient { connection, opened: Instant::now() });
                    }
                    Err(e) => warn!("Connexion de {addr} refusée : {e}"),
                },
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => {
                    warn!("Erreur d'écoute : {e}");
                    break;
                }
            }
        }
    }

    fn process_handshakes(&mut self) {
        for pending in std::mem::take(&mut self.pending) {
            let packet = match pending.connection.try_recv() {
                Ok(Some(packet)) => packet,
                Ok(None) if pending.opened.elapsed() < HANDSHAKE_TIMEOUT => {
                    self.pending.push(pending);
                    continue;
                }
                Ok(None) => {
                    reject(&pending.connection, "Délai de connexion dépassé");
                    continue;
                }
                Err(_) => continue,
            };
            let ClientPacket::Connect { player_name, protocol_version, skills } = packet else {
                reject(&pending.connection, "Le premier paquet doit être Connect");
                continue;
            };
            if protocol_version != PROTOCOL_VERSION {
                reject(
                    &pending.connection,
                    &format!("Version du protocole incompatible (client {protocol_version}, serveur {PROTOCOL_VERSION})"),
                );
                continue;
            }
            if skills != herocraft_common::skills().fingerprint() {
                reject(&pending.connection, "Fichiers de compétences différents de ceux du serveur (assets/skills/)");
                continue;
            }
            let name: String = player_name.trim().chars().filter(|c| !c.is_control()).take(MAX_NAME_CHARS).collect();
            if name.is_empty() {
                reject(&pending.connection, "Nom de joueur vide");
                continue;
            }
            if self.players.values().any(|p| p.name.eq_ignore_ascii_case(&name)) {
                reject(&pending.connection, &format!("Le nom « {name} » est déjà en jeu"));
                continue;
            }
            self.join(pending.connection, name);
        }
    }

    /// Accueille un joueur : identifiant, graine, chunks modifiés et joueurs déjà là, puis annonce
    /// son arrivée aux autres. Tout part dans le même tick : aucun bloc modifié entre-temps n'est
    /// manqué.
    fn join(&mut self, connection: ClientConnection, name: String) {
        let id = PlayerId(self.next_player_id);
        self.next_player_id += 1;

        let chunks = self.edits.snapshot();
        connection.send(&ServerPacket::ConnectAck {
            player_id: id,
            world_seed: self.seed,
            spawn_position: self.last_positions.get(&name).copied(),
            server_tickrate: TICK_RATE,
            edited_chunks: chunks.len() as u32,
            rules: self.rules,
        });
        for (coord, chunk) in chunks {
            connection.send(&ServerPacket::ChunkData { coord, compressed_voxels: chunk.compress_rle() });
        }
        for other in self.players.values() {
            connection.send(&ServerPacket::PlayerJoined { player_id: other.id, name: other.name.clone() });
            if let Some(appearance) = &other.appearance {
                connection.send(&ServerPacket::PlayerAppearance { player_id: other.id, appearance: appearance.clone() });
            }
        }
        connection.send(&self.clock_packet());

        info!("{name} a rejoint la partie (joueur #{id}, {}).", connection.peer_addr());
        self.broadcast(&ServerPacket::PlayerJoined { player_id: id, name: name.clone() });
        self.broadcast(&ServerPacket::ChatMessage { sender: String::new(), message: format!("{name} a rejoint la partie") });
        let mut stats = self.last_stats.remove(&name).unwrap_or_else(|| CharacterStats::new(PlayerClass::Adventurer));
        // Compétences d'avant le passage aux identifiants anglais : oubliées, points rendus
        herocraft_common::skills().forget_unknown(&mut stats);
        // Mode créatif : jauges pleines, aucun dégât, toutes les compétences au rang le plus haut
        stats.set_creative(self.rules.mode == herocraft_common::GameMode::Creative);
        connection.send(&ServerPacket::StatsUpdate(stats.clone()));
        self.players.insert(
            id,
            ConnectedPlayer {
                id,
                name,
                stats,
                position: None,
                yaw: 0.0,
                pitch: 0.0,
                sprinting: false,
                crouching: false,
                holding: None,
                protection: 0.0,
                appearance: None,
                known_creatures: HashSet::new(),
                visible_scratch: HashSet::new(),
                vision: None,
                connection,
            },
        );
    }

    fn process_players(&mut self) {
        let ids: Vec<PlayerId> = self.players.keys().copied().collect();
        for id in ids {
            while let Some(player) = self.players.get(&id) {
                match player.connection.try_recv() {
                    Ok(Some(packet)) => self.handle_packet(id, packet),
                    Ok(None) => break,
                    Err(reason) => {
                        self.leave(id, &reason.to_string());
                        break;
                    }
                }
            }
        }
    }

    fn handle_packet(&mut self, id: PlayerId, packet: ClientPacket) {
        match packet {
            ClientPacket::Connect { .. } => {}
            ClientPacket::PlayerMove { position, yaw, pitch, sprinting, crouching, holding } => {
                if !(position.is_finite() && yaw.is_finite() && pitch.is_finite()) {
                    return;
                }
                if let Some(player) = self.players.get_mut(&id) {
                    player.position = Some(position);
                    player.yaw = yaw;
                    player.pitch = pitch;
                    player.sprinting = sprinting;
                    player.crouching = crouching;
                    player.holding = holding.map(ItemId);
                    self.skill_runner.hold(id, player.holding, player.stats.class);
                }
            }
            ClientPacket::Fall { blocks } => self.fall(id, blocks),
            ClientPacket::InteractBlock { block, action } => self.interact_block(id, block.into(), action),
            ClientPacket::Ignite { block, before } => self.ignite(id, block.into(), before.map(BlockPos::from)),
            ClientPacket::HitCreature { creature_id } => self.hit_creature(id, creature_id),
            ClientPacket::TalkToVillager { creature_id } => self.talk_to_villager(id, creature_id),
            ClientPacket::FeedCreature { creature_id, item } => self.feed_creature(id, creature_id, ItemId(item)),
            ClientPacket::SkinCreature { creature_id } => self.skin_creature(id, creature_id),
            ClientPacket::LearnSkill { id: skill } => self.learn_skill(id, &skill),
            ClientPacket::CastSkill { skill, aim, aimed } => self.cast_skill(id, skill, aim, aimed),
            ClientPacket::BeginCharge { skill } => self.skill_runner.arsenal_mut().begin_charge(id, skill.as_deref()),
            ClientPacket::Shoot { aim, ammo } => self.shoot(id, aim, ItemId(ammo)),
            ClientPacket::Legend(legend) => self.legend(id, *legend),
            ClientPacket::Eat { item } => self.eat(id, ItemId(item)),
            ClientPacket::Equipment(worn) => {
                if let Some(player) = self.players.get_mut(&id) {
                    player.protection = herocraft_common::items().protection(worn.into_iter().take(MAX_WORN).map(ItemId));
                }
            }
            ClientPacket::ChatMessage(text) => {
                let text: String = text.trim().chars().filter(|c| !c.is_control()).take(MAX_CHAT_CHARS).collect();
                if text.is_empty() {
                    return;
                }
                let Some(player) = self.players.get(&id) else { return };
                info!("<{}> {}", player.name, text);
                let sender = player.name.clone();
                self.broadcast(&ServerPacket::ChatMessage { sender, message: text });
            }
            ClientPacket::Summon { .. }
            | ClientPacket::Heal
            | ClientPacket::GainExperience(_)
            | ClientPacket::SetSky { .. }
            | ClientPacket::Vision { enter: true }
                if !self.rules.cheats =>
            {
                if let Some(player) = self.players.get(&id) {
                    tell(player, "Cheats are disabled on this server");
                }
            }
            ClientPacket::Vision { enter: true } | ClientPacket::VisionAwaken if !self.rules.mode.has_visions() => {
                if let Some(player) = self.players.get(&id) {
                    tell(player, &format!("No visions in {} mode", self.rules.mode.label()));
                }
            }
            ClientPacket::Summon { species, count, feet } => self.summon(id, &species, count, feet),
            ClientPacket::Respawn => {
                if let Some(player) = self.players.get_mut(&id) {
                    player.stats.fallen = false;
                    player.stats.slow_time = 0.0;
                    player.stats.stun_time = 0.0;
                    player.stats.tick_status(0.0);
                }
            }
            ClientPacket::Heal => {
                let Some(player) = self.players.get_mut(&id) else { return };
                player.stats.revive();
                player.connection.send(&ServerPacket::StatsUpdate(player.stats.clone()));
                tell(player, "Healed");
            }
            ClientPacket::GainExperience(amount) => self.grant_experience(id, amount.min(MAX_EXPERIENCE)),
            ClientPacket::SetSky { time, forced } => {
                let Some(player) = self.players.get(&id) else { return };
                info!("{} change le ciel (temps {:?}, météo {:?}).", player.name, time, forced);
                self.set_sky(time, forced);
            }
            ClientPacket::VisionAwaken => self.awaken_in_vision(id),
            ClientPacket::Vision { enter: true } => {
                if let Err(reason) = self.enter_vision(id)
                    && let Some(player) = self.players.get(&id)
                {
                    tell(player, &reason.to_string());
                }
            }
            ClientPacket::Vision { enter: false } => self.leave_vision(id),
            ClientPacket::Disconnect => self.leave(id, "déconnexion"),
        }
    }

    /// Le joueur mange : sa satiété remonte de ce que rend l'aliment, et ses jauges lui sont
    /// renvoyées (même refusé, pour que son client se recale)
    fn eat(&mut self, id: PlayerId, item: ItemId) {
        let Some(player) = self.players.get_mut(&id) else { return };
        if let Some(satiety) = item.satiety() {
            player.stats.eat(satiety);
        }
        player.connection.send(&ServerPacket::StatsUpdate(player.stats.clone()));
    }

    /// Légende d'un héros : refusée si un choix sort de l'atlas, sinon sa voie devient celle du
    /// joueur, qui reçoit aussitôt ses jauges
    fn legend(&mut self, id: PlayerId, mut legend: herocraft_common::hero::Legend) {
        let Some(player) = self.players.get_mut(&id) else { return };
        if let Err(reason) = legend.verify() {
            warn!("Légende de {} refusée : {}", player.name, reason);
            return;
        }
        info!("{} est {} ({}, {}).", player.name, legend.appearance.nom, legend.appearance.species().nom, legend.class.label());
        player.stats.class = legend.class;
        player.connection.send(&ServerPacket::StatsUpdate(player.stats.clone()));
        let appearance = Box::new(legend.appearance);
        player.appearance = Some(appearance.clone());
        self.broadcast(&ServerPacket::PlayerAppearance { player_id: id, appearance });
    }

    /// `/xp` : le joueur gagne `amount` points d'expérience, ses nouvelles jauges lui sont envoyées
    pub fn grant_experience(&mut self, id: PlayerId, amount: u64) {
        let Some(player) = self.players.get_mut(&id) else { return };
        let level = player.stats.level;
        player.stats.add_experience(amount);
        player.connection.send(&ServerPacket::StatsUpdate(player.stats.clone()));
        let gained = player.stats.level.saturating_sub(level);
        let message = match gained {
            0 => format!("+{amount} XP"),
            n => format!("+{amount} XP, level {} (+{n})", player.stats.level),
        };
        tell(player, &message);
    }

    /// `/summon` : `count` créatures de l'espèce `species` aux pieds `feet`, s'ils sont près du joueur
    fn summon(&mut self, id: PlayerId, species: &str, count: u32, feet: Vec3) {
        let Some(player) = self.players.get(&id) else { return };
        let near = player.position.is_some_and(|p| p.distance(feet) as f64 <= MAX_SUMMON_BLOCKS * self.geometry.block_height);
        let reply = match self.creatures.registry().find(species) {
            _ if !feet.is_finite() || !near => "Too far away to summon there".to_string(),
            None => format!("Unknown creature: {species}"),
            Some(index) => {
                let count = count.clamp(1, MAX_SUMMON);
                for _ in 0..count {
                    self.creatures.spawn(index, feet);
                }
                let name = self.creatures.registry().get(index).map_or(species.to_string(), |s| s.name.clone());
                info!("{} a fait apparaître {count} × {name}.", player.name);
                format!("Summoned {count} × {name}")
            }
        };
        if let Some(player) = self.players.get(&id) {
            tell(player, &reply);
        }
    }

    /// Dommages d'une chute ; le joueur tué revient à la vie (son client le replace au point
    /// d'apparition). Ses nouvelles jauges lui sont envoyées aussitôt.
    fn fall(&mut self, id: PlayerId, blocks: f32) {
        let damage = fall_damage(blocks);
        let Some(player) = self.players.get_mut(&id) else { return };
        if damage <= 0.0 {
            return;
        }
        let died = player.stats.take_damage(damage) && self.falls(id);
        let Some(player) = self.players.get(&id) else { return };
        player.connection.send(&ServerPacket::StatsUpdate(player.stats.clone()));
        if died {
            let name = player.name.clone();
            info!("{name} est mort d'une chute de {blocks:.0} blocs.");
            self.broadcast(&ServerPacket::ChatMessage { sender: String::new(), message: format!("{name} s'est écrasé au sol") });
        }
    }

    /// Le joueur `id` vient de tomber à zéro point de vie. Un effet à la mort (Abomination de
    /// l'Étherium) le sauve : sa nova est annoncée, et il reste debout (faux). Sinon il tombe (vrai) :
    /// ranimé pour la suite, il attend de réapparaître.
    fn falls(&mut self, id: PlayerId) -> bool {
        let stand = self.skill_runner.last_stand(id, &mut self.creatures, &mut PlayersView(&mut self.players));
        match stand {
            Some(impact) => {
                self.announce_impact(impact);
                false
            }
            None => {
                if let Some(player) = self.players.get_mut(&id) {
                    player.stats.revive();
                    player.stats.fallen = true;
                }
                true
            }
        }
    }

    /// Annonce une frappe à tous, et les meurtres et agressions d'habitants qu'elle a faits
    fn announce_impact(&mut self, impact: herocraft_world::SkillImpact) {
        let name = self.players.get(&impact.caster).map(|p| p.name.clone()).unwrap_or_default();
        self.broadcast(&ServerPacket::SkillHit {
            player_id: impact.caster,
            skill: impact.skill,
            rank: impact.rank,
            center: impact.center,
            creatures: impact.creatures,
            players: impact.players,
            parried: impact.parried,
            contact: impact.contact,
        });
        for murder in self.creatures.take_murders() {
            self.broadcast(&ServerPacket::ChatMessage { sender: String::new(), message: murder.announce(&name) });
        }
        for assault in self.creatures.take_assaults() {
            if let Some(player) = self.players.get(&assault.player) {
                tell(player, &assault.warning());
            }
        }
    }

    /// Coup d'une créature de l'espèce de rang `species` sur un joueur (dégâts déjà réduits par
    /// l'armure et les défenses) ; comme une chute, celui qu'il tue revient à la vie et ses
    /// nouvelles jauges lui sont envoyées aussitôt
    fn creature_attack(&mut self, id: PlayerId, species: usize, damage: f32, kind: DamageKind) {
        let cause = herocraft_world::creature_attack_cause(&self.creatures, species).to_string();
        // Lié par une Marque du Martyr : le chapelain encaisse sa part des dégâts
        let (damage, shared) = self.skill_runner.share_damage(id, damage);
        if let Some((martyr, part)) = shared.filter(|s| s.0 != id) {
            let hurt = self.players.get_mut(&martyr).filter(|m| !m.stats.fallen).map(|m| m.stats.take_hit(part, Some(kind)));
            if hurt == Some(true) {
                self.falls(martyr);
            }
            if let Some(m) = self.players.get(&martyr).filter(|_| hurt.is_some()) {
                m.connection.send(&ServerPacket::PlayerHurt { damage: part, cause: "Un coup encaissé pour un allié".to_string() });
                m.connection.send(&ServerPacket::StatsUpdate(m.stats.clone()));
            }
        }
        let Some(player) = self.players.get_mut(&id) else { return };
        let died = player.stats.take_hit(damage, Some(kind)) && self.falls(id);
        let Some(player) = self.players.get(&id) else { return };
        player.connection.send(&ServerPacket::PlayerHurt { damage, cause: cause.clone() });
        player.connection.send(&ServerPacket::StatsUpdate(player.stats.clone()));
        if died {
            let name = player.name.clone();
            info!("{name} a été tué par : {cause}.");
            self.broadcast(&ServerPacket::ChatMessage { sender: String::new(), message: format!("{name} a été tué par : {cause}") });
        }
    }

    /// Un joueur met le feu au bloc visé, s'il est à sa portée (hors d'une vision : ses blocs ne
    /// changent que pour lui)
    fn ignite(&mut self, id: PlayerId, pos: BlockPos, before: Option<BlockPos>) {
        let Some(player) = self.players.get(&id) else { return };
        if !pos.is_valid() || player.vision.is_some() {
            return;
        }
        let in_reach = player.position.is_some_and(|feet| {
            let center = self.geometry.corner(pos.face, pos.x as f64 + 0.5, pos.y as f64 + 0.5, pos.z as f64 + 0.5);
            center.distance(feet.as_dvec3()) <= MAX_REACH_BLOCKS * self.geometry.block_height
        });
        if in_reach {
            self.fires.ignite(&self.generator, &self.edits, pos, before);
        }
    }

    /// Valide et applique une action sur un bloc, puis diffuse le résultat. Une action refusée
    /// renvoie à son auteur le vrai bloc, qui annule ce que son client avait déjà affiché.
    fn interact_block(&mut self, id: PlayerId, pos: BlockPos, action: BlockInteractionAction) {
        let Some(player) = self.players.get(&id) else { return };
        if !pos.is_valid() {
            return;
        }
        let (generator, edits) = match &player.vision {
            Some(v) => (&v.generator, &v.edits),
            None => (&self.generator, &self.edits),
        };
        let current = edits.block(generator, pos);
        let target = match action {
            BlockInteractionAction::Break if current.is_targetable() => Some(BlockId::AIR),
            // Seul un bloc décrit par une fiche se pose, à la place de l'air ou d'un liquide
            BlockInteractionAction::Place(block)
                if herocraft_common::blocks().is_known(BlockId(block))
                    && current.is_replaceable()
                    && (!BlockId(block).is_solid() || !self.overlaps_other_player(id, pos)) =>
            {
                Some(BlockId(block))
            }
            // Labour à la houe (herbe ou terre en terre labourée), sans casser le bloc d'abord
            BlockInteractionAction::Place(block) if herocraft_common::cultures().allows_change(current, BlockId(block)) => {
                Some(BlockId(block))
            }
            _ => None,
        };
        let in_reach = player.position.is_some_and(|feet| {
            let center = self.geometry.corner(pos.face, pos.x as f64 + 0.5, pos.y as f64 + 0.5, pos.z as f64 + 0.5);
            center.distance(feet.as_dvec3()) <= MAX_REACH_BLOCKS * self.geometry.block_height
        });

        match target {
            // Dans une vision, le bloc ne change que pour lui
            Some(block) if in_reach && player.vision.is_some() => {
                let player = self.players.get_mut(&id).expect("joueur en ligne");
                let vision = player.vision.as_mut().expect("vision en cours");
                if vision.edits.set_block(&vision.generator, pos, block) {
                    player.connection.send(&ServerPacket::VoxelUpdate { block: pos.into(), block_id: block.0 });
                }
            }
            Some(block) if in_reach && self.edits.set_block(&self.generator, pos, block) => {
                self.fields.observe(pos, block);
                self.broadcast(&ServerPacket::VoxelUpdate { block: pos.into(), block_id: block.0 });
            }
            _ => {
                player.connection.send(&ServerPacket::VoxelUpdate { block: pos.into(), block_id: current.0 });
            }
        }
    }

    /// Coup d'un joueur sur une créature à sa portée : la simulation en tire dégâts, recul et fuite,
    /// que les joueurs voient avec les prochaines positions
    fn hit_creature(&mut self, id: PlayerId, creature_id: CreatureId) {
        let Some(feet) = self.players.get(&id).and_then(|p| p.position) else { return };
        let held = self.skill_runner.arsenal().held(id);
        let reach = (MAX_REACH_BLOCKS as f32 + held.reach) * self.geometry.block_height as f32;
        if self.creatures.get(creature_id).is_some_and(|c| c.position.distance(feet) <= reach) {
            // Les dégâts de l'arme, à son rythme : un coup trop rapproché est ignoré
            let Ok(mut damage) = self.skill_runner.arsenal_mut().strike(id) else { return };
            // Frappé par un joueur invisible : il se dévoile, et le coup est critique
            if let Some(player) = self.players.get_mut(&id).filter(|p| p.stats.is_invisible()) {
                player.stats.invisible_time = 0.0;
                player.connection.send(&ServerPacket::StatsUpdate(player.stats.clone()));
                damage *= herocraft_world::CRITICAL_FACTOR;
            }
            damage *= self.skill_runner.hit_factor(id, creature_id, &self.creatures);
            self.creatures.wound(creature_id, feet, id, damage);
            // Un renforcement qui porte des effets (Marteau Consacré) les joue autour de la bête frappée
            if let Some(at) = self.creatures.get(creature_id).map(|c| c.position) {
                for changed in self.skill_runner.ride(id, &[at], &mut self.creatures, &mut PlayersView(&mut self.players)) {
                    if let Some(player) = self.players.get(&changed) {
                        player.connection.send(&ServerPacket::StatsUpdate(player.stats.clone()));
                    }
                }
            }
            let name = self.players.get(&id).map(|p| p.name.clone()).unwrap_or_default();
            for murder in self.creatures.take_murders() {
                self.broadcast(&ServerPacket::ChatMessage { sender: String::new(), message: murder.announce(&name) });
            }
            // Un habitant frappé : son auteur, lui seul, apprend que les gardes vont s'en prendre à lui
            for assault in self.creatures.take_assaults() {
                if let Some(player) = self.players.get(&assault.player) {
                    tell(player, &assault.warning());
                }
            }
        }
    }

    /// Un tir d'arc ou d'arbalète du joueur `id` : la munition doit aller avec l'arme tenue, la
    /// cadence, le chargeur et l'arc bandé sont jugés ici. Annoncé à tous (`PlayerShot`).
    fn shoot(&mut self, id: PlayerId, aim: Vec3, ammo: ItemId) {
        let Some(feet) = self.players.get(&id).and_then(|p| p.position) else { return };
        if !aim.is_finite() || aim.length_squared() < 1e-6 {
            return;
        }
        let held = self.skill_runner.arsenal().held(id);
        let fits =
            ammo.block().is_none() && held.ammo.is_some() && herocraft_common::items().get(ammo).is_some_and(|s| s.ammo == held.ammo);
        if !fits || self.players.get(&id).is_some_and(|p| p.stats.is_stunned() || p.stats.fallen) {
            return;
        }
        let Ok(fired) = self.skill_runner.arsenal_mut().fire(id) else { return };
        if let Some(player) = self.players.get_mut(&id).filter(|p| p.stats.is_invisible()) {
            player.stats.invisible_time = 0.0;
            player.connection.send(&ServerPacket::StatsUpdate(player.stats.clone()));
        }
        let damage = held.damage + herocraft_common::weapons::ammo_damage(ammo);
        let hit =
            self.skill_runner.shoot(id, feet, aim.normalize(), damage, fired, &mut self.creatures, &mut PlayersView(&mut self.players));
        self.broadcast(&ServerPacket::PlayerShot { player_id: id, from: feet, to: hit.to, target: hit.target, special: hit.special });
        let name = self.players.get(&id).map(|p| p.name.clone()).unwrap_or_default();
        for murder in self.creatures.take_murders() {
            self.broadcast(&ServerPacket::ChatMessage { sender: String::new(), message: murder.announce(&name) });
        }
        for assault in self.creatures.take_assaults() {
            if let Some(player) = self.players.get(&assault.player) {
                tell(player, &assault.warning());
            }
        }
    }

    /// Un joueur parle à un habitant à sa portée : sa réplique va, dans le chat, à tous les joueurs
    /// qui l'entendent (à moins de `VILLAGER_HEARING_BLOCKS` de lui), et à eux seuls
    fn talk_to_villager(&mut self, id: PlayerId, creature_id: CreatureId) {
        let Some(feet) = self.players.get(&id).and_then(|p| p.position) else { return };
        let block = self.geometry.block_height as f32;
        let Some(at) = self
            .creatures
            .get(creature_id)
            .filter(|c| c.is_alive() && c.position.distance(feet) <= MAX_REACH_BLOCKS as f32 * block)
            .map(|c| c.position)
        else {
            return;
        };
        let Some(card) = self.creatures.villager_card(creature_id).cloned() else { return };
        let (speaker, line) = self.talks.say(creature_id, &card, &self.creatures);
        let packet = ServerPacket::VillagerSays { speaker, line };
        for player in self.players.values() {
            if player.position.is_some_and(|p| p.distance(at) <= herocraft_common::VILLAGER_HEARING_BLOCKS * block) {
                player.connection.send(&packet);
            }
        }
    }

    /// Un joueur dépèce une bête morte à sa portée (son client a vérifié qu'il tient un couteau ou
    /// une dague) : le butin tombe chez lui seul, les objets au sol étant propres à chaque client
    fn skin_creature(&mut self, id: PlayerId, creature_id: CreatureId) {
        let Some(feet) = self.players.get(&id).and_then(|p| p.position) else { return };
        let reach = MAX_REACH_BLOCKS as f32 * self.geometry.block_height as f32;
        if !self.creatures.get(creature_id).is_some_and(|c| !c.is_alive() && c.position.distance(feet) <= reach) {
            return;
        }
        let Some((species, position)) = self.creatures.skin(creature_id) else { return };
        let loot = herocraft_common::loot::creature_loot(self.creatures.registry(), species).roll(&mut self.loot_rng);
        if let (Some(player), false) = (self.players.get(&id), loot.is_empty()) {
            let items = loot.into_iter().map(|(item, count)| (item.0, count)).collect();
            player.connection.send(&ServerPacket::CreatureLoot { position, items });
        }
    }

    /// Repas donné par un joueur à une créature à sa portée : il la prévient de ce qu'il a obtenu
    fn feed_creature(&mut self, id: PlayerId, creature_id: CreatureId, item: ItemId) {
        let Some(feet) = self.players.get(&id).and_then(|p| p.position) else { return };
        let reach = MAX_REACH_BLOCKS as f32 * self.geometry.block_height as f32;
        if !self.creatures.get(creature_id).is_some_and(|c| c.position.distance(feet) <= reach) {
            return;
        }
        let feeding = self.creatures.feed(creature_id, item);
        let name = self.creatures.species_name(creature_id).unwrap_or("La bête").to_string();
        if let (Some(player), Some(message)) = (self.players.get(&id), herocraft_world::creatures::feeding_message(feeding, &name)) {
            tell(player, &message);
        }
    }

    /// Un bloc posé là enfermerait un autre joueur (bloc des pieds ou de la tête). L'auteur de
    /// l'action n'est pas testé : son client le fait déjà, avec sa position exacte.
    fn overlaps_other_player(&self, id: PlayerId, pos: BlockPos) -> bool {
        self.players.values().filter(|p| p.id != id).filter_map(|p| p.position).any(|feet| {
            let Some(feet_block) = self.geometry.block_at_point(feet.as_dvec3()) else { return false };
            feet_block.face == pos.face
                && feet_block.x == pos.x
                && feet_block.z == pos.z
                && (pos.y == feet_block.y || pos.y == feet_block.y + 1)
        })
    }

    /// Le joueur lance une compétence : refusée (et il le sait), ou annoncée à tous ; elle frappera
    /// à l'impact de son geste (`tick_skills`)
    fn cast_skill(&mut self, id: PlayerId, skill: String, aim: Vec3, aimed: Option<Vec3>) {
        let Some(player) = self.players.get_mut(&id) else { return };
        match self.skill_runner.cast_as(herocraft_common::skills(), id, &mut player.stats, &skill, aim, aimed) {
            Ok(casting) => {
                player.connection.send(&ServerPacket::StatsUpdate(player.stats.clone()));
                let fused = casting.skill != skill;
                self.broadcast(&ServerPacket::SkillCast {
                    player_id: id,
                    skill: casting.skill,
                    rank: casting.rank,
                    aim,
                    aimed,
                    fused,
                    amplified: casting.amplified,
                });
            }
            Err(error) => {
                player.connection.send(&ServerPacket::SkillRefused { skill, reason: error.message().to_string() });
            }
        }
    }

    /// Les compétences avancent : frappes annoncées à tous, jauges changées renvoyées à leurs joueurs
    fn tick_skills(&mut self, dt: f32) {
        let mut view = PlayersView(&mut self.players);
        let tick = self.skill_runner.tick(dt, herocraft_common::skills(), &mut self.creatures, &mut view);
        for impact in tick.impacts {
            self.announce_impact(impact);
        }
        for (id, motion) in tick.moves {
            if let Some(player) = self.players.get(&id) {
                player.connection.send(&ServerPacket::SkillMove(motion));
            }
        }
        // Une parade ratée : sa recharge s'allonge, le client l'affiche
        for (id, skill, seconds) in tick.missed {
            if let Some(player) = self.players.get(&id) {
                player.connection.send(&ServerPacket::SkillCooldown { skill, seconds });
            }
        }
        // Vidés de leur sang par un effet sur la durée
        for id in tick.died {
            if let Some(player) = self.players.get_mut(&id) {
                player.stats.revive();
                player.stats.fallen = true;
                let name = player.name.clone();
                info!("{name} a succombé à ses blessures.");
                self.broadcast(&ServerPacket::ChatMessage {
                    sender: String::new(), message: format!("{name} a succombé à ses blessures")
                });
            }
        }
        for id in tick.changed {
            if let Some(player) = self.players.get(&id) {
                player.connection.send(&ServerPacket::StatsUpdate(player.stats.clone()));
            }
        }
    }

    /// Investit un point du joueur dans une compétence, si la roue l'accepte, puis lui renvoie
    /// ses statistiques (inchangées en cas de refus, ce qui défait ce que son client a affiché)
    fn learn_skill(&mut self, id: PlayerId, skill: &str) {
        let Some(player) = self.players.get_mut(&id) else { return };
        if let Err(error) = self.skill_wheel.learn(&mut player.stats, skill) {
            warn!("{} n'apprend pas {skill} : {}.", player.name, error.message());
        }
        player.connection.send(&ServerPacket::StatsUpdate(player.stats.clone()));
    }

    fn leave(&mut self, id: PlayerId, reason: &str) {
        let Some(mut player) = self.players.remove(&id) else { return };
        // Ses compétences du présent lui reviennent, celles de la vision s'effacent
        if let Some(vision) = player.vision.as_mut() {
            std::mem::take(&mut vision.present_skills).restore(&mut player.stats);
        }
        self.skill_runner.forget_with(id, &mut self.creatures);
        info!("{} a quitté la partie ({reason}).", player.name);
        // Parti en pleine vision : il revient là où il l'avait commencée
        if let Some(position) = player.vision.as_ref().map(|v| v.back).or(player.position) {
            self.last_positions.insert(player.name.clone(), position);
        }
        self.last_stats.insert(player.name.clone(), player.stats);
        self.broadcast(&ServerPacket::PlayerLeft { player_id: id });
        self.broadcast(&ServerPacket::ChatMessage { sender: String::new(), message: format!("{} a quitté la partie", player.name) });
    }

    /// Fait entrer le joueur `id` dans la vision du temple le plus proche : il se retrouve seul
    /// dans le passé, devant la grande porte de la ville-souvenir, avec l'armée qui s'y masse.
    /// Renvoie la raison d'un refus.
    pub fn enter_vision(&mut self, id: PlayerId) -> Result<(), VisionError> {
        let player = self.players.get(&id).ok_or(VisionError::UnknownPlayer)?;
        if player.vision.is_some() {
            return Err(VisionError::AlreadyInVision);
        }
        let back = player.position.ok_or(VisionError::UnknownPosition)?;
        let pos = self.geometry.block_at_point(back.as_dvec3()).ok_or(VisionError::OffPlanet)?;
        let culture = player.appearance.as_deref().and_then(|a| Culture::from_espece_id(&a.espece)).unwrap_or(Culture::Humains);
        let entry = self.generator.vision_entry(pos.face, pos.x, pos.z, VISION_TEMPLE_BLOCKS, culture).ok_or(VisionError::NoTemple)?;
        let (site, holder) = (entry.site, entry.holder);
        let generator = self.generator.with_epoch(Epoch::Past(holder));
        let feet = self.geometry.corner(site.face, entry.feet.x as f64 + 0.5, entry.feet.y as f64, entry.feet.z as f64 + 0.5).as_vec3();
        let rank = Culture::ALL.iter().position(|&c| c == holder).expect("peuple connu") as u8;
        let player = self.players.get_mut(&id).expect("joueur en ligne");
        info!(
            "{} entre dans la vision du temple {:?} ({}, {}), tenu par les {}.",
            player.name,
            site.face,
            site.center().0,
            site.center().1,
            holder.name()
        );
        // Un simple soldat : ses compétences sont mises de côté jusqu'à l'éveil
        let present_skills = herocraft_common::vision::PresentSkills::set_aside(&mut player.stats);
        // L'éclat du tutoriel, pris dans sa roche, sur le terrain de l'armée
        let edits = TerrainEdits::new(None);
        if let Some(rock) = herocraft_common::blocks().find(herocraft_common::vision::SHARD_ROCK) {
            edits.set_block(&generator, entry.shard, rock);
        }
        player.vision = Some(Box::new(Vision { site, holder, generator, edits, back, present_skills, awakened: false }));
        player.position = Some(feet);
        player.connection.send(&ServerPacket::Vision { holder: Some(rank), feet });
        player.connection.send(&ServerPacket::StatsUpdate(player.stats.clone()));
        // Les autres ne le voient plus
        self.broadcast(&ServerPacket::PlayerLeft { player_id: id });
        Ok(())
    }

    /// Le joueur `id` a ramassé l'éclat de sa vision : les premières compétences de sa voie
    /// s'ouvrent, une seule fois
    fn awaken_in_vision(&mut self, id: PlayerId) {
        let Some(player) = self.players.get_mut(&id) else { return };
        let Some(vision) = player.vision.as_mut() else { return };
        if std::mem::replace(&mut vision.awakened, true) {
            return;
        }
        let names = herocraft_common::vision::awaken(&mut player.stats);
        info!("{} s'éveille dans la vision : {}.", player.name, names.join(", "));
        player.connection.send(&ServerPacket::StatsUpdate(player.stats.clone()));
    }

    /// Ramène le joueur `id` de sa vision, là où il l'avait commencée ; ses blocs de la vision
    /// s'effacent
    pub fn leave_vision(&mut self, id: PlayerId) {
        let Some(player) = self.players.get_mut(&id) else { return };
        let Some(vision) = player.vision.take() else { return };
        vision.present_skills.restore(&mut player.stats);
        player.connection.send(&ServerPacket::StatsUpdate(player.stats.clone()));
        player.position = Some(vision.back);
        player.connection.send(&ServerPacket::Vision { holder: None, feet: vision.back });
        info!("{} revient de la vision.", player.name);
        let (name, appearance) = (player.name.clone(), player.appearance.clone());
        let player = &self.players[&id];
        for other in self.players.values().filter(|p| p.id != id && p.vision.is_none()) {
            player.connection.send(&ServerPacket::PlayerJoined { player_id: other.id, name: other.name.clone() });
            if let Some(appearance) = &other.appearance {
                player.connection.send(&ServerPacket::PlayerAppearance { player_id: other.id, appearance: appearance.clone() });
            }
            other.connection.send(&ServerPacket::PlayerJoined { player_id: id, name: name.clone() });
            if let Some(appearance) = &appearance {
                other.connection.send(&ServerPacket::PlayerAppearance { player_id: id, appearance: appearance.clone() });
            }
        }
    }

    fn broadcast_player_states(&self) {
        if self.players.len() < 2 {
            return;
        }
        let states: Vec<PlayerState> = self
            .players
            .values()
            .filter(|p| p.vision.is_none())
            .filter_map(|p| p.position.map(|position| PlayerState { player_id: p.id, position, yaw: p.yaw, pitch: p.pitch }))
            .collect();
        // Chacun reçoit les autres, pas lui-même ; celui qui vit une vision y est seul
        for player in self.players.values().filter(|p| p.vision.is_none()) {
            let others: Vec<PlayerState> = states.iter().filter(|s| s.player_id != player.id).copied().collect();
            if !others.is_empty() {
                player.connection.send(&ServerPacket::PlayerStates(others));
            }
        }
    }

    /// Montre à chaque joueur les créatures de son voisinage : celles qui y entrent sont annoncées,
    /// celles qui en sortent (ou ont disparu) retirées, les autres ont leur position à jour
    fn send_creatures(&mut self) {
        let Self { players, creatures, geometry, .. } = self;
        let range = CREATURE_RANGE_BLOCKS * geometry.block_height as f32;
        let registry = creatures.registry();
        for player in players.values_mut() {
            let Some(feet) = player.position else { continue };
            player.visible_scratch.clear();
            let mut states: Vec<CreatureState> = Vec::new();
            // Les bêtes du présent n'entrent pas dans une vision
            if player.vision.is_none() {
                for creature in creatures.iter_near(feet, range).filter(|c| !c.is_hidden()) {
                    player.visible_scratch.insert(creature.id);
                    if player.known_creatures.contains(&creature.id) {
                        states.push(creature.state());
                    } else {
                        // Un habitant ou un voyageur : sa fiche d'abord, pour le dessiner
                        if let Some(card) = creatures.villager_card(creature.id) {
                            player
                                .connection
                                .send(&ServerPacket::VillagerCard { creature_id: creature.id, card: Box::new((**card).clone()) });
                        }
                        let species = registry.get(creature.species).map(|s| s.id.clone()).unwrap_or_default();
                        player.connection.send(&ServerPacket::CreatureSpawned { species, state: creature.state() });
                    }
                }
            }
            let gone: Vec<CreatureId> = player.known_creatures.difference(&player.visible_scratch).copied().collect();
            if !gone.is_empty() {
                player.connection.send(&ServerPacket::CreaturesDespawned(gone));
            }
            if !states.is_empty() {
                player.connection.send(&ServerPacket::CreatureStates(states));
            }
            std::mem::swap(&mut player.known_creatures, &mut player.visible_scratch);
        }
    }

    /// Envoie un paquet à tous les joueurs en ligne
    fn broadcast(&self, packet: &ServerPacket) {
        let frame = encode_frame(packet);
        for player in self.players.values() {
            player.connection.send_frame(frame.clone());
        }
    }
}

/// Réponse d'une commande, au seul joueur qui l'a tapée
/// Les joueurs connectés, tels que les compétences les voient
struct PlayersView<'a>(&'a mut HashMap<PlayerId, ConnectedPlayer>);

impl SkillPlayers for PlayersView<'_> {
    fn ids(&self) -> Vec<PlayerId> {
        self.0.keys().copied().collect()
    }

    fn feet(&self, id: PlayerId) -> Option<Vec3> {
        self.0.get(&id).and_then(|p| p.position)
    }

    fn stats_mut(&mut self, id: PlayerId) -> Option<&mut CharacterStats> {
        self.0.get_mut(&id).map(|p| &mut p.stats)
    }
}

fn tell(player: &ConnectedPlayer, message: &str) {
    player.connection.send(&ServerPacket::ChatMessage { sender: String::new(), message: message.to_string() });
}

fn reject(connection: &ClientConnection, reason: &str) {
    warn!("Connexion de {} refusée : {reason}", connection.peer_addr());
    connection.send(&ServerPacket::Disconnect(reason.to_string()));
}

/// Identifiant de partie tiré au hasard (clés aléatoires de `RandomState`)
fn random_instance() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_server(seed: u64) -> Server {
        Server::bind(ServerConfig {
            bind: "127.0.0.1:0".into(),
            seed,
            save_dir: None,
            rules: GameRules { mode: herocraft_common::GameMode::Adventure, cheats: true },
        })
        .unwrap()
    }

    #[test]
    fn console_commands_basic_responses() {
        let mut server = test_server(2026);
        assert_eq!(server.seed(), 2026);
        assert_eq!(server.console_command("seed"), vec!["Seed: 2026"]);
        assert_eq!(server.console_command("list"), vec!["0 player(s) online: "]);
        assert!(server.console_command("help")[0].contains("Commands:"));
        assert!(server.console_command("").is_empty());
        assert!(server.console_command("unknown_cmd")[0].starts_with("Unknown command:"));
    }

    #[test]
    fn console_weather_and_season_update_sky() {
        let mut server = test_server(42);
        let initial_time = server.sky_time();

        let reply = server.console_command("weather rain");
        assert_eq!(reply, vec!["Weather forced to rain"]);
        assert_eq!(server.clock.forced, Some(herocraft_common::WeatherKind::Rain));

        let reply = server.console_command("weather auto");
        assert_eq!(reply, vec!["Natural weather is back"]);
        assert_eq!(server.clock.forced, None);

        let reply = server.console_command("season winter");
        assert!(reply[0].contains("Winter"));
        assert!(server.sky_time() >= initial_time);
    }

    #[test]
    fn set_sky_ignores_invalid_time() {
        let mut server = test_server(7);
        let before = server.sky_time();
        server.set_sky(Some(-10.0), None);
        server.set_sky(Some(f64::NAN), None);
        assert_eq!(server.sky_time(), before);
        server.set_sky(Some(123.5), None);
        assert_eq!(server.sky_time(), 123.5);
    }

    #[test]
    fn enter_vision_unknown_player_returns_error() {
        let mut server = test_server(7);
        assert_eq!(server.enter_vision(PlayerId(999)), Err(VisionError::UnknownPlayer));
    }
}
