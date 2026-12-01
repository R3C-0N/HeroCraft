//! Habitants des villes et des villages, et voyageurs qui vont de l'un à l'autre par les chemins.
//!
//! **Habitants.** La première fois qu'un joueur approche d'une ville ou d'un village, ses habitants
//! sont tirés de la graine du monde : une à trois personnes par maison, de la culture de la ville
//! pour la plupart (`Settlement::resident_culture`), chacune avec son apparence, son nom et, sauf
//! certains, un métier (`assets/metiers/`) dont le lieu est dans le plan : forgeron à la forge,
//! marchand derrière son étal, fermier au bord de son champ, aubergiste et prêtre sur le seuil de la
//! taverne et de l'église, gardes aux portes de la ville ou près du puits du village.
//!
//! Tant qu'un joueur est près, chaque habitant est une créature humanoïde que la simulation des
//! créatures fait marcher ; ce module lui dit où aller. Le jour, il sort de chez lui, travaille,
//! flâne dans les rues, va au marché, s'arrête bavarder avec un voisin. Le soir venu, chacun à son
//! heure, il rentre chez lui et disparaît derrière sa porte jusqu'au matin. Les gardes se tiennent
//! de part et d'autre des portes, sans les quitter ; la moitié d'entre eux veille la nuit. Ils chassent les bêtes qui
//! approchent (à dix blocs, sans les poursuivre au-delà de trente) et s'en prennent au joueur qui frappe ou tue un habitant (`defends_herd`) ; les autres fuient
//! les bêtes (`afraid_of`). Les rues sont parcourues sur une grille du plan qui contourne bâtiments,
//! champs et remparts (`NavGrid`).
//!
//! **Voyageurs.** Colporteurs, pèlerins, aventuriers suivent les chemins d'un établissement à
//! l'autre, même loin de tout joueur (leur avancée est alors simplement comptée le long du chemin).
//! Arrivés, ils restent un moment, flânent et bavardent, dorment à l'auberge, puis repartent par un
//! autre chemin. La nuit, sur la route, ils s'écartent du chemin et campent ; un voyageur armé se
//! défend contre les bêtes qui l'attaquent, les autres s'enfuient.
//!
//! Les habitants ne sont pas enregistrés : un habitant tué revient quand la partie est relancée.

use std::collections::{HashMap, VecDeque};
use std::f32::consts::TAU;
use std::sync::Arc;

use glam::Vec3;
use herocraft_common::hero::atlas;
use herocraft_common::{CreatureId, CreatureRegistry, PlanetFace, Profession, VillagerCard, Workplace, professions};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

use crate::creatures::{CREATURE_RANGE_BLOCKS, CreatureWorld};
use crate::culture::Culture;
use crate::edits::{BlockGeometry, TerrainQuery, WORLD_HEIGHT};
use crate::generator::PlanetWorldGenerator;
use crate::roads::Road;
use crate::structures::{Piece, Rect, Settlement, SettlementKind, Use, face_index, hash2, mix};

/// Distance du centre d'un établissement au joueur le plus proche sous laquelle ses habitants
/// sont dans les rues, en blocs
pub(in crate::villagers) const ACTIVE_RANGE_BLOCKS: f32 = CREATURE_RANGE_BLOCKS + 40.0;
/// Marge au-delà de laquelle ils s'effacent de nouveau (pour ne pas clignoter à la limite)
pub(in crate::villagers) const INACTIVE_MARGIN_BLOCKS: f32 = 30.0;
/// Un voyageur prend corps à moins de tant de blocs d'un joueur, s'efface au-delà de la seconde
pub(in crate::villagers) const TRAVELLER_EMBODY_BLOCKS: f32 = CREATURE_RANGE_BLOCKS + 10.0;
pub(in crate::villagers) const TRAVELLER_RELEASE_BLOCKS: f32 = CREATURE_RANGE_BLOCKS + 40.0;
/// Au-delà, un voyageur est oublié (personne n'ira jamais le voir)
pub(in crate::villagers) const TRAVELLER_FORGET_BLOCKS: f32 = 3000.0;
/// Voyageurs au plus sur toute la planète
pub(in crate::villagers) const MAX_TRAVELLERS: usize = 40;
/// Écart entre deux points de la route d'un voyageur, en blocs
pub(in crate::villagers) const ROUTE_SPACING: f64 = 3.0;
/// Marge de la grille de déplacement autour du plan, en blocs (pour rejoindre le bout des rues)
pub(in crate::villagers) const NAV_MARGIN: i32 = 12;
/// Temps entre deux recherches des établissements proches des joueurs, en secondes
pub(in crate::villagers) const SCAN_INTERVAL: f32 = 1.0;
/// Hauteur du soleil sous laquelle les habitants rentrent chez eux (décalée pour chacun)
pub(in crate::villagers) const DUSK_HEIGHT: f32 = 0.03;
/// Hauteur du soleil sous laquelle les voyageurs campent
pub(in crate::villagers) const CAMP_HEIGHT: f32 = -0.02;
/// Distance à laquelle deux habitants désœuvrés s'aperçoivent et vont bavarder, en blocs
pub(in crate::villagers) const CHAT_RADIUS_BLOCKS: f32 = 12.0;
/// Sans avancer vers son but pendant ce temps, un habitant passe au point suivant (en secondes)
pub(in crate::villagers) const STUCK_TIME: f32 = 6.0;
/// Distance du chemin où un voyageur campe, en blocs
pub(in crate::villagers) const CAMP_OFFSET_BLOCKS: f32 = 3.5;
/// Premier numéro des troupeaux des villages et des voyageurs (les bêtes ont les leurs)
pub(in crate::villagers) const VILLAGE_HERD_BASE: u64 = 1 << 60;
pub(in crate::villagers) const TRAVELLER_HERD_BASE: u64 = 1 << 61;

/// Un établissement : sa face et la colonne de son centre
pub(in crate::villagers) type TownKey = (PlanetFace, i32, i32);
pub(in crate::villagers) type Cell = (i32, i32);

/// Un poste : la colonne où se tenir et celle à regarder
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::villagers) struct Spot {
    pub(in crate::villagers) cell: Cell,
    pub(in crate::villagers) look: Cell,
    /// Plancher du bâtiment voisin (pour poser les pieds sur son seuil plutôt que sur son toit)
    pub(in crate::villagers) floor: Option<i32>,
}

/// Une maison : la colonne de sa porte (dans le mur) et celle juste devant
#[derive(Debug, Clone, Copy)]
pub(in crate::villagers) struct Home {
    pub(in crate::villagers) door: Cell,
    pub(in crate::villagers) out: Cell,
    pub(in crate::villagers) floor: i32,
}

/// Ce que fait un habitant ou un voyageur
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::villagers) enum Task {
    /// Chez lui (ou à l'auberge), sans corps
    Indoors,
    /// Arrêté, il attend la fin de `timer` pour choisir quoi faire
    Idle,
    /// En chemin vers un but
    Going(Goal),
    /// À son poste
    Working,
    /// Il bavarde avec quelqu'un (ou attend qu'il le rejoigne)
    Chatting,
    /// Endormi au bord du chemin
    Camping,
    /// Sur la route d'un établissement à un autre
    Travelling,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::villagers) enum Goal {
    Home,
    Work,
    Wander,
    Shop,
    Chat,
    Camp,
}

/// Le trajet d'un voyageur
#[derive(Debug, Clone)]
pub(in crate::villagers) struct Trip {
    /// Centres de l'établissement quitté et de celui visé
    pub(in crate::villagers) from: Cell,
    pub(in crate::villagers) to: Cell,
    /// Points du chemin, de l'un à l'autre
    pub(in crate::villagers) route: Vec<Cell>,
    /// Prochain point à atteindre, et avancée vers lui (entre 0 et 1) loin des joueurs
    pub(in crate::villagers) k: usize,
    pub(in crate::villagers) frac: f32,
    /// En visite dans un établissement : lequel, et pour combien de temps encore
    pub(in crate::villagers) visiting: Option<(TownKey, f32)>,
    pub(in crate::villagers) walk_speed: f32,
}

#[derive(Debug, Clone)]
pub(in crate::villagers) enum Role {
    Resident { town: TownKey, home: usize, work: Option<Spot> },
    Traveller(Trip),
}

/// Un habitant ou un voyageur
pub(in crate::villagers) struct Person {
    pub(in crate::villagers) card: Arc<VillagerCard>,
    pub(in crate::villagers) species: usize,
    pub(in crate::villagers) face: PlanetFace,
    pub(in crate::villagers) role: Role,
    pub(in crate::villagers) guard: bool,
    /// Garde de nuit : il reste dehors quand les autres dorment
    pub(in crate::villagers) night_watch: bool,
    pub(in crate::villagers) creature: Option<CreatureId>,
    pub(in crate::villagers) alive: bool,
    pub(in crate::villagers) task: Task,
    pub(in crate::villagers) timer: f32,
    pub(in crate::villagers) path: VecDeque<Cell>,
    /// Poste où il s'arrêtera au bout du chemin
    pub(in crate::villagers) destination: Option<Spot>,
    /// Interlocuteur (rang dans `Villages::people`)
    pub(in crate::villagers) partner: Option<usize>,
    pub(in crate::villagers) chat_cooldown: f32,
    /// Distance au but au dernier progrès, et temps depuis
    pub(in crate::villagers) progress: (f32, f32),
    /// Décalage de l'heure à laquelle il rentre (en hauteur du soleil)
    pub(in crate::villagers) bias: f32,
    pub(in crate::villagers) herd: u64,
}

/// Espèces des créatures qui incarnent les habitants
#[derive(Debug, Clone, Default)]
pub(in crate::villagers) struct SpeciesIds {
    pub(in crate::villagers) by_id: HashMap<String, usize>,
    /// Rang de l'inactivité de chaque nom, par espèce
    pub(in crate::villagers) pauses: HashMap<(usize, &'static str), u8>,
}

/// Les habitants et les voyageurs de la planète
pub struct Villages {
    pub(in crate::villagers) seed: u64,
    pub(in crate::villagers) enabled: bool,
    pub(in crate::villagers) species: SpeciesIds,
    pub(in crate::villagers) towns: HashMap<TownKey, Town>,
    pub(in crate::villagers) people: Vec<Person>,
    /// Fiche de chaque créature qui incarne quelqu'un
    pub(in crate::villagers) cards: HashMap<CreatureId, Arc<VillagerCard>>,
    pub(in crate::villagers) rng: StdRng,
    pub(in crate::villagers) scan_timer: f32,
    /// Habitants (hors gardes) qui ont un corps, par établissement : recompté à chaque pas
    pub(in crate::villagers) outdoors: HashMap<TownKey, usize>,
    /// Positions des joueurs au pas en cours
    pub(in crate::villagers) players: Vec<Vec3>,
}

impl Default for Villages {
    fn default() -> Self {
        Self {
            seed: 0,
            enabled: false,
            species: SpeciesIds::default(),
            towns: HashMap::new(),
            people: Vec::new(),
            cards: HashMap::new(),
            rng: StdRng::seed_from_u64(0),
            scan_timer: 0.0,
            outdoors: HashMap::new(),
            players: Vec::new(),
        }
    }
}

pub(in crate::villagers) mod cards;
pub(in crate::villagers) mod nav;
pub(in crate::villagers) mod simulation;
#[cfg(test)]
pub(in crate::villagers) mod tests;

pub use cards::sample_villager;
pub(crate) use cards::town_name;
pub(in crate::villagers) use cards::*;
pub(in crate::villagers) use nav::*;
