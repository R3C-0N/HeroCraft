//! Exécution des compétences : le même code juge et applique les compétences sur le serveur et dans
//! une partie solo, sur les créatures et les joueurs.
//!
//! Un lancement réussi (`SkillRunner::cast`) paie son coût, arme sa recharge et attend l'instant
//! d'impact de son geste ; à l'impact (`SkillRunner::tick`), la zone est posée devant le lanceur
//! et chaque cible subit les effets de la compétence. Les effets qui durent (soins et dégâts par
//! seconde, renforcements) sont suivis ici ; ralentis et étourdissements, par les créatures.

use std::collections::HashMap;

use glam::Vec3;
use herocraft_common::skills::{
    Around, BuffStat, CastError, Center, Copies, CounterAt, Effect, EffectEntry, Facing, Fused, GrappleTo, Guard, PlacedArea,
    SKILL_BASE_DAMAGE, SkillCatalog, SkillMove, Status, Targets,
};
use herocraft_common::{CharacterStats, CreatureId, DamageKind, PlayerId};

use crate::CreatureWorld;
use crate::arsenal::{Arsenal, Fired, Special};

/// Intervalle entre deux coups d'un effet par seconde, en secondes
pub(in crate::skill_runner) const OVER_TIME_STEP: f32 = 0.5;

/// Les joueurs, tels que les compétences les voient
pub trait SkillPlayers {
    /// Identifiants des joueurs en jeu
    fn ids(&self) -> Vec<PlayerId>;
    /// Pieds du joueur, s'il est placé
    fn feet(&self, id: PlayerId) -> Option<Vec3>;
    fn stats_mut(&mut self, id: PlayerId) -> Option<&mut CharacterStats>;
}

/// Un seul joueur : la partie solo
pub struct SoloPlayer<'a> {
    pub id: PlayerId,
    pub feet: Vec3,
    pub stats: &'a mut CharacterStats,
}

impl SkillPlayers for SoloPlayer<'_> {
    fn ids(&self) -> Vec<PlayerId> {
        vec![self.id]
    }

    fn feet(&self, id: PlayerId) -> Option<Vec3> {
        (id == self.id).then_some(self.feet)
    }

    fn stats_mut(&mut self, id: PlayerId) -> Option<&mut CharacterStats> {
        (id == self.id).then_some(&mut *self.stats)
    }
}

/// Qui subit un effet qui dure
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum SkillTarget {
    Creature(CreatureId),
    Player(PlayerId),
}

/// Ce qu'a fait une compétence en frappant, pour l'annoncer aux joueurs
#[derive(Debug, Clone, PartialEq)]
pub struct SkillImpact {
    pub caster: PlayerId,
    pub skill: String,
    pub rank: u8,
    /// Centre de la zone
    pub center: Vec3,
    pub creatures: Vec<CreatureId>,
    pub players: Vec<PlayerId>,
    /// Entités que la frappe a fait apparaître (`summon`)
    pub summoned: Vec<CreatureId>,
    /// La touche d'un projectile en vol (seuls ses visuels « hit » jouent)
    pub contact: bool,
    /// La riposte d'une garde qui vient de parer un coup : le client n'en joue que les visuels
    /// de parade (`Moment::Parry`)
    pub parried: bool,
}

/// Ce qu'une garde fait d'un coup reçu (`SkillRunner::parry`)
#[derive(Debug, Clone, PartialEq)]
pub struct Parry {
    /// Dégâts qui passent encore
    pub damage: f32,
    /// Le coup a été paré : ni ralenti, ni étourdissement, ni recul
    pub parried: bool,
    /// La riposte, à annoncer
    pub impact: Option<SkillImpact>,
}

/// Ce que `tick` renvoie : les frappes du moment et les joueurs dont les jauges ont changé
#[derive(Debug, Default)]
pub struct SkillTick {
    pub impacts: Vec<SkillImpact>,
    /// Joueurs à qui renvoyer leurs statistiques
    pub changed: Vec<PlayerId>,
    /// Joueurs qu'un effet sur la durée vient de tuer
    pub died: Vec<PlayerId>,
    /// Déplacements imposés aux lanceurs (téléportation, traction vers une cible) : à qui, lequel
    pub moves: Vec<(PlayerId, SkillMove)>,
    /// Gardes fermées sans avoir rien paré : joueur, compétence, secondes de recharge en plus
    pub missed: Vec<(PlayerId, String, f32)>,
}

/// Ce qu'une frappe laisse pour plus tard, sur les ennemis qu'elle a trouvés
#[derive(Debug, Clone)]
pub(in crate::skill_runner) enum Later {
    /// La seconde frappe (`follow_up`)
    FollowUp,
    /// La téléportation du lanceur près de la première cible (`movement.teleport`)
    Teleport,
}

#[derive(Debug, Clone)]
pub(in crate::skill_runner) struct Delayed {
    pub(in crate::skill_runner) pending: Pending,
    pub(in crate::skill_runner) targets: Vec<CreatureId>,
    pub(in crate::skill_runner) left: f32,
    pub(in crate::skill_runner) what: Later,
}

/// Hauteur visée sur le corps d'une bête quand on se tourne vers elle, en blocs
pub(in crate::skill_runner) const LOOK_AT_HEIGHT: f32 = 0.6;
/// Hauteur des yeux du héros au-dessus de ses pieds, en blocs
pub(in crate::skill_runner) const EYE_HEIGHT: f32 = 1.6;

#[derive(Debug, Clone)]
pub(in crate::skill_runner) struct Pending {
    pub(in crate::skill_runner) caster: PlayerId,
    pub(in crate::skill_runner) skill: String,
    pub(in crate::skill_runner) rank: u8,
    pub(in crate::skill_runner) aim: Vec3,
    pub(in crate::skill_runner) aimed: Option<Vec3>,
    pub(in crate::skill_runner) left: f32,
    /// Lancée depuis l'invisibilité : ses dégâts sont tous critiques
    pub(in crate::skill_runner) crit: bool,
    /// Amplifiée par la Fusion : facteur de ses dégâts, soins, boucliers et reculs, et de sa zone
    pub(in crate::skill_runner) power: f32,
    pub(in crate::skill_runner) size: f32,
    /// Type de ses dégâts (`Cast::damage_kind`)
    pub(in crate::skill_runner) kind: DamageKind,
}

/// Un lancement accepté : la compétence vraiment lancée (le mélange, pour la Fusion), son rang, et
/// si elle est amplifiée
#[derive(Debug, Clone, PartialEq)]
pub struct Casting {
    pub skill: String,
    pub rank: u8,
    pub amplified: bool,
}

#[derive(Debug, Clone)]
pub(in crate::skill_runner) struct OverTime {
    pub(in crate::skill_runner) caster: PlayerId,
    pub(in crate::skill_runner) target: SkillTarget,
    /// Points par seconde : négatifs pour des dégâts, positifs pour des soins
    pub(in crate::skill_runner) per_second: f32,
    pub(in crate::skill_runner) left: f32,
    /// Temps avant le prochain coup
    pub(in crate::skill_runner) next: f32,
    /// Facteur des dégâts tant que la bête bouge, et où elle était au coup précédent
    pub(in crate::skill_runner) moving: f32,
    pub(in crate::skill_runner) last: Option<Vec3>,
    /// Type de ses dégâts
    pub(in crate::skill_runner) kind: DamageKind,
}

#[derive(Debug, Clone)]
pub(in crate::skill_runner) struct Buff {
    pub(in crate::skill_runner) player: PlayerId,
    pub(in crate::skill_runner) stat: BuffStat,
    pub(in crate::skill_runner) value: f32,
    pub(in crate::skill_runner) left: f32,
    /// Dégâts en plus contre les créatures qui portent cette étiquette
    pub(in crate::skill_runner) against: Option<(String, f32)>,
    /// La valeur suit la vie qui manque au joueur, et la part qui manque en ce moment (1 sinon)
    pub(in crate::skill_runner) scaled: bool,
    pub(in crate::skill_runner) scale: f32,
    /// Effets à la mort du joueur et à chacune de ses attaques, la compétence et son rang
    pub(in crate::skill_runner) on_death: Option<Around>,
    pub(in crate::skill_runner) rider: Option<Around>,
    pub(in crate::skill_runner) skill: String,
    pub(in crate::skill_runner) rank: u8,
    /// Pour la défense : le seul type de coups qu'elle réduit (aucun : tous)
    pub(in crate::skill_runner) kind: Option<DamageKind>,
}

/// Une garde levée (`Effect::Guard`)
#[derive(Debug, Clone)]
pub(in crate::skill_runner) struct Guarding {
    pub(in crate::skill_runner) player: PlayerId,
    pub(in crate::skill_runner) skill: String,
    pub(in crate::skill_runner) rank: u8,
    pub(in crate::skill_runner) guard: Guard,
    pub(in crate::skill_runner) left: f32,
    /// Coups qu'elle pare encore (`None` : jusqu'à la fin de la fenêtre)
    pub(in crate::skill_runner) hits: Option<u32>,
    /// Coups déjà parés
    pub(in crate::skill_runner) parried: u32,
    /// Direction visée au lancement : celle de la garde quand on ne sait pas où regarde le joueur
    pub(in crate::skill_runner) aim: Vec3,
    /// Lancée en mode créatif : une garde ratée n'allonge pas la recharge
    pub(in crate::skill_runner) creative: bool,
}

/// Une immunité (`Effect::Immune`) : qui, à quoi, secondes restantes
#[derive(Debug, Clone)]
pub(in crate::skill_runner) struct Immunity {
    pub(in crate::skill_runner) player: PlayerId,
    pub(in crate::skill_runner) from: Vec<Status>,
    pub(in crate::skill_runner) left: f32,
}

/// Part de sa vie que garde un joueur sauvé par un effet à la mort (Abomination de l'Étherium)
pub(in crate::skill_runner) const LAST_STAND_HEALTH: f32 = 0.1;

/// Un allié lié à un lanceur, qui encaisse une part de ses dégâts
#[derive(Debug, Clone)]
pub(in crate::skill_runner) struct Link {
    pub(in crate::skill_runner) caster: PlayerId,
    pub(in crate::skill_runner) ally: PlayerId,
    pub(in crate::skill_runner) share: f32,
    pub(in crate::skill_runner) left: f32,
    /// Coups que le lien encaisse encore avant de se défaire (`None` : jusqu'à sa durée)
    pub(in crate::skill_runner) hits: Option<u32>,
}

/// Une zone qui reste posée (`Cast::zone`) : son lancement, où était le lanceur, si elle le suit,
/// secondes restantes et temps avant de rejouer ses effets
#[derive(Debug, Clone)]
pub(in crate::skill_runner) struct Zone {
    pub(in crate::skill_runner) pending: Pending,
    pub(in crate::skill_runner) feet: Vec3,
    pub(in crate::skill_runner) follow: bool,
    pub(in crate::skill_runner) left: f32,
    pub(in crate::skill_runner) next: f32,
}

/// Intervalle entre deux passages d'une zone sur ceux qui s'y trouvent, en secondes
pub(in crate::skill_runner) const ZONE_STEP: f32 = 0.5;
/// Durée des états qu'une zone donne (ralenti, invisibilité, renforcement…) : ils cessent dès qu'on
/// en sort, la zone les redonne à chaque passage
pub(in crate::skill_runner) const ZONE_HOLD: f32 = 2.0 * ZONE_STEP;

/// L'effet `entry` tel qu'une zone qui reste le joue : à sa frappe (`first`) ou à un passage. Les
/// effets d'un coup ne jouent qu'à la frappe ; ceux qui durent sont raccourcis au passage suivant.
pub(in crate::skill_runner) fn zone_entry(entry: &EffectEntry, first: bool) -> Option<EffectEntry> {
    use herocraft_common::skills::Ranked;
    let hold = Ranked::One(ZONE_HOLD);
    let effect = match &entry.effect {
        Effect::OverTime { damage, heal, moving, .. } => {
            Effect::OverTime { damage: damage.clone(), heal: heal.clone(), duration: Ranked::One(ZONE_STEP), moving: moving.clone() }
        }
        Effect::Slow { strength, .. } => Effect::Slow { strength: strength.clone(), duration: hold },
        Effect::Blind { .. } => Effect::Blind { duration: hold },
        Effect::Invisible { .. } => Effect::Invisible { duration: hold },
        Effect::Taunt { .. } => Effect::Taunt { duration: hold },
        Effect::Mark { chance, .. } => Effect::Mark { chance: chance.clone(), duration: hold },
        Effect::Buff { stat, value, against, per_missing_health, on_death, rider, kind, .. } => Effect::Buff {
            stat: *stat,
            value: value.clone(),
            duration: hold,
            against: against.clone(),
            per_missing_health: *per_missing_health,
            on_death: on_death.clone(),
            rider: rider.clone(),
            kind: *kind,
        },
        // Chaque passage ronge un peu plus l'armure, et le bris cesse peu après la sortie
        Effect::Shred { amount, max, .. } => Effect::Shred { amount: amount.clone(), duration: hold, max: max.clone() },
        // Une zone repousse ou aspire à chaque passage (Bastion de Lumière, Tempête des Âmes)
        Effect::Knockback { .. } | Effect::Pull { .. } => entry.effect.clone(),
        other if first => other.clone(),
        _ => return None,
    };
    Some(EffectEntry { effect, to: entry.to })
}

/// Une entité invoquée, suivie jusqu'à sa disparition
#[derive(Debug, Clone)]
pub(in crate::skill_runner) struct Summoned {
    pub(in crate::skill_runner) caster: PlayerId,
    pub(in crate::skill_runner) species: String,
    pub(in crate::skill_runner) id: CreatureId,
    /// Secondes avant qu'elle disparaisse (`None` : jusqu'à sa destruction)
    pub(in crate::skill_runner) left: Option<f32>,
    /// Effets sur le lanceur à la fin de sa durée, et le rang de la compétence
    pub(in crate::skill_runner) on_end: Vec<EffectEntry>,
    pub(in crate::skill_runner) rank: u8,
    /// Elle avance : direction (unitaire), blocs restants, vitesse en blocs par seconde
    pub(in crate::skill_runner) advance: Option<(Vec3, f32, f32)>,
}

/// Un tir de compétence en vol : son lancement, ses touches, le facteur de ses dégâts
#[derive(Debug, Clone)]
pub(in crate::skill_runner) struct Flight {
    pub(in crate::skill_runner) pending: Pending,
    pub(in crate::skill_runner) hits: u32,
    pub(in crate::skill_runner) damage_factor: f32,
}

/// Une défense contre les tirs (Mur vivant, Manteau de Zéphyr)
#[derive(Debug, Clone)]
pub(in crate::skill_runner) struct ShotWard {
    pub(in crate::skill_runner) player: PlayerId,
    /// Garde frontale : direction visée au lancement, cosinus du demi-arc
    pub(in crate::skill_runner) front: Option<(Vec3, f32)>,
    pub(in crate::skill_runner) deflect: Option<herocraft_common::ProjectileSize>,
    pub(in crate::skill_runner) left: f32,
}

/// Hauteur d'où part le tir d'une compétence, en blocs au-dessus des pieds
pub(in crate::skill_runner) const SHOT_HEIGHT: f32 = 1.4;

/// Distance devant un mur qui avance où il pousse les ennemis, en blocs ; demi-longueur du mur
pub(in crate::skill_runner) const ADVANCE_REACH: f32 = 1.5;
pub(in crate::skill_runner) const ADVANCE_HALF_WIDTH: f32 = 3.0;

/// Points de vie rendus chaque seconde par un renforcement de régénération de 1 (100 %)
pub(in crate::skill_runner) const REGENERATION_HP: f32 = 5.0;
/// Points de mana et d'endurance rendus chaque seconde par un renforcement de récupération de 1
/// (100 % de la récupération au repos)
pub(in crate::skill_runner) const REGENERATION_MANA: f32 = 2.0;
pub(in crate::skill_runner) const REGENERATION_STAMINA: f32 = 10.0;

/// Écart entre deux entités invoquées ensemble, en blocs
pub(in crate::skill_runner) const SUMMON_SPACING: f32 = 1.5;

/// Lancements en attente d'impact, recharges et effets qui durent
#[derive(Debug, Default)]
pub struct SkillRunner {
    pub(in crate::skill_runner) pending: Vec<Pending>,
    pub(in crate::skill_runner) over_time: Vec<OverTime>,
    pub(in crate::skill_runner) buffs: Vec<Buff>,
    /// Entités invoquées, de la plus ancienne à la plus récente
    pub(in crate::skill_runner) summoned: Vec<Summoned>,
    /// Joueurs changés en bête (formes du Druide) : qui, par quelle compétence, secondes restantes
    pub(in crate::skill_runner) forms: Vec<(PlayerId, String, f32)>,
    /// Recharge restante de chaque compétence de chaque joueur, en secondes
    pub(in crate::skill_runner) cooldowns: HashMap<(PlayerId, String), f32>,
    /// Bêtes marquées : par qui, laquelle, chance de critique en plus, secondes restantes
    pub(in crate::skill_runner) marks: Vec<(PlayerId, CreatureId, f32, f32)>,
    /// État du tirage des coups critiques
    pub(in crate::skill_runner) luck: u64,
    /// Les deux derniers sorts élémentaires de chaque joueur, que la Fusion mêle
    pub(in crate::skill_runner) recent: HashMap<PlayerId, Vec<String>>,
    /// Alliés liés à un lanceur (Marque du Martyr, Intervention Vertueuse)
    pub(in crate::skill_runner) links: Vec<Link>,
    /// Zones qui restent posées après leur frappe
    pub(in crate::skill_runner) zones: Vec<Zone>,
    /// Tirs de compétence en vol, par repère
    pub(in crate::skill_runner) flights: HashMap<u64, Flight>,
    pub(in crate::skill_runner) next_flight: u64,
    /// Défenses des joueurs contre les tirs (Mur vivant, Manteau de Zéphyr)
    pub(in crate::skill_runner) wards: Vec<ShotWard>,
    /// Direction visée par chaque joueur à son dernier lancement
    pub(in crate::skill_runner) aims: HashMap<PlayerId, Vec3>,
    /// Secondes frappes et téléportations en attente
    pub(in crate::skill_runner) delayed: Vec<Delayed>,
    /// Déplacements des lanceurs décidés par les frappes, rendus par `tick`
    pub(in crate::skill_runner) moves: Vec<(PlayerId, SkillMove)>,
    /// Gardes levées
    pub(in crate::skill_runner) guards: Vec<Guarding>,
    /// Immunités en cours
    pub(in crate::skill_runner) immunities: Vec<Immunity>,
    /// L'arme de chaque joueur : cadence, chargeur, charge, munitions spéciales
    pub(in crate::skill_runner) arsenal: Arsenal,
}

/// Un tir d'arc ou d'arbalète arrivé : la bête touchée (la plus proche dans son couloir), où il
/// s'arrête, et la munition spéciale qu'il portait
#[derive(Debug, Clone, PartialEq)]
pub struct ShotHit {
    pub target: Option<CreatureId>,
    pub to: Vec3,
    pub special: Option<String>,
}

/// Facteur des dégâts d'un coup critique
pub const CRITICAL_FACTOR: f32 = 2.0;

pub(in crate::skill_runner) mod casting;
pub(in crate::skill_runner) mod effects;
#[cfg(test)]
pub(in crate::skill_runner) mod tests;
pub(in crate::skill_runner) mod tick;
