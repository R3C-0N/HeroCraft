//! Sonde du son : compte, pendant que le son joue, les échantillons qui feraient taire ou
//! grésiller la carte son (NaN ou infinis, valeurs hors de [-1, 1]) et les volumes invalides.
//!
//! Les détecteurs du client (`diagnostic::sentinel`) relèvent ces compteurs à chaque image : une
//! coupure du son comme celle du murmure de l'éclat (PR 143) y apparaît sans avoir à l'entendre.
//! Un échantillon invalide est remplacé par du silence avant d'arriver au mixage.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};

static INVALID: AtomicU64 = AtomicU64::new(0);
static CLIPPED: AtomicU64 = AtomicU64::new(0);
static BAD_VOLUMES: AtomicU64 = AtomicU64::new(0);

/// Ce que la sonde a vu depuis le relevé précédent
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProbeCounts {
    /// Échantillons NaN ou infinis (remplacés par du silence)
    pub invalid: u64,
    /// Échantillons hors de [-1, 1] après le gain d'un son (grésillement)
    pub clipped: u64,
    /// Volumes NaN ou infinis demandés à une boucle (vent, pluie, murmure), remplacés par 0
    pub bad_volumes: u64,
}

impl ProbeCounts {
    pub fn is_clean(&self) -> bool {
        *self == Self::default()
    }
}

/// Relève les compteurs et les remet à zéro
pub fn take_counts() -> ProbeCounts {
    ProbeCounts {
        invalid: INVALID.swap(0, Ordering::Relaxed),
        clipped: CLIPPED.swap(0, Ordering::Relaxed),
        bad_volumes: BAD_VOLUMES.swap(0, Ordering::Relaxed),
    }
}

/// Un volume sûr : un volume invalide est compté et remplacé par le silence
pub(crate) fn volume(v: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        BAD_VOLUMES.fetch_add(1, Ordering::Relaxed);
        0.0
    }
}

/// Un son sous la sonde : chaque échantillon est vérifié au moment où il est joué
pub(crate) struct Probed<S> {
    input: S,
}

impl<S: Source> Probed<S> {
    pub(crate) fn new(input: S) -> Self {
        Self { input }
    }
}

impl<S: Source> Iterator for Probed<S> {
    type Item = Sample;

    #[inline]
    fn next(&mut self) -> Option<Sample> {
        let s = self.input.next()?;
        if !s.is_finite() {
            INVALID.fetch_add(1, Ordering::Relaxed);
            return Some(0.0);
        }
        if s.abs() > 1.0 {
            CLIPPED.fetch_add(1, Ordering::Relaxed);
        }
        Some(s)
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.input.size_hint()
    }
}

impl<S: Source> Source for Probed<S> {
    #[inline]
    fn current_span_len(&self) -> Option<usize> {
        self.input.current_span_len()
    }

    #[inline]
    fn channels(&self) -> ChannelCount {
        self.input.channels()
    }

    #[inline]
    fn sample_rate(&self) -> SampleRate {
        self.input.sample_rate()
    }

    #[inline]
    fn total_duration(&self) -> Option<Duration> {
        self.input.total_duration()
    }

    #[inline]
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.input.try_seek(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::buffer::SamplesBuffer;
    use std::num::NonZero;

    #[test]
    fn the_probe_silences_and_counts_broken_samples() {
        let _ = take_counts();
        let buffer = SamplesBuffer::new(NonZero::<u16>::MIN, NonZero::new(44_100).unwrap(), vec![0.5, f32::NAN, 1.5, f32::INFINITY, -0.2]);
        let played: Vec<f32> = Probed::new(buffer).collect();
        assert_eq!(played, vec![0.5, 0.0, 1.5, 0.0, -0.2]);
        assert_eq!(volume(f32::NAN), 0.0);
        let counts = take_counts();
        // Les tests tournent en parallèle : d'autres sons peuvent passer sous la sonde
        assert!(counts.invalid >= 2 && counts.clipped >= 1 && counts.bad_volumes >= 1, "{counts:?}");
    }
}
