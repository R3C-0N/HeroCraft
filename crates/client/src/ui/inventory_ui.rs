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
        let screen = egui::Area::new(egui::Id::unique("inventory_screen"))
            .order(egui::Order::Middle)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                crate::ui_skin::SkinFrame::panel().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let title = match self.station {
                            Some(at) => crafting().place_name(Some(at)).to_string(),
                            None => "Inventaire".to_string(),
                        };
                        ui.label(egui::RichText::new(title).font(crate::ui_skin::title_font(20.0_f32)).color(GOLD_BRIGHT));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(egui::RichText::new(format!("[{}] ou [Échap] pour fermer", open_key)).size(11.0_f32).color(TEXT_DIM));
                        });
                    });
                    ui.add_space(4.0_f32);
                    // Pile tenue à la souris : les cases d'équipement où elle se porte s'éclairent
                    let held_kind = self.inventory.held().and_then(|s| s.item.equip_slot());
                    let inventory = &self.inventory;
                    let icons = &self.icons;
                    // Une case cliquable de l'inventaire, quelle qu'elle soit
                    let cell = |ui: &mut egui::Ui, i: usize| {
                        let size = egui::vec2(INVENTORY_SLOT_SIZE, INVENTORY_SLOT_SIZE);
                        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
                        let selected = i == inventory.selected();
                        let stack = inventory.slot(i);
                        let kind = crate::inventory::equipment_kind(i);
                        paint_slot(ui.painter(), icons, rect, stack, selected, response.hovered());
                        if let Some(kind) = kind {
                            paint_equipment_placeholder(ui.painter(), rect, kind, stack.is_none(), held_kind == Some(kind));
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
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            caption(ui, "ÉQUIPEMENT");
                            let column_height = 4.0_f32 * INVENTORY_SLOT_SIZE + 3.0_f32 * 4.0_f32;
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(6.0_f32, 4.0_f32);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(4.0_f32, 4.0_f32);
                                    for i in 0..4 {
                                        cell(ui, FIRST_EQUIPMENT + i);
                                    }
                                });
                                let (well, _) = ui.allocate_exact_size(egui::vec2(PORTRAIT_WIDTH, column_height), egui::Sense::hover());
                                ui.painter().rect_filled(well, 4.0_f32, egui::Color32::from_black_alpha(90));
                                ui.painter().rect_stroke(
                                    well,
                                    4.0_f32,
                                    egui::Stroke::new(1.0_f32, egui::Color32::from_white_alpha(18)),
                                    egui::StrokeKind::Middle,
                                );
                                match &self.legend {
                                    Some(legend) => {
                                        // Le héros dans l'armure qu'il porte, comme dans le monde
                                        let outfit = crate::equipment_models::Outfit::new(self.inventory.worn(), None);
                                        self.hero_portrait.paint_dressed(ui.painter(), well.shrink(4.0_f32), &legend.appearance, &outfit)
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
                                        cell(ui, FIRST_EQUIPMENT + i);
                                    }
                                });
                            });
                            ui.add_space(4.0_f32);
                            if let Some(legend) = &self.legend {
                                ui.label(
                                    egui::RichText::new(&legend.appearance.nom)
                                        .font(crate::ui_skin::title_font(15.0_f32))
                                        .color(GOLD_BRIGHT),
                                );
                            }
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("Protection").size(12.5_f32).color(TEXT_SOFT));
                                ui.label(
                                    egui::RichText::new(inventory.protection().to_string()).size(12.5_f32).strong().color(GOLD_BRIGHT),
                                );
                                // La part des coups physiques que l'armure retire
                                let kept = herocraft_common::armor_factor(inventory.protection() as f32);
                                ui.label(
                                    egui::RichText::new(format!("−{:.0} % physique", (1.0 - kept) * 100.0)).size(11.0_f32).color(TEXT_DIM),
                                );
                            });
                            ui.label(egui::RichText::new("Maj + clic : porter / ôter").size(11.0_f32).color(TEXT_DIM));
                        });
                        ui.add_space(10.0_f32);
                        ui.vertical(|ui| {
                            let slot_row = |ui: &mut egui::Ui, range: std::ops::Range<usize>| {
                                ui.spacing_mut().item_spacing = egui::vec2(4.0_f32, 4.0_f32);
                                ui.horizontal(|ui| {
                                    for i in range {
                                        cell(ui, i);
                                    }
                                });
                            };
                            caption(ui, "SAC");
                            for row in 0..BAG_SLOTS / HOTBAR_SLOTS {
                                let start = HOTBAR_SLOTS + row * HOTBAR_SLOTS;
                                slot_row(ui, start..start + HOTBAR_SLOTS);
                            }
                            ui.add_space(6.0_f32);
                            caption(ui, "BARRE D'OBJETS");
                            slot_row(ui, 0..HOTBAR_SLOTS);
                            ui.add_space(2.0_f32);
                            ui.label(
                                egui::RichText::new(format!(
                                    "Clic gauche : prendre / poser une pile · Clic droit : moitié / un seul · Hors de la fenêtre ou [{drop_key}] : jeter (Ctrl : la pile)"
                                ))
                                .size(11.0_f32)
                                .color(TEXT_DIM),
                            );
                        });
                        ui.add_space(10.0_f32);
                        if self.rules.mode.has_item_catalog() {
                            // Créatif : tous les objets du jeu, à la place de la fabrication
                            ui.vertical(|ui| {
                                caption(ui, "CATALOGUE");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.catalog_search)
                                        .hint_text("Rechercher…")
                                        .desired_width(CATALOG_COLUMNS as f32 * (INVENTORY_SLOT_SIZE + 4.0_f32)),
                                );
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
                                                    paint_slot(ui.painter(), icons, rect, stack, false, response.hovered());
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
                                    egui::RichText::new("Clic gauche : une pile · Clic droit : un seul").size(11.0_f32).color(TEXT_DIM),
                                );
                            });
                        } else {
                        ui.vertical(|ui| {
                            let place = match self.station {
                                Some(at) => format!("FABRICATION · {} ET À LA MAIN", crafting().place_name(Some(at)).to_uppercase()),
                                None => "FABRICATION À LA MAIN".to_string(),
                            };
                            caption(ui, &place);
                            self.crafting.draw(ui, &self.icons, &self.inventory, self.station, &mut crafted, &mut hovered);
                            ui.add_space(2.0_f32);
                            ui.label(
                                egui::RichText::new("Clic gauche : une fois · Clic droit : autant que possible")
                                    .size(11.0_f32)
                                    .color(TEXT_DIM),
                            );
                        });
                        }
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

/// Case d'équipement : vide, le nom de ce qui s'y porte, en clair ; un liseré d'or quand la pile
/// tenue à la souris peut s'y poser
pub(in crate::ui) fn paint_equipment_placeholder(
    painter: &egui::Painter,
    rect: egui::Rect,
    kind: herocraft_common::EquipSlot,
    empty: bool,
    accepts_held: bool,
) {
    if accepts_held {
        painter.rect_stroke(rect.shrink(3.0_f32), 2.0_f32, egui::Stroke::new(1.5_f32, GOLD_BRIGHT), egui::StrokeKind::Middle);
    }
    if empty {
        let color = if accepts_held { GOLD_BRIGHT } else { TEXT_DIM.gamma_multiply(0.75_f32) };
        // Le nom tient entre les coins de fer de la case : « Amulette » se resserre
        let room = rect.width() - 12.0_f32;
        let mut galley = painter.layout_no_wrap(kind.name().to_string(), egui::FontId::proportional(8.5_f32), color);
        if galley.size().x > room {
            galley = painter.layout_no_wrap(kind.name().to_string(), egui::FontId::proportional(8.5_f32 * room / galley.size().x), color);
        }
        painter.galley(rect.center() - galley.size() / 2.0_f32, galley, color);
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
