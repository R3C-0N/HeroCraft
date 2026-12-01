use super::catalog::skills;
use super::types::SkillBranch;
use crate::CharacterStats;

// ------------------------------------------------------------------------------------------------
// La roue

/// Une compétence de la roue
#[derive(Debug, Clone)]
pub struct SkillNode {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Identifiant de la classe qui la porte
    pub branch: String,
    /// Palier : 1 et 2 pour les niveaux 1 et 2, 3 pour les fusions, 4 pour l'ultime
    pub tier: u8,
    pub ring: Option<f32>,
    pub slot: f32,
    pub requires: Vec<String>,
    pub max_rank: u8,
    pub planner: Option<u32>,
    /// Compétences que ce nœud donne
    pub grants: Vec<String>,
}

impl SkillNode {
    /// Anneau où la dessiner
    pub fn ring(&self) -> f32 {
        self.ring.unwrap_or(self.tier as f32)
    }

    /// Nom du palier, pour sa fiche
    pub fn tier_label(&self) -> &'static str {
        match self.tier {
            1 => "Niveau 1",
            2 => "Niveau 2",
            3 => "Fusion",
            _ => "Ultime",
        }
    }

    pub fn is_ultimate(&self) -> bool {
        self.tier >= 4
    }
}

/// La roue entière
#[derive(Debug, Clone)]
pub struct SkillWheel {
    pub branches: Vec<SkillBranch>,
    pub nodes: Vec<SkillNode>,
}

/// Pourquoi une compétence ne peut pas être apprise
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{}", self.message())]
pub enum LearnError {
    Unknown,
    NoPoint,
    MaxRank,
    MissingPrerequisite,
}

impl LearnError {
    pub fn message(self) -> &'static str {
        match self {
            LearnError::Unknown => "compétence inconnue",
            LearnError::NoPoint => "aucun point à dépenser",
            LearnError::MaxRank => "déjà au rang maximal",
            LearnError::MissingPrerequisite => "prérequis manquant",
        }
    }
}

impl SkillWheel {
    /// La roue du jeu, lue dans `assets/skills/`
    pub fn standard() -> Self {
        skills().wheel()
    }

    pub fn node(&self, id: &str) -> Option<&SkillNode> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn branch(&self, id: &str) -> Option<&SkillBranch> {
        self.branches.iter().find(|b| b.id == id)
    }

    /// Anneau le plus éloigné du centre
    pub fn rings(&self) -> f32 {
        self.nodes.iter().map(SkillNode::ring).fold(1.0, f32::max)
    }

    /// Ce qui empêche d'apprendre `id` (ou de le renforcer), `None` si c'est possible
    pub fn check(&self, stats: &CharacterStats, id: &str) -> Option<LearnError> {
        let Some(node) = self.node(id) else { return Some(LearnError::Unknown) };
        if rank(stats, id) >= node.max_rank {
            return Some(LearnError::MaxRank);
        }
        if node.requires.iter().any(|r| rank(stats, r) == 0) {
            return Some(LearnError::MissingPrerequisite);
        }
        if stats.skill_points == 0 {
            return Some(LearnError::NoPoint);
        }
        None
    }

    /// Dépense un point pour apprendre `id`, ou le renforcer d'un rang : renvoie le nouveau rang
    pub fn learn(&self, stats: &mut CharacterStats, id: &str) -> Result<u8, LearnError> {
        if let Some(error) = self.check(stats, id) {
            return Err(error);
        }
        stats.skill_points -= 1;
        let rank = stats.skills.entry(id.to_string()).or_insert(0);
        *rank += 1;
        Ok(*rank)
    }
}

/// Rang du nœud `id` chez ce personnage (0 : pas appris)
pub fn rank(stats: &CharacterStats, id: &str) -> u8 {
    stats.skills.get(id).copied().unwrap_or(0)
}
