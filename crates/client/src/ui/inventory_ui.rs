use super::*;

impl UiState {
    /// Écran des échanges : qui est l'habitant, ce qu'il dit, et chacun de ses échanges avec le
    /// bouton pour le faire (grisé s'il manque quelque chose)
    pub(in crate::ui) fn draw_trade_screen(&mut self, ctx: &egui::Context) {
        let Some(trade) = self.trade.as_ref() else { return };
        let card = trade.card.clone();
        let notice = trade.notice.clone();
        let mut done: Option<usize> = None;
        let mut close = false;
        let mut hovered: Option<(ItemId, Option<u16>)> = None;
        egui::Area::new(egui::Id::unique("trade_screen"))
            .order(egui::Order::Middle)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                crate::ui_skin::SkinFrame::panel().show(ui, |ui| {
                    ui.set_min_width(380.0_f32);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(&card.name).font(crate::ui_skin::title_font(20.0_f32)).color(GOLD_BRIGHT));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(SkinButton::new("Fermer").kind(ButtonKind::Secondary).small())
                                .on_hover_text("Fermer (Échap)")
                                .clicked()
                            {
                                close = true;
                            }
                        });
                    });
                    let who = [card.profession.as_str(), card.culture.as_str(), card.origin.as_str()]
                        .iter()
                        .filter(|s| !s.is_empty())
                        .copied()
                        .collect::<Vec<_>>()
                        .join(" · ");
                    ui.label(egui::RichText::new(who).size(12.0_f32).color(TEXT_DIM));
                    ui.add_space(6.0_f32);
                    ui.label(egui::RichText::new(format!("« {} »", card.greeting)).italics().color(egui::Color32::from_rgb(232, 220, 196)));
                    ui.add_space(8.0_f32);
                    if card.trades.is_empty() {
                        ui.label(egui::RichText::new("Il n'a rien à échanger.").size(12.0_f32).color(TEXT_DIM));
                    } else {
                        caption(ui, "ÉCHANGES");
                    }
                    for (index, offer) in card.trades.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(4.0_f32, 4.0_f32);
                            let mut slot = |ui: &mut egui::Ui, item: ItemId, count: u16| {
                                let size = egui::vec2(INVENTORY_SLOT_SIZE, INVENTORY_SLOT_SIZE);
                                let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
                                paint_slot(ui.painter(), &self.icons, rect, Some(ItemStack { item, count }), false, response.hovered());
                                if response.hovered() {
                                    hovered = Some((item, Some(count)));
                                }
                            };
                            for &(item, count) in &offer.give {
                                slot(ui, item, count);
                            }
                            ui.label(egui::RichText::new("»").size(22.0_f32).color(GOLD_BRIGHT));
                            slot(ui, offer.get.0, offer.get.1);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let can = self.inventory.can_trade(offer);
                                let button = ui.add_enabled(can, SkinButton::new("Échanger").kind(ButtonKind::Secondary).small());
                                if button.clicked() {
                                    done = Some(index);
                                }
                                if !can {
                                    button.on_disabled_hover_text("Il te manque de quoi payer");
                                }
                            });
                        });
                    }
                    if let Some(notice) = notice {
                        ui.add_space(4.0_f32);
                        ui.label(egui::RichText::new(notice).size(12.0_f32).color(TEXT_DIM));
                    }
                });
            });
        if let Some((item, count)) = hovered {
            show_tooltip_at_pointer(ctx, "trade_tip", |ui| item_tooltip(ui, item, count));
        }
        if let Some(index) = done {
            let offer = &card.trades[index];
            let notice = if self.inventory.trade(offer) {
                self.inventory.save();
                format!("Échangé : {} × {}", offer.get.0.name(), offer.get.1)
            } else {
                "Plus de place dans le sac.".to_string()
            };
            if let Some(t) = self.trade.as_mut() {
                t.notice = Some(notice);
            }
        }
        if close {
            self.trade = None;
        }
    }

    /// Écran d'inventaire : à gauche le héros entre ses huit cases d'équipement (tête, torse,
    /// jambes et pieds d'un côté, cape, amulette et anneaux de l'autre) et sa protection, au milieu
    /// le sac de 27 cases au-dessus de la barre d'objets, et à droite les recettes faisables ici (à
    /// la main, ou à l'établi ouvert). Clic gauche : prendre, poser, fusionner ou échanger une pile ;
    /// clic droit : prendre la moitié ou poser un exemplaire ; Maj + clic : porter ou ôter une
    /// pièce. Sur une recette, clic gauche : la faire une fois, clic droit : autant que possible.
    pub(in crate::ui) fn draw_inventory_screen(&mut self, ctx: &egui::Context) {
        use rpg_style::{
            BRASS, BRASS_BRIGHT, BRASS_DIM, CodexAccent, LEATHER_STITCH, LeatherSatchelFrame, OBSIDIAN_DEEP, PARCHMENT_BORDER,
            PARCHMENT_INK, PARCHMENT_INK_DIM, ParchmentLedgerFrame, RpgIcon, paint_diamond, paint_equipment_silhouette,
            paint_filigree_divider, paint_forged_equip_slot, paint_leather_pocket, paint_rpg_icon, rpg_badge,
        };

        let open_key = self.controls.action_key_label(Action::OpenInventory);
        let drop_key = self.controls.action_key_label(Action::DropItem);
        let shift = ctx.input(|i| i.modifiers.shift);
        // Ce que les cases ont reçu : des `Cell`, pour que la case se dessine depuis chaque colonne
        let clicked: std::cell::Cell<Option<(usize, bool)>> = std::cell::Cell::new(None);
        let quick: std::cell::Cell<Option<usize>> = std::cell::Cell::new(None);
        let hovered_empty: std::cell::Cell<Option<herocraft_common::EquipSlot>> = std::cell::Cell::new(None);
        let hovered_cell: std::cell::Cell<Option<(ItemId, Option<u16>)>> = std::cell::Cell::new(None);
        let hovered_slot: std::cell::Cell<Option<usize>> = std::cell::Cell::new(None);
        let mut crafted: Option<(usize, bool)> = None;
        // Créatif : objet pris dans le catalogue, et combien
        let taken: std::cell::Cell<Option<(ItemId, u16)>> = std::cell::Cell::new(None);
        let mut hovered: Option<(ItemId, Option<u16>)> = None;

        // Voile atmosphérique sur la couche de fond pour garder les bornes d'inventory_screen ajustées aux 3 panneaux
        ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("inventory_scrim"))).rect_filled(
            ctx.content_rect(),
            0.0_f32,
            egui::Color32::from_black_alpha(148),
        );

        let view_w = ctx.content_rect().width();
        let panel_scale = if view_w <= 1360.0_f32 { 2.0_f32 / 3.0_f32 } else { 0.85_f32 };
        let panel_gap = if view_w <= 1360.0_f32 { 10.0_f32 } else { 14.0_f32 };

        let screen = egui::Area::new(egui::Id::unique("inventory_screen"))
            .order(egui::Order::Middle)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                // Pile tenue à la souris : les cases d'équipement où elle se porte s'éclairent
                let held_kind = self.inventory.held().and_then(|s| s.item.equip_slot());
                let inventory = &self.inventory;
                let icons = &self.icons;

                let equip_cell = |ui: &mut egui::Ui, i: usize| {
                    let size = egui::vec2(INVENTORY_SLOT_SIZE, INVENTORY_SLOT_SIZE);
                    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
                    let stack = inventory.slot(i);
                    let kind = crate::inventory::equipment_kind(i);
                    let accepts = kind.is_some_and(|k| held_kind == Some(k));
                    paint_forged_equip_slot(ui.painter(), rect, response.hovered(), accepts);
                    if let Some(stack) = stack {
                        paint_stack(ui.painter(), icons, rect, stack);
                    } else if let Some(kind) = kind {
                        let sil_col = if accepts { GOLD_BRIGHT } else { BRASS_DIM.gamma_multiply(0.95_f32) };
                        paint_equipment_silhouette(ui.painter(), rect, kind, sil_col);
                    }
                    if response.hovered() {
                        hovered_cell.set(stack.map(|s| (s.item, Some(s.count))));
                        hovered_slot.set(Some(i));
                        if stack.is_none() {
                            hovered_empty.set(kind);
                        }
                    }
                    if response.clicked() && shift {
                        quick.set(Some(i));
                    } else if response.clicked() {
                        clicked.set(Some((i, false)));
                    } else if response.secondary_clicked() {
                        clicked.set(Some((i, true)));
                    }
                };

                let pocket_cell = |ui: &mut egui::Ui, i: usize, holster_key: Option<usize>| {
                    let size = egui::vec2(INVENTORY_SLOT_SIZE, INVENTORY_SLOT_SIZE);
                    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
                    let selected = i == inventory.selected();
                    let stack = inventory.slot(i);
                    paint_leather_pocket(ui.painter(), rect, selected, response.hovered(), holster_key);
                    if let Some(stack) = stack {
                        paint_stack(ui.painter(), icons, rect, stack);
                    }
                    if response.hovered() {
                        hovered_cell.set(stack.map(|s| (s.item, Some(s.count))));
                        hovered_slot.set(Some(i));
                    }
                    if response.clicked() && shift {
                        quick.set(Some(i));
                    } else if response.clicked() {
                        clicked.set(Some((i, false)));
                    } else if response.secondary_clicked() {
                        clicked.set(Some((i, true)));
                    }
                };

                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = panel_gap;

                    // 1. Panneau gauche : Équipement (bois cerclé de fer & alcôve du héros)
                    crate::ui_skin::SkinFrame::panel_scaled(panel_scale).show(ui, |ui| {
                        let equip_w = 2.0_f32 * INVENTORY_SLOT_SIZE + PORTRAIT_WIDTH + 12.0_f32;
                        ui.set_width(equip_w);
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new("Équipement").font(crate::ui_skin::title_font(19.0_f32)).color(GOLD_BRIGHT));
                            let (div_r, _) = ui.allocate_exact_size(egui::vec2(equip_w, 10.0_f32), egui::Sense::hover());
                            paint_filigree_divider(ui.painter(), div_r, CodexAccent::Brass);

                            let column_height = 4.0_f32 * INVENTORY_SLOT_SIZE + 3.0_f32 * 4.0_f32;
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(6.0_f32, 4.0_f32);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(4.0_f32, 4.0_f32);
                                    for i in 0..4 {
                                        equip_cell(ui, FIRST_EQUIPMENT + i);
                                    }
                                });

                                // Alcôve de bois sombre + lueur de torche derrière le héros habillé
                                let (well, _) = ui.allocate_exact_size(egui::vec2(PORTRAIT_WIDTH, column_height), egui::Sense::hover());
                                let p = ui.painter();
                                p.rect_filled(well, egui::CornerRadius::same(5), OBSIDIAN_DEEP);
                                for x_off in [22.0_f32, 44.0_f32, 68.0_f32, 90.0_f32] {
                                    let x = well.left() + x_off;
                                    p.line_segment(
                                        [egui::pos2(x, well.top() + 3.0), egui::pos2(x, well.bottom() - 3.0)],
                                        egui::Stroke::new(1.0_f32, egui::Color32::from_rgba_unmultiplied(96, 64, 34, 42)),
                                    );
                                }
                                p.circle_filled(
                                    egui::pos2(well.center().x, well.center().y - 12.0_f32),
                                    38.0_f32,
                                    egui::Color32::from_rgba_unmultiplied(214, 146, 52, 22),
                                );
                                // Socle de pierre sous les pieds du personnage
                                p.rect_filled(
                                    egui::Rect::from_center_size(
                                        egui::pos2(well.center().x, well.bottom() - 15.0_f32),
                                        egui::vec2(well.width() - 20.0_f32, 12.0_f32),
                                    ),
                                    egui::CornerRadius::same(6),
                                    egui::Color32::from_rgba_unmultiplied(88, 66, 42, 72),
                                );
                                p.rect_stroke(
                                    well,
                                    egui::CornerRadius::same(5),
                                    egui::Stroke::new(1.2_f32, BRASS_DIM),
                                    egui::StrokeKind::Inside,
                                );

                                match &self.legend {
                                    Some(legend) => {
                                        // Le héros dans l'armure qu'il porte, comme dans le monde
                                        let outfit = crate::equipment_models::Outfit::new(self.inventory.worn(), None);
                                        self.hero_portrait.paint_dressed(ui.painter(), well.shrink(4.0_f32), &legend.appearance, &outfit);
                                    }
                                    None => {
                                        ui.painter().text(
                                            well.center(),
                                            egui::Align2::CENTER_CENTER,
                                            "Héros\nsans légende",
                                            egui::FontId::proportional(11.0_f32),
                                            TEXT_DIM,
                                        );
                                    }
                                }

                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(4.0_f32, 4.0_f32);
                                    for i in 4..EQUIPMENT.len() {
                                        equip_cell(ui, FIRST_EQUIPMENT + i);
                                    }
                                });
                            });

                            ui.add_space(6.0_f32);
                            // Cartouche de statistiques encastré sous l'alcôve
                            egui::Frame::new()
                                .fill(OBSIDIAN_DEEP)
                                .stroke(egui::Stroke::new(1.0_f32, BRASS_DIM))
                                .corner_radius(egui::CornerRadius::same(4))
                                .inner_margin(egui::Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.set_width((equip_w - 18.0_f32).max(120.0_f32));
                                    if let Some(legend) = &self.legend {
                                        ui.label(
                                            egui::RichText::new(&legend.appearance.nom)
                                                .font(crate::ui_skin::title_font(14.5_f32))
                                                .color(GOLD_BRIGHT),
                                        );
                                    }
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 5.0_f32;
                                        let (sh_r, _) = ui.allocate_exact_size(egui::vec2(13.0_f32, 13.0_f32), egui::Sense::hover());
                                        paint_rpg_icon(ui.painter(), RpgIcon::Shield, sh_r, BRASS_BRIGHT);
                                        ui.label(egui::RichText::new("Protection").size(12.0_f32).color(TEXT_SOFT));
                                        ui.label(
                                            egui::RichText::new(inventory.protection().to_string())
                                                .size(12.5_f32)
                                                .strong()
                                                .color(GOLD_BRIGHT),
                                        );
                                        // La part des coups physiques que l'armure retire
                                        let kept = herocraft_common::armor_factor(inventory.protection() as f32);
                                        ui.label(
                                            egui::RichText::new(format!("−{:.0} % physique", (1.0 - kept) * 100.0))
                                                .size(10.5_f32)
                                                .color(TEXT_DIM),
                                        );
                                    });
                                    ui.label(egui::RichText::new("Maj + clic : porter / ôter").size(10.5_f32).color(TEXT_DIM));
                                });
                        });
                    });

                    // 2. Panneau central : Besace en cuir cousu + étuis de ceinture
                    ui.vertical(|ui| {
                        ui.add_space(22.0_f32);
                        LeatherSatchelFrame::new(crate::ui_skin::Margin { left: 16.0, right: 16.0, top: 14.0, bottom: 14.0 }).show(
                            ui,
                            |ui| {
                                let grid_w = 9.0_f32 * INVENTORY_SLOT_SIZE + 8.0_f32 * 4.0_f32;
                                let well_w = grid_w + 12.0_f32;
                                ui.set_width(well_w);
                                let used = (HOTBAR_SLOTS..HOTBAR_SLOTS + BAG_SLOTS).filter(|&i| inventory.slot(i).is_some()).count();

                                ui.horizontal(|ui| {
                                    ui.set_width(well_w);
                                    ui.label(egui::RichText::new("Sac").font(crate::ui_skin::title_font(19.0_f32)).color(GOLD_BRIGHT));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        rpg_badge(ui, &format!("Besace · {used}/{BAG_SLOTS}"), OBSIDIAN_DEEP, BRASS_DIM, LEATHER_STITCH);
                                    });
                                });
                                ui.add_space(4.0_f32);

                                // Compartiment de besace sombre en creux (3 × 9 poches)
                                egui::Frame::new()
                                    .fill(egui::Color32::from_rgb(26, 14, 7))
                                    .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(78, 44, 22)))
                                    .corner_radius(egui::CornerRadius::same(6))
                                    .inner_margin(egui::Margin::same(6))
                                    .show(ui, |ui| {
                                        for row in 0..BAG_SLOTS / HOTBAR_SLOTS {
                                            let start = HOTBAR_SLOTS + row * HOTBAR_SLOTS;
                                            ui.spacing_mut().item_spacing = egui::vec2(4.0_f32, 4.0_f32);
                                            ui.horizontal(|ui| {
                                                for i in start..start + HOTBAR_SLOTS {
                                                    pocket_cell(ui, i, None);
                                                }
                                            });
                                        }
                                    });

                                ui.add_space(6.0_f32);
                                // Séparateur CEINTURE
                                let (belt_div, _) = ui.allocate_exact_size(egui::vec2(well_w, 16.0_f32), egui::Sense::hover());
                                {
                                    let p = ui.painter();
                                    let y = belt_div.center().y;
                                    let txt = "CEINTURE";
                                    let galley = p.layout_no_wrap(txt.to_owned(), crate::ui_skin::strong_font(10.5_f32), LEATHER_STITCH);
                                    let half = galley.size().x * 0.5_f32 + 12.0_f32;
                                    let left_end = (belt_div.center().x - half).max(belt_div.left());
                                    let right_start = (belt_div.center().x + half).min(belt_div.right());
                                    let st = egui::Stroke::new(1.0_f32, BRASS_DIM);
                                    p.line_segment([egui::pos2(belt_div.left(), y), egui::pos2(left_end, y)], st);
                                    p.line_segment([egui::pos2(right_start, y), egui::pos2(belt_div.right(), y)], st);
                                    paint_diamond(p, egui::pos2(left_end, y), 2.5_f32, BRASS, egui::Stroke::NONE);
                                    paint_diamond(p, egui::pos2(right_start, y), 2.5_f32, BRASS, egui::Stroke::NONE);
                                    p.galley(belt_div.center() - galley.size() * 0.5_f32, galley, LEATHER_STITCH);
                                }
                                ui.add_space(2.0_f32);

                                // Bande de ceinture huilée (9 étuis numérotés 1..9)
                                egui::Frame::new()
                                    .fill(egui::Color32::from_rgb(66, 36, 18))
                                    .stroke(egui::Stroke::new(1.2_f32, BRASS_DIM))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::same(6))
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing = egui::vec2(4.0_f32, 4.0_f32);
                                        ui.horizontal(|ui| {
                                            for i in 0..HOTBAR_SLOTS {
                                                pocket_cell(ui, i, Some(i + 1));
                                            }
                                        });
                                    });

                                ui.add_space(4.0_f32);
                                egui::Frame::NONE.inner_margin(egui::Margin::symmetric(14, 0)).show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(format!(
                                                "Clic gauche : pile · Clic droit : moitié / un · Hors fenêtre ou [{drop_key}] : jeter"
                                            ))
                                            .size(10.5_f32)
                                            .color(LEATHER_STITCH.gamma_multiply(0.85_f32)),
                                        )
                                        .wrap(),
                                    );
                                });
                            },
                        );
                    });

                    // 3. Panneau droit : Grimoire en parchemin tissé (Fabrication ou Catalogue)
                    ParchmentLedgerFrame::new(crate::ui_skin::Margin { left: 18.0, right: 16.0, top: 14.0, bottom: 14.0 }).show(ui, |ui| {
                        let panel_w = crafting_panel::CRAFTING_WIDTH + 8.0_f32;
                        ui.set_width(panel_w);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.set_width(panel_w);
                                let heading = if self.rules.mode.has_item_catalog() {
                                    "Catalogue".to_string()
                                } else {
                                    match self.station {
                                        Some(at) => crafting().place_name(Some(at)).to_string(),
                                        None => "Fabrication".to_string(),
                                    }
                                };
                                ui.label(egui::RichText::new(heading).font(crate::ui_skin::title_font(19.0_f32)).color(PARCHMENT_INK));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(
                                        egui::RichText::new(format!("[{open_key}] · [Échap]")).size(11.0_f32).color(PARCHMENT_INK_DIM),
                                    );
                                });
                            });

                            // Filet d'encre et losange de cire/laiton
                            let (ink_div, _) = ui.allocate_exact_size(egui::vec2(panel_w, 8.0_f32), egui::Sense::hover());
                            {
                                let p = ui.painter();
                                let y = ink_div.center().y;
                                let cx = ink_div.center().x;
                                let st = egui::Stroke::new(1.0_f32, PARCHMENT_BORDER);
                                p.line_segment([egui::pos2(ink_div.left(), y), egui::pos2((cx - 8.0).max(ink_div.left()), y)], st);
                                p.line_segment([egui::pos2((cx + 8.0).min(ink_div.right()), y), egui::pos2(ink_div.right(), y)], st);
                                paint_diamond(p, egui::pos2(cx, y), 3.4_f32, BRASS, egui::Stroke::new(0.8_f32, PARCHMENT_INK));
                            }

                            if self.rules.mode.has_item_catalog() {
                                // Créatif : tous les objets du jeu, à la place de la fabrication
                                let search_frame = egui::Frame::new()
                                    .fill(egui::Color32::from_rgb(246, 237, 214))
                                    .stroke(egui::Stroke::new(1.0_f32, PARCHMENT_BORDER))
                                    .corner_radius(egui::CornerRadius::same(4))
                                    .inner_margin(egui::Margin::symmetric(6, 4))
                                    .show(ui, |ui| {
                                        ui.visuals_mut().override_text_color = Some(PARCHMENT_INK);
                                        ui.visuals_mut().widgets.inactive.fg_stroke.color = PARCHMENT_INK_DIM;
                                        ui.visuals_mut().text_cursor.stroke.color = PARCHMENT_INK;
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 5.0_f32;
                                            let (ic_r, _) = ui.allocate_exact_size(egui::vec2(12.0_f32, 12.0_f32), egui::Sense::hover());
                                            paint_rpg_icon(ui.painter(), RpgIcon::Search, ic_r, PARCHMENT_INK_DIM);
                                            ui.add(
                                                egui::TextEdit::singleline(&mut self.catalog_search)
                                                    .frame(egui::Frame::NONE)
                                                    .text_color(PARCHMENT_INK)
                                                    .hint_text(
                                                        egui::RichText::new("Rechercher dans le catalogue…").color(PARCHMENT_INK_DIM),
                                                    )
                                                    .desired_width((panel_w - 34.0_f32).max(120.0_f32)),
                                            )
                                        })
                                        .inner
                                    });
                                if search_frame.inner.has_focus() {
                                    ui.painter().rect_stroke(
                                        search_frame.response.rect,
                                        egui::CornerRadius::same(4),
                                        egui::Stroke::new(1.4_f32, BRASS),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                                ui.add_space(4.0_f32);
                                let search = self.catalog_search.trim().to_lowercase();
                                let shown: Vec<ItemId> = catalog_items()
                                    .into_iter()
                                    .filter(|item| search.is_empty() || item.name().to_lowercase().contains(&search))
                                    .collect();
                                egui::ScrollArea::vertical()
                                    .id_salt("creative_catalog")
                                    .max_height(6.0_f32 * (INVENTORY_SLOT_SIZE + 4.0_f32))
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing = egui::vec2(4.0_f32, 4.0_f32);
                                        for row in shown.chunks(CATALOG_COLUMNS) {
                                            ui.horizontal(|ui| {
                                                for &item in row {
                                                    let size = egui::vec2(INVENTORY_SLOT_SIZE, INVENTORY_SLOT_SIZE);
                                                    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
                                                    let stack = Some(ItemStack { item, count: 1 });
                                                    paint_forged_equip_slot(ui.painter(), rect, response.hovered(), false);
                                                    if let Some(stack) = stack {
                                                        paint_stack(ui.painter(), icons, rect, stack);
                                                    }
                                                    if response.hovered() {
                                                        hovered = Some((item, None));
                                                    }
                                                    if response.clicked() {
                                                        taken.set(Some((item, item.max_stack())));
                                                    } else if response.secondary_clicked() {
                                                        taken.set(Some((item, 1)));
                                                    }
                                                }
                                            });
                                        }
                                    });
                                ui.add_space(2.0_f32);
                                ui.label(
                                    egui::RichText::new("Clic gauche : une pile · Clic droit : un seul")
                                        .size(11.0_f32)
                                        .color(PARCHMENT_INK_DIM),
                                );
                            } else {
                                let place = match self.station {
                                    Some(at) => format!("{} ET À LA MAIN", crafting().place_name(Some(at)).to_uppercase()),
                                    None => "À LA MAIN".to_string(),
                                };
                                ui.label(egui::RichText::new(place).font(crate::ui_skin::strong_font(10.5_f32)).color(PARCHMENT_INK_DIM));
                                ui.add_space(2.0_f32);
                                self.crafting.draw(ui, &self.icons, &self.inventory, self.station, &mut crafted, &mut hovered);
                                ui.add_space(2.0_f32);
                                ui.label(
                                    egui::RichText::new("Clic gauche : une fois · Clic droit : autant que possible")
                                        .size(11.0_f32)
                                        .color(PARCHMENT_INK_DIM),
                                );
                            }
                        });
                    });
                });
            });
        if let Some((item, count)) = taken.get() {
            self.inventory.add_many(item, count);
        }

        // Pile tenue lâchée hors de l'écran d'inventaire : clic gauche, toute la pile tombe au sol ;
        // clic droit, un seul exemplaire
        if self.inventory.held().is_some() && clicked.get().is_none() {
            let (primary, secondary, pos) =
                ctx.input(|i| (i.pointer.primary_clicked(), i.pointer.secondary_clicked(), i.pointer.interact_pos()));
            let outside = pos.is_some_and(|p| !screen.response.rect.contains(p));
            if outside && (primary || secondary) {
                self.thrown.extend(self.inventory.throw_held(primary));
            }
        }
        self.hovered_slot = hovered_slot.get();
        if let Some(cell) = hovered_cell.get() {
            hovered = Some(cell);
        }
        match clicked.get() {
            Some((i, false)) => self.inventory.click(i),
            Some((i, true)) => self.inventory.click_secondary(i),
            None => {}
        }
        if let Some(i) = quick.get() {
            self.inventory.quick_move(i);
        }
        if let Some((index, all)) = crafted {
            let recipe = &crafting().recipes[index];
            // Autant que possible : jusqu'à une pile de ce que donne la recette
            let times = if all { (recipe.result.max_stack() / recipe.count).max(1) as u32 } else { 1 };
            self.inventory.craft_many(recipe, times);
        }

        // Pile tenue sous le curseur, sinon fiche de l'objet survolé
        if let Some(held) = self.inventory.held() {
            if let Some(pos) = ctx.pointer_latest_pos() {
                let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("held_stack")));
                let rect = egui::Rect::from_center_size(pos, egui::vec2(INVENTORY_SLOT_SIZE, INVENTORY_SLOT_SIZE));
                paint_stack(&painter, &self.icons, rect, held);
            }
        } else if let Some((item, count)) = hovered {
            show_tooltip_at_pointer(ctx, "inventory_tip", |ui| {
                item_tooltip(ui, item, count);
            });
        } else if let Some(kind) = hovered_empty.get() {
            show_tooltip_at_pointer(ctx, "inventory_tip", |ui| {
                ui.label(egui::RichText::new(kind.name()).strong().color(GOLD_BRIGHT));
                ui.label(egui::RichText::new("Rien de porté").size(11.0_f32).color(TEXT_DIM));
            });
        }
    }
}

/// Cases par rangée du catalogue du mode créatif
const CATALOG_COLUMNS: usize = 8;

/// Tout ce que le joueur peut tenir : les blocs, puis les objets
fn catalog_items() -> Vec<ItemId> {
    let blocks =
        blocks().iter().map(|s| ItemId::from(herocraft_common::BlockId(s.numeric_id))).filter(|&item| crate::inventory::can_hold(item));
    blocks.chain(items().iter().map(|s| s.item())).collect()
}

/// Case d'inventaire : fond, liseré (or si choisie) et pile éventuelle
pub(in crate::ui) fn paint_slot(
    painter: &egui::Painter,
    icons: &ItemIcons,
    rect: egui::Rect,
    stack: Option<ItemStack>,
    selected: bool,
    hovered: bool,
) {
    let skin = crate::ui_skin::skin(painter.ctx());
    let slice = if selected { crate::ui_skin::SLOT.with_tex(crate::ui_skin::Tex::SlotSelected) } else { crate::ui_skin::SLOT };
    // Coins de fer à l'échelle du dessin (trois pixels de texture pour un du dessin, ramenés à deux)
    crate::ui_skin::paint_slice(painter, &skin, slice, rect, 2.0_f32 / 3.0_f32, egui::Color32::WHITE);
    if hovered {
        painter.rect_filled(rect.shrink(4.0_f32), 0.0_f32, egui::Color32::from_white_alpha(22));
    }
    if let Some(stack) = stack {
        paint_stack(painter, icons, rect, stack);
    }
}

/// Pile : icône du bloc ou de l'objet et nombre en bas à droite
pub(in crate::ui) fn paint_stack(painter: &egui::Painter, icons: &ItemIcons, rect: egui::Rect, stack: ItemStack) {
    icons.paint(painter, rect, stack.item);
    if stack.count > 1 {
        let pos = rect.right_bottom() - egui::vec2(3.0_f32, 1.0_f32);
        let font = egui::FontId::proportional(12.0_f32);
        let text = stack.count.to_string();
        painter.text(pos + egui::vec2(1.0_f32, 1.0_f32), egui::Align2::RIGHT_BOTTOM, &text, font.clone(), egui::Color32::BLACK);
        painter.text(pos, egui::Align2::RIGHT_BOTTOM, text, font, egui::Color32::WHITE);
    }
}

/// Fiche d'un bloc ou d'un objet survolé : nom (et nombre), rubrique, description, caractéristiques
pub(in crate::ui) fn item_tooltip(ui: &mut egui::Ui, item: ItemId, count: Option<u16>) {
    ui.set_min_width(180.0_f32);
    let title = match count {
        Some(count) => format!("{} × {}", item.name(), count),
        None => item.name().to_string(),
    };
    ui.label(egui::RichText::new(title).strong().color(GOLD_BRIGHT));
    let (category, description, stats) = match item.block() {
        Some(block) => match blocks().get(block) {
            Some(sheet) => (sheet.category.as_str(), sheet.description.as_str(), None),
            None => ("", "", None),
        },
        None => match items().get(item) {
            Some(sheet) => (sheet.category.as_str(), sheet.description.as_str(), Some(&sheet.stats)),
            None => ("", "", None),
        },
    };
    if !category.is_empty() {
        ui.label(egui::RichText::new(category).size(11.0_f32).color(TEXT_DIM));
    }
    if let Some(kind) = item.equip_slot() {
        ui.label(egui::RichText::new(format!("Se porte : {}", kind.name())).size(11.0_f32).color(TEXT_SOFT));
    }
    if !description.is_empty() {
        ui.label(description);
    }
    for (name, value) in stats.into_iter().flatten() {
        ui.label(egui::RichText::new(format!("{name} : {value}")).size(12.0_f32).color(TEXT_SOFT));
    }
    if item.satiety().is_some() {
        ui.label(egui::RichText::new("Clic droit en main : manger").size(11.0_f32).color(TEXT_DIM));
    }
}
