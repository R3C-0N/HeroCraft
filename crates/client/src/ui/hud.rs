use super::inventory_ui::paint_slot;
use super::*;

impl UiState {
    /// Barre d'objets en bas de l'écran : la case choisie est cerclée d'or, le nom de son bloc
    /// s'affiche au-dessus
    /// La consigne du tutoriel de la vision, en haut au centre, teintée du violet du Néant
    pub(in crate::ui) fn draw_vision_hint(&self, ctx: &egui::Context) {
        let Some(hint) = &self.vision_hint else { return };
        egui::Area::new(egui::Id::unique("vision_hint"))
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0_f32, 64.0_f32))
            .interactable(false)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(egui::Color32::from_rgba_unmultiplied(14, 4, 24, 205))
                    .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(140, 0, 255)))
                    .corner_radius(6.0_f32)
                    .inner_margin(egui::Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(560.0_f32);
                        ui.label(egui::RichText::new(hint).size(16.0_f32).color(egui::Color32::from_rgb(236, 222, 255)));
                    });
            });
    }

    pub(in crate::ui) fn draw_hotbar(&self, ctx: &egui::Context) {
        let screen = ctx.content_rect();
        let bottom = screen.bottom() - SCREEN_MARGIN;
        egui::Area::new(egui::Id::unique("hotbar"))
            .order(egui::Order::Background)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(egui::pos2(screen.center().x, bottom))
            .interactable(false)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    let selected = self.inventory.slot(self.inventory.selected());
                    let name = selected.map(|s| s.item.name()).unwrap_or("Main vide");
                    // Sur un fond clair (sable, neige), le nom reste lisible sur sa pastille sombre
                    let galley = ui.painter().layout_no_wrap(name.to_string(), egui::FontId::proportional(12.5_f32), TEXT_SOFT);
                    let (rect, _) = ui.allocate_exact_size(galley.size() + egui::vec2(16.0_f32, 4.0_f32), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 4.0_f32, egui::Color32::from_black_alpha(150));
                    ui.painter().galley(rect.min + egui::vec2(8.0_f32, 2.0_f32), galley, TEXT_SOFT);
                    hud_frame(crate::ui_skin::Margin::same(6.0_f32)).show(ui, |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(3.0_f32, 0.0_f32);
                        ui.horizontal(|ui| {
                            for i in 0..HOTBAR_SLOTS {
                                let (rect, _) =
                                    ui.allocate_exact_size(egui::vec2(HOTBAR_SLOT_SIZE, HOTBAR_SLOT_SIZE), egui::Sense::hover());
                                paint_slot(ui.painter(), &self.icons, rect, self.inventory.slot(i), i == self.inventory.selected(), false);
                                ui.painter().text(
                                    rect.left_top() + egui::vec2(4.0_f32, 2.0_f32),
                                    egui::Align2::LEFT_TOP,
                                    (i + 1).to_string(),
                                    egui::FontId::proportional(9.5_f32),
                                    TEXT_DIM,
                                );
                            }
                        });
                    });
                });
            });
    }

    /// Barre de compétences, à droite de la barre d'objets : l'icône de chaque case, sa touche,
    /// sa recharge qui se vide, grisée si elle ne peut pas partir ; au-dessus, le dernier refus
    /// Au-dessus de la barre d'objets : le chargeur de l'arbalète et son rechargement, la munition
    /// spéciale chargée ; sous le réticule, la jauge de l'arc bandé ou de la compétence chargée
    pub(in crate::ui) fn draw_weapon_hud(&self, ctx: &egui::Context) {
        let hud = &self.weapon_hud;
        let screen = ctx.content_rect();
        let mut parts: Vec<String> = Vec::new();
        if let Some((loaded, size, left, _)) = hud.magazine {
            let mut text = format!("Carreaux {loaded}/{size}");
            if left > 0.0 {
                text += &format!(" · recharge {left:.1} s");
            }
            parts.push(text);
        }
        if let Some((name, shots)) = &hud.special {
            parts.push(format!("{name} ×{shots}"));
        }
        if !parts.is_empty() {
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("weapon_hud")));
            let bottom = screen.bottom() - SCREEN_MARGIN - HOTBAR_SLOT_SIZE - 52.0_f32;
            let galley = painter.layout_no_wrap(parts.join("   "), egui::FontId::proportional(12.0_f32), TEXT_SOFT);
            let rect = egui::Rect::from_center_size(
                egui::pos2(screen.center().x, bottom - galley.size().y / 2.0_f32),
                galley.size() + egui::vec2(16.0_f32, 6.0_f32),
            );
            painter.rect_filled(rect, 4.0_f32, egui::Color32::from_black_alpha(150));
            painter.galley(rect.min + egui::vec2(8.0_f32, 3.0_f32), galley, TEXT_SOFT);
            // Le rechargement : une fine jauge sous le texte
            if let Some((_, _, left, total)) = hud.magazine.filter(|m| m.2 > 0.0 && m.3 > 0.0) {
                let done = (1.0 - left / total).clamp(0.0, 1.0);
                let bar =
                    egui::Rect::from_min_size(egui::pos2(rect.left(), rect.bottom() + 2.0_f32), egui::vec2(rect.width() * done, 3.0_f32));
                painter.rect_filled(bar, 1.0_f32, GOLD_BRIGHT);
            }
        }
        if let Some((label, progress, ready)) = &hud.charge {
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("charge_gauge")));
            let center = screen.center() + egui::vec2(0.0_f32, 28.0_f32);
            let back = egui::Rect::from_center_size(center, egui::vec2(90.0_f32, 6.0_f32));
            painter.rect_filled(back, 2.0_f32, egui::Color32::from_black_alpha(160));
            let fill = egui::Rect::from_min_size(back.min, egui::vec2(back.width() * progress.clamp(0.0, 1.0), back.height()));
            painter.rect_filled(fill, 2.0_f32, if *ready { GOLD_BRIGHT } else { egui::Color32::from_gray(150) });
            painter.text(
                back.center_bottom() + egui::vec2(0.0_f32, 3.0_f32),
                egui::Align2::CENTER_TOP,
                label,
                egui::FontId::proportional(11.0_f32),
                TEXT_SOFT,
            );
        }
    }

    pub(in crate::ui) fn draw_skill_bar(&self, ctx: &egui::Context) {
        use crate::skill_bar::SKILL_SLOTS;
        const SLOT_ACTIONS: [Action; SKILL_SLOTS] = [Action::Skill1, Action::Skill2, Action::Skill3, Action::Skill4, Action::Skill5];
        let screen = ctx.content_rect();
        let bottom = screen.bottom() - SCREEN_MARGIN;
        // Le bord droit de la barre d'objets, à l'image d'avant (une estimation à la première)
        let hotbar_right = ctx
            .memory(|m| m.area_rect(egui::Id::unique("hotbar")))
            .map_or(screen.center().x + (HOTBAR_SLOTS as f32 * (HOTBAR_SLOT_SIZE + 3.0_f32) + 12.0_f32) / 2.0_f32, |r| r.right());
        let catalog = herocraft_common::skills();
        egui::Area::new(egui::Id::unique("skill_bar"))
            .order(egui::Order::Background)
            .pivot(egui::Align2::LEFT_BOTTOM)
            .fixed_pos(egui::pos2(hotbar_right + 12.0_f32, bottom))
            .interactable(false)
            .show(ctx, |ui| {
                ui.vertical(|ui| {
                    let notice = self.skill_notice.as_ref().filter(|(_, at)| at.elapsed().as_secs_f32() < 2.5_f32);
                    let text = notice.map_or(String::new(), |(text, _)| text.clone());
                    let galley =
                        ui.painter().layout_no_wrap(text, egui::FontId::proportional(12.0_f32), egui::Color32::from_rgb(255, 170, 150));
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(galley.size().x + 16.0_f32, galley.size().y + 4.0_f32), egui::Sense::hover());
                    if notice.is_some() {
                        ui.painter().rect_filled(rect, 4.0_f32, egui::Color32::from_black_alpha(150));
                        ui.painter().galley(rect.min + egui::vec2(8.0_f32, 2.0_f32), galley, TEXT_SOFT);
                    }
                    hud_frame(crate::ui_skin::Margin::same(6.0_f32)).show(ui, |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(3.0_f32, 0.0_f32);
                        ui.horizontal(|ui| {
                            for (slot, action) in SLOT_ACTIONS.into_iter().enumerate() {
                                let (rect, _) =
                                    ui.allocate_exact_size(egui::vec2(HOTBAR_SLOT_SIZE, HOTBAR_SLOT_SIZE), egui::Sense::hover());
                                paint_slot(ui.painter(), &self.icons, rect, None, false, false);
                                if let Some(id) = self.skill_bar.get(slot) {
                                    let (left, total) = self.skill_cooldowns[slot];
                                    let mut blocked = catalog.cast_check(&self.player.stats, id, 0.0).is_some();
                                    // La Fusion montre le mélange qu'elle lancerait, grisé s'il n'est pas appris
                                    let mut face = id;
                                    if let Some((shown, locked)) =
                                        self.fusion_face.as_ref().filter(|_| catalog.get(id).is_some_and(|d| d.fusion.is_some()))
                                    {
                                        face = shown.as_str();
                                        blocked = *locked;
                                    }
                                    let icon = rect.shrink(4.0_f32);
                                    self.skill_icons.paint(ui.painter(), icon, face, blocked);
                                    if left > 0.0 && total > 0.0 {
                                        // Le voile descend à mesure que la recharge passe
                                        let part = (left / total).clamp(0.0, 1.0);
                                        let veil = egui::Rect::from_min_max(
                                            egui::pos2(icon.left(), icon.bottom() - icon.height() * part),
                                            icon.max,
                                        );
                                        ui.painter().rect_filled(veil, 0.0_f32, egui::Color32::from_black_alpha(160));
                                        let seconds = if left >= 1.0 { format!("{}", left.ceil() as u32) } else { format!("{left:.1}") };
                                        ui.painter().text(
                                            icon.center(),
                                            egui::Align2::CENTER_CENTER,
                                            seconds,
                                            egui::FontId::proportional(14.0_f32),
                                            egui::Color32::WHITE,
                                        );
                                    }
                                }
                                ui.painter().text(
                                    rect.left_top() + egui::vec2(4.0_f32, 2.0_f32),
                                    egui::Align2::LEFT_TOP,
                                    self.controls.action_key_label(action),
                                    egui::FontId::proportional(9.5_f32),
                                    GOLD_BRIGHT,
                                );
                            }
                        });
                    });
                });
            });
    }

    /// Écran de mort : voile sombre et rouge, cause de la mort, puis bouton de réapparition une
    /// fois le délai passé (Saut fait de même)
    pub(in crate::ui) fn draw_death_screen(&mut self, ctx: &egui::Context, action: &mut Option<UiAction>) {
        let Some(death) = self.player.death.clone() else { return };
        let fade = (death.at.elapsed().as_secs_f32() / 0.8_f32).min(1.0_f32);
        ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("death_backdrop"))).rect_filled(
            ctx.content_rect(),
            0.0_f32,
            egui::Color32::from_rgba_unmultiplied(60, 0, 0, (170.0_f32 * fade) as u8),
        );
        let wait = self.player.respawn_in().unwrap_or(0.0_f32);
        egui::Area::new(egui::Id::unique("death_screen"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0_f32, -30.0_f32))
            .show(ctx, |ui| {
                ui.set_opacity(fade);
                ui.vertical_centered(|ui| {
                    ui.label(egui::RichText::new("Vous êtes mort").font(crate::ui_skin::title_font(44.0_f32)).color(DANGER));
                    ui.add_space(4.0_f32);
                    ui.label(egui::RichText::new(&death.cause).size(16.0_f32).color(TEXT_SOFT));
                    ui.add_space(24.0_f32);
                    let label = if wait > 0.0_f32 { format!("Réapparaître ({:.0})", wait.ceil()) } else { "Réapparaître".to_string() };
                    let button = SkinButton::new(egui::RichText::new(label).size(18.0_f32)).min_size(egui::vec2(220.0_f32, 48.0_f32));
                    if ui.add_enabled(wait <= 0.0_f32, button).clicked() {
                        *action = Some(UiAction::Respawn);
                    }
                });
            });
    }

    /// HUD du personnage : classe, niveau, expérience et jauges de vie, de mana, d'endurance et de
    /// satiété
    pub(in crate::ui) fn draw_vitals_hud(&mut self, ctx: &egui::Context) {
        let stats = &self.player.stats;
        // Blessure : éclair rouge sur tout l'écran et bords rougis qui s'estompent
        let mut flash = 0.0_f32;
        if let Some(hurt) = self.player.hurt_at {
            let t = hurt.elapsed().as_secs_f32() / HURT_FLASH_SECS;
            if t < 1.0_f32 {
                flash = (1.0_f32 - t).powf(1.5_f32) * (0.5_f32 + 0.5_f32 * self.player.hurt_strength);
            }
        }
        // Vie basse : les bords battent comme un cœur
        let hp_fraction = stats.hp / stats.max_hp.max(1.0_f32);
        let mut pulse = 0.0_f32;
        if hp_fraction < LOW_HP_FRACTION && !self.player.is_dead() {
            let beat = 0.6_f32 + 0.4_f32 * (ctx.input(|i| i.time) as f32 * 5.0_f32).sin();
            pulse = (1.0_f32 - hp_fraction / LOW_HP_FRACTION) * 0.7_f32 * beat;
        }
        let vignette = flash.max(pulse);
        if vignette > 0.0_f32 {
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("hurt_flash")));
            painter.rect_filled(ctx.content_rect(), 0.0_f32, egui::Color32::from_rgba_unmultiplied(200, 20, 20, (70.0_f32 * flash) as u8));
            painter.add(red_vignette(ctx.content_rect(), (220.0_f32 * vignette) as u8));
        }

        let screen = ctx.content_rect();
        // Classe, niveau et expérience en bas à gauche
        egui::Area::new(egui::Id::unique("class_hud"))
            .order(egui::Order::Background)
            .pivot(egui::Align2::LEFT_BOTTOM)
            .fixed_pos(egui::pos2(SCREEN_MARGIN, screen.bottom() - SCREEN_MARGIN))
            .interactable(false)
            .show(ctx, |ui| {
                hud_frame(crate::ui_skin::Margin::symmetric(12.0_f32, 8.0_f32)).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0_f32, 4.0_f32);
                    if let Some(legend) = &self.legend {
                        ui.label(egui::RichText::new(&legend.appearance.nom).size(15.0_f32).strong().color(TEXT_SOFT));
                    }
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(stats.class.label()).strong().color(GOLD_BRIGHT));
                        ui.label(egui::RichText::new(format!("Niv. {}", stats.level)).color(TEXT_SOFT));
                        // Points en attente : rappel de la touche de la roue
                        if stats.skill_points > 0 {
                            let key = self.controls.action_key_label(Action::OpenSkills);
                            ui.label(egui::RichText::new(format!("+{} pt [{key}]", stats.skill_points)).size(11.0_f32).color(GOLD_BRIGHT));
                        }
                    });
                    let next = stats.exp_for_next_level();
                    gauge(ui, 120.0_f32, 6.0_f32, stats.experience as f32 / next.max(1) as f32, GOLD, None);
                    ui.label(egui::RichText::new(format!("{} / {} XP", stats.experience, next)).size(11.0_f32).color(TEXT_DIM));
                });
            });

        // Vie, mana et endurance empilées en bas à droite, sans cadre
        egui::Area::new(egui::Id::unique("vitals_hud"))
            .order(egui::Order::Background)
            .pivot(egui::Align2::RIGHT_BOTTOM)
            .fixed_pos(egui::pos2(screen.right() - SCREEN_MARGIN, screen.bottom() - SCREEN_MARGIN))
            .interactable(false)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(0.0_f32, 5.0_f32);
                // Faim : la jauge de satiété clignote quand le ventre crie famine
                let hunger = stats.hunger();
                let satiety_color = match hunger {
                    Hunger::Fed => SATIETY_COLOR,
                    Hunger::Hungry | Hunger::Starving => {
                        let speed = if hunger == Hunger::Starving { 6.0_f32 } else { 3.0_f32 };
                        let blink = 0.5_f32 + 0.5_f32 * (ctx.input(|i| i.time) as f32 * speed).sin();
                        lerp_color(SATIETY_COLOR, egui::Color32::from_rgb(235, 70, 40), blink)
                    }
                };
                let gauges = [
                    ("Vie", stats.hp, stats.max_hp, egui::Color32::from_rgb(200, 45, 45)),
                    ("Mana", stats.mana, stats.max_mana, egui::Color32::from_rgb(55, 105, 220)),
                    ("Endurance", stats.stamina, stats.max_stamina, egui::Color32::from_rgb(70, 175, 70)),
                    ("Satiété", stats.satiety, stats.max_satiety, satiety_color),
                ];
                for (name, value, max, color) in gauges {
                    let text = format!("{name}  {:.0} / {:.0}", value.max(0.0_f32).ceil(), max);
                    gauge(ui, GAUGE_WIDTH, 16.0_f32, value / max.max(1.0_f32), color, Some(&text));
                }
                if hunger != Hunger::Fed && !self.player.is_dead() {
                    let warning = if hunger == Hunger::Starving { "Vous mourez de faim" } else { "Vous avez faim" };
                    ui.label(egui::RichText::new(warning).size(12.0_f32).color(egui::Color32::from_rgb(240, 150, 110)));
                }
                // États du moment : étourdi, ralenti, invisible, avec le temps qui reste
                if !self.player.is_dead() {
                    let states = [
                        (stats.is_stunned(), format!("Étourdi  {:.0} s", stats.stun_time.ceil()), egui::Color32::from_rgb(240, 200, 80)),
                        (
                            stats.slow > 0.0_f32 && stats.slow_time > 0.0_f32,
                            format!("Ralenti {:.0} %  {:.0} s", stats.slow * 100.0_f32, stats.slow_time.ceil()),
                            egui::Color32::from_rgb(130, 180, 240),
                        ),
                        (
                            stats.is_invisible(),
                            format!("Invisible  {:.0} s", stats.invisible_time.ceil()),
                            egui::Color32::from_rgb(190, 160, 240),
                        ),
                    ];
                    for (active, text, color) in states {
                        if active {
                            ui.label(egui::RichText::new(text).size(12.0_f32).strong().color(color));
                        }
                    }
                }
            });
    }

    /// Compteur FPS en haut à droite, seul élément permanent de l'écran
    pub(in crate::ui) fn draw_status_hud(&self, ctx: &egui::Context) {
        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::unique("top_right_hud"))
            .pivot(egui::Align2::RIGHT_TOP)
            .fixed_pos(egui::pos2(screen.right() - SCREEN_MARGIN, SCREEN_MARGIN))
            .interactable(false)
            .show(ctx, |ui| {
                hud_frame(crate::ui_skin::Margin::symmetric(12.0_f32, 8.0_f32)).show(ui, |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    let fps_color = if self.current_fps >= 55 {
                        egui::Color32::from_rgb(80, 220, 100)
                    } else if self.current_fps >= 30 {
                        egui::Color32::from_rgb(240, 190, 50)
                    } else {
                        egui::Color32::from_rgb(240, 80, 80)
                    };
                    ui.label(egui::RichText::new(format!("{} FPS", self.current_fps)).strong().color(fps_color));
                    // Le compteur est une moyenne : un gel d'une seconde y passe presque inaperçu
                    if let Some((ms, _)) = self.hitch.filter(|(_, at)| at.elapsed().as_secs_f32() < HITCH_DISPLAY_SECS) {
                        ui.label(
                            egui::RichText::new(format!("à-coup {ms:.0} ms")).size(11.0_f32).color(egui::Color32::from_rgb(240, 80, 80)),
                        );
                    }
                });
            });
    }
}

/// Couleur entre `a` (t = 0) et `b` (t = 1)
pub(in crate::ui) fn lerp_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t.clamp(0.0_f32, 1.0_f32)).round() as u8;
    egui::Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

/// Jauge horizontale remplie à `fraction`, avec son texte centré
pub(in crate::ui) fn gauge(ui: &mut egui::Ui, width: f32, height: f32, fraction: f32, color: egui::Color32, text: Option<&str>) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let painter = ui.painter();
    let rounding = egui::CornerRadius::ZERO;
    painter.rect_filled(rect, rounding, egui::Color32::from_rgba_premultiplied(23, 13, 8, 210));
    let fraction = if fraction.is_finite() { fraction.clamp(0.0_f32, 1.0_f32) } else { 0.0_f32 };
    if fraction > 0.0_f32 {
        let filled = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width() * fraction, rect.height()));
        painter.rect_filled(filled, rounding, color);
    }
    // Liseré de bois clair puis bord sombre, comme les cadres de l'ancien HUD
    painter.rect_stroke(rect, rounding, egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(92, 65, 45)), egui::StrokeKind::Middle);
    painter.rect_stroke(
        rect.expand(1.0_f32),
        rounding,
        egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(23, 13, 8)),
        egui::StrokeKind::Middle,
    );
    if let Some(text) = text {
        let font = egui::FontId::proportional(11.5_f32);
        painter.text(
            rect.center() + egui::vec2(1.0_f32, 1.0_f32),
            egui::Align2::CENTER_CENTER,
            text,
            font.clone(),
            egui::Color32::from_black_alpha(200),
        );
        painter.text(rect.center(), egui::Align2::CENTER_CENTER, text, font, egui::Color32::WHITE);
    }
}

/// Bords de l'écran rougis (opacité `alpha` au bord, nulle vers le centre)
pub(in crate::ui) fn red_vignette(screen: egui::Rect, alpha: u8) -> egui::Shape {
    let edge = egui::Color32::from_rgba_unmultiplied(170, 0, 0, alpha);
    let clear = egui::Color32::from_rgba_unmultiplied(170, 0, 0, 0);
    let inner = screen.shrink2(screen.size() * 0.3_f32);
    let mut mesh = egui::Mesh::default();
    for (pos, color) in [
        (screen.left_top(), edge),
        (screen.right_top(), edge),
        (screen.right_bottom(), edge),
        (screen.left_bottom(), edge),
        (inner.left_top(), clear),
        (inner.right_top(), clear),
        (inner.right_bottom(), clear),
        (inner.left_bottom(), clear),
    ] {
        mesh.colored_vertex(pos, color);
    }
    // Un trapèze par bord, entre le cadre de l'écran et le rectangle intérieur transparent
    for k in 0..4_u32 {
        let next = (k + 1) % 4;
        mesh.add_triangle(k, next, 4 + next);
        mesh.add_triangle(k, 4 + next, 4 + k);
    }
    egui::Shape::mesh(mesh)
}

/// Cadre commun des panneaux du HUD : bois sombre à liseré, comme les bulles de l'ancien jeu
/// Ce que l'affichage montre de l'arme en main
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct WeaponHud {
    /// Arbalète : carreaux prêts, contenance, rechargement restant et total (secondes)
    pub magazine: Option<(u8, u8, f32, f32)>,
    /// Munition spéciale chargée : nom de la compétence, tirs restants
    pub special: Option<(String, u32)>,
    /// Arc bandé ou compétence chargée : ce qu'on charge, avancement (0 à 1), assez pour partir
    pub charge: Option<(String, f32, bool)>,
}
