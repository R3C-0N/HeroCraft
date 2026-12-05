//! Compétences : la roue des quinze classes et ce que fait chaque compétence quand on la lance.
//!
//! Chaque compétence est un fichier `assets/skills/<classe>/<id>.json` ; les classes sont dans
//! `assets/skills/classes.json`. Le fichier dit sa place sur la roue (`wheel`), ses règles
//! (`cast`, lues par le serveur) et ce que le client en montre (`visuals`, `sounds`). Une
//! compétence sans `cast` s'apprend mais ne se lance pas encore.
//!
//! Chaque niveau du héros donne un point de compétence ; un point apprend une compétence, de
//! n'importe quelle classe, ou la renforce d'un rang, pourvu que celles qu'elle demande soient
//! déjà apprises. Un nœud de la roue peut donner plusieurs compétences (`grants`) : elles ont
//! alors le rang du nœud.
//!
//! Les dossiers sont lus au premier appel de `skills()`, depuis le dossier de lancement, sinon
//! celui des sources ; un fichier invalide est signalé et ignoré. Serveur et client lisent les
//! mêmes fichiers ; `SkillCatalog::fingerprint` permet de vérifier qu'ils sont d'accord.

/// Dossier des compétences, depuis la racine du projet
pub(crate) const SKILLS_DIR: &str = "assets/skills";
/// Dossier des gestes du héros (le serveur n'en lit que la durée et l'impact)
pub const GESTURES_DIR: &str = "assets/hero/animations";
/// Rang maximal d'une compétence, sauf mention contraire
pub(crate) const DEFAULT_MAX_RANK: u8 = 3;
/// Dégâts d'une compétence de puissance 1, en attendant les dégâts propres aux armes
pub const SKILL_BASE_DAMAGE: f32 = 5.0;

mod area;
mod catalog;
#[cfg(test)]
mod tests;
mod types;
mod wheel;

pub use crate::paths::asset_dir;
pub use area::PlacedArea;
pub use catalog::{CastError, SkillCatalog, reload_skills, skills};
pub use types::*;
pub use wheel::{LearnError, SkillNode, SkillWheel, rank};
