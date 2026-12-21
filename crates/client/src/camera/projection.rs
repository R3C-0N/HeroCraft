use super::*;

impl OrbitCamera {
    /// Position 3D de l'œil de la caméra dans l'espace monde (garantie strictement au-dessus du sol)
    pub(crate) fn eye_position(&self) -> Vec3 {
        self.cinematic.map_or(self.effective_eye, |c| c.eye)
    }

    /// Point autour duquel le relief se détaille : l'œil du joueur, même quand une cinématique
    /// tient la caméra (la scène de papier, loin au-dessus, ne doit pas faire perdre le sol)
    pub(crate) fn lod_eye(&self) -> Vec3 {
        self.lod_focus.unwrap_or(self.effective_eye)
    }

    /// Matrice View-Projection avec FOV adaptatif selon le mode (FPS immersif -> Satellite téléobjectif)
    pub(crate) fn build_view_projection_matrix(&self) -> Mat4 {
        let v = self.view_setup();
        Mat4::perspective_rh(v.fov, self.aspect, v.near, self.z_far) * Mat4::look_at_rh(v.eye, v.target, v.up)
    }

    /// La même vue, l'œil à l'origine : sans la position de l'œil (~330 unités du centre de la
    /// planète), son inverse donne la direction de chaque point de l'écran sans perte de précision
    pub(crate) fn build_view_rotation_projection_matrix(&self) -> Mat4 {
        let v = self.view_setup();
        Mat4::perspective_rh(v.fov, self.aspect, v.near, self.z_far) * Mat4::look_at_rh(Vec3::ZERO, v.target - v.eye, v.up)
    }

    /// Œil, point visé, haut, champ de vision (avec son effet) et plan proche de la vue
    fn view_setup(&self) -> ViewSetup {
        if let Some(c) = self.cinematic {
            let shake = self.impact_offset((c.target - c.eye).normalize_or_zero(), c.up);
            return ViewSetup { eye: c.eye + shake, target: c.target + shake * 0.5, up: c.up, fov: c.fov * self.fov_factor(), near: 0.01 };
        }
        let eye = self.effective_eye;
        let (up, _, _, look_dir) = self.look_vectors();
        let eye_height = self.eye_height();
        let head = self.player_pos + up * eye_height;

        // Secousse d'une blessure et joueur mort couché : la vue tourne autour du regard
        let rolled_up = glam::Quat::from_axis_angle(look_dir, self.view_roll()) * up;
        let mut eye = eye;
        let (target, cam_up, fov, z_near) = if self.effective_distance <= 0.05 {
            // FPS : regard orienté selon le pitch/yaw du joueur ; mort, les yeux tombent au ras du sol
            let fall = self.death_fall * self.death_fall * (3.0 - 2.0 * self.death_fall);
            eye -= up * eye_height * 0.8 * fall;
            (eye + look_dir, rolled_up, 70.0_f32.to_radians(), 0.01_f32)
        } else if self.effective_distance <= self.base_radius {
            // TPS : regard centré sur la tête du joueur
            let t_fov = (self.effective_distance / self.base_radius).clamp(0.0, 1.0);
            let fov = (70.0 * (1.0 - t_fov) + 38.0 * t_fov).to_radians();
            (head, rolled_up, fov, 0.05_f32)
        } else {
            // Satellite / Orbite : transition douce de la cible vers le centre du monde (0,0,0)
            let t_orbit = ((self.effective_distance - self.base_radius) / (self.base_radius * 1.8)).clamp(0.0, 1.0);
            let target = head.lerp(Vec3::ZERO, t_orbit);
            let cam_up = up.lerp(Vec3::Y, t_orbit).normalize();
            let fov = (38.0 * (1.0 - t_orbit) + 22.0 * t_orbit).to_radians();
            (target, cam_up, fov, 0.1_f32)
        };

        // Secousse d'un coup porté : l'œil tremble plus que le point visé
        let shake = if self.effective_distance <= self.base_radius { self.impact_offset(look_dir, up) } else { Vec3::ZERO };
        ViewSetup { eye: eye + shake, target: target + shake * 0.5, up: cam_up, fov: fov * self.fov_factor(), near: z_near }
    }

    /// Réinitialise la caméra en vue satellite avec transition fluide
    pub(crate) fn reset(&mut self) {
        self.target_distance = self.base_radius * 6.6;
        self.orbit_yaw = 0.5;
        self.orbit_pitch = 0.35;
    }

    /// Rayon de visée du centre de l'écran (réticule) en jeu : origine à l'œil, direction du regard,
    /// et distance de l'œil à la tête du joueur (non nulle en troisième personne). `None` en vue
    /// satellite, où rien n'est visé.
    pub(crate) fn view_ray(&self) -> Option<(Vec3, Vec3, f32)> {
        if self.view_mode() == CameraViewMode::SatelliteOrbit {
            return None;
        }
        let (up, _, _, look_dir) = self.look_vectors();
        let scale = herocraft_world::block_scale(self.base_radius as f64) as f32;
        let head = self.player_pos + up * 0.065 * scale;
        Some((self.effective_eye, look_dir, (self.effective_eye - head).length()))
    }
}

/// Ce qui fait une vue de la caméra (`OrbitCamera::view_setup`)
struct ViewSetup {
    eye: Vec3,
    target: Vec3,
    up: Vec3,
    /// Champ de vision vertical, en radians
    fov: f32,
    near: f32,
}
