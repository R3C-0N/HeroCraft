//! Commandes tapées dans le chat : une ligne qui commence par « / » (`/tp 12 -40`, `/give stone 64`…).
//! Les noms des commandes et leurs messages sont en anglais.
//!
//! Ce module lit la ligne (`parse`), propose la suite au Tab (`complete`) et décrit chaque commande
//! (`/help`). C'est la boucle de jeu qui les exécute (`main.rs`, `run_command`).

/// Effet applicable via `/effect`
#[derive(Debug, Clone, PartialEq)]
pub enum EffectKind {
    Heal,
    Speed(f32),
    Shield { amount: f32, duration: f32 },
    Invisibility { duration: f32 },
    Mana,
    Stamina,
    Feed,
    Slow { fraction: f32, duration: f32 },
    Stun { duration: f32 },
    Clear,
}

/// Filtre de visualisation de la planète (`/filter`)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewFilter {
    Tectonics,
    Currents,
    Off,
}

impl ViewFilter {
    pub fn name(self) -> &'static str {
        match self {
            ViewFilter::Tectonics => "tectonics",
            ViewFilter::Currents => "currents",
            ViewFilter::Off => "off",
        }
    }
}

/// Une commande lue dans le chat
/// Spectacles du ciel de nuit que `/sky` peut forcer
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkyShowCommand {
    Meteors,
    Aurora,
    Auto,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Liste des commandes, ou détail de l'une d'elles
    Help(Option<String>),
    /// Téléportation au sol à cette latitude et longitude (degrés), `height` blocs au-dessus
    TeleportLatLon {
        lat: f32,
        lon: f32,
        height: f32,
    },
    /// Téléportation près d'un autre joueur (en ligne)
    TeleportPlayer(String),
    /// Téléportation vers le biome le plus proche
    TeleportBiome(herocraft_world::BiomeType),
    /// Téléportation vers la structure la plus proche
    TeleportStructure(herocraft_world::StructureKind),
    /// Localisation d'un biome, d'une structure ou d'un joueur (retour cliquable)
    FindBiome(herocraft_world::BiomeType),
    FindStructure(herocraft_world::StructureKind),
    FindPlayer(String),
    /// Retour au point d'apparition
    Spawn,
    /// Position du joueur
    Position,
    /// Heure locale
    TimeQuery,
    /// Règle l'heure locale (0 à 24 h)
    TimeSet(f32),
    /// Vitesse du ciel (1 : jour de 20 min, 0 : ciel figé)
    TimeSpeed(f32),
    /// Graine de la planète
    Seed,
    /// Nouvelle planète, de cette graine ou tirée au hasard (solo)
    Planet(Option<u64>),
    /// Donne `count` exemplaires d'un bloc ou d'un objet (identifiant de sa fiche)
    Give {
        item: String,
        count: u16,
    },
    /// Pose `count` exemplaires d'un bloc ou d'un objet au sol, devant le joueur (pour essayer
    /// le ramassage, une Pierre du Néant par exemple)
    Drop {
        item: String,
        count: u16,
    },
    /// Vole ou cesse de voler
    Fly,
    /// Recule la caméra à `distance` blocs du héros (0 : première personne), tournée vers
    /// `yaw` degrés (0 : nord, 90 : est) et inclinée de `pitch` degrés (négatif : vers le bas)
    Camera {
        distance: f32,
        yaw: Option<f32>,
        pitch: Option<f32>,
    },
    /// Effet sur le personnage (`/effect heal`, `/effect speed 3`, `/effect shield`…)
    Effect(EffectKind),
    /// Fait apparaître `count` créatures devant le joueur (identifiant de l'espèce)
    Summon {
        species: String,
        count: u32,
    },
    /// Lance une compétence apprise (identifiant de son fichier)
    Cast(String),
    /// Points d'expérience gagnés
    Experience(u64),
    /// Joueurs en ligne
    List,
    /// Efface le chat
    ClearChat,
    /// Temps qu'il fait (`None`), temps imposé (`Some(Some(kind))`) ou retour au temps naturel
    /// (`Some(None)`)
    Weather(Option<Option<herocraft_common::WeatherKind>>),
    /// Saison et jour de l'année (`None`), ou passage au début d'une saison (hémisphère nord)
    Season(Option<herocraft_world::Season>),
    /// Spectacle du ciel de nuit forcé : étoiles filantes, aurores, ou retour au ciel naturel
    Sky(SkyShowCommand),
    /// Filtre plaques tectoniques ou courants marins sur la planète, ou aucun
    Filter(ViewFilter),
    /// Vue satellite remise à sa place de départ
    ResetView,
    /// Entre dans la vision du temple le plus proche (`true`) ou en revient
    Vision(bool),
    /// Liste des cinématiques (`None`), ou lecture de l'une d'elles
    Cinematic(Option<String>),
    /// Envoie un événement du jeu (`nom clé=valeur…`), qui peut déclencher une cinématique
    Event(String),
    /// Ouvre le créateur du Néant (éventuellement directement à un jalon)
    VoidCreator(Option<String>),
}

/// Une commande : nom, arguments, description (affichés par `/help`)
pub(crate) struct CommandHelp {
    pub name: &'static str,
    pub usage: &'static str,
    pub description: &'static str,
}

/// Toutes les commandes, dans l'ordre de `/help`
pub(crate) const COMMANDS: &[CommandHelp] = &[
    CommandHelp { name: "help", usage: "/help [command]", description: "List the commands, or explain one" },
    CommandHelp {
        name: "tp",
        usage: "/tp <latitude> <longitude> [height] | /tp <player> | /tp biome <biome> | /tp structure <structure>",
        description: "Teleport to coordinates, a player, or the nearest biome or structure",
    },
    CommandHelp {
        name: "find",
        usage: "/find biome <biome> | /find structure <structure> | /find player <player>",
        description: "Locate the nearest biome, structure, or a player (click the result in chat to teleport)",
    },
    CommandHelp { name: "spawn", usage: "/spawn", description: "Go back to the spawn point" },
    CommandHelp { name: "pos", usage: "/pos", description: "Show your latitude, longitude, altitude and block" },
    CommandHelp {
        name: "time",
        usage: "/time [set <0-24|hh:mm|sunrise|day|noon|sunset|night|midnight>] | /time speed <factor>",
        description: "Show or set the local time, or change how fast the sky moves (1 = 20 min day, 0 = frozen)",
    },
    CommandHelp {
        name: "weather",
        usage: "/weather [clear|cloudy|rain|storm|snow|fog|sandstorm|blizzard|auto]",
        description: "Show the weather, force it everywhere, or let nature decide again (auto)",
    },
    CommandHelp {
        name: "sky",
        usage: "/sky [meteors|aurora|auto]",
        description: "Force a meteor shower or auroras tonight (they also come by themselves), or let the sky decide again (auto)",
    },
    CommandHelp {
        name: "season",
        usage: "/season [spring|summer|autumn|winter]",
        description: "Show the season, or jump to the start of one (northern hemisphere; the south has the opposite)",
    },
    CommandHelp { name: "seed", usage: "/seed", description: "Show the planet seed" },
    CommandHelp {
        name: "planet",
        usage: "/planet [seed]",
        description: "Generate a new planet, random or from a seed (single player only)",
    },
    CommandHelp {
        name: "give",
        usage: "/give <item> [count]",
        description: "Put blocks or items in your inventory (Tab completes the name)",
    },
    CommandHelp {
        name: "drop",
        usage: "/drop <item> [count]",
        description: "Drop blocks or items on the ground in front of you (Tab completes the name)",
    },
    CommandHelp { name: "fly", usage: "/fly", description: "Toggle flight" },
    CommandHelp {
        name: "camera",
        usage: "/camera <distance> [yaw|~] [pitch|~]",
        description: "Put the camera some blocks behind the hero (0 = first person), facing yaw degrees (0 = north) and tilted pitch degrees (negative = down); ~ keeps the current angle",
    },
    CommandHelp {
        name: "effect",
        usage: "/effect <heal|speed [factor]|shield [amount] [sec]|invisibility [sec]|mana|stamina|feed|slow [sec]|stun [sec]|clear>",
        description: "Apply a status effect (heal, speed, shield, invisibility, mana, stamina, feed, slow, stun) or clear active effects",
    },
    CommandHelp { name: "summon", usage: "/summon <creature> [count]", description: "Spawn creatures in front of you" },
    CommandHelp { name: "vision", usage: "/vision [end]", description: "Enter the vision of the nearest temple, or leave it" },
    CommandHelp { name: "cast", usage: "/cast <skill>", description: "Cast a learned skill (Tab completes the name)" },
    CommandHelp { name: "xp", usage: "/xp <amount>", description: "Gain experience points" },
    CommandHelp { name: "list", usage: "/list", description: "List the players online" },
    CommandHelp { name: "clear", usage: "/clear", description: "Clear the chat" },
    CommandHelp { name: "cinematic", usage: "/cinematic [name]", description: "List the cinematics, or play one (Tab completes the name)" },
    CommandHelp {
        name: "filter",
        usage: "/filter <tectonics|currents|off>",
        description: "Show the tectonic plates or the ocean currents on the planet",
    },
    CommandHelp { name: "resetview", usage: "/resetview", description: "Put the satellite view back in its starting place" },
    CommandHelp {
        name: "void_creator",
        usage: "/void_creator [stone|path|fountain|arena|rift]",
        description: "Open the playable Void Stone character creator (optionally jumping to a phase)",
    },
    CommandHelp {
        name: "event",
        usage: "/event <name> [key=value ...]",
        description: "Send a game event at your feet, as the game would (e.g. /event stone_obtained stone=voidStone kind=whole)",
    },
];

/// Exemplaires au plus d'un `/give`, de créatures d'un `/summon`, et vitesse maximale
pub(crate) const MAX_GIVE: u16 = 64 * 36;
pub const MAX_SUMMON: u32 = 20;
/// Exemplaires au plus d'un `/drop`
pub(crate) const MAX_DROP: u16 = 64;
pub(crate) const MAX_SPEED: f32 = 20.0;
pub(crate) const MAX_XP: u64 = 1_000_000;

/// Commandes ouvertes à tous, triches ou non : les autres sont des triches
const FREE_COMMANDS: &[&str] = &["help", "pos", "seed", "list", "clear", "time", "weather", "season", "sky"];

/// Vrai si la commande de ce nom (« give », « tp »…) est une triche
pub fn is_cheat_command(name: &str) -> bool {
    !FREE_COMMANDS.contains(&name)
}

impl Command {
    /// Vrai si la commande n'est permise qu'avec les triches de la partie
    pub fn is_cheat(&self) -> bool {
        !matches!(
            self,
            Command::Help(_)
                | Command::Position
                | Command::TimeQuery
                | Command::Seed
                | Command::List
                | Command::ClearChat
                | Command::Weather(None)
                | Command::Season(None)
        )
    }
}

/// Lit une ligne de chat qui commence par « / ». Renvoie le message d'erreur à afficher sinon.
pub fn parse(line: &str) -> Result<Command, String> {
    let line = line.trim();
    let body = line.strip_prefix('/').ok_or_else(|| "Commands start with /".to_string())?;
    let mut words = body.split_whitespace();
    let name = words.next().unwrap_or_default().to_lowercase();
    let args: Vec<&str> = words.collect();
    let usage = || COMMANDS.iter().find(|c| c.name == name).map_or(String::new(), |c| format!("Usage: {}", c.usage));
    let wrong = |what: &str| format!("{what}. {}", usage());

    let parse_biome = |name: &str| {
        herocraft_world::BiomeType::parse(name).ok_or_else(|| {
            let names: Vec<_> = herocraft_world::BiomeType::ALL.iter().map(|b| b.command_name()).collect();
            wrong(&format!("Unknown biome \"{name}\" ({})", names.join(", ")))
        })
    };
    let parse_structure = |name: &str| {
        herocraft_world::StructureKind::parse(name).ok_or_else(|| {
            let names: Vec<_> = herocraft_world::StructureKind::ALL.iter().map(|s| s.command_name()).collect();
            wrong(&format!("Unknown structure \"{name}\" ({})", names.join(", ")))
        })
    };

    let command = match (name.as_str(), args.as_slice()) {
        ("help" | "?", []) => Command::Help(None),
        ("help" | "?", [command]) => Command::Help(Some(command.trim_start_matches('/').to_lowercase())),
        ("tp" | "teleport", [sub, target]) if sub.eq_ignore_ascii_case("biome") => Command::TeleportBiome(parse_biome(target)?),
        ("tp" | "teleport", [sub, target]) if sub.eq_ignore_ascii_case("structure") => Command::TeleportStructure(parse_structure(target)?),
        ("tp" | "teleport", [player]) => Command::TeleportPlayer(player.to_string()),
        ("tp" | "teleport", [lat, lon, rest @ ..]) if rest.len() <= 1 => {
            let lat = number(lat).filter(|l| l.abs() <= 90.0).ok_or_else(|| wrong(&format!("Invalid latitude \"{lat}\" (-90 to 90)")))?;
            let lon =
                number(lon).filter(|l| l.abs() <= 180.0).ok_or_else(|| wrong(&format!("Invalid longitude \"{lon}\" (-180 to 180)")))?;
            let height = match rest.first() {
                Some(h) => number(h)
                    .filter(|h| (0.0..=10_000.0).contains(h))
                    .ok_or_else(|| wrong(&format!("Invalid height \"{h}\" (0 to 10000 blocks)")))?,
                None => 0.0,
            };
            Command::TeleportLatLon { lat, lon, height }
        }
        ("find" | "locate", [sub, target]) if sub.eq_ignore_ascii_case("biome") => Command::FindBiome(parse_biome(target)?),
        ("find" | "locate", [sub, target]) if sub.eq_ignore_ascii_case("structure") => Command::FindStructure(parse_structure(target)?),
        ("find" | "locate", [sub, player]) if sub.eq_ignore_ascii_case("player") => Command::FindPlayer(player.to_string()),
        ("spawn", []) => Command::Spawn,
        ("pos" | "where", []) => Command::Position,
        ("time", []) | ("time", ["query"]) => Command::TimeQuery,
        ("time", ["set", hour]) => Command::TimeSet(parse_hour(hour).ok_or_else(|| wrong(&format!("Invalid time \"{hour}\"")))?),
        ("time", ["speed", factor]) => Command::TimeSpeed(
            number(factor).filter(|f| (0.0..=100.0).contains(f)).ok_or_else(|| wrong(&format!("Invalid speed \"{factor}\" (0 to 100)")))?,
        ),
        ("seed", []) => Command::Seed,
        ("planet", []) => Command::Planet(None),
        ("planet", [seed]) => {
            Command::Planet(Some(seed.parse().map_err(|_| wrong(&format!("Invalid seed \"{seed}\" (a positive whole number)")))?))
        }
        ("give", [item, rest @ ..]) if rest.len() <= 1 => {
            let count = match rest.first() {
                Some(n) => n
                    .parse::<u16>()
                    .ok()
                    .filter(|n| (1..=MAX_GIVE).contains(n))
                    .ok_or_else(|| wrong(&format!("Invalid count \"{n}\" (1 to {MAX_GIVE})")))?,
                None => 1,
            };
            Command::Give { item: item.to_string(), count }
        }
        ("drop", [item, rest @ ..]) if rest.len() <= 1 => {
            let count = match rest.first() {
                Some(n) => n
                    .parse::<u16>()
                    .ok()
                    .filter(|n| (1..=MAX_DROP).contains(n))
                    .ok_or_else(|| wrong(&format!("Invalid count \"{n}\" (1 to {MAX_DROP})")))?,
                None => 1,
            };
            Command::Drop { item: item.to_string(), count }
        }
        ("fly", []) => Command::Fly,
        ("camera" | "cam", [distance, rest @ ..]) if rest.len() <= 2 => {
            let distance = number(distance)
                .filter(|d| (0.0..=2000.0).contains(d))
                .ok_or_else(|| wrong(&format!("Invalid distance \"{distance}\" (0 to 2000 blocks)")))?;
            let angle = |i: usize, max: f32| -> Result<Option<f32>, String> {
                rest.get(i)
                    .filter(|a| **a != "~")
                    .map(|a| number(a).filter(|v| v.abs() <= max).ok_or_else(|| wrong(&format!("Invalid angle \"{a}\""))))
                    .transpose()
            };
            Command::Camera { distance, yaw: angle(0, 360.0)?, pitch: angle(1, 89.0)? }
        }
        ("effect", [kind, rest @ ..]) => Command::Effect(parse_effect(kind, rest, &wrong)?),
        ("summon", [species, rest @ ..]) if rest.len() <= 1 => {
            let count = match rest.first() {
                Some(n) => n
                    .parse::<u32>()
                    .ok()
                    .filter(|n| (1..=MAX_SUMMON).contains(n))
                    .ok_or_else(|| wrong(&format!("Invalid count \"{n}\" (1 to {MAX_SUMMON})")))?,
                None => 1,
            };
            Command::Summon { species: species.to_string(), count }
        }
        ("vision", []) => Command::Vision(true),
        ("vision", ["end" | "leave" | "exit"]) => Command::Vision(false),
        ("cast", [skill]) => Command::Cast(skill.to_string()),
        ("xp" | "experience", [amount]) => Command::Experience(
            amount
                .parse()
                .ok()
                .filter(|n| (1..=MAX_XP).contains(n))
                .ok_or_else(|| wrong(&format!("Invalid amount \"{amount}\" (1 to {MAX_XP})")))?,
        ),
        ("list" | "who", []) => Command::List,
        ("clear", []) => Command::ClearChat,
        ("weather" | "meteo", []) => Command::Weather(None),
        ("weather" | "meteo", ["auto" | "natural" | "reset"]) => Command::Weather(Some(None)),
        ("weather" | "meteo", [kind]) => Command::Weather(Some(Some(
            herocraft_common::WeatherKind::parse(kind).ok_or_else(|| wrong(&format!("Unknown weather \"{kind}\"")))?,
        ))),
        ("sky" | "ciel", ["meteors" | "meteor" | "etoiles" | "shooting"]) => Command::Sky(SkyShowCommand::Meteors),
        ("sky" | "ciel", ["aurora" | "aurore" | "aurores" | "auroras"]) => Command::Sky(SkyShowCommand::Aurora),
        ("sky" | "ciel", ["auto" | "natural" | "reset"]) => Command::Sky(SkyShowCommand::Auto),
        ("season" | "saison", []) => Command::Season(None),
        ("season" | "saison", [season]) => {
            Command::Season(Some(herocraft_world::Season::parse(season).ok_or_else(|| wrong(&format!("Unknown season \"{season}\"")))?))
        }
        ("cinematic" | "cine", []) => Command::Cinematic(None),
        ("cinematic" | "cine", [id]) => Command::Cinematic(Some(id.to_string())),
        ("filter", ["tectonics" | "plates"]) => Command::Filter(ViewFilter::Tectonics),
        ("filter", ["currents" | "ocean"]) => Command::Filter(ViewFilter::Currents),
        ("filter", ["off" | "none"]) => Command::Filter(ViewFilter::Off),
        ("resetview", []) => Command::ResetView,
        ("void_creator", []) => Command::VoidCreator(None),
        ("void_creator", [phase]) => Command::VoidCreator(Some(phase.to_string())),
        ("event", [_, ..]) => {
            if args[1..].iter().any(|a| !a.contains('=') || a.starts_with('=')) {
                return Err(wrong("Tags are written key=value"));
            }
            Command::Event(args.join(" "))
        }
        ("", _) => return Err("Type /help to list the commands".into()),
        (other, _) if COMMANDS.iter().any(|c| c.name == other) => return Err(wrong("Wrong arguments")),
        (other, _) => return Err(format!("Unknown command /{other}. Type /help to list the commands")),
    };
    Ok(command)
}

/// Effets supportés par `/effect`
const EFFECT_NAMES: &[&str] = &["clear", "feed", "heal", "invisibility", "mana", "shield", "slow", "speed", "stamina", "stun"];

fn parse_effect(kind: &str, rest: &[&str], wrong: &dyn Fn(&str) -> String) -> Result<EffectKind, String> {
    let duration = |arg: &str, max: f32| {
        number(arg).filter(|d| (0.5..=max).contains(d)).ok_or_else(|| wrong(&format!("Invalid duration \"{arg}\" (0.5 to {max} s)")))
    };
    match (kind.to_lowercase().as_str(), rest) {
        ("heal", []) => Ok(EffectKind::Heal),
        ("speed", []) => Ok(EffectKind::Speed(2.0)),
        ("speed", [factor]) => number(factor)
            .filter(|f| (0.1..=MAX_SPEED).contains(f))
            .map(EffectKind::Speed)
            .ok_or_else(|| wrong(&format!("Invalid speed \"{factor}\" (0.1 to {MAX_SPEED})"))),
        ("shield", []) => Ok(EffectKind::Shield { amount: 100.0, duration: 30.0 }),
        ("shield", [amount]) => {
            let amount = number(amount)
                .filter(|a| (1.0..=100_000.0).contains(a))
                .ok_or_else(|| wrong(&format!("Invalid shield \"{amount}\" (1 to 100000)")))?;
            Ok(EffectKind::Shield { amount, duration: 30.0 })
        }
        ("shield", [amount, sec]) => {
            let amount = number(amount)
                .filter(|a| (1.0..=100_000.0).contains(a))
                .ok_or_else(|| wrong(&format!("Invalid shield \"{amount}\" (1 to 100000)")))?;
            Ok(EffectKind::Shield { amount, duration: duration(sec, 3600.0)? })
        }
        ("invisibility" | "invis" | "invisible", []) => Ok(EffectKind::Invisibility { duration: 30.0 }),
        ("invisibility" | "invis" | "invisible", [sec]) => Ok(EffectKind::Invisibility { duration: duration(sec, 3600.0)? }),
        ("mana", []) => Ok(EffectKind::Mana),
        ("stamina", []) => Ok(EffectKind::Stamina),
        ("feed" | "food" | "satiety", []) => Ok(EffectKind::Feed),
        ("slow", []) => Ok(EffectKind::Slow { fraction: 0.5, duration: 10.0 }),
        ("slow", [sec]) => Ok(EffectKind::Slow { fraction: 0.5, duration: duration(sec, 600.0)? }),
        ("stun", []) => Ok(EffectKind::Stun { duration: 3.0 }),
        ("stun", [sec]) => Ok(EffectKind::Stun { duration: duration(sec, 120.0)? }),
        ("clear" | "reset", []) => Ok(EffectKind::Clear),
        _ => Err(wrong(&format!("Unknown or invalid effect \"{kind}\""))),
    }
}

/// Nombre décimal, virgule acceptée (« 45,5 »)
fn number(text: &str) -> Option<f32> {
    text.replace(',', ".").parse::<f32>().ok().filter(|n| n.is_finite())
}

/// Heure de 0 à 24 : « 14 », « 6.5 », « 18:30 » ou un mot (noon, night…)
pub(crate) fn parse_hour(text: &str) -> Option<f32> {
    let named = match text.to_lowercase().as_str() {
        "sunrise" | "dawn" => Some(6.0),
        "day" | "morning" => Some(8.0),
        "noon" | "midday" => Some(12.0),
        "sunset" | "dusk" => Some(18.0),
        "night" => Some(21.0),
        "midnight" => Some(0.0),
        _ => None,
    };
    if named.is_some() {
        return named;
    }
    let hour = match text.split_once([':', 'h']) {
        Some((h, m)) => {
            let h: u32 = h.parse().ok()?;
            let m: u32 = if m.is_empty() { 0 } else { m.parse().ok()? };
            (m < 60).then_some(h as f32 + m as f32 / 60.0)?
        }
        None => number(text)?,
    };
    (0.0..=24.0).contains(&hour).then_some(hour % 24.0)
}

/// Heure lisible (« 14:05 »)
pub fn format_hour(hour: f32) -> String {
    let minutes = (hour.rem_euclid(24.0) * 60.0).round() as u32 % (24 * 60);
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// Ce que Tab peut proposer selon la commande : blocs et objets, créatures, joueurs
pub struct CompletionSources<'a> {
    pub items: &'a [String],
    pub creatures: &'a [String],
    pub players: &'a [String],
    pub cinematics: &'a [String],
    /// Triches de la partie : sans elles, Tab ne propose pas les commandes de triche
    pub cheats: bool,
}

/// Suites possibles du dernier mot de `line` (« /gi » → « /give », « /give cob » → « /give
/// cobbleStone »…), chacune étant la ligne complète. Vide si rien ne correspond.
pub fn complete(line: &str, sources: &CompletionSources) -> Vec<String> {
    let Some(body) = line.strip_prefix('/') else { return Vec::new() };
    let words: Vec<&str> = body.split(' ').collect();
    let (last, before) = words.split_last().expect("split renvoie au moins un morceau");
    let candidates: Vec<String> = match before {
        [] => COMMANDS.iter().filter(|c| sources.cheats || !is_cheat_command(c.name)).map(|c| c.name.to_string()).collect(),
        [command] => match command.to_lowercase().as_str() {
            "give" | "drop" => sources.items.to_vec(),
            "summon" => sources.creatures.to_vec(),
            "cast" => herocraft_common::skills().iter().filter(|s| s.is_castable()).map(|s| s.id.clone()).collect(),
            "tp" | "teleport" => {
                let mut opts = vec!["biome".to_string(), "structure".to_string()];
                opts.extend(sources.players.iter().cloned());
                opts
            }
            "find" | "locate" => ["biome", "player", "structure"].map(String::from).to_vec(),
            "effect" => EFFECT_NAMES.iter().map(|s| s.to_string()).collect(),
            "help" | "?" => COMMANDS.iter().filter(|c| sources.cheats || !is_cheat_command(c.name)).map(|c| c.name.to_string()).collect(),
            "time" => vec!["set".into(), "speed".into()],
            "weather" | "meteo" => ["clear", "cloudy", "rain", "storm", "snow", "auto"].map(String::from).to_vec(),
            "season" | "saison" => ["spring", "summer", "autumn", "winter"].map(String::from).to_vec(),
            "sky" | "ciel" => ["meteors", "aurora", "auto"].map(String::from).to_vec(),
            "cinematic" | "cine" => sources.cinematics.to_vec(),
            "void_creator" => ["stone", "path", "fountain", "arena", "rift"].map(String::from).to_vec(),
            "filter" => ["tectonics", "currents", "off"].map(String::from).to_vec(),
            _ => Vec::new(),
        },
        [command, sub] if command.eq_ignore_ascii_case("time") && sub.eq_ignore_ascii_case("set") => {
            ["sunrise", "day", "noon", "sunset", "night", "midnight"].map(String::from).to_vec()
        }
        [command, sub]
            if (command.eq_ignore_ascii_case("find")
                || command.eq_ignore_ascii_case("locate")
                || command.eq_ignore_ascii_case("tp")
                || command.eq_ignore_ascii_case("teleport"))
                && sub.eq_ignore_ascii_case("biome") =>
        {
            herocraft_world::BiomeType::ALL.iter().map(|b| b.command_name().to_string()).collect()
        }
        [command, sub]
            if (command.eq_ignore_ascii_case("find")
                || command.eq_ignore_ascii_case("locate")
                || command.eq_ignore_ascii_case("tp")
                || command.eq_ignore_ascii_case("teleport"))
                && sub.eq_ignore_ascii_case("structure") =>
        {
            herocraft_world::StructureKind::ALL.iter().map(|s| s.command_name().to_string()).collect()
        }
        [command, sub]
            if (command.eq_ignore_ascii_case("find") || command.eq_ignore_ascii_case("locate")) && sub.eq_ignore_ascii_case("player") =>
        {
            sources.players.to_vec()
        }
        _ => Vec::new(),
    };
    let prefix = last.to_lowercase();
    let head = &line[..line.len() - last.len()];
    let mut found: Vec<String> =
        candidates.into_iter().filter(|c| c.to_lowercase().starts_with(&prefix)).map(|c| format!("{head}{c}")).collect();
    found.sort_by_key(|c| c.to_lowercase());
    found.dedup();
    found
}

/// Texte de `/help` : toutes les commandes (sans les triches si elles sont coupées), ou le détail
/// de l'une
pub fn help(command: Option<&str>, cheats: bool) -> Result<Vec<String>, String> {
    match command {
        None => {
            let mut lines = vec!["Commands (Tab completes, ↑/↓ recall):".to_string()];
            lines.extend(
                COMMANDS.iter().filter(|c| cheats || !is_cheat_command(c.name)).map(|c| format!("{} — {}", c.usage, c.description)),
            );
            if !cheats {
                lines.push("Cheats are disabled in this world.".to_string());
            }
            Ok(lines)
        }
        Some(name) => {
            let c = COMMANDS.iter().find(|c| c.name == name).ok_or_else(|| format!("Unknown command /{name}"))?;
            Ok(vec![format!("{}: {}", c.usage, c.description)])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_commands() {
        assert_eq!(parse("/help"), Ok(Command::Help(None)));
        assert_eq!(parse("/HELP /tp"), Ok(Command::Help(Some("tp".into()))));
        assert_eq!(parse("/tp 45.5 -73,25"), Ok(Command::TeleportLatLon { lat: 45.5, lon: -73.25, height: 0.0 }));
        assert_eq!(parse("/tp 0 0 30"), Ok(Command::TeleportLatLon { lat: 0.0, lon: 0.0, height: 30.0 }));
        assert_eq!(parse("/tp Mat"), Ok(Command::TeleportPlayer("Mat".into())));
        assert_eq!(parse("/time set noon"), Ok(Command::TimeSet(12.0)));
        assert_eq!(parse("/time set 18:30"), Ok(Command::TimeSet(18.5)));
        assert_eq!(parse("/time speed 0"), Ok(Command::TimeSpeed(0.0)));
        assert_eq!(parse("/time"), Ok(Command::TimeQuery));
        assert_eq!(parse("/planet 1234"), Ok(Command::Planet(Some(1234))));
        assert_eq!(parse("/give cobbleStone 64"), Ok(Command::Give { item: "cobbleStone".into(), count: 64 }));
        assert_eq!(parse("/give torch"), Ok(Command::Give { item: "torch".into(), count: 1 }));
        assert_eq!(parse("/summon loup 3"), Ok(Command::Summon { species: "loup".into(), count: 3 }));
        assert_eq!(parse("/effect heal"), Ok(Command::Effect(EffectKind::Heal)));
        assert_eq!(parse("  /effect speed 4 "), Ok(Command::Effect(EffectKind::Speed(4.0))));
        assert_eq!(parse("/effect shield 250 15"), Ok(Command::Effect(EffectKind::Shield { amount: 250.0, duration: 15.0 })));
        assert_eq!(parse("/effect invisibility 20"), Ok(Command::Effect(EffectKind::Invisibility { duration: 20.0 })));
        assert_eq!(parse("/effect clear"), Ok(Command::Effect(EffectKind::Clear)));
        assert_eq!(parse("/find biome forest"), Ok(Command::FindBiome(herocraft_world::BiomeType::Forest)));
        assert_eq!(parse("/find structure temple"), Ok(Command::FindStructure(herocraft_world::StructureKind::Temple)));
        assert_eq!(parse("/find player Mat"), Ok(Command::FindPlayer("Mat".into())));
        assert_eq!(parse("/tp biome snow_peaks"), Ok(Command::TeleportBiome(herocraft_world::BiomeType::SnowPeaks)));
        assert_eq!(parse("/tp structure capital"), Ok(Command::TeleportStructure(herocraft_world::StructureKind::Capital)));
        assert_eq!(parse("/fly"), Ok(Command::Fly));
        assert_eq!(parse("/camera 12 90 -30"), Ok(Command::Camera { distance: 12.0, yaw: Some(90.0), pitch: Some(-30.0) }));
        assert_eq!(parse("/camera 0"), Ok(Command::Camera { distance: 0.0, yaw: None, pitch: None }));
        assert!(parse("/camera 12 90 -95").is_err());
        assert_eq!(parse("/camera 20 ~ -40"), Ok(Command::Camera { distance: 20.0, yaw: None, pitch: Some(-40.0) }));
        assert_eq!(parse("/xp 250"), Ok(Command::Experience(250)));
        assert_eq!(parse("/cinematic"), Ok(Command::Cinematic(None)));
        assert_eq!(parse("/cinematic fin-de-la-vision"), Ok(Command::Cinematic(Some("fin-de-la-vision".into()))));
        assert_eq!(parse("/event stone_obtained stone=voidStone"), Ok(Command::Event("stone_obtained stone=voidStone".into())));
        assert!(parse("/event stone_obtained voidStone").is_err());
    }

    #[test]
    fn test_parse_errors_explain_usage() {
        assert!(parse("/tp 95 0").unwrap_err().contains("latitude"));
        assert!(parse("/give").unwrap_err().contains("Usage: /give"));
        assert!(parse("/summon loup 500").unwrap_err().contains("1 to 20"));
        assert!(parse("/effect speed 0").is_err());
        assert!(parse("/speed 4").is_err());
        assert!(parse("/heal").is_err());
        assert!(parse("/find biome unknown").is_err());
        assert!(parse("/tp structure unknown").is_err());
        assert!(parse("/time set 25").is_err());
        assert!(parse("/dance").unwrap_err().contains("Unknown command /dance"));
        assert!(parse("/").is_err());
    }

    #[test]
    fn test_hours() {
        assert_eq!(parse_hour("24"), Some(0.0));
        assert_eq!(parse_hour("6h30"), Some(6.5));
        assert_eq!(parse_hour("7h"), Some(7.0));
        assert_eq!(parse_hour("12:60"), None);
        assert_eq!(format_hour(13.999), "14:00");
        assert_eq!(format_hour(-1.0), "23:00");
    }

    #[test]
    fn test_complete() {
        let items = ["cobbleStone".to_string(), "coalOre".to_string(), "stone".to_string()];
        let creatures = ["loup".to_string(), "lapin".to_string()];
        let players = ["Mat".to_string()];
        let sources = CompletionSources { items: &items, creatures: &creatures, players: &players, cinematics: &[], cheats: true };
        assert_eq!(complete("/gi", &sources), vec!["/give"]);
        assert_eq!(complete("/give co", &sources), vec!["/give coalOre", "/give cobbleStone"]);
        assert_eq!(complete("/give COBB", &sources), vec!["/give cobbleStone"]);
        assert_eq!(complete("/summon lo", &sources), vec!["/summon loup"]);
        assert_eq!(complete("/tp m", &sources), vec!["/tp Mat"]);
        assert_eq!(complete("/tp st", &sources), vec!["/tp structure"]);
        assert_eq!(complete("/tp structure te", &sources), vec!["/tp structure temple"]);
        assert_eq!(complete("/find bi", &sources), vec!["/find biome"]);
        assert_eq!(complete("/find biome fo", &sources), vec!["/find biome forest"]);
        assert_eq!(complete("/find player m", &sources), vec!["/find player Mat"]);
        assert_eq!(complete("/effect sp", &sources), vec!["/effect speed"]);
        assert_eq!(complete("/time set n", &sources), vec!["/time set night", "/time set noon"]);
        assert!(complete("hello", &sources).is_empty());
        assert!(complete("/give stone 6", &sources).is_empty());
    }

    #[test]
    fn test_weather_and_season() {
        use herocraft_common::WeatherKind;
        assert_eq!(parse("/weather"), Ok(Command::Weather(None)));
        assert_eq!(parse("/weather storm"), Ok(Command::Weather(Some(Some(WeatherKind::Storm)))));
        assert_eq!(parse("/weather pluie"), Ok(Command::Weather(Some(Some(WeatherKind::Rain)))));
        assert_eq!(parse("/weather auto"), Ok(Command::Weather(Some(None))));
        assert!(parse("/weather hail").is_err());
        assert_eq!(parse("/drop voidStone"), Ok(Command::Drop { item: "voidStone".into(), count: 1 }));
        assert!(parse("/drop voidStone 65").unwrap_err().contains("1 to 64"));
        assert_eq!(parse("/season winter"), Ok(Command::Season(Some(herocraft_world::Season::Winter))));
        assert!(parse("/season monsoon").is_err());
        let sources = CompletionSources { items: &[], creatures: &[], players: &[], cinematics: &[], cheats: true };
        assert_eq!(complete("/weather st", &sources), vec!["/weather storm".to_string()]);
    }

    #[test]
    fn test_every_command_has_help_and_parses() {
        for c in COMMANDS {
            assert!(help(Some(c.name), true).is_ok());
        }
        // Chaque commande sans argument obligatoire se lit telle quelle
        for name in ["help", "spawn", "pos", "time", "seed", "planet", "fly", "vision", "list", "clear", "weather", "season", "cinematic"] {
            assert!(parse(&format!("/{name}")).is_ok(), "/{name}");
        }
    }

    #[test]
    fn test_cheats() {
        for line in
            ["/give stone", "/tp 0 0", "/summon loup", "/xp 10", "/fly", "/time set noon", "/weather storm", "/void_creator", "/vision"]
        {
            assert!(parse(line).unwrap().is_cheat(), "{line}");
        }
        for line in ["/help", "/pos", "/seed", "/list", "/clear", "/time", "/weather", "/season"] {
            assert!(!parse(line).unwrap().is_cheat(), "{line}");
        }
        let sources = CompletionSources { items: &[], creatures: &[], players: &[], cinematics: &[], cheats: false };
        assert!(complete("/gi", &sources).is_empty());
        assert_eq!(complete("/se", &sources), vec!["/season", "/seed"]);
        assert!(parse("/filter tectonics").unwrap().is_cheat());
        assert_eq!(parse("/filter off"), Ok(Command::Filter(ViewFilter::Off)));
        assert_eq!(parse("/resetview"), Ok(Command::ResetView));
        let lines = help(None, false).unwrap();
        assert!(!lines.iter().any(|l| l.starts_with("/give")));
        assert!(lines.iter().any(|l| l.starts_with("/pos")));
    }
}
