//! Modes de jeu et triches, choisis à la création d'une partie
//!
//! - Créatif : tous les objets du jeu à portée de main (le catalogue de l'inventaire) ;
//! - Survie : le monde seul, sans visions des temples ni missions ;
//! - Aventure : la survie, plus les visions et les missions.
//!
//! Les triches (`/give`, `/tp`, `/summon`…) sont un choix à part : actives par défaut en
//! créatif, coupées par défaut dans les autres modes.

use serde::{Deserialize, Serialize};

/// Mode de jeu d'une partie
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameMode {
    Creative,
    Survival,
    /// Le mode d'origine du jeu, celui des parties créées avant les modes
    #[default]
    Adventure,
}

impl GameMode {
    pub const ALL: [GameMode; 3] = [GameMode::Creative, GameMode::Survival, GameMode::Adventure];

    /// Nom affiché dans les menus
    pub fn label(self) -> &'static str {
        match self {
            GameMode::Creative => "Créatif",
            GameMode::Survival => "Survie",
            GameMode::Adventure => "Aventure",
        }
    }

    /// Une phrase qui décrit le mode
    pub fn description(self) -> &'static str {
        match self {
            GameMode::Creative => "Tous les objets du jeu à disposition",
            GameMode::Survival => "Le monde seul, sans visions ni missions",
            GameMode::Adventure => "La survie, avec les visions et les missions",
        }
    }

    /// Triches actives par défaut à la création d'une partie de ce mode
    pub fn cheats_by_default(self) -> bool {
        self == GameMode::Creative
    }

    /// Les visions des temples (et les missions) existent dans ce mode
    pub fn has_visions(self) -> bool {
        self == GameMode::Adventure
    }

    /// Le catalogue de tous les objets est ouvert dans ce mode
    pub fn has_item_catalog(self) -> bool {
        self == GameMode::Creative
    }
}

/// Règles d'une partie : son mode et ses triches
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameRules {
    pub mode: GameMode,
    pub cheats: bool,
}

impl GameRules {
    /// Règles d'une nouvelle partie de ce mode, triches comprises
    pub fn new(mode: GameMode) -> Self {
        Self { mode, cheats: mode.cheats_by_default() }
    }
}

impl Default for GameRules {
    /// Aventure sans triches
    fn default() -> Self {
        Self::new(GameMode::Adventure)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triches_par_defaut_en_creatif_seulement() {
        assert!(GameRules::new(GameMode::Creative).cheats);
        assert!(!GameRules::new(GameMode::Survival).cheats);
        assert!(!GameRules::new(GameMode::Adventure).cheats);
        assert_eq!(GameRules::default(), GameRules { mode: GameMode::Adventure, cheats: false });
    }

    #[test]
    fn visions_en_aventure_seulement() {
        assert!(GameMode::Adventure.has_visions());
        assert!(!GameMode::Survival.has_visions());
        assert!(!GameMode::Creative.has_visions());
    }
}

#[cfg(test)]
mod creative_tests {
    use crate::{CharacterStats, PlayerClass};

    #[test]
    fn en_creatif_ni_degats_ni_faim_et_tout_est_appris() {
        let mut stats = CharacterStats::new(PlayerClass::Adventurer);
        stats.set_creative(true);
        assert!(!stats.take_hit(10_000.0, None));
        assert_eq!(stats.hp, stats.max_hp);
        stats.mana = 0.0;
        stats.satiety = 0.0;
        stats.regenerate(0.1, true);
        assert_eq!((stats.mana, stats.satiety, stats.stamina), (stats.max_mana, stats.max_satiety, stats.max_stamina));
        assert_eq!(stats.cooldown(30.0), crate::character::CREATIVE_COOLDOWN);
        let catalog = crate::skills();
        let all = catalog.iter().filter(|s| s.wheel.is_some()).count();
        assert!(all > 0);
        assert_eq!(stats.skills.len(), all);
        assert!(catalog.iter().filter_map(|s| s.wheel.as_ref().map(|w| (s, w))).all(|(s, w)| stats.skills[&s.id] == w.max_rank));
        let refused: Vec<_> = catalog
            .castable(&stats)
            .filter(|s| s.cast.is_some())
            .filter_map(|s| catalog.cast_check(&stats, &s.id, 0.0).map(|e| (s.id.clone(), e)))
            .collect();
        assert!(refused.is_empty(), "{refused:?}");
    }
}
