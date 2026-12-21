//! Les outils de diagnostic (`crate::diagnostic`) branchés sur la partie : enregistrement des
//! entrées, lecture des séquences et des parcours, rafales de captures, détecteurs.

use super::*;
use crate::diagnostic::burst::{self, Burst};
use crate::diagnostic::replay::{Mode, Playback, Tick};
use crate::diagnostic::{self, InputEvent, Pose};
use winit::keyboard::{Key, NativeKey};

impl App {
    /// Un événement de la fenêtre passe d'abord ici : il est enregistré, ou avalé pendant une
    /// lecture (le joueur ne joue pas pendant qu'on rejoue ; Échap arrête la lecture). Rend vrai si
    /// l'événement ne doit pas aller plus loin.
    pub(super) fn diag_window_event(&mut self, event: &WindowEvent) -> bool {
        let replaying = self.diag.replaying();
        let recorded = match event {
            WindowEvent::KeyboardInput { event: KeyEvent { state, physical_key: PhysicalKey::Code(code), repeat, .. }, .. } => {
                let pressed = *state == ElementState::Pressed;
                if replaying
                    && pressed
                    && *code == KeyCode::Escape
                    && let Some(p) = self.diag.playback.as_mut()
                {
                    p.stop = true;
                }
                Some(InputEvent::Key { code: *code, pressed, repeat: *repeat })
            }
            WindowEvent::MouseInput { state, button, .. } => {
                diagnostic::button_index(*button).map(|button| InputEvent::Mouse { button, pressed: *state == ElementState::Pressed })
            }
            WindowEvent::MouseWheel { delta, .. } => Some(match delta {
                MouseScrollDelta::LineDelta(_, y) => InputEvent::Wheel { y: *y, pixels: false },
                MouseScrollDelta::PixelDelta(p) => InputEvent::Wheel { y: p.y as f32, pixels: true },
            }),
            WindowEvent::ModifiersChanged(m) => Some(InputEvent::Modifiers { bits: m.state().bits() }),
            // Le curseur et la perte du focus ne sont pas rejoués, mais ne doivent pas déranger la lecture
            WindowEvent::CursorMoved { .. } | WindowEvent::Focused(false) => None,
            _ => return false,
        };
        if replaying {
            return true;
        }
        if let Some(event) = recorded {
            self.diag.recorder.push(event);
        }
        false
    }

    /// Mouvement brut de la souris : enregistré, ou avalé pendant une lecture
    pub(super) fn diag_motion(&mut self, delta: (f64, f64)) -> bool {
        if self.diag.replaying() {
            return true;
        }
        self.diag.recorder.push(InputEvent::Motion { dx: delta.0 as f32, dy: delta.1 as f32 });
        false
    }

    /// Début d'une image : lecture (pose de départ, entrées rejouées, durée imposée), sauvegarde
    /// demandée (F10), rafales. Rend la durée de l'image pour la simulation.
    pub(super) fn diag_begin_frame(&mut self, dt: f32, event_loop: &EventLoopTarget) -> f32 {
        self.diag.cut = false;
        if self.diag.quit_pending && self.diag.bursts.is_empty() {
            // Lancement par `--quitter-apres` : les images et planches en cours d'écriture d'abord
            crate::capture::wait_idle(std::time::Duration::from_secs(120));
            self.diag.quit_pending = false;
            self.close(event_loop);
            return dt;
        }
        self.start_launch_playback(event_loop);
        if std::mem::take(&mut self.diag.save_requested) {
            match self.save_replay(None) {
                Ok(dir) => self.ui_state.chat.info(format!("Last {:.0} s saved in {}", diagnostic::recorder::SAVE_SECS, dir.display())),
                Err(e) => self.ui_state.chat.error(format!("Replay not saved: {e:#}")),
            }
        }
        if std::mem::take(&mut self.diag.burst_requested) {
            let b = Burst::named(None, burst::DEFAULT_IMAGES, burst::DEFAULT_EVERY, false);
            self.ui_state.chat.info(format!("Burst: {} frames, one every {}…", burst::DEFAULT_IMAGES, burst::DEFAULT_EVERY));
            self.diag.bursts.push(b);
        }

        let mut dt = dt;
        let tick = self.diag.playback.as_mut().map(|p| p.tick(dt));
        match tick {
            None => {}
            Some(Tick::Prepare) => {
                if let Some(start) = self.diag.playback.as_ref().and_then(|p| p.start) {
                    start.apply(&mut self.camera, &self.generator, true);
                    self.state.simulated_time = start.sky_time;
                }
                self.window_focused = true;
                self.diag.cut = true;
            }
            Some(Tick::Play { dt: recorded, events, first }) => {
                // En mode `poses`, l'heure du ciel est celle de chaque pose enregistrée
                if self.diag.playback.as_ref().is_some_and(|p| p.mode == Mode::Inputs) {
                    self.diag.sky_clock = Some((self.state.simulated_time, dt, recorded));
                }
                dt = recorded;
                self.window_focused = true;
                if first {
                    self.diag.cut = true;
                    let frame = self.diag.sentinel.frame();
                    if let Some(p) = self.diag.playback.as_mut() {
                        p.sentinel_frame = frame;
                        if let Some(start) = p.start {
                            self.modifiers = ModifiersState::from_bits_truncate(start.modifiers);
                        }
                        if let Some(every) = p.every {
                            let images = (p.len() as u32).div_ceil(every.max(1)).min(burst::MAX_IMAGES);
                            self.diag.bursts.push(Burst::new(p.out_dir.join("images"), images, every, false));
                        }
                    }
                }
                for event in events {
                    self.inject(event);
                }
            }
            Some(Tick::Done) => self.finish_playback(),
        }

        // Rafales : la planche et le GIF sont demandés une image après la dernière capture, qui
        // n'est envoyée au fil des captures qu'au rendu de son image
        let mut i = 0;
        while i < self.diag.bursts.len() {
            if self.diag.bursts[i].done() {
                let dir = self.diag.bursts.remove(i).finish();
                self.ui_state.chat.info(format!("Burst saved in {} (planche.png, anim.gif)", dir.display()));
                continue;
            }
            if let Some(request) = self.diag.bursts[i].on_frame(dt) {
                self.state.capture_requests.push(request);
            }
            i += 1;
        }
        dt
    }

    /// Une entrée rejouée, comme si elle venait de la fenêtre
    fn inject(&mut self, event: InputEvent) {
        let state = |pressed: bool| if pressed { ElementState::Pressed } else { ElementState::Released };
        match event {
            // Les touches des outils eux-mêmes ne se rejouent pas (la séquence finit par F10)
            InputEvent::Key { code: KeyCode::F8 | KeyCode::F10 | KeyCode::F12, .. } => {}
            InputEvent::Key { code, pressed, repeat } => {
                self.keyboard_input(state(pressed), code, &Key::Unidentified(NativeKey::Unidentified), repeat);
            }
            InputEvent::Mouse { button, pressed } => self.mouse_input(state(pressed), diagnostic::button_of(button)),
            InputEvent::Motion { dx, dy } => self.mouse_motion((dx as f64, dy as f64)),
            InputEvent::Wheel { y, pixels } => self.mouse_wheel(if pixels {
                MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, y as f64))
            } else {
                MouseScrollDelta::LineDelta(0.0, y)
            }),
            InputEvent::Modifiers { bits } => self.modifiers = ModifiersState::from_bits_truncate(bits),
            InputEvent::Chat { line } => self.ui_state.chat.inject(line),
            InputEvent::Look { yaw, pitch } => {
                if !self.cinematics.is_playing() && self.camera.cinematic.is_none() {
                    self.camera.look(yaw, pitch);
                    self.diag.look_input += yaw.abs() + pitch.abs();
                }
            }
            InputEvent::SetLook { yaw, pitch } => {
                self.camera.player_yaw = yaw;
                self.camera.player_pitch = pitch.clamp(-1.48, 1.48);
                self.camera.sync_orbit_to_ground();
                self.diag.cut = true;
            }
            InputEvent::Capture { name, ui } => {
                let dir = self.diag.playback.as_ref().map(|p| p.out_dir.clone()).unwrap_or_default();
                let path = dir.join(format!("{}.png", diagnostic::clean_name(&name)));
                self.diag.playback_captures.push(path.clone());
                self.state.capture_requests.push(crate::capture::CaptureRequest { path, with_ui: ui });
            }
            InputEvent::Burst { images, every, name, ui } => {
                let dir = self.diag.playback.as_ref().map(|p| p.out_dir.clone()).unwrap_or_default();
                self.diag.bursts.push(Burst::new(dir.join(diagnostic::clean_name(&name)), images, every, ui));
            }
        }
    }

    /// Après la physique du joueur : en mode `poses`, la caméra reprend la pose enregistrée
    pub(super) fn diag_after_player(&mut self) {
        let Some(pose) = self.diag.playback.as_ref().filter(|p| p.mode == Mode::Poses && p.playing()).and_then(|p| p.expected_pose())
        else {
            return;
        };
        pose.apply(&mut self.camera, &self.generator, false);
        self.state.simulated_time = pose.sky_time;
    }

    /// Fin d'une image : détecteurs, enregistrement de la pose, écart de la lecture
    pub(super) fn diag_end_frame(&mut self, dt: f32, record: &benchmark::FrameRecord) {
        let block = herocraft_world::BlockGeometry::new(self.camera.base_radius as f64).block_height as f32;
        let view_mode = self.camera.view_mode();
        let cuts = self.camera.view_cuts;
        let ui = &self.ui_state;
        let elsewhere = ui.in_main_menu || self.void_creator.is_some() || self.bench.is_some() || self.skill_bench.is_some();
        let expected_cut = self.diag.cut
            || cuts != self.diag.last_view_cuts
            || elsewhere
            || self.camera.cinematic.is_some()
            || self.cinematics.is_playing()
            || self.ultimate_cam.is_some()
            || self.is_dragging
            || ui.player.is_dead();
        self.diag.last_view_cuts = cuts;
        let eye = self.camera.eye_position();
        let eye_in_block = !elsewhere
            && view_mode != crate::camera::CameraViewMode::SatelliteOrbit
            && self.camera.cinematic.is_none()
            && self.camera.collider.as_ref().is_some_and(|c| c.any_solid(&self.generator, &[eye]));
        let view_proj = self.camera.build_view_projection_matrix();
        // Les quatre coins du plan de coupe proche (profondeur 0 de wgpu), un à un
        let near_in_block = if !elsewhere
            && view_mode == crate::camera::CameraViewMode::FirstPerson
            && self.camera.cinematic.is_none()
            && let Some(c) = self.camera.collider.as_ref()
        {
            let inv = view_proj.as_dmat4().inverse();
            [(-1.0, 1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)].iter().enumerate().fold(0u8, |bits, (i, &(x, y))| {
                let p = inv * glam::DVec4::new(x, y, 0.0, 1.0);
                let corner = (p.truncate() / p.w).as_vec3();
                if c.any_solid(&self.generator, &[corner]) { bits | 1 << i } else { bits }
            })
        } else {
            0
        };
        let frame_ms = record.total().as_secs_f32() * 1000.0;
        let view = diagnostic::sentinel::FrameView {
            dt,
            frame_ms,
            slowest: if frame_ms >= 25.0 { record.describe() } else { String::new() },
            eye,
            player_pos: self.camera.player_pos,
            view_proj,
            look_input: std::mem::take(&mut self.diag.look_input),
            expected_cut,
            at_rest: self.camera.at_rest() && !ui.is_settings_open,
            eye_in_block,
            near_in_block,
            block,
            view_mode,
            audio: herocraft_audio::probe::take_counts(),
        };
        self.diag.sentinel.check(&view);
        // Le ciel au temps de la lecture, pas au temps réel (une machine lente le ferait filer)
        if let Some((before, real, played)) = self.diag.sky_clock.take()
            && real > 0.0
        {
            self.state.simulated_time = before + (self.state.simulated_time - before) * (played / real);
        }
        let pose = Pose::of(&self.camera, self.state.simulated_time, self.modifiers, self.cursor_captured);
        self.diag.recorder.end_frame(dt, pose);
        if let Some(p) = self.diag.playback.as_mut() {
            p.measure(self.camera.player_pos, block);
        }
        for notice in self.diag.sentinel.take_notices() {
            self.ui_state.chat.error(notice);
        }
        if let Some(kind) = self.diag.sentinel.take_auto_save()
            && !self.diag.replaying()
        {
            match self.save_replay(Some(&diagnostic::dated(&format!("auto-{}", kind.name())))) {
                Ok(dir) => self.ui_state.chat.info(format!("Detector {} : replay saved in {}", kind.name(), dir.display())),
                Err(e) => log::warn!("Séquence automatique non écrite : {e:#}"),
            }
        }
    }

    /// Écrit les 10 dernières secondes dans `replays/<nom>/` : la séquence (`replay.json`), les
    /// signalements des détecteurs (`anomalies.jsonl`) et un mot d'explication (`lisezmoi.txt`)
    pub(super) fn save_replay(&mut self, name: Option<&str>) -> anyhow::Result<std::path::PathBuf> {
        let (start, frames) =
            self.diag.recorder.last(diagnostic::recorder::SAVE_SECS).ok_or_else(|| anyhow::anyhow!("nothing recorded yet"))?;
        let seconds: f32 = frames.iter().map(|f| f.dt).sum();
        let base = herocraft_common::paths::data_path(diagnostic::REPLAYS_DIR);
        let name = name.map_or_else(|| diagnostic::dated("bug"), diagnostic::clean_name);
        let mut dir = base.join(&name);
        let mut n = 2;
        while dir.exists() {
            dir = base.join(format!("{name}-{n}"));
            n += 1;
        }
        std::fs::create_dir_all(&dir)?;
        let header = diagnostic::ReplayHeader {
            version: diagnostic::REPLAY_VERSION,
            seed: self.current_seed,
            created: diagnostic::now_secs(),
            start,
            weather_forced: self.client_weather.model.forced,
            video: format!("{:?}", self.ui_state.video_settings),
            online: self.net.is_some(),
            frames: frames.len(),
            seconds,
        };
        let file = diagnostic::ReplayFile { header, frames };
        herocraft_common::fs_util::atomic_write(dir.join("replay.json"), file.to_text()?)?;
        let anomalies = self.diag.sentinel.recent(seconds);
        let lines: Vec<String> = anomalies.iter().filter_map(|a| serde_json::to_string(a).ok()).collect();
        std::fs::write(dir.join("anomalies.jsonl"), lines.join("\n") + if lines.is_empty() { "" } else { "\n" })?;
        let mut readme = format!(
            "Séquence de {seconds:.1} s ({} images), planète #{}, enregistrée en {}.\n\
             Rejouer : /replay play {name}   (ou herocraft_client --replay {name})\n\
             Rejouer avec une capture toutes les 2 images : /replay play {name} rafale 2\n\n",
            file.header.frames,
            self.current_seed,
            if self.net.is_some() { "ligne (les autres joueurs et les créatures ne seront pas rejoués)" } else { "solo" },
        );
        if anomalies.is_empty() {
            readme.push_str("Détecteurs : rien à signaler pendant ces secondes.\n");
        } else {
            readme.push_str("Détecteurs (secondes depuis le début de la séquence) :\n");
            for a in &anomalies {
                readme.push_str(&format!("  {:>5.2} s  {:<16} {}\n", a.t, a.kind.name(), a.detail));
            }
        }
        std::fs::write(dir.join("lisezmoi.txt"), readme)?;
        info!("Séquence enregistrée : {} ({} images, {} signalements).", dir.display(), file.header.frames, anomalies.len());
        Ok(dir)
    }

    /// La lecture demandée au lancement (`--replay`, `--parcours`), une fois le joueur en jeu
    fn start_launch_playback(&mut self, event_loop: &EventLoopTarget) {
        let ready = !self.ui_state.in_main_menu
            && self.void_creator.is_none()
            && !self.cinematics.is_playing()
            && self.ui_state.legend.is_some()
            && !self.diag.replaying();
        if !ready {
            return;
        }
        let Some(request) = self.diag.launch.take() else { return };
        let mut opts: Vec<String> = Vec::new();
        if request.inputs {
            opts.push("entrees".into());
        }
        if let Some(every) = request.every {
            opts.extend(["rafale".into(), every.to_string()]);
        }
        if request.quit {
            opts.push("quitter".into());
        }
        let opts: Vec<&str> = opts.iter().map(String::as_str).collect();
        let result = match (&request.replay, &request.parcours) {
            (Some(name), _) => self.start_replay(name, &opts),
            (None, Some(name)) => self.start_parcours(name, &opts),
            (None, None) => return,
        };
        match result {
            Ok(message) => {
                info!("{message}");
                self.ui_state.chat.info(message);
            }
            Err(e) => {
                log::error!("Lecture impossible : {e}");
                self.ui_state.chat.error(e);
                if request.quit {
                    self.close(event_loop);
                }
            }
        }
    }

    /// Options d'une lecture : `entrees`, `poses`, `rafale [N]`, `quitter`
    fn playback_options(playback: &mut Playback, opts: &[&str]) {
        for (i, &opt) in opts.iter().enumerate() {
            match opt {
                "entrees" | "inputs" => playback.mode = Mode::Inputs,
                "poses" => playback.mode = Mode::Poses,
                "rafale" | "burst" => {
                    playback.every = Some(opts.get(i + 1).and_then(|n| n.parse().ok()).unwrap_or(1));
                }
                "quitter" | "quit" => playback.quit_at_end = true,
                _ => {}
            }
        }
    }

    fn start_replay(&mut self, name: &str, opts: &[&str]) -> Result<String, String> {
        if self.diag.replaying() {
            return Err("A replay is already running (/replay stop)".into());
        }
        let path = diagnostic::replay_path(name);
        let mut playback = Playback::from_replay(&path, Mode::Poses).map_err(|e| format!("Replay \"{name}\" unreadable: {e:#}"))?;
        if let Some(seed) = playback.seed.filter(|&s| s != self.current_seed) {
            return Err(format!("\"{name}\" was recorded on planet #{seed}: restart the game with --replay {name}"));
        }
        Self::playback_options(&mut playback, opts);
        Ok(self.begin_playback(playback))
    }

    fn start_parcours(&mut self, name: &str, opts: &[&str]) -> Result<String, String> {
        if self.diag.replaying() {
            return Err("A replay is already running (/replay stop)".into());
        }
        let path = diagnostic::parcours::parcours_path(name)
            .ok_or_else(|| format!("Unknown parcours \"{name}\" (available: {})", diagnostic::parcours::list().join(", ")))?;
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{} : {e}", path.display()))?;
        let parcours = diagnostic::parcours::parse(name, &text, &self.ui_state.controls)?;
        // Écrit pour une autre planète : il se joue quand même (les parcours se téléportent), mais
        // les images ne se comparent qu'à graine égale
        let other_planet = parcours.seed.filter(|&s| s != self.current_seed);
        let mut playback = Playback::from_parcours(parcours);
        Self::playback_options(&mut playback, opts);
        let message = self.begin_playback(playback);
        Ok(match other_planet {
            Some(seed) => format!("{message} (written for planet #{seed}, this is #{})", self.current_seed),
            None => message,
        })
    }

    fn begin_playback(&mut self, mut playback: Playback) -> String {
        if let Some(forced) = playback.weather_forced {
            playback.weather_before = Some(self.client_weather.model.forced);
            self.client_weather.model.forced = forced;
        }
        self.camera.release_inputs();
        self.zoom_modifier_held = false;
        self.diag.recorder.paused = true;
        self.diag.playback_captures.clear();
        let message = format!(
            "Replaying \"{}\": {} frames, {} mode, Esc to stop",
            playback.name,
            playback.len(),
            if playback.mode == Mode::Poses { "poses" } else { "inputs" }
        );
        self.diag.playback = Some(playback);
        message
    }

    /// Fin de la lecture : rapport, temps d'avant remis, et l'enregistrement repart de zéro
    fn finish_playback(&mut self) {
        let Some(playback) = self.diag.playback.take() else { return };
        self.camera.release_inputs();
        self.zoom_modifier_held = false;
        if let Some(before) = playback.weather_before {
            self.client_weather.model.forced = before;
        }
        let anomalies = self.diag.sentinel.since_frame(playback.sentinel_frame);
        let captures = std::mem::take(&mut self.diag.playback_captures);
        let report = playback.report(&anomalies, &captures);
        let written = std::fs::create_dir_all(&playback.out_dir).and_then(|_| {
            std::fs::write(playback.out_dir.join("rapport.txt"), &report)?;
            let lines: Vec<String> = anomalies.iter().filter_map(|a| serde_json::to_string(a).ok()).collect();
            std::fs::write(playback.out_dir.join("anomalies.jsonl"), lines.join("\n"))
        });
        if let Err(e) = written {
            log::warn!("Rapport de lecture non écrit dans {} : {e}", playback.out_dir.display());
        }
        info!("{}", report.trim_end().replace('\n', " | "));
        self.ui_state.chat.info(playback.summary(anomalies.len()));
        self.diag.recorder.clear();
        self.diag.recorder.paused = false;
        if playback.quit_at_end {
            self.diag.quit_pending = true;
        }
    }

    /// `/replay`, `/burst`, `/parcours`, `/detect`
    pub(super) fn diag_command(&mut self, line: &str) {
        self.ui_state.chat.echo(line);
        let words: Vec<&str> = line.split_whitespace().collect();
        let result: Result<String, String> = match words.as_slice() {
            ["/replay"] | ["/replay", "list"] => Ok(list_dirs(&herocraft_common::paths::data_path(diagnostic::REPLAYS_DIR), "replays")),
            ["/replay", "save", rest @ ..] => {
                self.save_replay(rest.first().copied()).map(|dir| format!("Saved in {}", dir.display())).map_err(|e| format!("{e:#}"))
            }
            ["/replay", "play", name, opts @ ..] => self.start_replay(name, opts),
            ["/replay", "stop"] => match self.diag.playback.as_mut() {
                Some(p) => {
                    p.stop = true;
                    Ok("Stopping the replay".into())
                }
                None => Err("No replay running".into()),
            },
            ["/burst" | "/rafale", args @ ..] => {
                let numbers: Vec<u32> = args.iter().filter_map(|a| a.parse().ok()).collect();
                let ui = args.iter().any(|a| a.eq_ignore_ascii_case("ui"));
                let name = args.iter().find(|a| a.parse::<u32>().is_err() && !a.eq_ignore_ascii_case("ui")).copied();
                let images = numbers.first().copied().unwrap_or(burst::DEFAULT_IMAGES);
                let every = numbers.get(1).copied().unwrap_or(burst::DEFAULT_EVERY);
                let b = Burst::named(name, images, every, ui);
                let message = format!("Burst: {images} frames, one every {every}, in {}", b.dir.display());
                self.diag.bursts.push(b);
                Ok(message)
            }
            ["/parcours"] => Ok(format!("Parcours: {}", diagnostic::parcours::list().join(", "))),
            ["/parcours", name, opts @ ..] => self.start_parcours(name, opts),
            ["/detect"] => Ok(self.diag.sentinel.status()),
            ["/detect", "on" | "off"] => {
                self.diag.sentinel.off = words[1] == "off";
                Ok(self.diag.sentinel.status())
            }
            ["/detect", "chat", "on" | "off"] => {
                self.diag.sentinel.chat = words[2] == "on";
                Ok(self.diag.sentinel.status())
            }
            ["/detect", "auto", "on" | "off"] => {
                self.diag.sentinel.auto = words[2] == "on";
                Ok(self.diag.sentinel.status())
            }
            // Un effet coupé ou remis pour la suite de la partie : trouver lequel cause un défaut
            ["/reglage", effect, state @ ("on" | "off")] => {
                let on = *state == "on";
                let ui = &mut self.ui_state;
                let setting = match *effect {
                    "bloom" => Some(&mut ui.post_settings.bloom_enabled),
                    "msaa" => Some(&mut ui.video_settings.msaa),
                    "ombres" => Some(&mut ui.shadow_settings.enabled),
                    "ombres_nuages" => Some(&mut ui.shadow_settings.cloud_shadows),
                    "rayons" => Some(&mut ui.atmosphere_settings.god_rays),
                    _ => None,
                };
                match setting {
                    Some(s) => {
                        *s = on;
                        Ok(format!("{effect}: {state}"))
                    }
                    None => Err(format!("Unknown effect « {effect} » (bloom, msaa, ombres, ombres_nuages, rayons)")),
                }
            }
            _ => Err("Usage: /replay [list|save [name]|play <name> [inputs] [burst N]|stop], /burst [frames] [every] [name] [ui], \
                      /parcours [name], /detect [on|off|chat on|off|auto on|off], \
                      /reglage <bloom|msaa|ombres|ombres_nuages|rayons> <on|off>"
                .into()),
        };
        match result {
            Ok(text) => self.ui_state.chat.info(text),
            Err(text) => self.ui_state.chat.error(text),
        }
    }
}

/// Les derniers dossiers de `dir`, du plus récent au plus ancien
fn list_dirs(dir: &std::path::Path, what: &str) -> String {
    let mut entries: Vec<(std::time::SystemTime, String)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| (e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), e.file_name().to_string_lossy().into_owned()))
        .collect();
    entries.sort_by_key(|e| std::cmp::Reverse(e.0));
    if entries.is_empty() {
        return format!("No {what} yet (F10 saves the last 10 s)");
    }
    let names: Vec<String> = entries.into_iter().take(10).map(|(_, n)| n).collect();
    format!("Last {what}: {}", names.join(", "))
}
