//! Gestion des parties solo (`saves/monde_<graine>/monde.json`) et des serveurs multijoueur
//! enregistrés (`serveurs.json`) pour le menu principal.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use log::warn;
use serde::{Deserialize, Serialize};

/// Métadonnées d'une partie solo, enregistrées dans `monde.json`
#[derive(Debug, Clone, Serialize, Deserialize)]
struct WorldMeta {
    pub name: String,
    pub seed: u64,
    pub last_played: u64,
    /// Mode de jeu : aventure pour les parties créées avant les modes
    #[serde(default)]
    pub mode: herocraft_common::GameMode,
    /// Triches, choisies à la création
    #[serde(default)]
    pub cheats: bool,
}

/// Résumé d'une partie solo trouvée sur le disque
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SoloWorldInfo {
    pub name: String,
    pub seed: u64,
    pub hero_name: Option<String>,
    pub hero_summary: Option<String>,
    pub level: Option<u32>,
    pub last_played: u64,
    pub rules: herocraft_common::GameRules,
    pub dir: PathBuf,
}

/// Serveur multijoueur enregistré dans les favoris (`serveurs.json`)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SavedServer {
    pub name: String,
    pub addr: String,
}

const META_FILE: &str = "monde.json";
const SERVERS_FILE: &str = "serveurs.json";

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn dir_mtime_secs(path: &Path) -> u64 {
    std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}

/// Transforme la graine saisie : nombre tel quel, vide -> graine aléatoire, texte -> empreinte
/// déterministe sur 10 chiffres
pub(crate) fn parse_seed_input(input: &str) -> u64 {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return herocraft_world::random_seed();
    }
    if let Ok(seed) = trimmed.parse::<u64>() {
        return seed;
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in trimmed.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    let bounded = hash % 10_000_000_000;
    if bounded == 0 { 1 } else { bounded }
}

fn seed_from_dir_name(name: &str) -> Option<u64> {
    let rest = name.strip_prefix("monde_")?;
    let digits = rest.split('_').next()?;
    let seed: u64 = digits.parse().ok()?;
    let expected = herocraft_world::save_dir_name("monde", seed);
    (expected.strip_prefix("saves/") == Some(name)).then_some(seed)
}

fn read_hero_summary(dir: &Path) -> (Option<String>, Option<String>) {
    let Ok(text) = std::fs::read_to_string(dir.join("heros.json")) else {
        return (None, None);
    };
    let Ok(mut legend) = serde_json::from_str::<herocraft_common::hero::Legend>(&text) else {
        return (None, None);
    };
    if legend.verify().is_err() {
        return (None, None);
    }
    let name = (!legend.appearance.nom.trim().is_empty()).then(|| legend.appearance.nom.clone());
    let summary = Some(format!("{} · {}", legend.appearance.species().nom, legend.class.label()));
    (name, summary)
}

fn read_level(dir: &Path) -> Option<u32> {
    let text = std::fs::read_to_string(dir.join("progression.json")).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value.get("level").and_then(|n| n.as_u64()).map(|n| n as u32)
}

/// Dossier d'une sauvegarde solo à partir de sa graine
pub(crate) fn solo_world_dir(seed: u64) -> PathBuf {
    herocraft_common::paths::data_path(herocraft_world::save_dir_name("monde", seed))
}

/// Liste les parties solo présentes dans `saves_root`, triées de la plus récente à la plus ancienne
pub(crate) fn list_solo_worlds_in(saves_root: &Path) -> Vec<SoloWorldInfo> {
    let Ok(entries) = std::fs::read_dir(saves_root) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(dir_name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(seed) = seed_from_dir_name(dir_name) else {
            continue;
        };
        let meta = std::fs::read_to_string(path.join(META_FILE)).ok().and_then(|s| serde_json::from_str::<WorldMeta>(&s).ok());
        let name =
            meta.as_ref().map(|m| m.name.trim()).filter(|n| !n.is_empty()).map(str::to_string).unwrap_or_else(|| format!("Monde #{seed}"));
        let rules = meta.as_ref().map(WorldMeta::rules).unwrap_or_default();
        let last_played = meta.map(|m| m.last_played).filter(|&t| t > 0).unwrap_or_else(|| dir_mtime_secs(&path));
        let (hero_name, hero_summary) = read_hero_summary(&path);
        let level = read_level(&path);
        out.push(SoloWorldInfo { name, seed, hero_name, hero_summary, level, last_played, rules, dir: path });
    }
    out.sort_by(|a, b| b.last_played.cmp(&a.last_played).then_with(|| a.seed.cmp(&b.seed)));
    out
}

/// Liste les parties solo du dossier de données du jeu
pub(crate) fn list_solo_worlds() -> Vec<SoloWorldInfo> {
    list_solo_worlds_in(&herocraft_common::paths::data_path("saves"))
}

impl WorldMeta {
    fn rules(&self) -> herocraft_common::GameRules {
        herocraft_common::GameRules { mode: self.mode, cheats: self.cheats }
    }
}

/// Crée ou met à jour `monde.json` dans `dir`, et renvoie les règles de la partie : celles
/// déjà enregistrées, sinon `new_rules` (nouvelle partie), sinon l'aventure sans triches
pub(crate) fn touch_solo_world_at(
    dir: &Path,
    seed: u64,
    name: Option<&str>,
    new_rules: Option<herocraft_common::GameRules>,
) -> herocraft_common::GameRules {
    let meta_path = dir.join(META_FILE);
    let existing = std::fs::read_to_string(&meta_path).ok().and_then(|s| serde_json::from_str::<WorldMeta>(&s).ok());
    let rules = existing.as_ref().map(WorldMeta::rules).or(new_rules).unwrap_or_default();
    if let Err(e) = std::fs::create_dir_all(dir) {
        warn!("Dossier du monde {} impossible à créer : {e}", dir.display());
        return rules;
    }
    let resolved_name = name
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .or_else(|| existing.map(|m| m.name).filter(|n| !n.trim().is_empty()))
        .unwrap_or_else(|| format!("Monde #{seed}"));
    let meta = WorldMeta { name: resolved_name, seed, last_played: unix_now(), mode: rules.mode, cheats: rules.cheats };
    if let Ok(json) = serde_json::to_string_pretty(&meta)
        && let Err(e) = herocraft_common::fs_util::atomic_write(&meta_path, json)
    {
        warn!("Métadonnées du monde non enregistrées dans {} : {e}", meta_path.display());
    }
    rules
}

/// Règles enregistrées de la partie solo `seed`, si elle a un `monde.json`
pub(crate) fn solo_world_rules(seed: u64) -> Option<herocraft_common::GameRules> {
    let text = std::fs::read_to_string(solo_world_dir(seed).join(META_FILE)).ok()?;
    serde_json::from_str::<WorldMeta>(&text).ok().map(|m| m.rules())
}

/// Crée ou met à jour `monde.json` pour la graine `seed` : voir `touch_solo_world_at`
pub(crate) fn touch_solo_world(
    seed: u64,
    name: Option<&str>,
    new_rules: Option<herocraft_common::GameRules>,
) -> herocraft_common::GameRules {
    touch_solo_world_at(&solo_world_dir(seed), seed, name, new_rules)
}

/// Supprime un dossier de sauvegarde solo
pub(crate) fn delete_solo_world_at(dir: &Path) -> std::io::Result<()> {
    if dir.exists() { std::fs::remove_dir_all(dir) } else { Ok(()) }
}

/// Supprime la sauvegarde solo correspondant à `seed`
pub(crate) fn delete_solo_world(seed: u64) -> std::io::Result<()> {
    delete_solo_world_at(&solo_world_dir(seed))
}

/// Charge les serveurs enregistrés depuis `path`
pub(crate) fn load_saved_servers_from(path: &Path) -> Vec<SavedServer> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

/// Charge la liste des serveurs favoris du joueur (`serveurs.json`)
pub(crate) fn load_saved_servers() -> Vec<SavedServer> {
    load_saved_servers_from(&herocraft_common::paths::data_path(SERVERS_FILE))
}

/// Enregistre les serveurs favoris dans `path`
pub(crate) fn save_saved_servers_to(path: &Path, servers: &[SavedServer]) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(servers).map_err(std::io::Error::other)?;
    herocraft_common::fs_util::atomic_write(path, json)
}

/// Enregistre la liste des serveurs favoris (`serveurs.json`)
pub(crate) fn save_saved_servers(servers: &[SavedServer]) {
    let path = herocraft_common::paths::data_path(SERVERS_FILE);
    if let Err(e) = save_saved_servers_to(&path, servers) {
        warn!("Serveurs favoris non enregistrés dans {} : {e}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("herocraft_saves_{tag}_{}", unix_now()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parse_seed_input_handles_numbers_and_text() {
        assert_eq!(parse_seed_input("  2026 "), 2026);
        assert_eq!(parse_seed_input("0"), 0);
        let text_a = parse_seed_input("Valmont");
        let text_b = parse_seed_input("Valmont");
        assert_eq!(text_a, text_b);
        assert_ne!(text_a, parse_seed_input("Autre"));
        assert_ne!(text_a, 0);
        // Entrée vide : graine générée
        let _ = parse_seed_input("   ");
    }

    #[test]
    fn solo_world_roundtrip_list_touch_delete() {
        let root = temp_dir("worlds");
        let folder_for = |seed: u64| {
            let rel = herocraft_world::save_dir_name("monde", seed);
            root.join(rel.strip_prefix("saves/").unwrap())
        };
        let d1 = folder_for(101);
        let d2 = folder_for(202);
        let creative = herocraft_common::GameRules::new(herocraft_common::GameMode::Creative);
        assert_eq!(touch_solo_world_at(&d1, 101, Some("Terre d'Aube"), Some(creative)), creative);
        std::fs::write(d1.join("progression.json"), r#"{"level":4,"experience":12}"#).unwrap();
        touch_solo_world_at(&d2, 202, None, None);

        // Mettre `monde.json` sans nom ne doit pas écraser le nom existant
        // ni ses règles, choisies à la création
        assert_eq!(touch_solo_world_at(&d1, 101, None, Some(herocraft_common::GameRules::default())), creative);
        // Un autre dossier quelconque ne doit pas apparaître
        std::fs::create_dir_all(root.join("en_ligne_999")).unwrap();

        let worlds = list_solo_worlds_in(&root);
        assert_eq!(worlds.len(), 2);
        let w1 = worlds.iter().find(|w| w.seed == 101).unwrap();
        assert_eq!(w1.name, "Terre d'Aube");
        assert_eq!(w1.level, Some(4));
        assert_eq!(w1.rules, creative);
        let w2 = worlds.iter().find(|w| w.seed == 202).unwrap();
        assert_eq!(w2.name, "Monde #202");
        assert_eq!(w2.rules, herocraft_common::GameRules::default());

        delete_solo_world_at(&d1).unwrap();
        let after = list_solo_worlds_in(&root);
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].seed, 202);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn saved_servers_roundtrip() {
        let root = temp_dir("servers");
        let file = root.join("serveurs.json");
        assert!(load_saved_servers_from(&file).is_empty());

        let servers = vec![
            SavedServer { name: "Citadelle".into(), addr: "127.0.0.1:7777".into() },
            SavedServer { name: "Royaume".into(), addr: "192.168.1.10:7777".into() },
        ];
        save_saved_servers_to(&file, &servers).unwrap();
        assert_eq!(load_saved_servers_from(&file), servers);

        let _ = std::fs::remove_dir_all(&root);
    }
}
