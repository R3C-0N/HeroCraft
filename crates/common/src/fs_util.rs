//! Utilitaires d'écriture atomique sur disque pour les sauvegardes et réglages.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TMP_ID: AtomicU64 = AtomicU64::new(0);

/// Écrit `bytes` dans `path` de manière atomique (fichier temporaire dans le même dossier puis
/// `rename`), afin qu'une coupure ou un plantage en cours d'écriture ne tronque jamais le fichier
/// existant.
pub fn atomic_write(path: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    let path = path.as_ref();
    if let Some(dir) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }
    let tmp = temp_path_for(path);
    if let Err(err) = fs::write(&tmp, bytes.as_ref()).and_then(|()| fs::rename(&tmp, path)) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

fn temp_path_for(path: &Path) -> PathBuf {
    let seq = NEXT_TMP_ID.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp_name = format!("{name}.tmp.{pid}.{seq}");
    match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.join(tmp_name),
        _ => PathBuf::from(tmp_name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_creates_parents_and_replaces_existing_file() {
        let root = std::env::temp_dir().join(format!("herocraft_atomic_write_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let target = root.join("nested").join("save.json");

        atomic_write(&target, b"first").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"first");

        atomic_write(&target, b"second_longer").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"second_longer");

        let leftover_temps = fs::read_dir(target.parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .count();
        assert_eq!(leftover_temps, 0);

        let _ = fs::remove_dir_all(&root);
    }
}
