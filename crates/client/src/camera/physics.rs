use super::*;

impl OrbitCamera {
    /// Mise à jour physique du joueur et de la caméra (déplacement ZQSD, gravité sphérique, détection de relief)
    pub(crate) fn update(&mut self, dt: f32, generator: &PlanetWorldGenerator) {
        herocraft_common::prof_scope!("camera::update");
        let (start_up, start_forward) = (self.player_pos.normalize_or_zero(), self.look_vectors().1);
        // 0. Transition fluide et sans à-coups de la distance de zoom (sans téléportation)
        if self.distance > self.base_radius && self.target_distance <= self.base_radius {
            self.sync_ground_to_orbit(generator);
        }

        let diff = self.target_distance - self.distance;
        if diff.abs() > 0.001 {
            let speed = if diff.abs() > 10.0 { 6.0 } else { 9.0 };
            let factor = 1.0 - (-speed * dt).exp();
            let step = diff * factor;
            let min_step = 1.5 * dt * diff.signum();
            if step.abs() < min_step.abs() && diff.abs() > 0.02 {
                self.distance += min_step;
            } else {
                self.distance += step;
            }
            if (self.distance - self.target_distance).abs() < 0.01 {
                self.distance = self.target_distance;
            }
        }

        if self.auto_rotate && self.view_mode() == CameraViewMode::SatelliteOrbit {
            self.orbit_yaw += self.auto_rotate_speed * dt;
        }

        self.hurt_shake = (self.hurt_shake - dt).max(0.0);
        self.tick_impact_shake(dt);
        let crouch_target = if self.is_crouching() { 1.0 } else { 0.0 };
        self.crouch_blend += (crouch_target - self.crouch_blend).clamp(-dt / CROUCH_SECS, dt / CROUCH_SECS);
        if self.is_dead {
            // Mort : plus de déplacement ni de vol, la vue s'effondre
            self.release_inputs();
            self.jump_requested = false;
            self.is_flying = false;
            self.death_fall = (self.death_fall + dt / DEATH_FALL_SECS).min(1.0);
        } else {
            self.death_fall = 0.0;
        }

        let (_up, forward_tangent, right_tangent, _) = self.look_vectors();
        let scale = herocraft_world::block_scale(self.base_radius as f64) as f32;

        // Accroché à une échelle : direction (tangente) vers sa plaque
        let ladder = match &self.collider {
            Some(collider) if !self.is_flying && !self.is_dead => ladder_contact(collider, generator, self.player_pos),
            _ => None,
        };
        let climbing = ladder.is_some();

        // 1. Déplacement horizontal ZQSD / WASD
        let mut move_dir = Vec3::ZERO;
        if self.move_forward {
            move_dir += forward_tangent;
        }
        if self.move_backward {
            move_dir -= forward_tangent;
        }
        if self.move_left {
            move_dir -= right_tangent;
        }
        if self.move_right {
            move_dir += right_tangent;
        }

        if move_dir.length_squared() > 0.001 {
            move_dir = move_dir.normalize();
            // Vitesse adaptée à l'échelle : ~5.2 blocs/s en marche, ~11.7 blocs/s en sprint,
            // ~13 blocs/s en vol et ~29 blocs/s en vol sprinté
            let sprinting = self.is_sprinting && (self.is_flying || !self.sprint_exhausted);
            let speed = match (self.is_flying, sprinting) {
                // Accroupi : ~2 blocs/s, sans sprint
                (false, _) if self.is_crouching() => 0.08,
                (false, false) => 0.20,
                (false, true) => 0.45,
                (true, false) => 0.50,
                (true, true) => 1.10,
            } * scale
                * self.speed_multiplier
                * self.buff_speed.max(0.0);
            let delta = move_dir * speed * dt;
            match &self.collider {
                // Les murs arrêtent le joueur, qui glisse le long d'eux (axe est puis axe nord)
                Some(collider) => {
                    let (_, east, north) = self.local_frame();
                    let start = self.player_pos;
                    // Sur une échelle, on prend pied en haut comme sur une marche
                    let step = if (self.is_grounded || climbing) && !self.is_flying { STEP_UP } else { GROUND_TOLERANCE };
                    let trapped = body_blocked(collider, generator, start, step);
                    // Pendu à une échelle, on ne la lâche pas en marchant dans le vide : on la quitte
                    // en prenant pied (en haut sur le mur, en bas au sol)
                    let holds = |candidate: Vec3| {
                        !climbing
                            || self.is_grounded
                            || ladder_contact(collider, generator, candidate).is_some()
                            || footprint_ground(collider, generator, candidate, STEP_UP)
                                >= start.length() - STEP_UP * collider.block_height()
                    };
                    let moved = [delta, east * delta.dot(east), north * delta.dot(north)].into_iter().find_map(|d| {
                        let candidate = (start + d).normalize() * start.length();
                        ((trapped || !body_blocked(collider, generator, candidate, step)) && holds(candidate)).then_some(candidate)
                    });
                    if let Some(pos) = moved {
                        self.player_pos = pos;
                    }
                }
                None => self.player_pos += delta,
            }
        }

        // 1 ter. Élan d'une compétence : le joueur file dans sa direction, arrêté par les murs
        if let Some((direction, speed, left)) = self.impulse.as_mut() {
            let step = dt.min(*left);
            *left -= dt;
            let delta = *direction * *speed * step * self.block_height();
            let candidate = (self.player_pos + delta).normalize() * self.player_pos.length();
            let blocked = match &self.collider {
                Some(collider) => body_blocked(collider, generator, candidate, STEP_UP),
                None => false,
            };
            if blocked || self.is_dead {
                self.impulse = None;
            } else {
                self.player_pos = candidate;
            }
            if self.impulse.is_some_and(|(_, _, left)| left <= 0.0) {
                self.impulse = None;
            }
        }

        // 1 quater. Porté par une compétence : tiré vers son point d'accroche, ou soulevé
        if self.is_dead {
            self.carried = None;
        }
        if let Some(carried) = self.carried {
            self.carry(carried, dt, generator);
        }

        // 1 bis. Les entités solides repoussent le joueur, de la part de leur résistance (un mur, de
        // résistance 1, ne se traverse pas)
        if !self.is_dead {
            let block = self.block_height();
            let me = herocraft_common::PLAYER_COLLIDER;
            let mut shift = Vec3::ZERO;
            for &(at, yaw, body, fixed) in &self.obstacles {
                if at.distance(self.player_pos) > (body.half_width + body.half_length + me.radius()) * block {
                    continue;
                }
                if let Some(out) = body.separation(at, yaw, block, self.player_pos, me.radius(), self.hero_height) {
                    shift += out * body.resistance * if fixed { 1.0 } else { 0.5 };
                }
            }
            if shift != Vec3::ZERO {
                let candidate = (self.player_pos + shift).normalize() * self.player_pos.length();
                let free = match &self.collider {
                    Some(collider) => !body_blocked(collider, generator, candidate, GROUND_TOLERANCE),
                    None => true,
                };
                if free {
                    self.player_pos = candidate;
                }
            }
        }

        // 2. Gravité sphérique et hauteur du relief sous les pieds
        let new_up = self.player_pos.normalize();
        let ground_radius = match &self.collider {
            // Dessus des blocs sous l'empreinte du joueur, jamais plus haut que ses pieds
            // Au sol, le joueur monte de lui-même une demi-marche (dalle, escalier)
            Some(collider) => {
                let step = if (self.is_grounded || climbing) && !self.is_flying { STEP_UP } else { GROUND_TOLERANCE };
                footprint_ground(collider, generator, self.player_pos, step)
            }
            None => self.ground_radius_at(new_up, generator),
        };

        let previous_radius = self.player_pos.length();
        let mut current_radius = previous_radius;

        if self.carried.is_some() {
            // Porté : ni gravité ni saut, jamais sous le sol
            self.vertical_velocity = 0.0;
            self.jump_requested = false;
            current_radius = current_radius.max(ground_radius);
            self.is_grounded = current_radius <= ground_radius;
        } else if self.is_flying {
            // Vol : vitesse verticale pilotée directement (~10 blocs/s), sans gravité
            let mut climb = 0.0;
            if self.ascend_held {
                climb += 0.40 * scale;
            }
            if self.descend_held {
                climb -= 0.40 * scale;
            }
            self.vertical_velocity = climb;
            self.jump_requested = false;
            current_radius += climb * dt;
            if current_radius <= ground_radius {
                current_radius = ground_radius;
                self.vertical_velocity = 0.0;
                self.is_grounded = true;
                // Se poser en descendant met fin au vol
                if climb < 0.0 {
                    self.is_flying = false;
                }
            } else {
                self.is_grounded = false;
            }
        } else if let Some(toward) = ladder {
            // Échelle : Saut ou pousser contre elle fait monter, Descendre ou s'en écarter fait
            // descendre ; sans rien toucher, le joueur reste accroché
            let push = if move_dir.length_squared() > 0.001 { move_dir.dot(toward) } else { 0.0 };
            let climb = if self.ascend_held || push > 0.3 {
                1.0
            } else if self.descend_held || push < -0.3 {
                -1.0
            } else {
                0.0
            };
            self.jump_requested = false;
            self.vertical_velocity = climb * CLIMB_SPEED * self.block_height();
            current_radius += self.vertical_velocity * dt;
            if current_radius <= ground_radius {
                current_radius = ground_radius;
                self.vertical_velocity = 0.0;
                self.is_grounded = true;
            } else {
                self.is_grounded = false;
            }
        } else {
            let block = self.block_height();
            // Saut : vitesse qui monte d'exactement `JUMP_HEIGHT` sous `GRAVITY`
            if self.jump_requested && self.is_grounded {
                self.vertical_velocity = (2.0 * GRAVITY * JUMP_HEIGHT).sqrt() * block;
                self.is_grounded = false;
                self.jump_requested = false;
            }

            if self.is_grounded && current_radius <= ground_radius + 0.05 * scale {
                // Au sol : suit le relief et descend directement les marches (< 1.5 bloc)
                current_radius = ground_radius;
                self.vertical_velocity = 0.0;
            } else {
                // En l'air : gravité sphérique jusqu'au contact du relief, freinée par l'air
                self.vertical_velocity = (self.vertical_velocity - GRAVITY * block * dt).max(-TERMINAL_FALL_SPEED * block);
                current_radius += self.vertical_velocity * dt;
                if current_radius <= ground_radius {
                    current_radius = ground_radius;
                    self.vertical_velocity = 0.0;
                    self.is_grounded = true;
                } else {
                    self.is_grounded = false;
                }
            }
        }

        // Plafond : la tête qui monte dans un bloc s'y arrête
        if current_radius > previous_radius
            && let Some(collider) = &self.collider
        {
            let h = collider.block_height();
            let head = new_up * (current_radius + self.hero_height * h);
            if collider.any_solid(generator, &footprint(head, h)) {
                // Arrêt contre le dessous du bloc touché par la tête
                let ceiling_altitude = ((head.length() - self.base_radius) / h).floor();
                let ceiling_radius = self.base_radius + ceiling_altitude * h;
                current_radius = (ceiling_radius - (self.hero_height + 0.01) * h).clamp(previous_radius, current_radius);
                self.vertical_velocity = 0.0;
            }
        }

        self.player_pos = new_up * current_radius;

        // Chute : du point le plus haut atteint en l'air jusqu'au contact du sol (l'échelle la remet à zéro)
        if self.is_flying || climbing || self.carried.is_some() {
            self.fall_peak = None;
        } else if self.is_grounded {
            if let Some(peak) = self.fall_peak.take() {
                let blocks = (peak - current_radius) / self.block_height();
                if blocks > 0.0 && !self.soft_landing {
                    self.landed_fall = Some(blocks);
                }
            }
            self.soft_landing = false;
        } else {
            let peak = self.fall_peak.unwrap_or(previous_radius);
            self.fall_peak = Some(peak.max(current_radius));
        }

        // Le regard suit le joueur sur la sphère sans tourner : le cap est mesuré depuis le nord, qui
        // pivote d'un demi-tour au passage d'un pôle, il faut donc le recalculer après chaque pas
        self.carry_heading(start_up, start_forward);

        // En mode sol, garder l'orbite alignée pour un dézoom fluide
        if self.view_mode() != CameraViewMode::SatelliteOrbit {
            self.sync_orbit_to_ground();
        }

        // Calcul anti-collision garanti au-dessus du relief
        self.update_camera_bounds(generator);
    }

    /// Une compétence lance le joueur : `dash` blocs droit devant (négatif : en arrière) au ras du
    /// sol, ou `leap` blocs en bondissant, le tout en `seconds` secondes
    /// Élan d'une compétence : ruée (`dash`) ou bond (`leap`) droit devant (en arrière s'ils sont
    /// négatifs), ou bond de côté (`side`, vers la gauche si le joueur y va, sinon vers la droite),
    /// en blocs, en `seconds` secondes
    pub(crate) fn launch(&mut self, dash: f32, leap: f32, side: f32, seconds: f32) {
        let (_, forward, right, _) = self.look_vectors();
        let seconds = seconds.max(0.1);
        let (direction, distance) = if side != 0.0 {
            (if self.move_left && !self.move_right { -right } else { right }, side.abs())
        } else {
            let distance = if leap != 0.0 { leap } else { dash };
            (forward * distance.signum(), distance.abs())
        };
        if distance != 0.0 {
            self.impulse = Some((direction, distance / seconds, seconds));
        }
        if (leap != 0.0 || side != 0.0) && !self.is_flying {
            // Assez d'élan vertical pour rester en l'air le temps du bond
            self.vertical_velocity = (GRAVITY * seconds * 0.5).max((2.0 * GRAVITY * 0.6).sqrt()) * self.block_height();
            self.is_grounded = false;
        }
    }

    /// Une compétence fait léviter le joueur : il monte de `height` blocs et flotte `duration`
    /// secondes, puis redescend sans se blesser
    pub(crate) fn hover(&mut self, height: f32, duration: f32) {
        if self.is_flying || self.is_dead {
            return;
        }
        let top = self.player_pos.length() + height.max(0.0) * self.block_height();
        let rise = height.max(0.0) * self.block_height() / HOVER_RISE_SECS;
        self.impulse = None;
        self.carried = Some(Carried::Hover { top, rise, left: duration.max(0.0) });
        self.is_grounded = false;
    }

    /// Une compétence tire le joueur vers `to` à `speed` blocs par seconde, jusqu'à `stop` blocs de
    /// lui ; avec `hoist`, il se hisse sur le rebord qui l'arrête (grappin)
    pub(crate) fn pull(&mut self, to: Vec3, speed: f32, stop: f32, hoist: bool) {
        if self.is_flying || self.is_dead || !to.is_finite() {
            return;
        }
        let h = self.block_height();
        self.impulse = None;
        self.carried = Some(Carried::Pull { to, speed: speed.max(0.1) * h, stop: stop.max(0.0) * h, hoist, left: PULL_MAX_SECS });
        self.is_grounded = false;
    }

    /// Le joueur porté avance d'une image ; la traction finie, il reprend pied (et se hisse sur un
    /// rebord), la lévitation finie, il redescend en douceur
    fn carry(&mut self, carried: Carried, dt: f32, generator: &PlanetWorldGenerator) {
        let h = self.block_height();
        match carried {
            Carried::Pull { to, speed, stop, hoist, left } => {
                let toward = to - self.player_pos;
                let distance = toward.length();
                let step = (speed * dt).min(distance - stop);
                let candidate = self.player_pos + toward / distance.max(1e-6) * step.max(0.0);
                let blocked = match &self.collider {
                    Some(collider) => body_blocked(collider, generator, candidate, GROUND_TOLERANCE),
                    None => false,
                };
                if !blocked {
                    self.player_pos = candidate;
                }
                let left = left - dt;
                if blocked || step <= 1e-4 || distance - step <= stop + 1e-3 || left <= 0.0 {
                    self.carried = None;
                    if hoist && self.player_pos.distance(to) <= HOIST_REACH * h {
                        self.hoist(to, generator);
                    }
                } else {
                    self.carried = Some(Carried::Pull { to, speed, stop, hoist, left });
                }
            }
            Carried::Hover { top, rise, left } => {
                let up = self.player_pos.normalize();
                let radius = self.player_pos.length();
                let next = (radius + rise * dt).min(top);
                let head_free = match &self.collider {
                    Some(collider) => !collider.any_solid(generator, &footprint(up * (next + self.hero_height * h), h)),
                    None => true,
                };
                if head_free {
                    self.player_pos = up * next;
                }
                let left = if next >= top || !head_free { left - dt } else { left };
                if left <= 0.0 {
                    self.carried = None;
                    self.soft_landing = true;
                } else {
                    self.carried = Some(Carried::Hover { top, rise, left });
                }
            }
        }
    }

    /// Au bout d'un grappin, arrêté contre un mur près de son point d'accroche `to` : le joueur se
    /// hisse sur le rebord s'il y trouve sa place, un peu plus haut et vers le mur
    fn hoist(&mut self, to: Vec3, generator: &PlanetWorldGenerator) {
        let Some(collider) = &self.collider else { return };
        let h = collider.block_height();
        let up = self.player_pos.normalize();
        let toward = to - self.player_pos;
        let flat = (toward - up * toward.dot(up)).normalize_or_zero();
        for lift in [0.6, 1.1, 1.6, 2.1] {
            for reach in [0.7, 1.0] {
                let candidate = self.player_pos + up * lift * h + flat * reach * h;
                let below = candidate - up * 0.3 * h;
                if !body_blocked(collider, generator, candidate, GROUND_TOLERANCE) && collider.any_solid(generator, &[below]) {
                    self.player_pos = candidate;
                    self.vertical_velocity = 0.0;
                    self.fall_peak = None;
                    return;
                }
            }
        }
    }

    /// Une compétence téléporte le joueur aux pieds `feet`, le regard vers `look`. Si la place est
    /// prise, il se pose sur la case libre la plus proche, à `TELEPORT_SLACK` blocs au plus ; sinon
    /// il reste où il est. Renvoie vrai s'il a bougé.
    pub(crate) fn skill_teleport(&mut self, feet: Vec3, look: Vec3, generator: &PlanetWorldGenerator) -> bool {
        if self.is_dead || !feet.is_finite() || feet.length() < 1.0 {
            return false;
        }
        let h = self.block_height();
        let spot = match &self.collider {
            Some(collider) => {
                let up = feet.normalize();
                let (east, north) = tangent_frame(up);
                let mut candidates = vec![feet];
                for ring in [0.5_f32, 1.0, 1.5, TELEPORT_SLACK] {
                    for k in 0..8 {
                        let angle = std::f32::consts::TAU * k as f32 / 8.0;
                        let side = (north * angle.cos() + east * angle.sin()) * ring * h;
                        candidates.push(feet + side);
                        candidates.push(feet + side + up * ring.min(1.0) * h);
                    }
                }
                candidates.into_iter().find(|&c| !body_blocked(collider, generator, c, GROUND_TOLERANCE))
            }
            None => Some(feet),
        };
        let Some(spot) = spot else { return false };
        self.player_pos = spot;
        self.impulse = None;
        self.carried = None;
        self.vertical_velocity = 0.0;
        self.is_grounded = false;
        self.fall_peak = None;
        self.soft_landing = true;
        self.look_toward(look);
        true
    }

    /// Garde la direction du regard d'avant le déplacement (`forward`, prise sous `from_up`) en la
    /// faisant glisser jusqu'à la position actuelle, sans rotation autour de la verticale. Sans ça,
    /// le cap (compté depuis le nord) resterait le même et le joueur ferait demi-tour en franchissant
    /// un pôle, ou pivoterait d'un coup en entrant dans la calotte où le nord est fixé.
    pub(in crate::camera) fn carry_heading(&mut self, from_up: Vec3, forward: Vec3) {
        let (up, east, north) = self.local_frame();
        if from_up == Vec3::ZERO || from_up.dot(up) < 0.0 || (up - from_up).length_squared() < 1e-14 {
            return;
        }
        let carried = glam::Quat::from_rotation_arc(from_up, up) * forward;
        let flat = carried - up * carried.dot(up);
        if flat.length_squared() > 1e-8 {
            self.player_yaw = flat.dot(east).atan2(flat.dot(north));
        }
    }

    /// Tourne le regard vers la direction `look` (repère du monde)
    pub(crate) fn look_toward(&mut self, look: Vec3) {
        let (up, east, north) = self.local_frame();
        let Some(look) = look.try_normalize() else { return };
        self.view_cuts += 1;
        let flat = look - up * look.dot(up);
        if flat.length_squared() > 1e-6 {
            self.player_yaw = flat.dot(east).atan2(flat.dot(north));
        }
        self.player_pitch = look.dot(up).clamp(-1.0, 1.0).asin().clamp(-85f32.to_radians(), 85f32.to_radians());
    }

    /// Le coup d'une bête repousse le joueur le long du sol dans `direction`, à `speed` blocs par
    /// seconde, avec un petit saut
    pub(crate) fn push(&mut self, direction: Vec3, speed: f32) {
        let up = self.player_pos.normalize_or_zero();
        let direction = (direction - up * direction.dot(up)).normalize_or_zero();
        if direction == Vec3::ZERO || speed <= 0.0 || self.is_dead {
            return;
        }
        self.impulse = Some((direction, speed, PUSH_SECONDS));
        if !self.is_flying && self.is_grounded {
            self.vertical_velocity = (2.0 * GRAVITY * PUSH_HOP).sqrt() * self.block_height();
            self.is_grounded = false;
        }
    }

    /// Bloc qui porte le joueur (sa matière donne le son des pas), ou l'eau quand il y a les pieds
    pub(crate) fn surface_block(&self, generator: &PlanetWorldGenerator) -> Option<BlockId> {
        let collider = self.collider.as_ref()?;
        let h = collider.block_height();
        let up = self.player_pos.normalize();
        let feet = collider.block_at(generator, self.player_pos + up * 0.3 * h);
        if feet == BlockId::WATER {
            return Some(feet);
        }
        Some(collider.block_at(generator, self.player_pos - up * 0.3 * h))
    }

    /// Un bloc au-dessus de la tête bouche le ciel (grotte, abri)
    pub(crate) fn sky_covered(&self, generator: &PlanetWorldGenerator) -> bool {
        let Some(collider) = &self.collider else { return false };
        let head = self.player_pos.length() + PLAYER_HEIGHT * collider.block_height();
        collider.column_top_radius(generator, self.player_pos) > head
    }
}

/// Le centre et les 4 coins de l'empreinte carrée du joueur autour du point `p`
pub(crate) fn footprint(p: Vec3, block_height: f32) -> [Vec3; 5] {
    let (east, north) = tangent_frame(p.normalize());
    let (e, n) = (east * PLAYER_HALF_WIDTH * block_height, north * PLAYER_HALF_WIDTH * block_height);
    [p, p + e + n, p + e - n, p - e + n, p - e - n]
}

/// Rayon du sol sous l'empreinte du joueur : le plus haut des sols de ses coins, au plus `step`
/// blocs au-dessus des pieds
pub(in crate::camera) fn footprint_ground(collider: &VoxelCollider, generator: &PlanetWorldGenerator, feet: Vec3, step: f32) -> f32 {
    footprint(feet, collider.block_height()).iter().map(|&p| collider.ground_radius(generator, p, step)).fold(f32::MIN, f32::max)
}

/// Le corps du joueur aux pieds `feet` touche une échelle (de ses pieds, ou juste dessous pour
/// la reprendre d'en haut, à sa tête) : la direction tangente des pieds vers sa plaque
pub(in crate::camera) fn ladder_contact(collider: &VoxelCollider, generator: &PlanetWorldGenerator, feet: Vec3) -> Option<Vec3> {
    let h = collider.block_height();
    let up = feet.normalize();
    let points: Vec<Vec3> = [-0.3, GROUND_TOLERANCE, 0.6, 1.2].iter().flat_map(|&height| footprint(feet + up * height * h, h)).collect();
    let plate = collider.climbable_at(generator, &points)?;
    let to = plate - feet;
    Some((to - up * to.dot(up)).normalize_or_zero())
}

/// Le corps du joueur, posé sur le sol qu'il trouverait aux pieds `feet`, entre dans un bloc solide
pub(in crate::camera) fn body_blocked(collider: &VoxelCollider, generator: &PlanetWorldGenerator, feet: Vec3, step: f32) -> bool {
    let h = collider.block_height();
    let up = feet.normalize();
    let base = feet.length().max(footprint_ground(collider, generator, feet, step));
    let points: Vec<Vec3> =
        [GROUND_TOLERANCE, 0.6, 1.2, PLAYER_HEIGHT].iter().flat_map(|&height| footprint(up * (base + height * h), h)).collect();
    collider.any_solid(generator, &points)
}
