use std::sync::Arc;

use glam::{DVec3, Mat4, Vec3};
use herocraft_common::BlockId;
pub(crate) use herocraft_common::tangent_frame;
use herocraft_world::TerrainEdits;
use herocraft_world::generator::PlanetWorldGenerator;

use crate::collision::VoxelCollider;

/// Demi-largeur du joueur, en blocs (0.6 bloc de large)
pub(crate) const PLAYER_HALF_WIDTH: f32 = 0.3;
/// Hauteur du corps testée contre les murs et plafonds, en blocs (le joueur mesure 1.8 bloc)
pub(crate) const PLAYER_HEIGHT: f32 = 1.75;
/// Distance de la vue TPS la plus proche, en blocs
const TPS_CLOSE_BLOCKS: f32 = 4.5;
/// Tolérance de contact avec le sol, en blocs : aucune marche n'est montée sans sauter
const GROUND_TOLERANCE: f32 = 0.05;
/// Marche que le joueur au sol monte sans sauter (une dalle), en blocs
const STEP_UP: f32 = 0.55;
/// Hauteur d'un saut sur place, en blocs : de quoi franchir une marche d'un bloc, pas deux
const JUMP_HEIGHT: f32 = 1.3;
/// Vitesse sur une échelle, en blocs par seconde
const CLIMB_SPEED: f32 = 3.0;
/// Gravité, en blocs par seconde au carré : un saut reste en l'air ~0,65 s
const GRAVITY: f32 = 25.0;
/// Durée d'un recul donné par le coup d'une bête, en secondes
const PUSH_SECONDS: f32 = 0.25;
/// Hauteur du petit saut d'un recul, en blocs
const PUSH_HOP: f32 = 0.3;
/// Vitesse de chute maximale, en blocs par seconde (atteinte après ~30 blocs de chute)
const TERMINAL_FALL_SPEED: f32 = 40.0;
/// Coup reçu : la vue penche de côté puis se redresse, en tant de secondes
const HURT_SHAKE_SECS: f32 = 0.4;
/// Demi-vie de la secousse d'un coup porté, en secondes
const IMPACT_SHAKE_HALF_LIFE: f32 = 0.1;
/// Écart de la vue au plus fort de la secousse d'un coup, en blocs
const IMPACT_SHAKE_BLOCKS: f32 = 0.35;
/// Part dont un gros coup resserre le champ de vision, au plus
const FOV_PUNCH: f32 = 0.14;
/// Demi-vie du coup de zoom, en secondes
const FOV_PUNCH_HALF_LIFE: f32 = 0.12;
/// Inclinaison de la vue au plus fort d'une blessure maximale, en radians (~9°)
const HURT_ROLL: f32 = 0.16;
/// Mort : la vue s'effondre au sol en tant de secondes, couchée sur le côté
const DEATH_FALL_SECS: f32 = 0.7;
const DEATH_ROLL: f32 = 1.25;
/// Accroupi : les yeux descendent de cette fraction de leur hauteur, en tant de secondes
const CROUCH_EYE_DROP: f32 = 0.2;
const CROUCH_SECS: f32 = 0.12;
/// Accroupi, à la première personne : l'œil passe devant les pieds de tant de blocs, pour voir
/// en dessous (sans sortir de la boîte de collision du joueur, `PLAYER_HALF_WIDTH`)
const CROUCH_EYE_LEAN: f32 = 0.25;
/// Regard tout en bas : l'œil avance et descend de tant de blocs (la tête se penche)
const BOW_EYE_FORWARD: f32 = 0.28;
const BOW_EYE_DROP: f32 = 0.1;
/// Avancée la plus grande de l'œil devant les pieds, en blocs (`PLAYER_HALF_WIDTH` moins une marge)
const EYE_REACH: f32 = 0.28;
/// Durée de la montée d'une lévitation, en secondes
const HOVER_RISE_SECS: f32 = 0.35;
/// Temps maximal d'une traction de compétence, en secondes (une traction qui piétine s'arrête)
const PULL_MAX_SECS: f32 = 2.0;
/// Distance au point d'accroche en deçà de laquelle un grappin arrêté hisse sur le rebord, en blocs
const HOIST_REACH: f32 = 2.5;
/// Écart le plus grand entre une téléportation et la case libre où elle se pose, en blocs
const TELEPORT_SLACK: f32 = 2.0;

/// Le joueur porté par une compétence, sans gravité
#[derive(Debug, Clone, Copy, PartialEq)]
enum Carried {
    /// Tiré vers `to` à `speed` (unités du monde par seconde) jusqu'à `stop`, et hissé sur le rebord
    /// qui l'arrête avec `hoist`
    Pull { to: Vec3, speed: f32, stop: f32, hoist: bool, left: f32 },
    /// Monté jusqu'au rayon `top`, il flotte encore `left` secondes
    Hover { top: f32, rise: f32, left: f32 },
}

/// Mode de vue actif selon le continuum de distance de zoom
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CameraViewMode {
    /// Vue à la Première Personne (les yeux à hauteur des blocs, 1.7 blocs au-dessus du sol)
    FirstPerson,
    /// Vue à la Troisième Personne (caméra reculée derrière le joueur)
    ThirdPerson,
    /// Vue Satellite / Orbite Planétaire (vue d'ensemble de la planète entière)
    SatelliteOrbit,
}

/// Caméra planétaire multi-échelle unifiée :
/// Passe sans couture de la Première Personne (FPS au sol) à la Troisième Personne (TPS)
/// puis à l'Orbite Planétaire globale (Satellite) par simple molette de souris.
/// Équipée d'un bras de collision dynamique (Spring-Arm) empêchant toute pénétration sous le relief.
pub(crate) struct OrbitCamera {
    /// Position 3D du joueur sur la sphère
    pub player_pos: Vec3,
    /// Taille du héros, en mètres (en blocs) : ses yeux et le haut de sa tête en dépendent
    pub hero_height: f32,
    /// Corps solides des entités proches, qui repoussent le joueur (mis à jour à chaque image)
    pub obstacles: Vec<crate::creatures::Obstacle>,
    /// Élan d'une compétence (ruée, bond) : direction dans le plan du sol, vitesse en blocs par
    /// seconde, secondes restantes
    impulse: Option<(Vec3, f32, f32)>,
    /// Porté par une compétence (grappin, lévitation) : ni gravité ni chute
    carried: Option<Carried>,
    /// La prochaine arrivée au sol ne compte pas comme une chute (fin d'une lévitation)
    soft_landing: bool,
    /// Allure donnée par les renforcements de vitesse (1 : aucun)
    pub buff_speed: f32,
    /// Azimut horizontal du regard (en radians sur le plan tangentiel local)
    pub player_yaw: f32,
    /// Inclinaison verticale du regard (tangage en radians, -85° à +85°)
    pub player_pitch: f32,
    /// Vitesse verticale pour la gravité et le saut
    pub vertical_velocity: f32,
    pub is_grounded: bool,

    /// Entrées de déplacement au sol (ZQSD / WASD)
    pub move_forward: bool,
    pub move_backward: bool,
    pub move_left: bool,
    pub move_right: bool,
    pub is_sprinting: bool,
    /// Endurance épuisée : le sprint au sol est impossible
    pub sprint_exhausted: bool,
    pub jump_requested: bool,

    /// Vol libre (double appui sur Saut) : pas de gravité, Saut monte et Descendre descend
    pub is_flying: bool,
    /// Multiplicateur de la vitesse de déplacement (commande `/speed`)
    pub speed_multiplier: f32,
    pub ascend_held: bool,
    pub descend_held: bool,
    /// Accroupissement affiché, de 0 (debout) à 1 (accroupi) : les yeux descendent en douceur
    crouch_blend: f32,

    /// Distance actuelle de la caméra (interpolée avec fluidité vers target_distance)
    pub distance: f32,
    /// Distance cible souhaitée de la caméra (définie par la molette, touches ou boutons)
    pub target_distance: f32,
    pub min_distance: f32,
    pub max_distance: f32,

    /// Distance effective après détection de collision avec le relief
    pub effective_distance: f32,
    /// Position 3D effective de l'œil de la caméra (garantie strictement au-dessus du sol)
    pub effective_eye: Vec3,

    /// Angles d'orientation pour la vue satellite orbitale
    pub orbit_yaw: f32,
    pub orbit_pitch: f32,

    /// Paramètres de projection
    #[allow(dead_code)]
    pub fov_y: f32,
    pub aspect: f32,
    #[allow(dead_code)]
    pub z_near: f32,
    pub z_far: f32,

    /// Sensibilités
    pub rotate_sensitivity: f32,
    pub zoom_sensitivity: f32,

    /// Auto-rotation pour le mode vitrine en orbite
    pub auto_rotate: bool,
    pub auto_rotate_speed: f32,

    /// Rayon de base de la planète
    pub base_radius: f32,

    /// Collisions par blocs avec le terrain modifiable (sans lui : relief lisse du générateur)
    pub collider: Option<VoxelCollider>,

    /// Rayon le plus haut atteint depuis que le joueur a quitté le sol (hors vol)
    fall_peak: Option<f32>,
    /// Hauteur en blocs de la dernière chute terminée, en attente de `take_landing`
    landed_fall: Option<f32>,

    /// Secondes restantes de la secousse de la dernière blessure, et sa force (0 à 1)
    hurt_shake: f32,
    /// Secousse d'un coup porté (compétences) : force restante, de 0 à 1, et temps qui la fait
    /// vibrer
    impact_shake: f32,
    /// Coup de zoom d'un gros impact : le champ se resserre puis se rouvre (0 à 1)
    fov_punch: f32,
    impact_clock: f32,
    hurt_strength: f32,
    /// Joueur mort : plus aucune entrée de déplacement, la vue s'effondre au sol
    pub is_dead: bool,
    /// Avancement de cet effondrement, de 0 (debout) à 1 (couché)
    death_fall: f32,
    /// Cinématique en cours : elle tient la caméra (le joueur reste où il est)
    pub cinematic: Option<CinematicView>,
    /// Point imposé autour duquel le relief se détaille (banc d'essai : l'œil de sa caméra fixe)
    pub lod_focus: Option<Vec3>,
    /// Coupes voulues de la vue (téléportation, regard tourné d'un coup par une compétence, retour
    /// au sol depuis l'orbite), comptées pour que les détecteurs ne les prennent pas pour un bug
    pub view_cuts: u32,
}

/// Caméra imposée par une cinématique, dans le repère du monde
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CinematicView {
    pub eye: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    /// Champ de vision vertical, en radians
    pub fov: f32,
}

/// Rayon de base de la planète par défaut
pub(crate) const DEFAULT_RADIUS: f32 = (herocraft_world::REFERENCE_BASE_RADIUS * herocraft_world::DEFAULT_PLANET_SCALE) as f32;

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            player_pos: Vec3::new(0.0, 52.0, 0.0),
            player_yaw: 0.0,
            player_pitch: 0.0,
            vertical_velocity: 0.0,
            is_grounded: true,

            move_forward: false,
            move_backward: false,
            move_left: false,
            move_right: false,
            is_sprinting: false,
            sprint_exhausted: false,
            jump_requested: false,

            is_flying: false,
            speed_multiplier: 1.0,
            ascend_held: false,
            descend_held: false,
            crouch_blend: 0.0,
            hero_height: PLAYER_HEIGHT,
            obstacles: Vec::new(),
            impulse: None,
            carried: None,
            soft_landing: false,
            buff_speed: 1.0,

            distance: 330.0,
            target_distance: 330.0,
            min_distance: 0.0,
            max_distance: 900.0,
            effective_distance: 330.0,
            effective_eye: Vec3::new(0.0, 330.0, 0.0),

            orbit_yaw: 0.5,
            orbit_pitch: 0.35,

            fov_y: 22.0_f32.to_radians(),
            aspect: 16.0 / 9.0,
            z_near: 0.05,
            z_far: 5000.0,

            rotate_sensitivity: 0.004,
            zoom_sensitivity: 0.12,

            auto_rotate: false,
            auto_rotate_speed: 0.2,

            base_radius: DEFAULT_RADIUS,

            collider: None,

            fall_peak: None,
            landed_fall: None,

            hurt_shake: 0.0,
            impact_shake: 0.0,
            fov_punch: 0.0,
            impact_clock: 0.0,
            hurt_strength: 0.0,
            is_dead: false,
            death_fall: 0.0,
            cinematic: None,
            lod_focus: None,
            view_cuts: 0,
        }
    }
}

impl OrbitCamera {
    pub(crate) fn new(distance: f32, base_radius: f32, generator: &PlanetWorldGenerator) -> Self {
        // Recul maximal de l'orbite et portée de la vue : à l'échelle de la planète entière
        let scale = base_radius / herocraft_world::REFERENCE_BASE_RADIUS as f32;
        let mut cam = Self {
            distance,
            target_distance: distance,
            effective_distance: distance,
            base_radius,
            max_distance: 450.0 * scale,
            z_far: 2500.0 * scale,
            ..Default::default()
        };
        cam.spawn_on_ground(generator);
        cam.distance = distance;
        cam.target_distance = distance;
        cam.update_camera_bounds(generator);
        cam
    }

    /// Active les collisions par blocs avec ce terrain (à refaire à chaque nouvelle planète)
    pub(crate) fn set_terrain(&mut self, edits: Arc<TerrainEdits>) {
        self.collider = Some(VoxelCollider::new(edits, self.base_radius));
    }

    /// Place le joueur directement sur la terre ferme au-dessus de la mer
    pub(crate) fn spawn_on_ground(&mut self, generator: &PlanetWorldGenerator) {
        herocraft_common::prof_scope!("camera::spawn_on_ground");
        self.view_cuts += 1;
        let candidates = [
            Vec3::new(1.0, 0.2, 0.2).normalize(),
            Vec3::new(-1.0, 0.3, 0.1).normalize(),
            Vec3::new(0.3, 0.5, 0.8).normalize(),
            Vec3::new(0.2, -0.4, -0.9).normalize(),
            Vec3::new(0.8, -0.3, 0.5).normalize(),
            Vec3::new(0.0, 0.0, 1.0),
        ];

        let mut spawn_dir = candidates[0];
        let mut spawn_ground_r = self.base_radius + 5.0;

        for &dir in &candidates {
            let dir_dvec = DVec3::new(dir.x as f64, dir.y as f64, dir.z as f64);
            let (lat, lon) = herocraft_world::cubed_sphere::unit_sphere_to_lat_lon(dir_dvec);
            let elev = generator.sample_elevation(dir_dvec, lat, lon);
            let sea = herocraft_world::generator::SEA_LEVEL_BLOCKS;
            if elev > sea + 2.0 {
                spawn_ground_r = self.ground_radius_at(dir, generator);
                spawn_dir = dir;
                break;
            }
        }

        self.player_pos = spawn_dir * spawn_ground_r;
        let visit_target = self.visit_settlement(generator);
        self.vertical_velocity = 0.0;
        self.is_grounded = true;
        self.is_flying = false;
        self.cancel_fall();
        // (Ré)apparition : debout, la vue droite
        self.is_dead = false;
        self.death_fall = 0.0;
        self.hurt_shake = 0.0;
        self.sync_orbit_to_ground();
        self.distance = 0.0;
        self.target_distance = 0.0;
        if let Some(target) = visit_target {
            // Le regard tourné vers le centre de l'établissement, un peu plongeant
            let (up, east, north) = self.local_frame();
            let toward = (target - up * target.dot(up)).normalize_or_zero();
            self.player_yaw = toward.dot(east).atan2(toward.dot(north));
            self.player_pitch = -0.25;
        }
        self.update_camera_bounds(generator);
    }

    /// `--visiter ville|village|ruines|temple` : place le joueur au bord du premier établissement de ce
    /// genre que porte la planète. Renvoie la direction de son centre.
    fn visit_settlement(&mut self, generator: &PlanetWorldGenerator) -> Option<Vec3> {
        use herocraft_world::structures::CELLS_PER_FACE;
        let args: Vec<String> = std::env::args().collect();
        let wanted = args.iter().position(|a| a == "--visiter").and_then(|i| args.get(i + 1))?;
        let rank: usize =
            args.iter().position(|a| a == "--visiter").and_then(|i| args.get(i + 2)).and_then(|n| n.parse().ok()).unwrap_or(1);
        // `--culture nain|humain|elfeBois|hautElfe` : seulement les établissements de cette culture
        let culture = args.iter().position(|a| a == "--culture").and_then(|i| args.get(i + 1)).and_then(|c| {
            let found = herocraft_world::Culture::ALL.into_iter().find(|k| k.espece_id().eq_ignore_ascii_case(c));
            if found.is_none() {
                log::warn!("--culture {c} : culture inconnue (humain, nain, elfeBois, hautElfe).");
            }
            found
        });
        let found = herocraft_common::PlanetFace::ALL.into_iter().flat_map(|face| {
            (0..CELLS_PER_FACE * CELLS_PER_FACE)
                .filter_map(move |i| generator.structures.cell(generator, face, i % CELLS_PER_FACE, i / CELLS_PER_FACE))
        });
        let found = found.filter(|s| culture.is_none() || s.culture == culture);
        // `temple` : les ruines qui gardent un temple (celui d'une ville-souvenir)
        let temple = wanted.as_str() == "temple";
        let has_temple = |s: &herocraft_world::structures::Settlement| {
            s.pieces.iter().any(|p| matches!(p, herocraft_world::structures::Piece::Temple(_)))
        };
        let mut found = found.filter(|s| !temple || has_temple(s));
        let kind = if temple { "ruines" } else { wanted.as_str() };
        let Some(settlement) = found
            .find(|s| s.kind.name() == kind)
            .and_then(|first| if rank <= 1 { Some(first) } else { found.filter(|s| s.kind == first.kind).nth(rank - 2) })
        else {
            log::warn!("--visiter {wanted} : aucun établissement de ce genre sur cette planète (ville, village ou ruines).");
            return None;
        };
        let face = settlement.face;
        let to_dir = |x: i32, z: i32| {
            let span = 2.0 / herocraft_world::FACE_BLOCKS as f64;
            let d = face.uv_to_sphere_direction(-1.0 + (x as f64 + 0.5) * span, -1.0 + (z as f64 + 0.5) * span);
            Vec3::new(d.x as f32, d.y as f32, d.z as f32)
        };
        let (cx, cz) = settlement.center;
        let dir = to_dir(cx, settlement.bounds.z0 - 3).normalize();
        self.player_pos = dir * self.ground_radius_at(dir, generator);
        log::info!(
            "Visite : {} n° {rank} ({}) sur la face {:?}, centre en ({cx}, {cz}), {} pièces.",
            settlement.kind.name(),
            settlement.culture.map_or("sans peuple", |c| c.name()),
            face,
            settlement.pieces.len()
        );
        Some(to_dir(cx, cz))
    }

    /// Mode de caméra déduit du continuum de distance effective
    pub(crate) fn view_mode(&self) -> CameraViewMode {
        // Cinématique : le héros est vu de l'extérieur, comme en troisième personne
        if self.cinematic.is_some() {
            CameraViewMode::ThirdPerson
        } else if self.effective_distance <= 0.05 {
            CameraViewMode::FirstPerson
        } else if self.effective_distance <= self.base_radius {
            CameraViewMode::ThirdPerson
        } else {
            CameraViewMode::SatelliteOrbit
        }
    }

    /// Calcule le repère orthonormé local (Up, East, North) à la position actuelle du joueur
    pub(crate) fn local_frame(&self) -> (Vec3, Vec3, Vec3) {
        let player_len = self.player_pos.length().max(1.0);
        let up = self.player_pos / player_len;
        let (east, north) = tangent_frame(up);
        (up, east, north)
    }

    /// Direction tangentielle avant, droite et direction 3D du regard (look_dir)
    pub(crate) fn look_vectors(&self) -> (Vec3, Vec3, Vec3, Vec3) {
        let (up, east, north) = self.local_frame();
        let forward_tangent = (north * self.player_yaw.cos() + east * self.player_yaw.sin()).normalize();
        let right_tangent = forward_tangent.cross(up).normalize();
        let look_dir = (forward_tangent * self.player_pitch.cos() + up * self.player_pitch.sin()).normalize();
        (up, forward_tangent, right_tangent, look_dir)
    }

    /// Direction orbitale unitaire de la caméra par rapport au centre planétaire
    pub(crate) fn orbit_direction(&self) -> Vec3 {
        Vec3::new(self.orbit_pitch.cos() * self.orbit_yaw.sin(), self.orbit_pitch.sin(), self.orbit_pitch.cos() * self.orbit_yaw.cos())
            .normalize()
    }

    /// Calcule le rayon minimum de sécurité du sol sous une direction donnée. Avec les collisions par
    /// blocs, une direction unitaire donne le dessus de toute la colonne, un point de l'espace le sol
    /// sous ce point (ou le dessus des blocs qui le contiennent).
    pub(crate) fn ground_radius_at(&self, dir: Vec3, generator: &PlanetWorldGenerator) -> f32 {
        herocraft_common::prof_scope!("camera::ground_radius_at");
        if let Some(collider) = &self.collider {
            return if dir.length() < self.base_radius * 0.5 {
                collider.column_top_radius(generator, dir)
            } else {
                collider.point_ground_radius(generator, dir)
            };
        }
        let dir_norm = dir.normalize();
        let dir_dvec = DVec3::new(dir_norm.x as f64, dir_norm.y as f64, dir_norm.z as f64);
        let (lat, lon) = herocraft_world::cubed_sphere::unit_sphere_to_lat_lon(dir_dvec);
        let elevation = generator.sample_elevation(dir_dvec, lat, lon);
        let sea = herocraft_world::generator::SEA_LEVEL_BLOCKS;
        let eff_elev = elevation.max(sea);
        let altitude_scale = (self.base_radius as f64 * std::f64::consts::FRAC_PI_4 * (2.0 / herocraft_world::FACE_BLOCKS as f64)) as f32;
        self.base_radius + (eff_elev as f32) * altitude_scale
    }

    /// Oriente la caméra ou le regard selon le glisser de souris
    pub(crate) fn orbit(&mut self, dx: f32, dy: f32) {
        match self.view_mode() {
            CameraViewMode::FirstPerson | CameraViewMode::ThirdPerson => {
                // Rotation de la tête / regard du joueur
                self.player_yaw += dx * self.rotate_sensitivity * 1.3;
                self.player_pitch -= dy * self.rotate_sensitivity * 1.3;
                let limit = 1.48; // ~85 degrés (haut/bas)
                self.player_pitch = self.player_pitch.clamp(-limit, limit);
                self.sync_orbit_to_ground();
            }
            CameraViewMode::SatelliteOrbit => {
                // Rotation orbitale autour du globe
                let dist_factor = (self.distance / (self.base_radius * 6.6)).clamp(0.20, 1.0);
                self.orbit_yaw += dx * self.rotate_sensitivity * dist_factor;
                self.orbit_pitch -= dy * self.rotate_sensitivity * dist_factor;
                let limit = 1.52; // ~87 degrés
                self.orbit_pitch = self.orbit_pitch.clamp(-limit, limit);
            }
        }
    }

    /// Oriente le regard du joueur (souris capturée). `yaw` et `pitch` sont en radians ;
    /// un pitch positif lève le regard.
    pub(crate) fn look(&mut self, yaw: f32, pitch: f32) {
        self.player_yaw += yaw;
        self.player_pitch = (self.player_pitch + pitch).clamp(-1.48, 1.48); // ~85 degrés
        self.sync_orbit_to_ground();
    }

    /// Relâche toutes les entrées de déplacement maintenues (menu ouvert, perte du focus)
    pub(crate) fn release_inputs(&mut self) {
        self.move_forward = false;
        self.move_backward = false;
        self.move_left = false;
        self.move_right = false;
        self.is_sprinting = false;
        self.ascend_held = false;
        self.descend_held = false;
    }

    /// Décolle ou cesse de voler
    pub(crate) fn toggle_flight(&mut self) {
        self.is_flying = !self.is_flying;
        self.vertical_velocity = 0.0;
        self.jump_requested = false;
        // Une chute se compte depuis l'arrêt du vol, pas depuis le saut qui l'a précédé
        self.fall_peak = None;
        if self.is_flying {
            self.is_grounded = false;
        }
    }

    /// Hauteur d'un bloc dans le repère du monde
    fn block_height(&self) -> f32 {
        match &self.collider {
            Some(collider) => collider.block_height(),
            None => herocraft_world::BlockGeometry::new(self.base_radius as f64).block_height as f32,
        }
    }

    /// Blessure de force `strength` (0 à 1) : la vue penche brièvement
    pub(crate) fn hurt(&mut self, strength: f32) {
        self.hurt_shake = HURT_SHAKE_SECS;
        self.hurt_strength = strength.clamp(0.0, 1.0);
    }

    /// Un coup porté secoue la vue, de `strength` (0 à 1) ; une secousse plus forte en cours reste
    pub(crate) fn impact_shake(&mut self, strength: f32) {
        self.impact_shake = self.impact_shake.max(strength.clamp(0.0, 1.0));
    }

    /// Un gros coup resserre le champ de vision d'un coup, de `strength` (0 à 1)
    pub(crate) fn fov_punch(&mut self, strength: f32) {
        self.fov_punch = self.fov_punch.max(strength.clamp(0.0, 1.0));
    }

    /// Facteur du champ de vision : resserré au coup, il se rouvre doucement
    pub(crate) fn fov_factor(&self) -> f32 {
        1.0 - FOV_PUNCH * self.fov_punch
    }

    /// La secousse d'un coup s'apaise (demi-vie de 0,1 s) et vibre
    pub(crate) fn tick_impact_shake(&mut self, dt: f32) {
        self.impact_clock += dt;
        self.fov_punch *= 0.5f32.powf(dt / FOV_PUNCH_HALF_LIFE);
        if self.fov_punch < 0.01 {
            self.fov_punch = 0.0;
        }
        self.impact_shake *= 0.5f32.powf(dt / IMPACT_SHAKE_HALF_LIFE);
        if self.impact_shake < 0.01 {
            self.impact_shake = 0.0;
        }
    }

    /// Décalage de l'œil et du point visé par la secousse d'un coup, dans le repère monde
    pub(crate) fn impact_offset(&self, look: Vec3, up: Vec3) -> Vec3 {
        if self.impact_shake <= 0.0 {
            return Vec3::ZERO;
        }
        let right = look.cross(up).normalize_or_zero();
        let up = right.cross(look).normalize_or_zero();
        let t = self.impact_clock;
        // Deux vibrations rapides et sans rapport, pour un tremblement qui ne se répète pas
        let x = (t * 71.0).sin() * 0.6 + (t * 113.0 + 1.3).sin() * 0.4;
        let y = (t * 89.0 + 0.7).sin() * 0.6 + (t * 131.0 + 2.1).sin() * 0.4;
        let amplitude = IMPACT_SHAKE_BLOCKS * self.block_height() * self.impact_shake * self.impact_shake;
        (right * x + up * y) * amplitude
    }

    /// Inclinaison de la vue autour du regard : secousse d'une blessure, joueur mort couché
    fn view_roll(&self) -> f32 {
        let t = 1.0 - self.hurt_shake / HURT_SHAKE_SECS;
        let shake = if self.hurt_shake > 0.0 { HURT_ROLL * self.hurt_strength * (std::f32::consts::PI * t).sin() } else { 0.0 };
        let fall = self.death_fall * self.death_fall * (3.0 - 2.0 * self.death_fall);
        shake + DEATH_ROLL * fall
    }

    /// Oublie la chute en cours (téléportation, apparition)
    pub(crate) fn cancel_fall(&mut self) {
        self.fall_peak = None;
        self.landed_fall = None;
    }

    /// Hauteur en blocs de la chute qui vient de se terminer au sol, une seule fois
    pub(crate) fn take_landing(&mut self) -> Option<f32> {
        self.landed_fall.take()
    }

    /// Le joueur est accroupi : Descendre maintenu, au sol. Il marche lentement, ne sprinte pas, et
    /// les bêtes craintives le remarquent de moins loin.
    pub(crate) fn is_crouching(&self) -> bool {
        self.descend_held && !self.is_flying && !self.is_dead && self.view_mode() != CameraViewMode::SatelliteOrbit
    }

    /// Avancée de l'accroupissement, de 0 (debout) à 1 (accroupi), au pas de la caméra
    pub(crate) fn crouch_blend(&self) -> f32 {
        self.crouch_blend
    }

    /// À la première personne, où l'œil s'écarte de sa place debout, en unités du monde :
    /// - accroupi, il passe devant les pieds ;
    /// - en regardant vers le bas, la tête se penche : l'œil avance devant la poitrine et descend un
    ///   peu, si bien qu'on voit ses jambes et ses pieds sous soi.
    ///
    /// L'œil ne sort jamais de la boîte de collision du joueur (`EYE_REACH`), pour ne pas voir à
    /// travers un mur.
    fn first_person_offset(&self) -> Vec3 {
        let c = self.crouch_blend.clamp(0.0, 1.0);
        let c = c * c * (3.0 - 2.0 * c);
        let (up, forward, _, _) = self.look_vectors();
        let size = self.block_height() * (self.hero_height / PLAYER_HEIGHT);
        // De 0 (regard à l'horizontale ou plus haut) à 1 (tout en bas)
        let bow = (-self.player_pitch.sin()).max(0.0);
        let ahead = (CROUCH_EYE_LEAN * c + BOW_EYE_FORWARD * bow).min(EYE_REACH);
        (forward * ahead - up * BOW_EYE_DROP * bow) * size
    }

    /// Hauteur des yeux d'un héros de taille ordinaire debout, en unités du monde (~1,7 bloc)
    fn eye_height_standing(&self) -> f32 {
        0.065 * herocraft_world::block_scale(self.base_radius as f64) as f32
    }

    /// Hauteur des yeux au-dessus des pieds, en unités du monde : ~1,7 bloc debout, ~1,35 accroupi
    fn eye_height(&self) -> f32 {
        let scale = herocraft_world::block_scale(self.base_radius as f64) as f32;
        0.065 * scale * (self.hero_height / PLAYER_HEIGHT) * (1.0 - CROUCH_EYE_DROP * self.crouch_blend)
    }

    /// Le joueur sprinte à pied (ce qui consomme son endurance)
    pub(crate) fn is_running(&self) -> bool {
        self.is_sprinting
            && !self.is_crouching()
            && !self.sprint_exhausted
            && !self.is_flying
            && (self.move_forward || self.move_backward || self.move_left || self.move_right)
            && self.view_mode() != CameraViewMode::SatelliteOrbit
    }

    /// Rien ne devrait faire bouger la vue : aucune touche de déplacement, posé au sol, ni élan ni
    /// compétence qui porte, aucune secousse, zoom arrivé, accroupissement fini, ni mort ni vol.
    /// Les détecteurs signalent une vue qui bouge quand même.
    pub(crate) fn at_rest(&self) -> bool {
        let settled_crouch = self.crouch_blend == 0.0 || self.crouch_blend == 1.0;
        !(self.move_forward || self.move_backward || self.move_left || self.move_right || self.jump_requested)
            && !self.ascend_held
            && self.is_grounded
            && !self.is_flying
            && self.impulse.is_none()
            && self.carried.is_none()
            && self.hurt_shake <= 0.0
            && self.impact_shake < 1e-3
            && self.fov_punch < 1e-3
            && !self.is_dead
            && settled_crouch
            && (self.distance - self.target_distance).abs() < 1e-4
            && self.cinematic.is_none()
    }

    /// Synchronise la position au sol du joueur avec la vue orbitale satellite
    pub(crate) fn sync_ground_to_orbit(&mut self, generator: &PlanetWorldGenerator) {
        let dir = self.orbit_direction();
        let ground_radius = self.ground_radius_at(dir, generator);

        self.view_cuts += 1;
        self.player_pos = dir * ground_radius;
        self.vertical_velocity = 0.0;
        self.is_grounded = true;
        self.is_flying = false;
        self.cancel_fall();
        self.update_camera_bounds(generator);
    }

    /// Synchronise les angles orbitaux avec la position du joueur au sol
    pub(crate) fn sync_orbit_to_ground(&mut self) {
        let len = self.player_pos.length();
        if len > 0.001 {
            let up = self.player_pos / len;
            self.orbit_pitch = up.y.clamp(-0.99, 0.99).asin();
            self.orbit_yaw = up.x.atan2(up.z);
        }
    }

    /// Téléporte le joueur aux pieds `feet` (vue au sol) : en vol s'il n'est pas posé au sol, pour
    /// qu'il ne fasse pas de chute
    pub(crate) fn teleport(&mut self, feet: Vec3, generator: &PlanetWorldGenerator) {
        let ground = self.ground_radius_at(feet.normalize_or_zero(), generator);
        let block = self.block_height();
        self.view_cuts += 1;
        self.player_pos = feet;
        self.vertical_velocity = 0.0;
        self.jump_requested = false;
        self.cancel_fall();
        self.is_flying = feet.length() > ground + 0.5 * block;
        self.is_grounded = !self.is_flying;
        self.sync_orbit_to_ground();
        self.distance = 0.0;
        self.target_distance = 0.0;
        self.update_camera_bounds(generator);
    }

    /// Pieds posés au sol à cette latitude et longitude (radians), `height_blocks` blocs au-dessus
    pub(crate) fn ground_point(&self, lat: f32, lon: f32, height_blocks: f32, generator: &PlanetWorldGenerator) -> Vec3 {
        let dir = Vec3::new(lat.cos() * lon.cos(), lat.sin(), lat.cos() * lon.sin());
        dir * (self.ground_radius_at(dir, generator) + height_blocks * self.block_height())
    }

    /// Caméra posée à `distance` blocs du héros (0 : première personne), tournée vers `yaw`
    /// degrés et inclinée de `pitch` degrés (commande `/camera`)
    pub(crate) fn set_view(&mut self, distance: f32, yaw: Option<f32>, pitch: Option<f32>) {
        self.target_distance = distance * self.block_height();
        if let Some(yaw) = yaw {
            self.player_yaw = yaw.to_radians();
        }
        if let Some(pitch) = pitch {
            self.player_pitch = pitch.to_radians();
        }
    }

    /// Zoom continu via la molette : passe sans couture de Satellite à TPS puis à FPS
    pub(crate) fn zoom(&mut self, delta_y: f32) {
        // Au plus près, la caméra se tient à quelques blocs du héros pour qu'on le voie en entier
        let close = TPS_CLOSE_BLOCKS * self.eye_height_standing() / 1.7;
        if self.target_distance <= 0.05 && delta_y < 0.0 {
            // Sortie du mode FPS vers TPS, juste derrière le héros
            self.target_distance = close;
            return;
        }

        if self.target_distance < 1.2 && delta_y < 0.0 {
            // Recul par pas égaux jusqu'à la vue TPS d'ensemble, puis zoom proportionnel
            self.target_distance = (self.target_distance - delta_y * 0.40).min(1.2);
            return;
        }

        if self.target_distance <= 2.5 && delta_y > 0.0 {
            // Rentrée douce : on s'arrête derrière le héros avant de rentrer dans ses yeux
            let next = self.target_distance - delta_y * 0.40;
            self.target_distance = if self.target_distance > close + 1e-3 { next.max(close) } else { next.max(0.0) };
            if self.target_distance < 0.05 {
                self.target_distance = 0.0;
            }
            return;
        }

        let factor = 1.0 - delta_y * self.zoom_sensitivity;
        self.target_distance = (self.target_distance * factor).clamp(self.min_distance, self.max_distance);

        if self.target_distance < 0.08 {
            self.target_distance = 0.0;
        }
    }

    /// Déclenche une transition fluide vers la vue satellite orbitale
    pub(crate) fn transition_to_orbit(&mut self) {
        self.sync_orbit_to_ground();
        self.target_distance = self.base_radius * 6.6;
    }

    /// Déclenche une transition fluide vers la vue au sol à la première personne (FPS)
    pub(crate) fn transition_to_ground(&mut self, generator: &PlanetWorldGenerator) {
        self.sync_ground_to_orbit(generator);
        self.target_distance = 0.0;
    }

    /// Bascule de manière fluide entre la vue au sol et la vue satellite orbitale
    pub(crate) fn toggle_view(&mut self, generator: &PlanetWorldGenerator) {
        if self.target_distance <= self.base_radius {
            self.transition_to_orbit();
        } else {
            self.transition_to_ground(generator);
        }
    }

    /// Calcule la position de la caméra sans aucune pénétration sous le relief (Spring-Arm anti-collision)
    pub(crate) fn update_camera_bounds(&mut self, generator: &PlanetWorldGenerator) {
        herocraft_common::prof_scope!("camera::update_camera_bounds");
        let scale = herocraft_world::block_scale(self.base_radius as f64) as f32;
        let (up, _, _, look_dir) = self.look_vectors();
        let eye_height = self.eye_height();
        let head = self.player_pos + up * eye_height;

        let margin = 0.035 * scale; // Marge de sécurité stricte au-dessus du sol (~0.9 bloc)

        if self.distance <= 0.05 {
            // Mode Première Personne (FPS) : positionné aux yeux de l'avatar
            self.effective_distance = 0.0;
            self.effective_eye = head + self.first_person_offset();
        } else if self.distance <= self.base_radius {
            // Mode Troisième Personne (TPS) : Spring-Arm optimisé avec test d'extrémité rapide + dichotomie
            let max_d = self.distance;
            let mut safe_d = max_d;

            // 1. Test direct de la position finale souhaitée
            let full_pos = head - look_dir * max_d;
            let full_r = full_pos.length();
            let full_ground_r = self.ground_radius_at(full_pos, generator);

            if full_r < full_ground_r + margin {
                // Collision détectée à l'extrémité : recherche dichotomique rapide en 4 itérations
                let mut low = 0.0_f32;
                let mut high = max_d;
                for _ in 0..4 {
                    let mid = (low + high) * 0.5;
                    let mid_pos = head - look_dir * mid;
                    let mid_r = mid_pos.length();
                    let mid_ground_r = self.ground_radius_at(mid_pos, generator);
                    if mid_r < mid_ground_r + margin {
                        high = mid;
                    } else {
                        low = mid;
                    }
                }
                safe_d = (low - margin * 0.5).max(0.0);
            }

            self.effective_distance = safe_d;
            if self.effective_distance <= 0.05 {
                // Adossé à un mur ou relief : bascule fluide et transparente en FPS
                self.effective_eye = head + self.first_person_offset();
            } else {
                let mut eye = head - look_dir * self.effective_distance;
                // Double sécurité : clamp strict au-dessus du relief sous l'œil
                let eye_ground_r = self.ground_radius_at(eye, generator);
                let eye_len = eye.length();
                if eye_len < eye_ground_r + margin {
                    eye = eye.normalize() * (eye_ground_r + margin);
                }
                self.effective_eye = eye;
            }
        } else {
            // Mode Satellite / Orbite globale
            let t_orbit = ((self.distance - self.base_radius) / (self.base_radius * 1.8)).clamp(0.0, 1.0);
            let target = head.lerp(Vec3::ZERO, t_orbit);

            let orbit_dir = self.orbit_direction();
            let orbit_eye = target + orbit_dir * self.distance;
            let tps_eye = head - look_dir * self.distance;

            let mut eye = tps_eye.lerp(orbit_eye, t_orbit);

            // Garantie d'altitude au-dessus du relief uniquement à basse altitude orbitale
            let eye_len = eye.length();
            if eye_len < self.base_radius + 0.80 * scale {
                let ground_r = self.ground_radius_at(eye, generator);
                if eye_len < ground_r + margin {
                    eye = eye.normalize() * (ground_r + margin);
                }
            }

            self.effective_distance = self.distance;
            self.effective_eye = eye;
        }
    }
}

mod physics;
mod projection;
#[cfg(test)]
mod tests;

pub(crate) use physics::footprint;
