//! L'enregistreur : les entrées du joueur et la pose de la caméra des dernières secondes, gardées en
//! continu dans un anneau. F10 (ou `/replay save`) en écrit les 10 dernières secondes.
//!
//! Le coût est négligeable : quelques octets par image et par entrée. Rien n'est écrit sur le disque
//! tant que le joueur ne le demande pas.

use std::collections::VecDeque;

use super::{FrameRec, InputEvent, Pose};

/// Durée gardée dans l'anneau, en secondes
const KEEP_SECS: f32 = 12.0;
/// Durée écrite par F10, en secondes
pub(crate) const SAVE_SECS: f32 = 10.0;
/// Au plus tant d'images gardées (un jeu à 500 images par seconde ne garde pas 6 000 images)
const MAX_FRAMES: usize = 3_000;

#[derive(Default)]
pub(crate) struct Recorder {
    frames: VecDeque<FrameRec>,
    seconds: f32,
    /// Entrées reçues depuis la dernière image
    pending: Vec<InputEvent>,
    /// En pause pendant une lecture : on n'enregistre pas ce qu'on rejoue
    pub paused: bool,
}

impl Recorder {
    pub(crate) fn push(&mut self, event: InputEvent) {
        if self.paused {
            return;
        }
        // Les mouvements de souris d'une même image sont cumulés : seule leur somme compte
        if let (InputEvent::Motion { dx, dy }, Some(InputEvent::Motion { dx: sx, dy: sy })) = (&event, self.pending.last_mut()) {
            *sx += dx;
            *sy += dy;
            return;
        }
        self.pending.push(event);
    }

    /// Fin d'une image de `dt` secondes, la caméra dans la pose `pose`
    pub(crate) fn end_frame(&mut self, dt: f32, pose: Pose) {
        if self.paused {
            self.pending.clear();
            return;
        }
        self.frames.push_back(FrameRec { dt, events: std::mem::take(&mut self.pending), pose: Some(pose) });
        self.seconds += dt;
        while self.frames.len() > MAX_FRAMES || (self.frames.len() > 2 && self.seconds - self.frames[0].dt > KEEP_SECS) {
            if let Some(old) = self.frames.pop_front() {
                self.seconds -= old.dt;
            }
        }
    }

    /// Oublie tout (après une lecture, ou un changement de planète)
    pub(crate) fn clear(&mut self) {
        self.frames.clear();
        self.pending.clear();
        self.seconds = 0.0;
    }

    /// Les `secs` dernières secondes : la pose d'avant leur première image (le départ) et leurs
    /// images. `None` s'il n'y a pas encore deux images.
    pub(crate) fn last(&self, secs: f32) -> Option<(Pose, Vec<FrameRec>)> {
        if self.frames.len() < 2 {
            return None;
        }
        let mut total = 0.0;
        let mut first = self.frames.len() - 1;
        while first > 0 && total + self.frames[first].dt <= secs {
            total += self.frames[first].dt;
            first -= 1;
        }
        // `first` est l'image d'avant la séquence : sa pose est le départ
        let start = self.frames[first].pose?;
        Some((start, self.frames.iter().skip(first + 1).cloned().collect()))
    }

    #[cfg(test)]
    pub(crate) fn seconds(&self) -> f32 {
        self.seconds
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::keyboard::KeyCode;

    fn pose(x: f32) -> Pose {
        Pose { pos: [x, 0.0, 0.0], ..Default::default() }
    }

    #[test]
    fn the_ring_keeps_only_the_last_seconds() {
        let mut r = Recorder::default();
        for i in 0..2_000 {
            r.end_frame(0.01, pose(i as f32));
        }
        assert!(r.seconds() <= KEEP_SECS + 0.02 && r.seconds() > KEEP_SECS - 0.05, "{}", r.seconds());
        let (start, frames) = r.last(SAVE_SECS).unwrap();
        assert!((frames.len() as i32 - 1000).abs() <= 1, "{}", frames.len());
        // Le départ est la pose de l'image d'avant la première gardée
        let first = frames[0].pose.unwrap().pos[0];
        assert_eq!(start.pos[0], first - 1.0);
        assert_eq!(frames.last().unwrap().pose.unwrap().pos[0], 1999.0);
    }

    #[test]
    fn inputs_land_in_the_frame_that_follows_them() {
        let mut r = Recorder::default();
        r.end_frame(0.016, pose(0.0));
        r.push(InputEvent::Key { code: KeyCode::KeyW, pressed: true, repeat: false });
        r.push(InputEvent::Motion { dx: 1.0, dy: 2.0 });
        r.push(InputEvent::Motion { dx: 3.0, dy: -1.0 });
        r.end_frame(0.016, pose(1.0));
        let (_, frames) = r.last(1.0).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(
            frames[0].events,
            vec![InputEvent::Key { code: KeyCode::KeyW, pressed: true, repeat: false }, InputEvent::Motion { dx: 4.0, dy: 1.0 }]
        );
        r.paused = true;
        r.push(InputEvent::Wheel { y: 1.0, pixels: false });
        r.end_frame(0.016, pose(2.0));
        assert_eq!(r.last(1.0).unwrap().1.len(), 1, "rien n'est gardé pendant une lecture");
    }
}
