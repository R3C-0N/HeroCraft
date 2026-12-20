//! La rafale : une capture toutes les `every` images, `images` en tout, dans
//! `captures/<nom>/0001.png…`, puis une planche (`planche.png`) et une animation (`anim.gif`).
//!
//! Le GIF garde le temps réel entre deux captures : une saccade y dure ce qu'elle a duré. La copie
//! de chaque image ralentit un peu le jeu pendant la rafale ; rejouée depuis une séquence
//! (`/replay play … rafale`), la durée des images est imposée et la rafale ne change rien.

use std::path::PathBuf;

use crate::capture::{CaptureRequest, GifRequest, SheetRequest};

/// Rafale par défaut (F8) : 60 images, une toutes les 2 images
pub(crate) const DEFAULT_IMAGES: u32 = 60;
pub(crate) const DEFAULT_EVERY: u32 = 2;
/// Au plus tant d'images dans une rafale
pub(crate) const MAX_IMAGES: u32 = 600;
/// Largeur d'une case de la planche et du GIF, en pixels
const SHEET_CELL: u32 = 320;
const GIF_WIDTH: u32 = 480;
/// Colonnes de la planche
const SHEET_COLUMNS: usize = 10;

pub(crate) struct Burst {
    pub dir: PathBuf,
    images: u32,
    every: u32,
    ui: bool,
    frame: u32,
    clock: f32,
    taken: Vec<(PathBuf, f32)>,
}

impl Burst {
    /// Une rafale dans le dossier `dir`
    pub(crate) fn new(dir: PathBuf, images: u32, every: u32, ui: bool) -> Self {
        Self { dir, images: images.clamp(1, MAX_IMAGES), every: every.max(1), ui, frame: 0, clock: 0.0, taken: Vec::new() }
    }

    /// Une rafale dans `captures/<nom>` (un nom daté s'il n'y en a pas)
    pub(crate) fn named(name: Option<&str>, images: u32, every: u32, ui: bool) -> Self {
        let name = name.map_or_else(|| super::dated("rafale"), super::clean_name);
        let base = herocraft_common::paths::data_path(crate::capture::CAPTURES_DIR);
        let mut dir = base.join(&name);
        let mut n = 2;
        while dir.exists() {
            dir = base.join(format!("{name}-{n}"));
            n += 1;
        }
        Self::new(dir, images, every, ui)
    }

    /// Une image de `dt` secondes commence : la capture à prendre pendant son rendu, s'il y en a une
    pub(crate) fn on_frame(&mut self, dt: f32) -> Option<CaptureRequest> {
        if self.done() {
            return None;
        }
        self.clock += dt;
        let take = self.frame.is_multiple_of(self.every);
        self.frame += 1;
        if !take {
            return None;
        }
        let path = self.dir.join(format!("{:04}.png", self.taken.len() + 1));
        self.taken.push((path.clone(), self.clock));
        Some(CaptureRequest { path, with_ui: self.ui })
    }

    pub(crate) fn done(&self) -> bool {
        self.taken.len() as u32 >= self.images
    }

    /// Les images sont demandées : la planche et le GIF passent après elles dans le fil des captures
    pub(crate) fn finish(self) -> PathBuf {
        let frames: Vec<PathBuf> = self.taken.iter().map(|(p, _)| p.clone()).collect();
        // Délai de chaque image du GIF : le temps jusqu'à la capture suivante, en centièmes
        let times: Vec<f32> = self.taken.iter().map(|&(_, t)| t).collect();
        let mut delays: Vec<u16> = times.windows(2).map(|w| ((w[1] - w[0]) * 100.0).round().clamp(2.0, 500.0) as u16).collect();
        delays.push(delays.last().copied().unwrap_or(4));
        if !frames.is_empty() {
            crate::capture::sheet(SheetRequest {
                frames: frames.clone(),
                out: self.dir.join("planche.png"),
                columns: SHEET_COLUMNS.min(frames.len()),
                crop: 1.0,
                cell_width: SHEET_CELL,
            });
            crate::capture::gif(GifRequest { frames, delays, out: self.dir.join("anim.gif"), width: GIF_WIDTH });
        }
        self.dir
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_takes_one_frame_in_every_n() {
        let mut b = Burst::new(PathBuf::from("x"), 3, 2, false);
        let taken: Vec<bool> = (0..8).map(|_| b.on_frame(0.016).is_some()).collect();
        assert_eq!(taken, [true, false, true, false, true, false, false, false]);
        assert!(b.done());
        assert_eq!(b.taken[2].0, PathBuf::from("x").join("0003.png"));
    }
}
