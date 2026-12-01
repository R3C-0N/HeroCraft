//! Résolution des chemins d'assets et de données utilisateur indépendante du répertoire courant.

use std::path::{Path, PathBuf};

/// Variable d'environnement optionnelle désignant le dossier racine des données (`assets/`, `saves/`,
/// `config/`, `cache/`).
pub const DATA_DIR_ENV: &str = "HEROCRAFT_DATA_DIR";

fn workspace_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().and_then(Path::parent).unwrap_or_else(|| Path::new("."))
}

fn candidate_paths(rel: &str) -> Vec<PathBuf> {
    let mut out = Vec::with_capacity(4);
    if let Some(root) = std::env::var_os(DATA_DIR_ENV).filter(|v| !v.is_empty()) {
        out.push(PathBuf::from(root).join(rel));
    }
    out.push(PathBuf::from(rel));
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        out.push(dir.join(rel));
    }
    out.push(workspace_root().join(rel));
    out
}

/// Résout un dossier d'assets relatif (ex. `"assets/blocks"`) en testant dans l'ordre :
/// `$HEROCRAFT_DATA_DIR/<rel>`, `./<rel>`, `<dir_exe>/<rel>`, puis `<workspace>/<rel>`.
pub fn asset_dir(rel: &str) -> Option<PathBuf> {
    candidate_paths(rel).into_iter().find(|p| p.is_dir())
}

/// Résout un fichier ou dossier d'assets relatif (`exists()`).
pub fn asset_path(rel: &str) -> Option<PathBuf> {
    candidate_paths(rel).into_iter().find(|p| p.exists())
}

/// Résout un chemin de données en écriture (`saves/`, `config/`, `cache/`) : sous
/// `$HEROCRAFT_DATA_DIR/<rel>` si la variable est définie, sinon `<rel>`.
pub fn data_path(rel: impl AsRef<Path>) -> PathBuf {
    let rel = rel.as_ref();
    if rel.is_absolute() {
        return rel.to_path_buf();
    }
    match std::env::var_os(DATA_DIR_ENV).filter(|v| !v.is_empty()) {
        Some(root) => PathBuf::from(root).join(rel),
        None => rel.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_workspace_assets_dir() {
        let dir = asset_dir("assets/blocks").expect("assets/blocks doit être trouvé");
        assert!(dir.is_dir());
    }

    #[test]
    fn resolves_workspace_asset_file() {
        let path = asset_path("assets/heros/atlas.json").expect("atlas.json doit être trouvé");
        assert!(path.is_file());
    }

    #[test]
    fn missing_asset_returns_none() {
        assert!(asset_dir("assets/__dossier_inexistant__").is_none());
        assert!(asset_path("assets/__fichier_inexistant__.json").is_none());
    }

    #[test]
    fn data_path_preserves_relative_when_unset() {
        if std::env::var_os(DATA_DIR_ENV).is_none() {
            assert_eq!(data_path("saves/test"), PathBuf::from("saves/test"));
        }
        let abs = std::env::temp_dir().join("abs_test");
        assert_eq!(data_path(&abs), abs);
    }
}
