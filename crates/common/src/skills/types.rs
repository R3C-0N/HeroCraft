use std::collections::BTreeMap;
use std::path::PathBuf;

use glam::Vec3;
use serde::{Deserialize, Serialize};

use super::DEFAULT_MAX_RANK;

// ------------------------------------------------------------------------------------------------
// Valeurs selon le rang

/// Un nombre, ou un nombre par rang : `3` ou `[3, 3.5, 4]`. Au-delà de la liste, la dernière
/// valeur vaut.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Ranked {
    One(f32),
    PerRank(Vec<f32>),
}

impl Default for Ranked {
    fn default() -> Self {
        Ranked::One(0.0)
    }
}

impl Ranked {
    /// La valeur au rang `rank` (1 pour le premier ; 0 compte comme 1)
    pub fn at(&self, rank: u8) -> f32 {
        match self {
            Ranked::One(v) => *v,
            Ranked::PerRank(values) => {
                let i = (rank.max(1) as usize - 1).min(values.len().saturating_sub(1));
                values.get(i).copied().unwrap_or(0.0)
            }
        }
    }

    pub(super) fn is_finite(&self) -> bool {
        match self {
            Ranked::One(v) => v.is_finite(),
            Ranked::PerRank(values) => !values.is_empty() && values.iter().all(|v| v.is_finite()),
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Format des fichiers

/// Une classe : une part de la roue
#[derive(Debug, Clone, Deserialize)]
pub struct SkillBranch {
    pub id: String,
    pub name: String,
    /// Famille de la classe : `magic`, `ranged` ou `melee`
    #[serde(default)]
    pub family: String,
    /// Répartition de départ de la classe entre mêlée, distance et magie (sur 100)
    #[serde(default)]
    pub mix: [u8; 3],
    /// Couleur de la part, en RGB
    pub color: [u8; 3],
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct ClassesFile {
    pub(super) classes: Vec<SkillBranch>,
}

/// Place d'une compétence sur la roue
#[derive(Debug, Clone, Deserialize)]
pub struct WheelPlace {
    /// Palier : 1 et 2 pour les niveaux 1 et 2, 3 pour les fusions, 4 pour l'ultime
    pub tier: u8,
    /// Distance au centre, en anneaux (1 : le plus proche) ; le palier par défaut
    #[serde(default)]
    pub ring: Option<f32>,
    /// Position dans la part de sa classe, de 0 (début) à 1 (fin)
    #[serde(default = "half")]
    pub slot: f32,
    /// Compétences à connaître avant de pouvoir l'apprendre (toutes)
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default = "default_max_rank")]
    pub max_rank: u8,
    /// Numéro de la fiche du carnet Planner qui la décrit
    #[serde(default)]
    pub planner: Option<u32>,
    /// Compétences que ce nœud donne au lieu de se lancer lui-même (les deux sorts d'un élément)
    #[serde(default)]
    pub grants: Vec<String>,
}

/// Ce qu'une compétence coûte
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Cost {
    #[serde(default)]
    pub mana: Ranked,
    #[serde(default)]
    pub stamina: Ranked,
}

/// Centre d'une zone circulaire
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Center {
    /// Les pieds du lanceur
    #[default]
    #[serde(rename = "self")]
    Caster,
    /// Le point visé au sol, à `distance` blocs au plus
    Aimed,
}

/// Où frappe une compétence
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Area {
    /// Disque autour du lanceur ou du point visé
    Circle {
        radius: Ranked,
        #[serde(default)]
        center: Center,
        /// Portée de la visée, pour `center: aimed`
        #[serde(default = "default_aim_distance")]
        distance: Ranked,
    },
    /// Secteur devant le lanceur : portée en blocs, ouverture en degrés
    Arc { range: Ranked, angle: Ranked },
    /// Rectangle droit devant le lanceur
    Line { length: Ranked, width: Ranked },
    /// Le lanceur seul
    #[serde(rename = "self")]
    Caster,
}

/// Déplacement du lanceur, en blocs : `dash` vers l'avant, `leap` (négatif : en arrière) en
/// bondissant, du lancement à l'impact ; `hover` dès le lancement ; `grapple` à l'impact ;
/// `teleport` quand la frappe touche
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Movement {
    #[serde(default)]
    pub dash: Option<Ranked>,
    #[serde(default)]
    pub leap: Option<Ranked>,
    /// Bond de côté, en blocs : vers la gauche si le joueur tient la touche de gauche, sinon vers
    /// la droite (Esquive tactique)
    #[serde(default)]
    pub side: Option<Ranked>,
    #[serde(default)]
    pub teleport: Option<Teleport>,
    #[serde(default)]
    pub grapple: Option<Grapple>,
    #[serde(default)]
    pub hover: Option<Hover>,
}

/// Téléportation près de l'ennemi touché le plus proche du lanceur. La place se compte dans le
/// repère de la cible vue du lanceur : `behind` blocs au-delà d'elle (négatif : entre elle et le
/// lanceur), `above` au-dessus, `side` sur sa droite. Le serveur la calcule et l'envoie au lanceur.
#[derive(Debug, Clone, Deserialize)]
pub struct Teleport {
    #[serde(default)]
    pub behind: Ranked,
    #[serde(default)]
    pub above: Ranked,
    #[serde(default)]
    pub side: Ranked,
    /// Où le lanceur regarde en arrivant
    #[serde(default)]
    pub face: Facing,
    /// Secondes entre la frappe et la téléportation
    #[serde(default)]
    pub delay: Ranked,
}

/// Regard du lanceur à l'arrivée d'une téléportation
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Facing {
    /// Vers la cible
    #[default]
    Target,
    /// Dans la direction qu'il visait au lancement
    Aim,
    /// À l'opposé de la cible
    Away,
}

/// Le lanceur est tiré en ligne droite à l'impact : vers le bloc visé (`block`, il s'y hisse s'il
/// en atteint le rebord) ou vers l'ennemi touché le plus proche (`target`)
#[derive(Debug, Clone, Deserialize)]
pub struct Grapple {
    #[serde(default)]
    pub to: GrappleTo,
    /// Portée, en blocs : un bloc plus loin n'est pas agrippé
    pub range: Ranked,
    /// Vitesse de la traction, en blocs par seconde
    #[serde(default = "grapple_speed")]
    pub speed: Ranked,
    /// Distance où la traction s'arrête avant le point d'accroche, en blocs
    #[serde(default = "grapple_stop")]
    pub stop: Ranked,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GrappleTo {
    #[default]
    Block,
    Target,
}

fn grapple_speed() -> Ranked {
    Ranked::One(25.0)
}

fn grapple_stop() -> Ranked {
    Ranked::One(0.0)
}

/// Lévitation : le lanceur monte de `height` blocs et flotte `duration` secondes, puis redescend
/// sans se blesser
#[derive(Debug, Clone, Deserialize)]
pub struct Hover {
    pub height: Ranked,
    pub duration: Ranked,
}

/// Un déplacement que le serveur impose au lanceur (`SkillTick::moves`)
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum SkillMove {
    /// Il apparaît aux pieds `feet`, le regard dans la direction `look`
    Teleport { feet: Vec3, look: Vec3 },
    /// Il est tiré vers `to` à `speed` blocs par seconde, jusqu'à `stop` blocs de lui
    Pull { to: Vec3, speed: f32, stop: f32 },
}

/// Une seconde frappe, `delay` secondes après la première, sur les ennemis qu'elle a trouvés dans
/// sa zone
#[derive(Debug, Clone, Deserialize)]
pub struct FollowUp {
    pub delay: Ranked,
    pub effects: Vec<EffectEntry>,
}

/// Qui subit les effets
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Targets {
    #[default]
    Enemies,
    /// Les joueurs et les bêtes apprivoisées, lanceur compris
    Allies,
    #[serde(rename = "self")]
    Caster,
    All,
    /// Les entités invoquées par le lanceur
    Summons,
}

/// Ce que subit une cible
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// `power` × `SKILL_BASE_DAMAGE` points de vie retirés, de type `kind` (celui de la compétence,
    /// `Cast::damage_kind`, par défaut). `pierce` : part de l'armure de la cible que ce coup ignore
    /// (0,5 : la moitié ; 1 : toute)
    Damage {
        power: Ranked,
        #[serde(default)]
        kind: Option<crate::DamageKind>,
        #[serde(default)]
        pierce: Ranked,
    },
    /// Brise l'armure de la cible : `amount` de son armure en moins (1 : toute) pendant `duration`
    /// secondes, pour tous les coups. Les bris s'additionnent jusqu'à `max` (1 par défaut). Placé
    /// avant les dégâts, il compte dès le coup qui le porte.
    Shred {
        amount: Ranked,
        duration: Ranked,
        #[serde(default)]
        max: Option<Ranked>,
    },
    /// Points de vie rendus
    Heal { amount: Ranked },
    /// Vitesse réduite de `strength` (0 à 1) pendant `duration` secondes
    Slow { strength: Ranked, duration: Ranked },
    /// Plus de mouvement ni d'attaque pendant `duration` secondes
    Stun { duration: Ranked },
    /// Repoussée loin du lanceur (vitesse de départ, en blocs par seconde)
    Knockback { strength: Ranked },
    /// Attirée vers le lanceur
    Pull { strength: Ranked },
    /// Projetée à `height` blocs en l'air : étourdie tant qu'elle vole, elle se blesse en retombant
    Launch { height: Ranked },
    /// Rabattue au sol : à l'atterrissage, `power` × `SKILL_BASE_DAMAGE` points de vie retirés
    Slam { power: Ranked },
    /// Points de dégâts absorbés pendant `duration` secondes
    Shield {
        amount: Ranked,
        duration: Ranked,
        /// Ce que le bouclier rend à son porteur à mesure qu'il encaisse (`{ "mana": 0.5 }` : la
        /// moitié des dégâts absorbés, en mana)
        #[serde(default)]
        absorb_to: Option<Absorb>,
        /// Il n'absorbe que les coups de ce type (aucun : tous)
        #[serde(default)]
        absorbs: Option<crate::DamageKind>,
    },
    /// Statistique augmentée de `value` (0,3 : +30 %) pendant `duration` secondes
    Buff {
        stat: BuffStat,
        value: Ranked,
        duration: Ranked,
        /// Pour `defense` : ne réduit que les coups de ce type (aucun : tous)
        #[serde(default)]
        kind: Option<crate::DamageKind>,
        /// Dégâts en plus contre une famille de créatures (`tags` de l'espèce)
        #[serde(default)]
        against: Option<Against>,
        /// La valeur suit la vie qui manque au joueur : nulle à pleine vie, entière au bord de la mort
        #[serde(default)]
        per_missing_health: bool,
        /// Si le joueur tombe à zéro point de vie tant que le renforcement dure, ces effets partent
        /// autour de lui et il survit, le renforcement consumé
        #[serde(default)]
        on_death: Option<Around>,
        /// Tant que le renforcement dure, chaque attaque du joueur qui touche joue ces effets autour
        /// de ses cibles
        #[serde(default)]
        rider: Option<Around>,
    },
    /// Dégâts (`damage`) ou soins (`heal`) par seconde pendant `duration` secondes
    OverTime {
        #[serde(default)]
        damage: Option<Ranked>,
        #[serde(default)]
        heal: Option<Ranked>,
        duration: Ranked,
        /// Facteur des dégâts tant que la bête bouge (saignement qui s'aggrave : 3, trois fois plus)
        #[serde(default)]
        moving: Option<Ranked>,
    },
    /// Fait apparaître des entités alliées : créatures, tourelles, pièges, murs, invocations
    /// humanoïdes (une espèce de `assets/creatures/`)
    Summon {
        species: String,
        /// Combien à chaque lancement
        #[serde(default = "one")]
        count: Ranked,
        /// Où elles apparaissent : aux pieds du lanceur (`self`) ou au point visé (`aimed`)
        #[serde(default)]
        at: Center,
        /// Secondes avant qu'elles disparaissent (sans : jusqu'à leur destruction)
        #[serde(default)]
        duration: Option<Ranked>,
        /// Nombre au plus en même temps pour ce lanceur : les plus anciennes disparaissent
        #[serde(default)]
        limit: Option<Ranked>,
        /// Elles prennent une autre allure : celle du lanceur (`caster`, un leurre), ou celle d'un
        /// cadavre de la zone (`corpse` : une par cadavre, à sa place, qui le remplace)
        #[serde(default)]
        copies: Option<Copies>,
        /// Effets sur le lanceur quand chacune disparaît au bout de sa durée (les ombres de la
        /// Légion du Néant implosent en bouclier)
        #[serde(default)]
        on_end: Vec<EffectEntry>,
        /// Elles avancent droit devant, dans la direction visée, en repoussant les ennemis (le mur
        /// du Rempart Tellurique)
        #[serde(default)]
        advance: Option<Advance>,
    },
    /// La créature s'en prend au lanceur pendant `duration` secondes
    Taunt { duration: Ranked },
    /// Le joueur disparaît aux yeux des bêtes pendant `duration` secondes ; sa première attaque le
    /// dévoile, et porte un coup critique
    Invisible { duration: Ranked },
    /// La bête aveuglée ne voit plus qu'à un bloc et demi pendant `duration` secondes
    Blind { duration: Ranked },
    /// La bête marquée encaisse plus souvent les coups critiques du lanceur : `chance` en plus (1 :
    /// toujours) pendant `duration` secondes
    Mark { chance: Ranked, duration: Ranked },
    /// Lie l'allié au lanceur pendant `duration` secondes : `share` des dégâts qu'il subit (0,4 : 40 %)
    /// sont encaissés par le lanceur à sa place. Avec `hits`, le lien se défait après tant de coups.
    Link {
        share: Ranked,
        duration: Ranked,
        #[serde(default)]
        hits: Option<Ranked>,
    },
    /// Points de vie que perd le joueur (une frappe qui blesse son lanceur)
    Sacrifice { health: Ranked },
    /// Retire au joueur son ralenti, son étourdissement et ses dégâts sur la durée
    Cleanse {},
    /// Points de mana et d'endurance rendus
    Restore {
        #[serde(default)]
        mana: Ranked,
        #[serde(default)]
        stamina: Ranked,
    },
    /// Les alliés tombés dans la zone se relèvent sur place avec `health` de leur vie (0,5 : la moitié)
    Revive { health: Ranked },
    /// Posture de garde du joueur pendant `duration` secondes : les coups des bêtes qui arrivent
    /// de face sont bloqués, et chaque coup paré peut déclencher une riposte
    Guard(Guard),
    /// Le joueur ignore ces états pendant `duration` secondes ; ceux qu'il subit déjà tombent
    Immune { from: Vec<Status>, duration: Ranked },
    /// La garde de la bête (`guard` de son espèce) tombe pendant `duration` secondes
    BreakGuard { duration: Ranked },
    /// Pendant `duration` secondes, les tirs ennemis qui arrivent sur le joueur de face, dans un
    /// arc de `arc` degrés autour de la direction visée au lancement, s'arrêtent sur lui (Mur vivant)
    ShotGuard { arc: Ranked, duration: Ranked },
    /// Pendant `duration` secondes, les projectiles de cette taille (`small` : les petits ; `large` :
    /// tous) qui atteignent le joueur sont déviés (Manteau de Zéphyr)
    Deflect {
        #[serde(default)]
        size: crate::creature::ProjectileSize,
        duration: Ranked,
    },
    /// Le chargeur de l'arbalète tenue se remplit d'un coup (Esquive tactique, Roulade Évasive)
    Reload {},
    /// Munition spéciale : les `shots` prochains tirs du joueur (tirs d'arc ou d'arbalète et
    /// compétences de tir), dans les `duration` secondes, portent en plus `effects` à ce qu'ils
    /// touchent ; avec `radius`, à tous les ennemis dans ce rayon autour de l'impact (Balles à
    /// Fragmentation)
    LoadAmmo {
        shots: Ranked,
        duration: Ranked,
        #[serde(default)]
        radius: Option<Ranked>,
        effects: Vec<EffectEntry>,
    },
}

/// Une garde (`Effect::Guard`)
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Guard {
    /// Secondes que dure la fenêtre
    pub duration: Ranked,
    /// Part des dégâts bloqués (1 : tout)
    #[serde(default = "one")]
    pub block: Ranked,
    /// Angle couvert devant le joueur, en degrés (360 ou rien : de tous les côtés)
    #[serde(default)]
    pub arc: Option<f32>,
    /// Coups parés avant que la garde tombe (rien : jusqu'à la fin de la fenêtre)
    #[serde(default)]
    pub hits: Option<Ranked>,
    /// Types de dégâts bloqués (`physical`, `magical`) ; vide : tous. Les coups des bêtes sont
    /// physiques tant qu'elles n'ont pas de type de dégâts.
    #[serde(default)]
    pub kinds: Vec<String>,
    /// Riposte : des effets joués à chaque coup paré, autour de l'attaquant ou du joueur
    #[serde(default)]
    pub counter: Option<Counter>,
    /// Renvoie à l'attaquant tant de fois les dégâts bloqués (2 : le double)
    #[serde(default)]
    pub reflect: Option<Ranked>,
    /// Facteur de la recharge quand la fenêtre se ferme sans avoir rien paré (2 : deux fois plus
    /// longue). Par défaut 2 pour une garde qui riposte, 1 sinon.
    #[serde(default)]
    pub miss_cooldown: Option<f32>,
}

impl Guard {
    /// Elle riposte (`counter` ou `reflect`)
    pub fn ripostes(&self) -> bool {
        self.counter.is_some() || self.reflect.is_some()
    }

    /// Facteur de la recharge après une garde qui n'a rien paré
    pub fn miss_factor(&self) -> f32 {
        self.miss_cooldown.unwrap_or(if self.ripostes() { 2.0 } else { 1.0 })
    }

    /// Elle bloque les dégâts de type `kind` (`physical`, `magical`)
    pub fn blocks(&self, kind: &str) -> bool {
        self.kinds.is_empty() || self.kinds.iter().any(|k| k == kind)
    }
}

/// La riposte d'une garde (`Guard::counter`)
#[derive(Debug, Clone, Deserialize)]
pub struct Counter {
    /// Autour de qui elle part : l'attaquant (par défaut) ou le joueur
    #[serde(default)]
    pub at: CounterAt,
    #[serde(flatten)]
    pub around: Around,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CounterAt {
    #[default]
    Attacker,
    #[serde(rename = "self")]
    Caster,
}

/// Ce qu'une immunité fait ignorer (`Effect::Immune`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Stun,
    Slow,
    Knockback,
    Pull,
    Damage,
}

/// Un vrai projectile (`Cast::projectile`) : le tir part de la main du lanceur dans la direction
/// visée (vers le point visé pour une zone `circle` visée), vole et touche ce qu'il rencontre. La
/// zone `line` donne sa portée (longueur) et son épaisseur (largeur).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Projectile {
    /// Vitesse, en blocs par seconde
    #[serde(default = "projectile_speed")]
    pub speed: Ranked,
    #[serde(default)]
    pub size: crate::creature::ProjectileSize,
    /// Ennemis traversés avant de s'arrêter
    #[serde(default)]
    pub pierce: Pierce,
    /// Après chaque touche, il repart vers l'ennemi le plus proche pas encore touché
    #[serde(default)]
    pub bounce: Option<Bounce>,
    /// Ce qu'il traverse sans s'arrêter
    #[serde(default)]
    pub through: Vec<Through>,
}

fn projectile_speed() -> Ranked {
    Ranked::One(40.0)
}

/// Ennemis qu'un projectile traverse : un nombre, ou tous (`"all"`)
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Pierce {
    Count(Ranked),
    All(PierceAll),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PierceAll {
    All,
}

impl Default for Pierce {
    fn default() -> Self {
        Pierce::Count(Ranked::One(0.0))
    }
}

impl Pierce {
    /// Ennemis traversés au rang `rank` (`u32::MAX` : tous)
    pub fn at(&self, rank: u8) -> u32 {
        match self {
            Pierce::Count(n) => n.at(rank).max(0.0).round() as u32,
            Pierce::All(_) => u32::MAX,
        }
    }
}

/// Rebonds d'un projectile : combien, et jusqu'à quelle distance de la cible touchée, en blocs
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bounce {
    pub count: Ranked,
    pub range: Ranked,
}

/// Ce qu'un projectile peut traverser
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Through {
    /// Le relief
    Terrain,
    /// Les murs et les gardes
    Obstacles,
}

/// Une zone qui reste posée après la frappe (`Cast::zone`). Deux fois par seconde, elle rejoue les
/// effets qui durent sur ceux qui s'y trouvent : les dégâts et soins par seconde comptent tant
/// qu'on y est, ralenti, aveuglement, invisibilité et renforcements cessent quand on en sort. La
/// durée de ces effets est celle de la zone. Les effets d'un coup (dégâts, soin, recul,
/// étourdissement, invocation) ne jouent qu'à la frappe.
#[derive(Debug, Clone, Deserialize)]
pub struct Zone {
    /// Secondes que dure la zone
    pub duration: Ranked,
    /// Elle suit le lanceur (une aura) au lieu de rester où elle a été posée
    #[serde(default)]
    pub follow: bool,
}

/// Des effets joués dans un rayon autour d'un point : un cadavre (`Cast::on_kill`), les cibles d'une
/// attaque (`rider`), le joueur qui tombe (`on_death`). Chaque effet dit à qui il va (`to`) : les
/// ennemis par défaut.
#[derive(Debug, Clone, Deserialize)]
pub struct Around {
    /// Rayon, en blocs
    pub radius: Ranked,
    pub effects: Vec<EffectEntry>,
}

/// Part des dégâts absorbés par un bouclier qu'il rend en mana (`Effect::Shield::absorb_to`)
#[derive(Debug, Clone, Deserialize)]
pub struct Absorb {
    pub mana: Ranked,
}

/// Bonus de dégâts contre les créatures d'une famille (`Effect::Buff::against`)
#[derive(Debug, Clone, Deserialize)]
pub struct Against {
    /// Étiquette de l'espèce (`tags` dans sa fiche) : `shadow` pour les créatures de l'ombre
    pub tag: String,
    /// Dégâts en plus contre elles (0,5 : +50 %), ajoutés à `value`
    pub value: Ranked,
}

/// Une invocation qui avance (`Effect::Summon::advance`)
#[derive(Debug, Clone, Deserialize)]
pub struct Advance {
    /// Distance parcourue, en blocs
    pub blocks: Ranked,
    /// Vitesse, en blocs par seconde
    pub speed: Ranked,
}

/// L'allure que prend une invocation (`Effect::Summon::copies`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Copies {
    Caster,
    Corpse,
}

/// Statistique qu'un `buff` augmente
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuffStat {
    /// Dégâts des compétences et des coups
    Damage,
    /// Dégâts subis réduits
    Defense,
    /// Vitesse de déplacement
    Speed,
    /// Régénération de la vie
    Regeneration,
    /// Chance de coup critique (0,3 : 30 % ; un critique double les dégâts)
    Critical,
    /// Portée des compétences : distance de visée, longueur des lignes et des secteurs (0,3 : +30 %)
    Range,
    /// Vitesse d'attaque : coups d'arme, rechargement de l'arbalète, cadence de tir des
    /// invocations (0,5 : 50 % plus vite). `haste` est l'ancien nom.
    #[serde(alias = "haste")]
    AttackSpeed,
    /// Récupération du mana (0,3 : +30 % de la récupération au repos)
    ManaRegen,
    /// Récupération de l'endurance
    StaminaRegen,
}

/// Un effet, et à qui il s'applique s'il ne vise pas les cibles de la compétence (`to`)
#[derive(Debug, Clone, Deserialize)]
pub struct EffectEntry {
    #[serde(flatten)]
    pub effect: Effect,
    #[serde(default)]
    pub to: Option<Targets>,
}

/// Les règles d'une compétence, que le serveur applique
#[derive(Debug, Clone, Deserialize)]
pub struct Cast {
    /// Familles d'arme à tenir en main pour la lancer (vide : n'importe quoi, mains nues comprises)
    #[serde(default)]
    pub weapons: Vec<crate::weapons::WeaponKind>,
    /// Elle tire un carreau du chargeur de l'arbalète : refusée tant qu'elle recharge (Tir de Recul)
    #[serde(default)]
    pub uses_round: bool,
    /// Elle se charge : on tient la touche, elle part au relâchement (Tir de Baliste)
    #[serde(default)]
    pub charge: Option<Charge>,
    #[serde(default)]
    pub cost: Cost,
    /// Secondes avant de pouvoir la relancer
    #[serde(default)]
    pub cooldown: Ranked,
    /// Geste du héros (`assets/hero/animations/<nom>.json`)
    pub animation: String,
    /// Instant du geste (0 à 1) où la zone frappe ; celui du geste par défaut
    #[serde(default)]
    pub impact: Option<f32>,
    /// Le geste plus vite (2 : deux fois plus court) ou plus lentement
    #[serde(default = "one_f32")]
    pub speed: f32,
    pub area: Area,
    #[serde(default)]
    pub movement: Option<Movement>,
    #[serde(default)]
    pub targets: Targets,
    #[serde(default)]
    pub effects: Vec<EffectEntry>,
    /// Effets sur le lanceur, quelle que soit la zone
    #[serde(default)]
    pub self_effects: Vec<EffectEntry>,
    /// Le cercle visé se pose sur la bête marquée (`mark`) par le lanceur la plus proche du point visé,
    /// à portée
    #[serde(default)]
    pub homing: bool,
    /// La zone reste posée : ses effets valent tant qu'on s'y trouve, pour qui y entre après la
    /// frappe aussi
    #[serde(default)]
    pub zone: Option<Zone>,
    /// Effets sur le lanceur pour chaque ennemi que la frappe touche
    #[serde(default)]
    pub on_hit: Vec<EffectEntry>,
    /// Effets sur le lanceur si la frappe ne touche aucun ennemi
    #[serde(default)]
    pub on_miss: Vec<EffectEntry>,
    /// Effets autour de chaque ennemi que la frappe tue
    #[serde(default)]
    pub on_kill: Option<Around>,
    /// Un vrai projectile : la compétence ne frappe pas sa zone d'un coup, son tir vole et touche
    /// ce qu'il rencontre
    #[serde(default)]
    pub projectile: Option<Projectile>,
    /// Seconde frappe sur les ennemis trouvés par la première
    #[serde(default)]
    pub follow_up: Option<FollowUp>,
    /// Type de ses dégâts (coups, dégâts sur la durée, zones). Sans : magique si elle coûte de la
    /// mana, physique sinon (`damage_kind`)
    #[serde(default)]
    pub kind: Option<crate::DamageKind>,
}

impl Cast {
    /// Type des dégâts de la compétence : `kind`, sinon celui de sa ressource
    pub fn damage_kind(&self) -> crate::DamageKind {
        self.kind.unwrap_or(if self.cost.mana.at(1) > 0.0 { crate::DamageKind::Magical } else { crate::DamageKind::Physical })
    }
}

/// Une compétence qui se charge (`Cast::charge`) : relâchée avant `min` secondes, elle ne part pas
/// (et n'est pas payée) ; au-delà, sa puissance va de `power[0]` à `power[1]`, atteinte à `max`
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Charge {
    pub min: f32,
    pub max: f32,
    pub power: [f32; 2],
}

impl Charge {
    /// Puissance au bout de `held` secondes de charge (`None` : pas assez)
    pub fn power_after(&self, held: f32) -> Option<f32> {
        if held + 1e-3 < self.min {
            return None;
        }
        let t = if self.max > self.min { ((held - self.min) / (self.max - self.min)).clamp(0.0, 1.0) } else { 1.0 };
        Some(self.power[0] + (self.power[1] - self.power[0]) * t)
    }
}

/// Les règles de la Fusion : elle mêle les deux derniers sorts élémentaires lancés
#[derive(Debug, Clone, Deserialize)]
pub struct FusionRules {
    /// Deux éléments différents (nœuds de la roue qui donnent les sorts) et la compétence qu'ils font
    pub mixes: Vec<FusionMix>,
    #[serde(default)]
    pub amplify: Amplify,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FusionMix {
    pub elements: [String; 2],
    pub skill: String,
}

/// Deux sorts du même élément : le dernier est relancé amplifié
#[derive(Debug, Clone, Deserialize)]
pub struct Amplify {
    /// Facteur des dégâts, soins, boucliers et reculs
    #[serde(default = "amplify_power")]
    pub power: f32,
    /// Facteur de la taille de la zone
    #[serde(default = "amplify_area")]
    pub area: f32,
    /// Facteur du coût
    #[serde(default = "amplify_cost")]
    pub cost: f32,
    /// Visuels joués en plus de ceux du sort
    #[serde(default)]
    pub visuals: Vec<Visual>,
    /// Icône de l'amplification de chaque élément (fichier à côté de celui de la Fusion)
    #[serde(default)]
    pub icons: BTreeMap<String, String>,
}

impl Default for Amplify {
    fn default() -> Self {
        Self { power: amplify_power(), area: amplify_area(), cost: amplify_cost(), visuals: Vec::new(), icons: BTreeMap::new() }
    }
}

fn amplify_power() -> f32 {
    1.75
}

fn amplify_area() -> f32 {
    1.3
}

fn amplify_cost() -> f32 {
    1.5
}

/// Ce que la Fusion lance : un mélange de deux éléments, ou le dernier sort amplifié
#[derive(Debug, Clone, PartialEq)]
pub enum Fused {
    Mix(String),
    Amplified { spell: String, element: String },
}

impl Fused {
    /// La compétence lancée
    pub fn skill(&self) -> &str {
        match self {
            Fused::Mix(s) => s,
            Fused::Amplified { spell, .. } => spell,
        }
    }
}

/// Moment d'un visuel
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Moment {
    /// Le geste commence
    Start,
    /// L'instant d'impact du geste
    Impact,
    /// Une cible est touchée
    Hit,
    /// Fin du geste
    End,
    /// Fin de l'effet sur la cible (ralenti, étourdi, bouclier…)
    EffectEnd,
    /// Le projectile s'arrête sur un mur, une garde ou le relief
    Blocked,
    /// Une garde pare un coup : la riposte part
    Parry,
}

/// Où un visuel se joue
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Anchor {
    RightHand,
    LeftHand,
    Weapon,
    Head,
    Body,
    Feet,
    /// Le point visé au sol
    Aimed,
    /// Chaque créature touchée
    Target,
    /// Le centre de la zone de la compétence
    Area,
    /// Le projectile de la compétence, de son départ à son arrêt (`Cast::projectile`)
    Projectile,
}

/// Un effet visuel joué par la compétence
#[derive(Debug, Clone, Deserialize)]
pub struct Visual {
    /// Effet de `assets/effects/`
    pub effect: String,
    pub anchor: Anchor,
    pub from: Moment,
    /// Fin du visuel ; sans elle, il dure le temps de ses couches
    #[serde(default)]
    pub to: Option<Moment>,
    /// Teinte (`#RRGGBB`) qui remplace la couleur de l'effet en gardant sa lumière ; `"none"`
    /// garde les couleurs de l'effet même s'il prend d'habitude celle de la classe
    #[serde(default)]
    pub color: Option<String>,
    /// Taille de l'effet, multipliée (1 par défaut)
    #[serde(default)]
    pub scale: Option<f32>,
    /// Lueur de l'effet, multipliée (1 par défaut)
    #[serde(default)]
    pub glow: Option<f32>,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct SkillFile {
    pub(super) name: String,
    #[serde(default)]
    pub(super) description: String,
    #[serde(default)]
    pub(super) icon: Option<String>,
    #[serde(default)]
    pub(super) wheel: Option<WheelPlace>,
    #[serde(default)]
    pub(super) cast: Option<Cast>,
    #[serde(default)]
    pub(super) visuals: Vec<Visual>,
    #[serde(default)]
    pub(super) sounds: BTreeMap<String, String>,
    #[serde(default)]
    pub(super) special: Option<String>,
    #[serde(default)]
    pub(super) feel: Feel,
    #[serde(default = "yes")]
    pub(super) flourish: bool,
    #[serde(default)]
    pub(super) graft: Option<String>,
    #[serde(default)]
    pub(super) form: Option<String>,
    #[serde(default)]
    pub(super) form_attacks: Vec<String>,
    #[serde(default)]
    pub(super) fusion: Option<FusionRules>,
}

/// Une compétence lue dans son fichier
#[derive(Debug, Clone)]
pub struct SkillDef {
    pub id: String,
    /// Classe (nom du dossier)
    pub class: String,
    pub name: String,
    pub description: String,
    /// Chemin de l'icône, si le fichier existe
    pub icon: Option<PathBuf>,
    pub wheel: Option<WheelPlace>,
    pub cast: Option<Cast>,
    pub visuals: Vec<Visual>,
    pub sounds: BTreeMap<String, String>,
    /// Mécanique écrite en Rust, appelée par son nom (ultimes et cas uniques)
    pub special: Option<String>,
    /// Poids de ses coups à l'écran, champ par champ au-dessus de celui de son geste
    pub feel: Feel,
    /// Le geste joue ses effets d'accompagnement (`assets/effects/flourishes/gestures.json`)
    pub flourish: bool,
    /// Pièce greffée sur le lanceur tant que durent ses effets (`assets/skills/models/<id>.gltf` :
    /// patte de loup, fourrure d'ours… du Druide)
    pub graft: Option<String>,
    /// Forme complète prise par le lanceur tant que durent ses effets : une espèce de
    /// `assets/creatures/` dessinée à la place du héros (formes du Druide)
    pub form: Option<String>,
    /// Les deux attaques de la forme, au clic gauche puis au clic droit : des compétences sans
    /// place sur la roue, apprises avec la forme et jouables seulement sous elle
    pub form_attacks: Vec<String>,
    /// La Fusion : elle lance le mélange des deux derniers sorts élémentaires
    pub fusion: Option<FusionRules>,
}

impl SkillDef {
    /// Se lance : elle a des règles (ce qu'elle invoque est vérifié au chargement), ou c'est la Fusion
    pub fn is_castable(&self) -> bool {
        self.cast.is_some() || self.fusion.is_some()
    }

    /// Les apparitions de la compétence (`summon`), dans l'ordre du fichier
    pub fn summons(&self) -> impl Iterator<Item = &Effect> {
        self.cast
            .iter()
            .flat_map(|c| c.effects.iter().chain(&c.self_effects))
            .map(|e| &e.effect)
            .filter(|e| matches!(e, Effect::Summon { .. }))
    }
}

/// Durée et impact d'un geste, la seule partie des gestes que les règles lisent, et le poids de
/// ses coups à l'écran (que le client seul lit)
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct GestureTiming {
    pub duration: f32,
    #[serde(default = "half")]
    pub impact: f32,
    #[serde(default)]
    pub feel: Feel,
}

/// Le poids d'un coup à l'écran, quand il touche : le jeu se fige un instant, la caméra tremble,
/// l'écran s'éclaire. Une compétence (`feel`) l'emporte sur son geste, champ par champ.
#[derive(Debug, Clone, Copy, PartialEq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feel {
    /// Arrêt sur image à la touche, en secondes (0,03 à 0,12)
    #[serde(default)]
    pub hitstop: Option<f32>,
    /// Secousse de la caméra, de 0 (rien) à 1 (très forte)
    #[serde(default)]
    pub shake: Option<f32>,
    /// Éclat de l'écran, de 0 à 1
    #[serde(default)]
    pub flash: Option<f32>,
}

impl Feel {
    /// Les champs de `self`, sinon ceux de `fallback`
    pub fn or(self, fallback: Feel) -> Feel {
        Feel { hitstop: self.hitstop.or(fallback.hitstop), shake: self.shake.or(fallback.shake), flash: self.flash.or(fallback.flash) }
    }
}

fn yes() -> bool {
    true
}

fn half() -> f32 {
    0.5
}

fn one() -> Ranked {
    Ranked::One(1.0)
}

fn one_f32() -> f32 {
    1.0
}

fn default_aim_distance() -> Ranked {
    Ranked::One(12.0)
}

fn default_max_rank() -> u8 {
    DEFAULT_MAX_RANK
}
