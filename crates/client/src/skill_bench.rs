//! Banc d'essai des compétences : `herocraft_client --banc-competences [compétence]`.
//!
//! Le héros se tient devant trois mannequins d'entraînement, sous un ciel de midi figé, et rejoue
//! en boucle la compétence choisie, au rang maximal, sans coût ni recharge, avec l'arme qu'elle
//! demande. Une caméra fixe le regarde de trois quarts. Les fichiers des compétences, des effets
//! et des gestes sont relus dès qu'ils changent : on règle un effet dans son éditeur et on voit le
//! résultat au tour suivant.
//!
//! Avec `--tour` (`herocraft_client --banc-competences --tour`), le banc passe tout seul d'une
//! compétence à la suivante après chaque lancer, jusqu'à la dernière ; `/bench tour` le lance en
//! cours de partie, `/bench tour off` l'arrête.
//!
//! Touches : F5 rejoue, F6 et F7 passent à la compétence précédente ou suivante, F8 met la boucle
//! en pause, F11 prend une planche (une suite d'images du geste mises côte à côte), F12 une
//! capture (Maj+F12 : avec l'interface). Les mêmes ordres passent par le chat, donc aussi par le
//! fichier `HEROCRAFT_COMMANDES` :
//!
//! - `/bench <compétence>|next|prev|replay|pause|play|tour [off]|class <classe>` ;
//! - `/bench cam <distance> <angle> <hauteur>` (blocs, degrés depuis l'avant du héros, blocs) ;
//! - `/capture [nom] [ui]` ;
//! - `/sheet [images] [intervalle_ms] [colonnes] [recadrage] [nom]` : planche de la compétence en
//!   cours, rejouée pour l'occasion.
//!
//! Captures et planches s'écrivent dans `captures/` (voir `capture`).

use std::path::PathBuf;
use std::time::{Instant, SystemTime};

use glam::Vec3;
use herocraft_common::PlayerClass;
use herocraft_common::skills::{SkillDef, skills};

use crate::capture::{CaptureRequest, SheetRequest};

/// Mannequins devant le héros
const DUMMIES: usize = 3;
/// Espèce des mannequins
const DUMMY_SPECIES: &str = "mannequin";
/// Distance des mannequins devant le héros, et écart entre eux, en blocs
const DUMMY_AHEAD: f32 = 5.0;
const DUMMY_SPACING: f32 = 2.2;
/// Relecture des fichiers surveillés, en secondes
const WATCH_EVERY: f32 = 0.5;
/// Durée de vie d'une note du panneau, en secondes
const NOTE_SECONDS: f32 = 8.0;

/// Le banc d'essai est demandé sur la ligne de commande ; la compétence de départ, si elle est
/// donnée après le drapeau
pub(crate) fn requested() -> Option<Option<String>> {
    let args: Vec<String> = std::env::args().collect();
    let at = args.iter().position(|a| a == "--banc-competences" || a == "--skill-bench")?;
    Some(args.get(at + 1).filter(|a| !a.starts_with("--")).cloned())
}

/// Le tour complet est demandé sur la ligne de commande (`--tour`)
pub(crate) fn tour_requested() -> bool {
    std::env::args().any(|a| a == "--tour")
}

/// Voie du personnage qui porte les compétences de la classe `class` (identifiant des fichiers)
pub(crate) fn player_class(class: &str) -> PlayerClass {
    match class {
        "warPriest" => PlayerClass::WarPriest,
        "chaplain" => PlayerClass::Chaplain,
        "necromancer" => PlayerClass::Necromancer,
        "druid" => PlayerClass::Druid,
        "elementalist" => PlayerClass::Sorcerer,
        "thief" => PlayerClass::Rogue,
        "ranger" => PlayerClass::Ranger,
        "archer" => PlayerClass::Archer,
        "engineer" => PlayerClass::Engineer,
        "monsterHunter" => PlayerClass::MonsterHunter,
        "windBlade" => PlayerClass::WindBlade,
        "soldier" => PlayerClass::Soldier,
        "champion" => PlayerClass::Champion,
        "berserker" => PlayerClass::Berserker,
        "paladin" => PlayerClass::Paladin,
        _ => PlayerClass::Adventurer,
    }
}

/// Les compétences jouables, classe par classe, dans l'ordre de la roue
pub(crate) fn bench_skills() -> Vec<String> {
    let mut list: Vec<&SkillDef> = skills().iter().filter(|s| s.is_castable()).collect();
    list.sort_by(|a, b| {
        let place = |s: &SkillDef| s.wheel.as_ref().map_or((9, 0.0), |w| (w.tier, w.slot));
        let (pa, pb) = (place(a), place(b));
        a.class.cmp(&b.class).then(pa.0.cmp(&pb.0)).then(pa.1.total_cmp(&pb.1)).then(a.id.cmp(&b.id))
    });
    list.into_iter().map(|s| s.id.clone()).collect()
}

/// Où regarde la caméra du banc : à `distance` blocs, à `angle` degrés de l'avant du héros
/// (90 : de profil, à sa droite), `height` blocs au-dessus de ses pieds
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct BenchCamera {
    pub distance: f32,
    pub angle: f32,
    pub height: f32,
}

impl Default for BenchCamera {
    fn default() -> Self {
        Self { distance: 9.0, angle: 115.0, height: 3.0 }
    }
}

/// Une planche en cours : les images prises depuis le lancement
#[derive(Debug, Clone)]
struct Sheet {
    skill: String,
    name: String,
    frames: usize,
    interval: f32,
    columns: usize,
    crop: f32,
    taken: Vec<PathBuf>,
    /// Secondes depuis le lancement (`None` : pas encore lancé)
    elapsed: Option<f32>,
}

/// Étape du tour en cours
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Stage {
    /// Le tour précédent se finit ; le suivant part dans `wait` secondes
    Idle,
    /// L'arme vient d'être mise en main : on attend que le jeu la voie
    Equip { frames: u8 },
    /// Compétence qui se charge : on la tient le temps qu'il faut
    Charging { left: f32 },
    /// La forme du Druide se prend avant son attaque
    Form { left: f32 },
    /// Lancer maintenant
    Cast,
}

/// Ce que le jeu doit faire pour le banc à cette image (rempli par `SkillBench::step`)
#[derive(Debug, Default)]
pub(crate) struct BenchOrders {
    /// Repartir de zéro : effets du héros oubliés, mannequins remis en place, arme en main
    pub reset: bool,
    /// Commencer à charger la compétence
    pub begin_charge: Option<String>,
    /// Lancer cette compétence
    pub cast: Option<String>,
    /// Lignes de chat à passer (réglages du ciel)
    pub chat: Vec<String>,
    /// Relire les fichiers des compétences, des effets et des gestes
    pub reload: bool,
    pub captures: Vec<CaptureRequest>,
}

/// Le banc d'essai
pub(crate) struct SkillBench {
    skills: Vec<String>,
    index: usize,
    paused: bool,
    /// Tour complet : chaque compétence une fois, puis la suivante
    tour: bool,
    /// La compétence en cours a été lancée au moins une fois (le tour peut passer à la suivante)
    cast_done: bool,
    stage: Stage,
    /// Secondes avant le prochain tour
    wait: f32,
    pub camera: BenchCamera,
    pub dummies: Vec<herocraft_common::CreatureId>,
    /// Le héros a été posé sur un terrain dégagé (une fois, au premier tour)
    pub placed: bool,
    /// Où le héros se tient entre deux lancers (un bond l'a peut-être emmené ailleurs)
    pub home: Option<Vec3>,
    /// Empreinte des fichiers surveillés, et quand la relire
    fingerprint: u64,
    watch_in: f32,
    notes: Vec<(String, Instant)>,
    sheet: Option<Sheet>,
    /// Ciel réglé
    setup: bool,
    /// Ordres de chat en attente (`/bench`, `/capture`, `/sheet`)
    commands: Vec<String>,
    /// Le tour en cours a été lancé (pour la planche)
    cast_at: Option<Instant>,
    /// Planche à assembler dans quelques images, une fois sa dernière capture confiée au fil
    sheet_due: Option<(SheetRequest, u8)>,
}

impl SkillBench {
    pub(crate) fn new(start: Option<&str>) -> Self {
        let skills = bench_skills();
        let index = start.and_then(|id| skills.iter().position(|s| s.eq_ignore_ascii_case(id))).unwrap_or(0);
        let mut bench = Self {
            skills,
            index,
            paused: false,
            tour: false,
            cast_done: false,
            stage: Stage::Idle,
            wait: 2.0,
            camera: BenchCamera::default(),
            dummies: Vec::new(),
            placed: false,
            home: None,
            fingerprint: watched_fingerprint(),
            watch_in: WATCH_EVERY,
            notes: Vec::new(),
            sheet: None,
            setup: false,
            commands: Vec::new(),
            cast_at: None,
            sheet_due: None,
        };
        if let Some(id) = start.filter(|id| !bench.skills.iter().any(|s| s.eq_ignore_ascii_case(id))) {
            bench.note(format!("!Compétence inconnue : {id}"));
        }
        bench
    }

    /// Lance (ou arrête) le tour complet, depuis la compétence en cours
    pub(crate) fn set_tour(&mut self, on: bool) {
        self.tour = on;
        if on {
            self.note(format!("Tour complet : {} compétences, depuis la n° {}", self.skills.len(), self.index + 1));
        } else {
            self.note("Tour complet arrêté".into());
        }
    }

    /// La compétence en cours
    pub(crate) fn skill(&self) -> Option<&str> {
        self.skills.get(self.index).map(String::as_str)
    }

    fn note(&mut self, text: String) {
        log::info!("Banc d'essai : {}", text.trim_start_matches('!'));
        self.notes.push((text, Instant::now()));
        if self.notes.len() > 6 {
            self.notes.remove(0);
        }
    }

    /// Un ordre du chat pour le banc (`/bench`, `/capture`, `/sheet`) : vrai s'il est pris
    pub(crate) fn take_command(&mut self, line: &str) -> bool {
        let word = line.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
        if matches!(word.as_str(), "/bench" | "/capture" | "/sheet") {
            self.commands.push(line.to_string());
            true
        } else {
            false
        }
    }

    /// Touches du banc ; vrai si la touche est prise
    pub(crate) fn key(&mut self, key: winit::keyboard::KeyCode, shift: bool) -> bool {
        use winit::keyboard::KeyCode;
        let command = match key {
            KeyCode::F5 => "/bench replay".to_string(),
            KeyCode::F6 => "/bench prev".to_string(),
            KeyCode::F7 => "/bench next".to_string(),
            KeyCode::F8 => if self.paused { "/bench play" } else { "/bench pause" }.to_string(),
            KeyCode::F11 => "/sheet".to_string(),
            KeyCode::F12 if shift => "/capture ui".to_string(),
            KeyCode::F12 => "/capture".to_string(),
            _ => return false,
        };
        self.commands.push(command);
        true
    }

    /// Passe à la compétence `index`, rejouée tout de suite
    fn select(&mut self, index: usize) {
        if self.skills.is_empty() {
            return;
        }
        self.index = index % self.skills.len();
        self.cast_done = false;
        self.replay_now();
    }

    fn replay_now(&mut self) {
        self.stage = Stage::Idle;
        self.wait = 0.0;
    }

    /// Exécute les ordres en attente
    fn run_commands(&mut self, orders: &mut BenchOrders) {
        for line in std::mem::take(&mut self.commands) {
            let mut words = line.split_whitespace();
            let head = words.next().unwrap_or("").to_ascii_lowercase();
            let args: Vec<&str> = words.collect();
            match head.as_str() {
                "/capture" => {
                    let with_ui = args.iter().any(|a| a.eq_ignore_ascii_case("ui"));
                    let name = args.iter().find(|a| !a.eq_ignore_ascii_case("ui")).map_or_else(
                        || format!("{}-{}", self.skill().unwrap_or("banc"), crate::capture::timestamp_name()),
                        |n| n.to_string(),
                    );
                    let path = crate::capture::path_for(&name);
                    self.note(format!("Capture : {}", path.display()));
                    orders.captures.push(CaptureRequest { path, with_ui });
                }
                "/sheet" => {
                    let Some(skill) = self.skill().map(str::to_string) else { continue };
                    let num = |i: usize, default: f32| args.get(i).and_then(|a| a.replace(',', ".").parse::<f32>().ok()).unwrap_or(default);
                    let frames = num(0, 8.0).clamp(1.0, 48.0) as usize;
                    let interval = num(1, 150.0).clamp(10.0, 5000.0) / 1000.0;
                    let columns = num(2, 4.0).clamp(1.0, 12.0) as usize;
                    let crop = num(3, 0.75).clamp(0.1, 1.0);
                    let name = args.get(4).map_or_else(|| format!("{skill}-planche"), |n| n.to_string());
                    self.note(format!("Planche de {skill} : {frames} images toutes les {:.0} ms", interval * 1000.0));
                    self.sheet = Some(Sheet { skill, name, frames, interval, columns, crop, taken: Vec::new(), elapsed: None });
                    self.replay_now();
                }
                "/bench" => self.bench_command(&args),
                _ => {}
            }
        }
    }

    fn bench_command(&mut self, args: &[&str]) {
        let first = args.first().map(|a| a.to_ascii_lowercase()).unwrap_or_default();
        match first.as_str() {
            "" | "replay" => self.replay_now(),
            "next" => self.select(self.index + 1),
            "prev" => self.select(self.index + self.skills.len().max(1) - 1),
            "pause" => {
                self.paused = true;
                self.note("Boucle en pause (F8 ou /bench play pour reprendre)".into());
            }
            "play" => {
                self.paused = false;
                self.replay_now();
            }
            "tour" => self.set_tour(!args.get(1).is_some_and(|a| a.eq_ignore_ascii_case("off"))),
            "cam" | "camera" => {
                let num = |i: usize| args.get(i).and_then(|a| a.replace(',', ".").parse::<f32>().ok());
                match (num(1), num(2), num(3)) {
                    (Some(distance), Some(angle), height) => {
                        self.camera =
                            BenchCamera { distance: distance.clamp(1.0, 60.0), angle, height: height.unwrap_or(self.camera.height) };
                        self.note(format!("Caméra : {distance} blocs, {angle}°"));
                    }
                    _ => self.note("!Usage : /bench cam <distance> <angle> [hauteur]".into()),
                }
            }
            "class" | "classe" => {
                let class = args.get(1).copied().unwrap_or("");
                match self.skills.iter().position(|s| skills().get(s).is_some_and(|d| d.class.eq_ignore_ascii_case(class))) {
                    Some(i) => self.select(i),
                    None => self.note(format!("!Classe inconnue : {class}")),
                }
            }
            _ => {
                let id = args[0];
                match self.skills.iter().position(|s| s.eq_ignore_ascii_case(id)) {
                    Some(i) => self.select(i),
                    None => self.note(format!("!Compétence inconnue : {id}")),
                }
            }
        }
    }

    /// Une image du banc : ordres, fichiers surveillés, étape du tour. `form_needed` dit, pour
    /// une attaque de forme du Druide, la forme à prendre d'abord si le héros ne l'a pas.
    pub(crate) fn step(&mut self, dt: f32, form_needed: impl Fn(&str) -> Option<String>) -> BenchOrders {
        let mut orders = BenchOrders::default();
        if !self.setup {
            self.setup = true;
            // La caméra du jeu descend près du héros (le relief se détaille autour d'elle) ; celle du
            // banc la remplace à l'écran
            orders.chat = ["/time set noon", "/time speed 0", "/weather clear", "/camera 3"].map(String::from).to_vec();
        }
        self.run_commands(&mut orders);

        // Fichiers modifiés : tout est relu, et la compétence rejouée
        self.watch_in -= dt;
        if self.watch_in <= 0.0 {
            self.watch_in = WATCH_EVERY;
            let fingerprint = watched_fingerprint();
            if fingerprint != self.fingerprint {
                self.fingerprint = fingerprint;
                orders.reload = true;
                self.replay_now();
            }
        }

        // Planche : une image à chaque intervalle depuis le lancement
        if let Some(sheet) = self.sheet.as_mut()
            && let Some(elapsed) = sheet.elapsed.as_mut()
        {
            *elapsed += dt;
            let due = sheet.taken.len() as f32 * sheet.interval;
            if *elapsed >= due && sheet.taken.len() < sheet.frames {
                let path = crate::capture::path_for(&format!("{}-{:02}", sheet.name, sheet.taken.len() + 1));
                orders.captures.push(CaptureRequest { path: path.clone(), with_ui: false });
                sheet.taken.push(path);
            }
            if sheet.taken.len() >= sheet.frames {
                let sheet = self.sheet.take().expect("planche en cours");
                let out = crate::capture::path_for(&sheet.name);
                self.note(format!("Planche : {}", out.display()));
                let request = SheetRequest { frames: sheet.taken, out, columns: sheet.columns, crop: sheet.crop, cell_width: 480 };
                self.sheet_due = Some((request, 3));
            }
        }
        // La dernière image d'une planche s'écrit au rendu de l'image où elle est demandée :
        // l'assemblage part quelques images plus tard, derrière elle dans la file du fil
        if let Some((request, frames)) = self.sheet_due.take() {
            if frames == 0 {
                crate::capture::sheet(request);
            } else {
                self.sheet_due = Some((request, frames - 1));
            }
        }

        let Some(skill) = self.skill().map(str::to_string) else { return orders };
        let def = skills().get(&skill);
        let cast = def.and_then(|d| d.cast.as_ref());
        match self.stage {
            Stage::Idle => {
                if !self.paused || self.wait <= 0.0 {
                    self.wait -= dt;
                }
                // Tour complet : la compétence a été vue, on passe à la suivante
                if self.wait <= 0.0 && self.tour && self.cast_done && self.sheet.is_none() {
                    if self.index + 1 >= self.skills.len() {
                        self.tour = false;
                        self.note("Tour complet terminé".into());
                    } else {
                        self.index += 1;
                        self.cast_done = false;
                    }
                }
                if self.wait <= 0.0 {
                    orders.reset = true;
                    self.stage = Stage::Equip { frames: 3 };
                }
            }
            Stage::Equip { frames } if frames > 0 => self.stage = Stage::Equip { frames: frames - 1 },
            Stage::Equip { .. } => {
                if let Some(form) = form_needed(&skill) {
                    orders.cast = Some(form);
                    self.stage = Stage::Form { left: 1.2 };
                } else if let Some(charge) = cast.and_then(|c| c.charge.as_ref()) {
                    orders.begin_charge = Some(skill.clone());
                    self.stage = Stage::Charging { left: charge.min.max(charge.max * 0.6) + 0.05 };
                } else {
                    self.stage = Stage::Cast;
                }
            }
            Stage::Form { left } | Stage::Charging { left } if left > 0.0 => {
                self.stage = match self.stage {
                    Stage::Form { .. } => Stage::Form { left: left - dt },
                    _ => Stage::Charging { left: left - dt },
                };
            }
            Stage::Form { .. } | Stage::Charging { .. } => self.stage = Stage::Cast,
            Stage::Cast => {
                orders.cast = Some(skill.clone());
                self.cast_at = Some(Instant::now());
                self.cast_done = true;
                if let Some(sheet) = self.sheet.as_mut().filter(|s| s.skill == skill && s.elapsed.is_none()) {
                    sheet.elapsed = Some(0.0);
                }
                self.wait = cycle_seconds(def);
                self.stage = Stage::Idle;
            }
        }
        orders
    }

    /// Le lancement a été refusé : la raison va au panneau
    pub(crate) fn refused(&mut self, reason: String) {
        self.note(format!("!Refusé : {reason}"));
    }

    /// Les fichiers ont été relus : bilan au panneau
    pub(crate) fn reloaded(&mut self, skills: usize, errors: Vec<String>) {
        self.skills = bench_skills();
        self.note(format!("Fichiers relus : {skills} compétences"));
        for e in errors.into_iter().take(3) {
            self.note(format!("!{e}"));
        }
    }

    /// Les lignes du panneau
    pub(crate) fn panel(&mut self) -> Vec<String> {
        self.notes.retain(|(_, at)| at.elapsed().as_secs_f32() < NOTE_SECONDS);
        let mut lines = Vec::new();
        let total = self.skills.len();
        match self.skill().and_then(|id| skills().get(id)) {
            Some(def) => {
                let cast = def.cast.as_ref();
                lines.push(format!("{} ({})", def.name, def.id));
                lines.push(format!(
                    "{} · {}/{} · geste {}{}",
                    player_class(&def.class).label(),
                    self.index + 1,
                    total,
                    cast.map_or("-", |c| c.animation.as_str()),
                    if self.paused {
                        " · en pause"
                    } else if self.tour {
                        " · tour complet"
                    } else {
                        ""
                    }
                ));
                let visuals: Vec<&str> = def.visuals.iter().map(|v| v.effect.as_str()).collect();
                lines.push(format!("Effets : {}", if visuals.is_empty() { "aucun".to_string() } else { visuals.join(", ") }));
            }
            None => lines.push("Banc d'essai des compétences".into()),
        }
        lines.push("F5 rejouer · F6/F7 précédente/suivante · F8 pause · F11 planche · F12 capture".into());
        lines.extend(self.notes.iter().map(|(t, _)| t.clone()));
        lines
    }

    /// Où placer la caméra : œil et point visé, d'après les pieds du héros, son avant et le haut
    pub(crate) fn camera_view(&self, feet: Vec3, forward: Vec3, up: Vec3, block: f32) -> (Vec3, Vec3) {
        let side = forward.cross(up).normalize_or_zero();
        let ahead = dummy_distance(self.skill().and_then(|id| skills().get(id)));
        let target = feet + forward * (ahead * 0.45 * block) + up * (1.1 * block);
        let angle = self.camera.angle.to_radians();
        let dir = forward * angle.cos() + side * angle.sin();
        let eye = target + dir * (self.camera.distance * block) + up * ((self.camera.height - 1.1) * block);
        (eye, target)
    }
}

/// Distance des mannequins devant le héros, en blocs : dans la zone de la compétence
pub(crate) fn dummy_distance(def: Option<&SkillDef>) -> f32 {
    use herocraft_common::skills::Area;
    let Some(cast) = def.and_then(|d| d.cast.as_ref()) else { return DUMMY_AHEAD };
    let rank = def.and_then(|d| d.wheel.as_ref()).map_or(1, |w| w.max_rank);
    match &cast.area {
        Area::Circle { radius, .. } => (radius.at(rank) * 0.6).clamp(1.8, DUMMY_AHEAD),
        Area::Arc { range, .. } => (range.at(rank) * 0.6).clamp(1.6, DUMMY_AHEAD),
        Area::Line { length, .. } => (length.at(rank) * 0.5).clamp(2.0, 7.0),
        Area::Caster => 2.5,
    }
}

/// Places des mannequins, en arc à `ahead` blocs devant le héros (pieds à la surface : le jeu
/// les pose au sol)
pub(crate) fn dummy_spots(feet: Vec3, forward: Vec3, up: Vec3, block: f32, ahead: f32) -> Vec<Vec3> {
    let side = forward.cross(up).normalize_or_zero();
    let spacing = DUMMY_SPACING.min(ahead * 0.7);
    (0..DUMMIES)
        .map(|i| {
            let offset = i as f32 - (DUMMIES as f32 - 1.0) / 2.0;
            let ahead = ahead + offset.abs() * 0.3;
            feet + (forward * ahead + side * offset * spacing) * block
        })
        .collect()
}

/// Le terrain du banc est-il dégagé : ni arbre, ni bloc, ni eau entre la caméra, le héros et les
/// mannequins, et un sol à peu près plat. `ground(dir)` donne le rayon du sol, `obstacle(p)` dit
/// si le point `p` tombe dans un bloc qui gêne la vue, `water(p)` s'il tombe dans l'eau.
pub(crate) fn arena_is_clear(
    feet: Vec3,
    forward: Vec3,
    up: Vec3,
    block: f32,
    mut ground: impl FnMut(Vec3) -> f32,
    mut obstacle: impl FnMut(Vec3) -> bool,
    mut water: impl FnMut(Vec3) -> bool,
) -> bool {
    let side = forward.cross(up).normalize_or_zero();
    let base = ground(feet);
    // De derrière le héros jusqu'au-delà des mannequins, et de part et d'autre jusqu'à la caméra
    for f in (-6..=10).step_by(2) {
        for s in (-4..=10).step_by(2) {
            let column = (feet + (forward * f as f32 + side * s as f32) * block).normalize_or_zero();
            let floor = ground(column);
            if (floor - base).abs() > 2.5 * block {
                return false;
            }
            if water(column * (floor - 0.5 * block)) {
                return false;
            }
            for h in 0..7 {
                if obstacle(column * (floor + (h as f32 + 0.5) * block)) {
                    return false;
                }
            }
        }
    }
    true
}

/// Index de l'espèce des mannequins
pub(crate) fn dummy_species(registry: &herocraft_common::CreatureRegistry) -> Option<usize> {
    registry.iter().position(|s| s.id == DUMMY_SPECIES)
}

/// Temps d'un tour : le geste, puis de quoi voir les effets finir
fn cycle_seconds(def: Option<&SkillDef>) -> f32 {
    let Some(cast) = def.and_then(|d| d.cast.as_ref()) else { return 3.0 };
    let gesture = skills().gesture(&cast.animation).map_or(0.8, |g| g.duration) / cast.speed.max(0.1);
    (gesture + 1.8).clamp(2.2, 6.0)
}

/// Empreinte des fichiers des compétences, des effets et des gestes (chemins, tailles, dates)
fn watched_fingerprint() -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |bytes: &[u8]| {
        for b in bytes {
            hash ^= *b as u64;
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    };
    for rel in ["assets/skills", "assets/effects", herocraft_common::skills::GESTURES_DIR] {
        let Some(root) = herocraft_common::paths::asset_dir(rel) else { continue };
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            let mut entries: Vec<_> = entries.flatten().collect();
            entries.sort_by_key(|e| e.path());
            for entry in entries {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "json") {
                    let meta = entry.metadata().ok();
                    let modified = meta.as_ref().and_then(|m| m.modified().ok()).unwrap_or(SystemTime::UNIX_EPOCH);
                    let stamp = modified.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
                    mix(path.to_string_lossy().as_bytes());
                    mix(&stamp.to_le_bytes());
                    mix(&meta.map_or(0, |m| m.len()).to_le_bytes());
                }
            }
        }
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_in_front_of_the_camera_spoils_the_arena() {
        let (radius, block) = (1000.0_f32, 1.0_f32);
        let feet = Vec3::Y * radius;
        let flat = |_: Vec3| radius;
        let nothing = |_: Vec3| false;
        assert!(arena_is_clear(feet, Vec3::Z, Vec3::Y, block, flat, nothing, nothing));
        // Un tronc à trois blocs devant le héros, sur deux blocs de haut
        let trunk = |p: Vec3| (p.z - 3.0).abs() < 1.0 && p.y > radius && p.y < radius + 2.0 && p.x.abs() < 1.0;
        assert!(!arena_is_clear(feet, Vec3::Z, Vec3::Y, block, flat, trunk, nothing));
        assert!(!arena_is_clear(feet, Vec3::Z, Vec3::Y, block, flat, nothing, |_| true));
        let cliff = |d: Vec3| if d.z > 0.003 { radius + 5.0 } else { radius };
        assert!(!arena_is_clear(feet, Vec3::Z, Vec3::Y, block, cliff, nothing, nothing));
    }

    #[test]
    fn every_class_of_the_wheel_has_a_player_class() {
        for def in skills().iter().filter(|s| s.is_castable() && s.wheel.is_some()) {
            assert_ne!(player_class(&def.class), PlayerClass::Adventurer, "{} ({})", def.id, def.class);
        }
    }

    #[test]
    fn the_bench_lists_skills_class_by_class_and_walks_through_them() {
        let list = bench_skills();
        assert!(list.len() > 150, "{} compétences", list.len());
        let mut bench = SkillBench::new(Some(&list[3]));
        assert_eq!(bench.skill(), Some(list[3].as_str()));
        bench.bench_command(&["next"]);
        assert_eq!(bench.skill(), Some(list[4].as_str()));
        bench.bench_command(&["prev"]);
        bench.bench_command(&["prev"]);
        assert_eq!(bench.skill(), Some(list[2].as_str()));
        bench.bench_command(&[list[10].to_uppercase().as_str()]);
        assert_eq!(bench.skill(), Some(list[10].as_str()));
    }

    #[test]
    fn a_turn_resets_equips_then_casts() {
        let id = bench_skills()
            .into_iter()
            .find(|id| skills().get(id).and_then(|d| d.cast.as_ref()).is_some_and(|c| c.charge.is_none()))
            .unwrap();
        let mut bench = SkillBench::new(Some(&id));
        let first = bench.step(0.016, |_| None);
        assert!(!first.chat.is_empty(), "le ciel se règle au premier tour");
        let mut casts = Vec::new();
        let mut resets = 0;
        for _ in 0..400 {
            let orders = bench.step(0.016, |_| None);
            resets += orders.reset as usize;
            casts.extend(orders.cast);
        }
        assert!(resets >= 2 && casts.len() >= 2, "{resets} remises, {} lancers", casts.len());
        assert!(casts.iter().all(|c| *c == id));
    }

    #[test]
    fn the_tour_walks_every_skill_once_then_stops() {
        let list = bench_skills();
        let start = list.len() - 2;
        let mut bench = SkillBench::new(Some(&list[start]));
        bench.set_tour(true);
        let mut cast = Vec::new();
        for _ in 0..4000 {
            if let Some(skill) = bench.step(0.05, |_| None).cast {
                cast.push(skill);
            }
        }
        let mut seen: Vec<String> = cast.clone();
        seen.dedup();
        assert_eq!(seen, list[start..].to_vec(), "chaque compétence passe, dans l'ordre");
        assert!(!bench.tour, "le tour s'arrête à la dernière");
    }

    #[test]
    fn a_sheet_takes_its_frames_after_the_cast() {
        let mut bench = SkillBench::new(None);
        bench.take_command("/sheet 3 100 3 1 essai-planche");
        let mut taken = 0;
        let mut cast = false;
        for _ in 0..200 {
            let orders = bench.step(0.02, |_| None);
            cast |= orders.cast.is_some();
            if !cast {
                assert!(orders.captures.is_empty(), "pas d'image avant le lancement");
            }
            taken += orders.captures.len();
        }
        assert_eq!(taken, 3);
        assert!(bench.sheet.is_none());
    }
}
