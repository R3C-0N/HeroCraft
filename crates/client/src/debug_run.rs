//! Essais en jeu : `/debug` (triches requises).
//!
//! `/debug feu [rayon]` mesure l'image quelques secondes sans feu, met le feu à toutes les
//! surfaces à moins de `rayon` blocs du joueur (60 par défaut), laisse les flammes grandir, puis
//! mesure de nouveau. `/debug mesure [secondes]` mesure seulement. `/debug feu off` éteint tout.
//! `/debug mur` dresse un mur de planches à quelques pas devant le joueur et y met le feu.
//! `/debug trois` pose devant lui, en pierre, trois feux au briquet : au sol, contre un mur de
//! deux blocs de haut (un feu par bloc) et sous un plafond.
//! Chaque mesure donne, dans le chat et dans la console : images par seconde, durée moyenne et
//! 95e centile d'une image, temps CPU des feux (simulation et préparation des flammes), étapes
//! de l'image les plus longues, ce que le GPU reçoit des flammes, et le temps GPU par passe si le
//! jeu a été lancé avec `--mesures-gpu` (ou `--benchmark`). La V-Sync plafonne les images par
//! seconde : la couper dans les réglages pour voir la vraie marge.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::benchmark::FrameRecord;

/// Rayon par défaut de `/debug feu`, en blocs
const DEFAULT_RADIUS: i32 = 60;
/// Mesure sans feu, attente que les flammes aient grandi, puis mesure avec, en secondes
const BEFORE_SECS: f32 = 5.0;
const SETTLE_SECS: f32 = 3.0;
const AFTER_SECS: f32 = 10.0;

/// Une étape d'un essai
enum Step {
    Measure { label: String, secs: f32 },
    Wait { secs: f32 },
    Ignite { radius: i32 },
}

/// Ce que la boucle du jeu doit faire pour l'essai
pub(crate) enum DebugAction {
    /// Mettre le feu aux surfaces autour du joueur
    Ignite { radius: i32 },
    /// Éteindre tous les feux
    Extinguish,
    /// Dresser un mur de planches devant le joueur et y mettre le feu
    BurningWall,
    /// Poser trois feux sur de la pierre : au sol, contre un mur, sous un plafond
    ThreeFires,
}

/// Ce que montre une image aux yeux de l'essai
pub(crate) struct FrameFacts {
    pub fires: usize,
    pub drawn: [usize; 3],
    pub triangles: usize,
}

/// Mesures en cours
#[derive(Default)]
struct Stats {
    frames: Vec<f32>,
    sections: BTreeMap<&'static str, f64>,
    gpu: BTreeMap<&'static str, (f64, u32)>,
    fire_sim: f64,
    fire_visual: f64,
    fires: usize,
    drawn: [usize; 3],
    triangles: usize,
}

#[derive(Default)]
pub(crate) struct DebugRun {
    steps: Vec<Step>,
    elapsed: f32,
    stats: Stats,
    /// Temps passé dans les feux à cette image (simulation, flammes)
    pub fire_sim: Duration,
    pub fire_visual: Duration,
    /// Lignes à écrire dans le chat
    replies: Vec<String>,
    actions: Vec<DebugAction>,
}

impl DebugRun {
    /// Une commande `/debug …` : rend vrai si elle a été prise
    pub(crate) fn command(&mut self, line: &str, solo: bool) -> bool {
        let mut words = line.split_whitespace();
        if words.next() != Some("/debug") {
            return false;
        }
        let args: Vec<&str> = words.collect();
        match args.as_slice() {
            ["feu" | "fire", "off" | "stop"] => {
                self.steps.clear();
                self.actions.push(DebugAction::Extinguish);
                self.replies.push("Debug : feux éteints.".into());
            }
            ["feu" | "fire", rest @ ..] => {
                if !solo {
                    self.replies.push("Debug : /debug feu ne marche qu'en solo pour l'instant.".into());
                    return true;
                }
                let radius = rest.first().and_then(|r| r.parse().ok()).unwrap_or(DEFAULT_RADIUS).clamp(1, 200);
                self.start(vec![
                    Step::Measure { label: "sans feu".into(), secs: BEFORE_SECS },
                    Step::Ignite { radius },
                    Step::Wait { secs: SETTLE_SECS },
                    Step::Measure { label: format!("feu sur {radius} blocs"), secs: AFTER_SECS },
                ]);
                self.replies.push(format!(
                    "Debug : mesure {BEFORE_SECS:.0} s sans feu, puis feu sur {radius} blocs, puis {AFTER_SECS:.0} s de mesure. Ne bouge pas."
                ));
            }
            ["mur" | "wall"] => {
                if !solo {
                    self.replies.push("Debug : /debug mur ne marche qu'en solo pour l'instant.".into());
                    return true;
                }
                self.actions.push(DebugAction::BurningWall);
                self.replies.push("Debug : mur de planches en feu devant toi.".into());
            }
            ["trois" | "three"] => {
                if !solo {
                    self.replies.push("Debug : /debug trois ne marche qu'en solo pour l'instant.".into());
                    return true;
                }
                self.actions.push(DebugAction::ThreeFires);
                self.replies.push("Debug : feux au sol (à gauche), contre un mur (au milieu) et sous un plafond (à droite).".into());
            }
            ["mesure" | "measure", rest @ ..] => {
                let secs = rest.first().and_then(|r| r.parse().ok()).unwrap_or(AFTER_SECS).clamp(1.0, 120.0);
                self.start(vec![Step::Measure { label: "mesure".into(), secs }]);
                self.replies.push(format!("Debug : mesure pendant {secs:.0} s."));
            }
            _ => {
                self.replies
                    .push("Debug : /debug feu [rayon] · /debug feu off · /debug mur · /debug trois · /debug mesure [secondes]".into());
            }
        }
        true
    }

    fn start(&mut self, steps: Vec<Step>) {
        self.steps = steps;
        self.steps.reverse();
        self.elapsed = 0.0;
        self.stats = Stats::default();
        crate::benchmark::take_gpu_samples();
    }

    /// Lignes du chat et ordres en attente
    pub(crate) fn take_replies(&mut self) -> Vec<String> {
        std::mem::take(&mut self.replies)
    }

    pub(crate) fn take_actions(&mut self) -> Vec<DebugAction> {
        std::mem::take(&mut self.actions)
    }

    /// Fin d'une image
    pub(crate) fn after_frame(&mut self, dt: f32, record: &FrameRecord, facts: FrameFacts) {
        let (sim, visual) = (std::mem::take(&mut self.fire_sim), std::mem::take(&mut self.fire_visual));
        let Some(step) = self.steps.last() else { return };
        let gpu = crate::benchmark::take_gpu_samples();
        match step {
            Step::Ignite { radius } => {
                self.actions.push(DebugAction::Ignite { radius: *radius });
                self.next();
            }
            Step::Wait { secs } => {
                self.elapsed += dt;
                if self.elapsed >= *secs {
                    self.next();
                }
            }
            Step::Measure { label, secs } => {
                let s = &mut self.stats;
                s.frames.push(dt);
                for (name, d) in &record.sections {
                    *s.sections.entry(name).or_default() += d.as_secs_f64();
                }
                for (name, ns) in gpu {
                    let e = s.gpu.entry(name).or_default();
                    e.0 += ns as f64;
                    e.1 += 1;
                }
                s.fire_sim += sim.as_secs_f64();
                s.fire_visual += visual.as_secs_f64();
                s.fires = s.fires.max(facts.fires);
                if facts.triangles >= s.triangles {
                    s.drawn = facts.drawn;
                    s.triangles = facts.triangles;
                }
                self.elapsed += dt;
                if self.elapsed >= *secs {
                    let report = report(label, &self.stats);
                    for line in &report {
                        log::info!("{line}");
                    }
                    self.replies.extend(report);
                    self.stats = Stats::default();
                    self.next();
                }
            }
        }
    }

    fn next(&mut self) {
        self.steps.pop();
        self.elapsed = 0.0;
    }

    /// Une étape prend la main : les feux de l'essai
    pub(crate) fn ignited(&mut self, lit: usize, took: Duration) {
        self.replies.push(format!("Debug : {lit} feux allumés en {:.0} ms.", took.as_secs_f64() * 1000.0));
    }
}

/// Le rapport d'une mesure, en quelques lignes
fn report(label: &str, s: &Stats) -> Vec<String> {
    let n = s.frames.len().max(1) as f64;
    let total: f64 = s.frames.iter().map(|&f| f as f64).sum();
    let mean_ms = total / n * 1000.0;
    let mut sorted = s.frames.clone();
    sorted.sort_by(f32::total_cmp);
    let p95 = sorted.get(((sorted.len() as f32 * 0.95) as usize).min(sorted.len().saturating_sub(1))).copied().unwrap_or(0.0) * 1000.0;
    let mut lines = vec![
        format!(
            "Debug [{label}] : {:.0} images/s, {mean_ms:.1} ms par image (95 % sous {p95:.1} ms), {} feux.",
            if total > 0.0 { n / total } else { 0.0 },
            s.fires
        ),
        format!(
            "  CPU des feux : simulation {:.2} ms, flammes {:.2} ms par image. GPU reçoit {} feux fins, {} moyens, {} lointains, {:.2} M triangles.",
            s.fire_sim / n * 1000.0,
            s.fire_visual / n * 1000.0,
            s.drawn[0],
            s.drawn[1],
            s.drawn[2],
            s.triangles as f64 / 1e6
        ),
    ];
    let mut sections: Vec<(&str, f64)> = s.sections.iter().map(|(k, v)| (*k, v / n * 1000.0)).collect();
    sections.sort_by(|a, b| b.1.total_cmp(&a.1));
    let top: Vec<String> = sections.iter().take(5).map(|(k, v)| format!("{k} {v:.1}")).collect();
    lines.push(format!("  Étapes (ms) : {}", top.join(", ")));
    if s.gpu.is_empty() {
        lines.push("  GPU : pas de temps par passe (lancer avec --mesures-gpu).".into());
    } else {
        let gpu: Vec<String> =
            s.gpu.iter().map(|(k, (ns, c))| format!("{} {:.2}", k.trim_start_matches("gpu::"), ns / (*c).max(1) as f64 / 1e6)).collect();
        lines.push(format!("  GPU (ms) : {}", gpu.join(", ")));
    }
    lines
}
