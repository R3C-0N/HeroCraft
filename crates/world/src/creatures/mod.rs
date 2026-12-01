//! Créatures : chaque zone de la planète a sa population, tirée de la graine du monde la première
//! fois qu'un joueur s'en approche, puis plus rien n'apparaît. Les bêtes s'y promènent au hasard,
//! s'endorment (ne sont plus simulées, mais gardées telles quelles) quand plus aucun joueur n'est
//! près, et se réveillent où elles étaient quand un joueur revient. Une bête tuée ne revient pas.
//! Voir `population` pour les zones et leur enregistrement.
//!
//! La même simulation tourne sur le serveur, qui fait autorité et diffuse les positions, et dans la
//! partie solo du client. Elle lit le terrain bloc par bloc (générateur + modifications) : une
//! créature marche sur les blocs posés, tombe dans les trous creusés, regarde quelques pas devant
//! elle pour contourner murs et falaises plutôt que de faire demi-tour, préfère la terre ferme et,
//! à l'eau, nage vers la rive la plus proche.
//! Corps, allure et biomes de chaque espèce viennent de sa description (`CreatureRegistry`).
//!
//! Une créature se tourne peu à peu vers son nouveau cap, saute pour monter sur un bloc, et, frappée
//! par un joueur, rougit, recule, puis s'enfuit ; sans vie, elle bascule sur le flanc et disparaît.
//!
//! Le tempérament de l'espèce règle sa réaction au joueur le plus proche : une bête craintive fuit
//! dès qu'il approche (de moins loin s'il est accroupi), une placide s'arrête pour le regarder, une curieuse le suit à distance.
//!
//! Chaque espèce vit à son rythme (`Activity`) : selon la hauteur du soleil là où elle se trouve, elle
//! est éveillée ou s'endort sur place, une bête après l'autre, jusqu'à ce que son heure revienne ou
//! qu'un coup la réveille.
//! Les bêtes apparues ensemble forment un troupeau : chacune revient vers ses voisines quand elle
//! s'en écarte et prend volontiers le cap de celles qui marchent. Quand l'une est frappée, les autres
//! s'affolent aussi, mais moins : elles courent moins vite et se calment plus tôt que la victime.
//!
//! Une bête dont la fiche décrit une attaque (`attack`) chasse : elle repère les joueurs et ses
//! proies à portée de vue, les poursuit et les frappe. Seule, elle mord dès qu'elle est au contact ;
//! en meute, elle n'ose qu'entourée de ses semblables, qui encerclent la cible avec elle ; à la
//! charge, elle vise, fonce en ligne droite, puis souffle. Frappée, elle riposte au lieu de fuir
//! (sauf une meute trop maigre). Les coups portés aux joueurs sont renvoyés par `tick`, qui laisse
//! au serveur ou à la partie solo le soin de les retirer des jauges de vie.

use std::collections::{HashMap, HashSet};
use std::f32::consts::{PI, TAU};
use std::path::PathBuf;
use std::sync::Arc;

use glam::{IVec3, Vec3};
use herocraft_common::skills::Status;
use herocraft_common::{
    AttackMode, BlockId, CORPSE_TIME, CREATURE_DEATH_TIME, CREATURE_HURT_TIME, Collider, CreatureAction, CreatureId, CreatureRegistry,
    CreatureShotEvent, CreatureSpecies, CreatureState, DEFAULT_PAUSE, DamageKind, ItemId, MOOD_HEARTS, MOOD_SATED, MOOD_TAMED,
    PLAYER_COLLIDER, PLAYER_HIT_DAMAGE, PlanetFace, PlayerId, Temperament, armor_factor, blocks, items, tangent_frame,
};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use rustc_hash::FxHashMap;

use crate::edits::{BlockGeometry, BlockPos, TerrainEdits, TerrainQuery, WORLD_HEIGHT};
use crate::generator::{BiomeType, PlanetWorldGenerator};
use crate::population::{PopulationSave, SleepingCreature, ZONE_BLOCKS, ZoneKey};

/// Un tir à lancer à la fin de la chasse : tireur, espèce, camp (invoqué), bouche, cible visée,
/// guidage, dégâts
pub(in crate::creatures) type Launch = (CreatureId, usize, bool, Vec3, Vec3, Option<projectiles::Homing>, f32, DamageKind);

#[path = "projectiles.rs"]
pub(in crate::creatures) mod projectiles;
pub use projectiles::{PlayerGuard, SkillContact, SkillShot};

/// Distance à laquelle le serveur montre une créature à un joueur, en blocs. Les zones dont le
/// centre est à moins de cette distance (plus une demi-diagonale de zone) sont éveillées.
pub const CREATURE_RANGE_BLOCKS: f32 = 96.0;
/// Demi-diagonale d'une zone, en blocs : une zone s'éveille dès qu'une partie peut être à portée
pub(in crate::creatures) const ZONE_HALF_DIAGONAL: f32 = ZONE_BLOCKS as f32 * std::f32::consts::FRAC_1_SQRT_2;
/// Zones par côté d'un groupe de zones (recherche des zones proches des joueurs)
pub(in crate::creatures) const ZONE_GROUP: i32 = 8;
/// Demi-diagonale d'un groupe de zones, en blocs
pub(in crate::creatures) const ZONE_GROUP_HALF_DIAGONAL: f32 = (ZONE_GROUP * ZONE_BLOCKS) as f32 * std::f32::consts::FRAC_1_SQRT_2;
/// Marge avant qu'une zone éveillée ne se rendorme, en blocs : un joueur qui fait les cent pas à la
/// limite ne la réveille et ne l'endort pas sans cesse
pub(in crate::creatures) const SLEEP_MARGIN_BLOCKS: f32 = 24.0;
/// Chance qu'une zone reçoive un groupe à sa création (l'espèce tirée a encore sa propre chance)
pub(in crate::creatures) const ZONE_GROUP_CHANCE: f64 = 0.25;
/// Écart des bêtes d'un groupe autour de son centre, en blocs
pub(in crate::creatures) const GROUP_SPREAD: i32 = 3;
/// Premier identifiant des bêtes posées à la main : celles des zones sont numérotées par zone en dessous
pub(in crate::creatures) const MANUAL_ID_BASE: u64 = 1 << 48;
/// Nom du fichier de la population dans le dossier de sauvegarde d'un monde
pub(crate) const POPULATION_FILE: &str = "creatures.json";
/// Chute, en blocs par seconde²
pub(in crate::creatures) const GRAVITY: f32 = 20.0;
/// Hauteur de marche franchie d'un saut, en blocs
pub(in crate::creatures) const STEP_BLOCKS: f32 = 1.0;
/// Élan d'un saut, en blocs par seconde : de quoi monter un peu plus haut qu'une marche
pub(in crate::creatures) const JUMP_SPEED: f32 = 7.2;
/// Vitesse à laquelle une créature se tourne, en radians par seconde
pub(in crate::creatures) const TURN_SPEED: f32 = 4.0;
/// Écart au cap visé sous lequel elle le considère atteint, en radians
pub(in crate::creatures) const FACING_TOLERANCE: f32 = 0.1;
/// Recul d'un coup : vitesse dans le plan, en blocs par seconde, et petit bond
pub(in crate::creatures) const KNOCKBACK_SPEED: f32 = 6.0;
pub(in crate::creatures) const KNOCKBACK_HOP: f32 = 4.5;
/// Freinage du recul, par seconde
pub(in crate::creatures) const KNOCKBACK_DAMPING: f32 = 5.0;
/// Vitesse d'une bête rabattue au sol par une compétence (`slam`), en blocs par seconde
pub(in crate::creatures) const SLAM_SPEED: f32 = 40.0;
/// Chute sans dommage d'une bête projetée en l'air (`launch`), en blocs, et dégâts par bloc au-delà
pub(in crate::creatures) const LAUNCH_SAFE_FALL: f32 = 3.0;
pub(in crate::creatures) const LAUNCH_FALL_DAMAGE: f32 = 3.0;
/// Fuite après un coup : durée, en secondes, et allure par rapport à la marche
pub(in crate::creatures) const PANIC_TIME: f32 = 4.0;
pub(in crate::creatures) const PANIC_SPEED: f32 = 1.8;
/// Une bête craintive fuit un joueur plus près que ça, en blocs, pendant `FLEE_TIME` secondes avant
/// de jeter un nouveau coup d'œil
pub(in crate::creatures) const FLEE_RADIUS_BLOCKS: f32 = 8.0;
/// Rayon de fuite face à un joueur accroupi, qui s'approche sans bruit, en blocs
pub(in crate::creatures) const FLEE_RADIUS_CROUCHING_BLOCKS: f32 = 3.0;
pub(in crate::creatures) const FLEE_TIME: f32 = 1.5;
/// Une bête placide regarde un joueur plus près que ça, en blocs
pub(in crate::creatures) const WATCH_RADIUS_BLOCKS: f32 = 6.0;
/// Une bête curieuse suit un joueur plus près que `FOLLOW_RADIUS_BLOCKS` et s'arrête à
/// `FOLLOW_STOP_BLOCKS` de lui ; elle repart quand il s'éloigne au-delà de `FOLLOW_RESUME_BLOCKS`
pub(in crate::creatures) const FOLLOW_RADIUS_BLOCKS: f32 = 16.0;
pub(in crate::creatures) const FOLLOW_STOP_BLOCKS: f32 = 3.0;
pub(in crate::creatures) const FOLLOW_RESUME_BLOCKS: f32 = 4.5;
/// Intervalle entre deux réveils possibles d'une créature endormie, en secondes : les bêtes d'un
/// troupeau ne se lèvent pas toutes ensemble
pub(in crate::creatures) const SLEEP_CHECK: (f32, f32) = (3.0, 12.0);
/// Fuite des voisines d'une bête frappée, qui n'ont pas reçu le coup : plus courte et moins rapide
pub(in crate::creatures) const ALARM_TIME: f32 = 1.8;
pub(in crate::creatures) const ALARM_SPEED: f32 = 1.35;
/// Portée de l'alerte autour de la bête frappée, en blocs
pub(in crate::creatures) const ALARM_RADIUS_BLOCKS: f32 = 16.0;
/// Voisines du troupeau prises en compte, en blocs
pub(in crate::creatures) const HERD_RADIUS_BLOCKS: f32 = 20.0;
/// Écart au centre du troupeau au-delà duquel une bête y revient plutôt que d'errer, en blocs
pub(in crate::creatures) const HERD_LOOSE_BLOCKS: f32 = 4.0;
/// Écart au-delà duquel elle ne s'arrête plus avant d'avoir rejoint les autres, en blocs
pub(in crate::creatures) const HERD_STRAY_BLOCKS: f32 = 7.0;
/// Chance qu'une bête au repos emboîte le pas de voisines qui marchent, à chaque changement d'humeur
pub(in crate::creatures) const HERD_FOLLOW_CHANCE: f64 = 0.6;
/// Rayon dans lequel les bêtes d'une même espèce se comptent comme une meute, en blocs
pub(in crate::creatures) const PACK_RADIUS: f32 = 16.0;
/// Colère d'une bête agressive frappée par un joueur, en secondes
pub(in crate::creatures) const ANGER_TIME: f32 = 20.0;
/// Temps pendant lequel les gardes s'en prennent au joueur qui a tué un habitant, en secondes
pub(in crate::creatures) const WANTED_TIME: f32 = 180.0;
/// Les gardes à moins de tant de blocs d'un habitant tué recherchent son meurtrier
pub(in crate::creatures) const WANTED_RADIUS_BLOCKS: f32 = 48.0;
/// Temps pendant lequel une bête qui a lâché sa cible au bout de sa laisse ne cherche plus querelle
/// (elle regagne son poste), en secondes
pub(in crate::creatures) const CALM_TIME: f32 = 8.0;
/// Une cible prise en chasse (ou signalée par la meute) se repère de plus loin, d'autant
pub(in crate::creatures) const PURSUIT_FACTOR: f32 = 1.6;
/// Répit d'un prédateur qui vient de tuer une proie, en secondes
pub(in crate::creatures) const SATED_TIME: f32 = 60.0;
/// Charge : visée, course au plus, souffle après, en secondes
pub(in crate::creatures) const CHARGE_AIM: f32 = 0.7;
pub(in crate::creatures) const CHARGE_RUN: f32 = 2.5;
pub(in crate::creatures) const CHARGE_REST: f32 = 2.0;
/// Encerclement d'une meute : plus loin que ça de la cible, chaque bête vise un point à côté
/// d'elle, à cette distance, en blocs
pub(in crate::creatures) const FLANK_DISTANCE: f32 = 5.0;
pub(in crate::creatures) const FLANK_OFFSET: f32 = 2.5;
/// Demi-largeur d'une cible, ajoutée à l'allonge, en blocs
pub(in crate::creatures) const TARGET_RADIUS: f32 = 0.3;
/// Distance des entités qu'un piège fait apparaître autour de lui, en blocs
pub(in crate::creatures) const SPAWN_RING: f32 = 0.5;
/// Écart de hauteur au-delà duquel un coup ne porte pas, en blocs
pub(in crate::creatures) const MAX_STRIKE_HEIGHT: f32 = 1.8;
/// Écart au cap de la cible au-delà duquel elle se tourne avant de frapper, en radians
pub(in crate::creatures) const STRIKE_ANGLE: f32 = 0.6;
/// Durée de l'animation d'un coup porté, si la fiche n'a pas d'animation `attaque`, en secondes
pub(in crate::creatures) const STRIKE_ANIMATION: f32 = 0.6;
/// Bond d'un coup : élan vers la cible, en blocs par seconde, et petit saut
pub(in crate::creatures) const LUNGE_SPEED: f32 = 3.0;
pub(in crate::creatures) const LUNGE_HOP: f32 = 3.0;
/// Une créature ne descend pas volontairement plus bas que ça, en blocs : au-delà, c'est une falaise
pub(in crate::creatures) const MAX_DROP_BLOCKS: f32 = 3.0;
/// Regard devant elle : nombre de points sondés sur son chemin, et écart entre eux, en blocs
pub(in crate::creatures) const LOOKAHEAD_STEPS: usize = 5;
pub(in crate::creatures) const PROBE_SPACING: f32 = 0.5;
/// Écarts au cap essayés pour contourner un obstacle, en radians, du plus petit au plus grand
pub(in crate::creatures) const DETOUR_ANGLES: [f32; 6] = [0.4, 0.8, 1.2, 1.6, 2.1, 2.6];
/// Nage : allure par rapport à la marche, et part du corps sous la surface (au plus un bloc)
pub(in crate::creatures) const SWIM_SPEED: f32 = 0.6;
pub(in crate::creatures) const SWIM_SINK: f32 = 0.5;
/// Recherche de la rive : portée, en blocs, directions sondées et intervalle, en secondes
pub(in crate::creatures) const SHORE_RANGE_BLOCKS: usize = 12;
pub(in crate::creatures) const SHORE_DIRECTIONS: usize = 16;
pub(in crate::creatures) const SHORE_SEARCH_INTERVAL: f32 = 1.0;
/// Distance de son but à laquelle une créature menée s'arrête, en blocs
pub(in crate::creatures) const GUIDE_ARRIVAL_BLOCKS: f32 = 0.6;
/// Temps entre deux visées d'une créature menée vers son but, en secondes (entre-temps, elle
/// contourne ce qui la gêne)
pub(in crate::creatures) const GUIDE_AIM_INTERVAL: f32 = 0.3;
/// Distance à laquelle une créature remarque une bête qu'elle craint, en blocs
pub(in crate::creatures) const FEAR_RADIUS_BLOCKS: f32 = 10.0;
/// Durée d'une fuite devant une bête crainte, renouvelée tant qu'elle est près
pub(in crate::creatures) const FEAR_TIME: f32 = 2.5;
/// Premier identifiant des créatures menées par la simulation des villages
pub(in crate::creatures) const MANAGED_ID_BASE: u64 = 1 << 56;
/// Pas de simulation le plus long, en secondes
pub(in crate::creatures) const MAX_STEP: f32 = 0.1;
/// Une bête suit le joueur qui tient sa nourriture à moins de tant de blocs, jusqu'à tant de blocs de lui
pub(in crate::creatures) const LURE_RADIUS_BLOCKS: f32 = 10.0;
pub(in crate::creatures) const LURE_STOP_BLOCKS: f32 = 2.0;
/// Durée pendant laquelle une bête nourrie cherche un partenaire, en secondes
pub(in crate::creatures) const LOVE_TIME: f32 = 30.0;
/// Délai avant qu'une bête qui vient d'avoir un petit puisse de nouveau aimer, en secondes
pub(in crate::creatures) const BREED_COOLDOWN: f32 = 300.0;
/// Une bête amoureuse va vers le partenaire le plus proche à moins de tant de blocs ; à moins de
/// `MATE_DISTANCE_BLOCKS`, le petit naît
pub(in crate::creatures) const MATE_RADIUS_BLOCKS: f32 = 8.0;
pub(in crate::creatures) const MATE_DISTANCE_BLOCKS: f32 = 1.3;
/// Durée des cœurs d'une bête tout juste apprivoisée, en secondes
pub(in crate::creatures) const HEARTS_TIME: f32 = 3.0;
/// Part de sa croissance qu'un petit gagne à chaque repas
pub(in crate::creatures) const MEAL_GROWTH: f32 = 0.1;
/// Taille d'un nouveau-né par rapport à un adulte
pub(in crate::creatures) const NEWBORN_SCALE: f32 = 0.5;
/// Au-delà, le cache de colonnes est vidé
pub(in crate::creatures) const MAX_CACHED_COLUMNS: usize = 4096;

pub(in crate::creatures) mod combat;
pub(in crate::creatures) mod navigation;
#[cfg(test)]
pub(in crate::creatures) mod tests;
pub(in crate::creatures) mod types;
pub(in crate::creatures) mod world;

pub(in crate::creatures) use navigation::*;
pub use types::{Assault, BLIND_SIGHT, Creature, Feeding, Murder, PlayerHit, PlayerPresence, feeding_message};
pub(in crate::creatures) use types::{Charge, Flight, Target};

/// Espèce candidate dans un biome : rang, poids, chance d'apparaître vraiment
pub(in crate::creatures) type SpawnCandidate = (usize, f32, f32);

pub struct CreatureWorld {
    pub(in crate::creatures) registry: Arc<CreatureRegistry>,
    /// Espèces qui peuplent chaque biome
    pub(in crate::creatures) spawn_table: HashMap<BiomeType, Vec<SpawnCandidate>>,
    /// Rangs des espèces que chaque espèce chasse
    pub(in crate::creatures) prey_table: Vec<Vec<usize>>,
    /// Rangs des espèces que chaque espèce fuit
    pub(in crate::creatures) fear_table: Vec<Vec<usize>>,
    /// Habitants des villes et des villages, voyageurs (voir `villagers`)
    pub(crate) villages: crate::villagers::Villages,
    /// Prochain identifiant d'une créature menée par les villages
    pub(in crate::creatures) next_managed_id: u64,
    /// Ce que mange chaque espèce qui s'élève (vide : elle ne s'élève pas)
    pub(in crate::creatures) food_table: Vec<Vec<ItemId>>,
    /// Ce que pond chaque espèce, et le temps entre deux pontes en minutes
    pub(in crate::creatures) lay_table: Vec<Option<(ItemId, [f32; 2])>>,
    /// Œufs pondus pas encore ramassés par `take_laid`
    pub(in crate::creatures) laid: Vec<(Vec3, ItemId)>,
    /// Joueurs recherchés par les gardes : clé du joueur, troupeau des gardes, temps restant
    pub(in crate::creatures) wanted: Vec<(PlayerId, u64, f32)>,
    /// Meurtres pas encore annoncés (voir `take_murders`)
    pub(in crate::creatures) murders: Vec<Murder>,
    /// Tirs partis, pas encore montrés (voir `take_shots`)
    pub(in crate::creatures) shots: Vec<CreatureShotEvent>,
    /// Projectiles en vol (voir `projectiles`)
    pub(in crate::creatures) projectiles: Vec<projectiles::Projectile>,
    /// Départs, déviations et arrêts pas encore montrés (`take_projectile_events`)
    pub(in crate::creatures) projectile_events: Vec<herocraft_common::ProjectileEvent>,
    /// Touches des tirs de compétence pas encore remises (`take_contacts`)
    pub(in crate::creatures) contacts: Vec<projectiles::SkillContact>,
    /// Défenses des joueurs contre les tirs (`set_guards`)
    pub(in crate::creatures) guards: Vec<projectiles::PlayerGuard>,
    pub(in crate::creatures) next_projectile: u64,
    /// Entités qu'un piège a fait apparaître, pas encore remises aux compétences (`take_spawned`)
    pub(crate) spawned: Vec<(PlayerId, CreatureId, f32)>,
    /// Coups portés aux habitants, pas encore signalés à leur auteur (voir `take_assaults`)
    pub(in crate::creatures) assaults: Vec<Assault>,
    pub(in crate::creatures) geometry: BlockGeometry,
    /// Graine du monde : elle décide de la population de chaque zone
    pub(in crate::creatures) seed: u64,
    /// Bêtes des zones éveillées, simulées
    pub(in crate::creatures) creatures: Vec<Creature>,
    /// Rang de chaque créature vivante/couchée dans `creatures`, en O(1)
    pub(in crate::creatures) id_index: FxHashMap<CreatureId, usize>,
    /// Grille spatiale 3D (pas `spatial_cell`) des identifiants dans `creatures`
    pub(in crate::creatures) spatial: FxHashMap<IVec3, Vec<CreatureId>>,
    pub(in crate::creatures) spatial_cell: f32,
    /// Zones éveillées : peuplées, leurs bêtes sont dans `creatures`
    pub(in crate::creatures) awake: HashSet<ZoneKey>,
    /// Zones peuplées endormies, avec leurs bêtes. Une zone ni éveillée ni ici n'a encore jamais été
    /// peuplée.
    pub(in crate::creatures) sleeping: HashMap<ZoneKey, Vec<SleepingCreature>>,
    /// Direction du centre de chaque zone depuis le centre de la planète, par groupes de
    /// `ZONE_GROUP` × `ZONE_GROUP` zones (direction du centre du groupe, zones du groupe) : la
    /// recherche des zones proches d'un joueur écarte d'un coup les groupes lointains
    pub(in crate::creatures) zone_groups: Vec<(Vec3, Vec<(ZoneKey, Vec3)>)>,
    /// Prochain identifiant d'une bête posée à la main
    pub(in crate::creatures) next_id: u64,
    pub(in crate::creatures) rng: StdRng,
    /// Direction du soleil (repère du centre de la planète), d'où l'heure en chaque lieu. `None` :
    /// pas d'horloge, toutes les espèces restent éveillées.
    pub(in crate::creatures) sun_dir: Option<Vec3>,
    /// Météo et temps du ciel : sous l'orage les bêtes s'abritent, l'hiver les ours hibernent.
    /// `None` : pas de météo.
    pub(in crate::creatures) climate: Option<(crate::weather::WeatherModel, f64)>,
    /// Faux : les zones restent vides (tests d'une bête seule)
    pub(in crate::creatures) populate: bool,
    /// Fichier où la population est enregistrée, ou `None` pour ne rien enregistrer
    pub(in crate::creatures) save_path: Option<PathBuf>,
    /// Colonnes du générateur déjà échantillonnées : les créatures restent longtemps sur les mêmes
    pub(in crate::creatures) columns: crate::edits::QueryCache,
}
