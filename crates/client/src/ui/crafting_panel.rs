use super::inventory_ui::paint_stack;
use super::*;

/// Onglet du panneau de fabrication : la rubrique de ce que fabrique la recette
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(in crate::ui) enum CraftTab {
    All,
    Weapons,
    Armor,
    Tools,
    Cooking,
    Materials,
    Building,
}

impl CraftTab {
    pub(in crate::ui) const ALL: [CraftTab; 7] =
        [CraftTab::All, CraftTab::Weapons, CraftTab::Armor, CraftTab::Tools, CraftTab::Cooking, CraftTab::Materials, CraftTab::Building];

    pub(in crate::ui) fn label(self) -> &'static str {
        match self {
            CraftTab::All => "Tout",
            CraftTab::Weapons => "Armes",
            CraftTab::Armor => "Armures",
            CraftTab::Tools => "Outils",
            CraftTab::Cooking => "Cuisine",
            CraftTab::Materials => "Matériaux",
            CraftTab::Building => "Construction",
        }
    }

    /// Onglet d'une recette, d'après la rubrique de la fiche de ce qu'elle fabrique
    pub(in crate::ui) fn of(recipe: &Recipe) -> CraftTab {
        let category = match recipe.result.block() {
            Some(block) => blocks().get(block).map(|s| s.category.as_str()),
            None => items().get(recipe.result).map(|s| s.category.as_str()),
        };
        match category.unwrap_or_default() {
            "Armes" => CraftTab::Weapons,
            "Armures" => CraftTab::Armor,
            "Outils" => CraftTab::Tools,
            "Plats" | "Nourriture" | "Récoltes" => CraftTab::Cooking,
            "Matériaux" => CraftTab::Materials,
            _ => CraftTab::Building,
        }
    }

    /// Les recettes de l'onglet se rangent par palier (armes, armures, outils)
    pub(in crate::ui) fn has_tiers(self) -> bool {
        matches!(self, CraftTab::Weapons | CraftTab::Armor | CraftTab::Tools)
    }
}

/// Paliers, du premier au dernier : début de l'identifiant de ce qui est fabriqué, et nom affiché
pub(in crate::ui) const TIERS: [(&[&str], &str); 11] = [
    (&["wooden", "plank", "log", "wicker"], "Bois"),
    (&["bone", "hide"], "Os et peau"),
    (&["flint"], "Silex"),
    (&["copper"], "Cuivre"),
    (&["bronze"], "Bronze"),
    (&["iron"], "Fer"),
    (&["steel"], "Acier"),
    (&["mithril"], "Mithril"),
    (&["orichalcum"], "Orichalque"),
    (&["adamantine"], "Adamantine"),
    (&["etherium"], "Étherium"),
];

/// Rang du palier d'une recette dans `TIERS` (`TIERS.len()` : sans palier connu)
pub(in crate::ui) fn tier_of(recipe: &Recipe) -> usize {
    let id = match recipe.result.block() {
        Some(block) => blocks().get(block).map(|s| s.id.as_str()),
        None => items().get(recipe.result).map(|s| s.id.as_str()),
    }
    .unwrap_or_default();
    TIERS.iter().position(|(prefixes, _)| prefixes.iter().any(|p| id.starts_with(p))).unwrap_or(TIERS.len())
}

/// Texte sans accents ni majuscules, pour la recherche
pub(in crate::ui) fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'œ' => 'o',
            c => c,
        })
        .collect()
}

/// Une section du panneau : un palier, ou une rubrique dans l'onglet Tout
pub(in crate::ui) struct CraftSection {
    pub title: String,
    /// Recettes (rangs dans `crafting().recipes`) et nombre de fois faisables
    pub recipes: Vec<(usize, u32)>,
}

impl CraftSection {
    pub(in crate::ui) fn craftable(&self) -> usize {
        self.recipes.iter().filter(|&&(_, times)| times > 0).count()
    }
}

/// Panneau de fabrication de l'écran d'inventaire : les recettes faisables là où se tient le joueur
/// (à la main, ou à l'établi ouvert), en onglets par rubrique et en sections par palier, celles
/// qu'il peut faire d'abord, avec une recherche par nom
#[derive(Default)]
pub(crate) struct CraftingPanel {
    pub search: String,
    /// Ne montrer que les recettes dont l'inventaire a tous les ingrédients
    pub only_craftable: bool,
    /// Onglet ouvert, retenu pour chaque établi (`None` : à la main)
    pub(in crate::ui) tabs: HashMap<Option<usize>, CraftTab>,
    /// Sections ouvertes ou refermées à la main (sinon : ouvertes s'il y a de quoi faire)
    pub(in crate::ui) folded: HashMap<(CraftTab, String), bool>,
}

impl CraftingPanel {
    /// Onglet ouvert là où se tient le joueur
    pub(in crate::ui) fn tab(&self, at: Option<StationAt>) -> CraftTab {
        self.tabs.get(&at.map(|a| a.station)).copied().unwrap_or(CraftTab::All)
    }

    pub(in crate::ui) fn set_tab(&mut self, at: Option<StationAt>, tab: CraftTab) {
        self.tabs.insert(at.map(|a| a.station), tab);
    }

    /// Recettes faisables ici qui répondent à la recherche, avec le nombre de fois que
    /// l'inventaire permet de les faire, tous onglets confondus
    pub(in crate::ui) fn matching(&self, inventory: &Inventory, at: Option<StationAt>) -> Vec<(usize, u32)> {
        let search = fold(self.search.trim());
        crafting()
            .recipes
            .iter()
            .enumerate()
            .filter(|(_, r)| r.is_available_at(at))
            .filter(|(_, r)| search.is_empty() || fold(r.result.name()).contains(&search))
            .map(|(i, r)| (i, inventory.craftable_times(r)))
            .filter(|&(_, times)| !self.only_craftable || times > 0)
            .collect()
    }

    /// Onglets qui ont des recettes ici, avec le nombre de recettes faisables de chacun
    pub(in crate::ui) fn tabs_here(&self, inventory: &Inventory, at: Option<StationAt>) -> Vec<(CraftTab, usize)> {
        let matching = self.matching(inventory, at);
        let recipes = &crafting().recipes;
        CraftTab::ALL
            .iter()
            .map(|&tab| {
                let in_tab: Vec<_> = matching.iter().filter(|&&(i, _)| tab == CraftTab::All || CraftTab::of(&recipes[i]) == tab).collect();
                (tab, in_tab.len(), in_tab.iter().filter(|&&&(_, times)| times > 0).count())
            })
            .filter(|&(tab, count, _)| tab == CraftTab::All || count > 0)
            .map(|(tab, _, craftable)| (tab, craftable))
            .collect()
    }

    /// Recettes de l'onglet ouvert, à plat : les faisables d'abord, puis par nom
    #[cfg(test)]
    pub(in crate::ui) fn visible(&self, inventory: &Inventory, at: Option<StationAt>) -> Vec<(usize, u32)> {
        self.sections(inventory, at).into_iter().flat_map(|s| s.recipes).collect::<Vec<_>>().sorted_by_craftable(at)
    }

    /// Sections de l'onglet ouvert : par palier (armes, armures, outils), par rubrique dans l'onglet
    /// Tout, une seule sinon. Dans chacune, les faisables d'abord, puis par nom.
    pub(in crate::ui) fn sections(&self, inventory: &Inventory, at: Option<StationAt>) -> Vec<CraftSection> {
        let tab = self.tab(at);
        let recipes = &crafting().recipes;
        let mut keyed: Vec<((usize, String), (usize, u32))> = self
            .matching(inventory, at)
            .into_iter()
            .filter(|&(i, _)| tab == CraftTab::All || CraftTab::of(&recipes[i]) == tab)
            .map(|(i, times)| {
                let recipe = &recipes[i];
                let key = if tab == CraftTab::All {
                    let t = CraftTab::of(recipe);
                    (t as usize, t.label().to_string())
                } else if tab.has_tiers() {
                    let tier = tier_of(recipe);
                    (tier, TIERS.get(tier).map_or("Autres", |t| t.1).to_string())
                } else {
                    (0, String::new())
                };
                (key, (i, times))
            })
            .collect();
        keyed.sort_by_key(|(key, _)| key.0);
        let mut sections: Vec<CraftSection> = Vec::new();
        for ((_, title), entry) in keyed {
            match sections.last_mut().filter(|s| s.title == title) {
                Some(section) => section.recipes.push(entry),
                None => sections.push(CraftSection { title, recipes: vec![entry] }),
            }
        }
        for section in &mut sections {
            section.recipes = std::mem::take(&mut section.recipes).sorted_by_craftable(at);
        }
        sections
    }

    /// Section ouverte : au choix du joueur, sinon s'il y a de quoi y faire (ou une recherche)
    pub(in crate::ui) fn is_open(&self, tab: CraftTab, section: &CraftSection) -> bool {
        if !self.search.trim().is_empty() || section.title.is_empty() {
            return true;
        }
        self.folded.get(&(tab, section.title.clone())).copied().unwrap_or(section.craftable() > 0)
    }

    /// Clic gauche sur une recette : une fois ; clic droit : autant que possible (au plus une pile)
    pub(in crate::ui) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        icons: &ItemIcons,
        inventory: &Inventory,
        at: Option<StationAt>,
        crafted: &mut Option<(usize, bool)>,
        hovered: &mut Option<(ItemId, Option<u16>)>,
    ) {
        use rpg_style::{
            BRASS, BRASS_DIM, OBSIDIAN_DEEP, PARCHMENT_BORDER, PARCHMENT_CARD, PARCHMENT_INK, PARCHMENT_INK_DIM, RpgIcon, paint_rpg_icon,
        };

        // Onglets : ceux qui ont des recettes ici, avec le nombre de faisables
        let tabs = self.tabs_here(inventory, at);
        if !tabs.iter().any(|&(t, _)| t == self.tab(at)) {
            self.set_tab(at, CraftTab::All);
        }
        let current = self.tab(at);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(5.0_f32, 4.0_f32);
            for &(tab, craftable) in &tabs {
                let selected = tab == current;
                let text = if craftable > 0 { format!("{} · {craftable}", tab.label()) } else { tab.label().to_string() };
                let font = crate::ui_skin::strong_font(12.0_f32);
                let galley = ui.painter().layout_no_wrap(text, font, PARCHMENT_INK);
                let size = egui::vec2(galley.size().x + 14.0_f32, 22.0_f32);
                let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
                if ui.is_rect_visible(rect) {
                    let hovered_tab = resp.hovered();
                    let fill = if selected {
                        PARCHMENT_INK
                    } else if hovered_tab {
                        egui::Color32::from_rgb(245, 232, 198)
                    } else {
                        PARCHMENT_CARD
                    };
                    let stroke = if selected {
                        BRASS
                    } else if hovered_tab {
                        PARCHMENT_INK
                    } else {
                        PARCHMENT_BORDER
                    };
                    let text_col = if selected {
                        GOLD_BRIGHT
                    } else if craftable > 0 {
                        PARCHMENT_INK
                    } else {
                        PARCHMENT_INK_DIM
                    };
                    ui.painter().rect_filled(rect, egui::CornerRadius::same(11), fill);
                    ui.painter().rect_stroke(
                        rect,
                        egui::CornerRadius::same(11),
                        egui::Stroke::new(1.0_f32, stroke),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().galley_with_override_text_color(rect.center() - galley.size() * 0.5_f32, galley, text_col);
                }
                if resp.clicked() {
                    self.set_tab(at, tab);
                }
            }
        });
        ui.add_space(2.0_f32);
        ui.horizontal(|ui| {
            let search_w = (CRAFTING_WIDTH - 104.0_f32).max(140.0_f32);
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
                            egui::TextEdit::singleline(&mut self.search)
                                .frame(egui::Frame::NONE)
                                .text_color(PARCHMENT_INK)
                                .hint_text(egui::RichText::new("Rechercher…").color(PARCHMENT_INK_DIM))
                                .desired_width((search_w - 30.0_f32).max(80.0_f32)),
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

            // Case « Faisables » en cuir sombre et coche dorée
            let (chk_rect, chk_resp) = ui.allocate_exact_size(egui::vec2(88.0_f32, 24.0_f32), egui::Sense::click());
            if chk_resp.clicked() {
                self.only_craftable = !self.only_craftable;
            }
            if ui.is_rect_visible(chk_rect) {
                let box_r = egui::Rect::from_min_size(
                    egui::pos2(chk_rect.left() + 2.0_f32, chk_rect.center().y - 9.0_f32),
                    egui::vec2(18.0_f32, 18.0_f32),
                );
                ui.painter().rect_filled(
                    box_r,
                    egui::CornerRadius::same(3),
                    if self.only_craftable { PARCHMENT_INK } else { OBSIDIAN_DEEP },
                );
                ui.painter().rect_stroke(
                    box_r,
                    egui::CornerRadius::same(3),
                    egui::Stroke::new(1.2_f32, if chk_resp.hovered() || self.only_craftable { BRASS } else { PARCHMENT_BORDER }),
                    egui::StrokeKind::Inside,
                );
                if self.only_craftable {
                    let c = box_r.center();
                    ui.painter().add(egui::Shape::line(
                        vec![egui::pos2(c.x - 4.5, c.y + 0.5), egui::pos2(c.x - 1.0, c.y + 3.5), egui::pos2(c.x + 5.0, c.y - 3.5)],
                        egui::Stroke::new(2.0_f32, GOLD_BRIGHT),
                    ));
                }
                ui.painter().text(
                    egui::pos2(box_r.right() + 6.0_f32, chk_rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    "Faisables",
                    crate::ui_skin::strong_font(12.5_f32),
                    PARCHMENT_INK,
                );
            }
        });
        ui.add_space(4.0_f32);
        let tab = self.tab(at);
        let sections = self.sections(inventory, at);
        let recipes = &crafting().recipes;
        let mut toggled: Option<(String, bool)> = None;
        // Hauteur fixe : l'écran ne change pas de taille au fil de la recherche
        let height = 4.0_f32 * (INVENTORY_SLOT_SIZE + 6.0_f32) + 8.0_f32;
        egui::ScrollArea::vertical().id_salt(("crafting", tab)).max_height(height).auto_shrink([false, false]).show(ui, |ui| {
            ui.set_width(CRAFTING_WIDTH);
            ui.spacing_mut().item_spacing = egui::vec2(4.0_f32, 5.0_f32);
            for section in &sections {
                let open = self.is_open(tab, section);
                if !section.title.is_empty() {
                    let craftable = section.craftable();
                    let mut text = section.title.clone();
                    if craftable > 0 {
                        text += &format!("  ·  {craftable} faisable{}", if craftable > 1 { "s" } else { "" });
                    }
                    let (rect, header) = ui.allocate_exact_size(egui::vec2(CRAFTING_WIDTH, 20.0_f32), egui::Sense::click());
                    let color = match (header.hovered(), craftable > 0) {
                        (true, _) => PARCHMENT_INK,
                        (false, true) => egui::Color32::from_rgb(122, 68, 12),
                        (false, false) => PARCHMENT_INK_DIM,
                    };
                    let c = egui::pos2(rect.left() + 7.0_f32, rect.center().y);
                    let points = if open {
                        vec![c + egui::vec2(-4.0_f32, -2.5_f32), c + egui::vec2(4.0_f32, -2.5_f32), c + egui::vec2(0.0_f32, 3.0_f32)]
                    } else {
                        vec![c + egui::vec2(-2.5_f32, -4.0_f32), c + egui::vec2(3.0_f32, 0.0_f32), c + egui::vec2(-2.5_f32, 4.0_f32)]
                    };
                    ui.painter().add(egui::Shape::convex_polygon(points, color, egui::Stroke::NONE));
                    ui.painter().text(
                        egui::pos2(rect.left() + 18.0_f32, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        text,
                        crate::ui_skin::strong_font(12.5_f32),
                        color,
                    );
                    ui.painter().line_segment(
                        [egui::pos2(rect.left(), rect.bottom() - 1.0_f32), egui::pos2(rect.right(), rect.bottom() - 1.0_f32)],
                        egui::Stroke::new(0.8_f32, BRASS_DIM.gamma_multiply(0.35_f32)),
                    );
                    if header.clicked() {
                        toggled = Some((section.title.clone(), !open));
                    }
                }
                if !open {
                    continue;
                }
                for &(index, times) in &section.recipes {
                    let recipe = &recipes[index];
                    let (rect, response) =
                        ui.allocate_exact_size(egui::vec2(CRAFTING_WIDTH, RECIPE_ROW_HEIGHT - 2.0_f32), egui::Sense::click());
                    if ui.is_rect_visible(rect) {
                        paint_recipe(ui, icons, inventory, rect, recipe, times, response.hovered(), hovered);
                    }
                    if times > 0 && response.clicked() {
                        *crafted = Some((index, false));
                    } else if times > 0 && response.secondary_clicked() {
                        *crafted = Some((index, true));
                    }
                }
            }
            if sections.is_empty() {
                let text =
                    if self.search.trim().is_empty() && !self.only_craftable { "Aucune recette ici." } else { "Rien ne correspond." };
                ui.label(egui::RichText::new(text).color(PARCHMENT_INK_DIM));
            }
        });
        if let Some((title, open)) = toggled {
            self.folded.insert((tab, title), open);
        }
    }
}

/// Tri des recettes d'une liste : les faisables d'abord ; devant un établi, les siennes avant
/// celles faites à la main ; le plus haut niveau d'établi d'abord ; puis par nom
pub(in crate::ui) trait SortedByCraftable {
    fn sorted_by_craftable(self, at: Option<StationAt>) -> Self;
}

impl SortedByCraftable for Vec<(usize, u32)> {
    fn sorted_by_craftable(mut self, at: Option<StationAt>) -> Self {
        let recipes = &crafting().recipes;
        self.sort_by_key(|&(i, times)| {
            let recipe = &recipes[i];
            (
                times == 0,
                at.is_some() && recipe.station.is_none(),
                std::cmp::Reverse(recipe.station.map_or(0, |s| s.level)),
                recipe.result.name(),
            )
        });
        self
    }
}

/// Largeur du panneau de fabrication
pub(in crate::ui) const CRAFTING_WIDTH: f32 = 380.0;
/// Hauteur d'une recette dans la liste
pub(in crate::ui) const RECIPE_ROW_HEIGHT: f32 = 52.0;
pub(in crate::ui) const RECIPE_ICON_SIZE: f32 = 40.0;
pub(in crate::ui) const INGREDIENT_ICON_SIZE: f32 = 18.0;
pub(in crate::ui) const CRAFTABLE_INK: egui::Color32 = egui::Color32::from_rgb(26, 112, 42);
pub(in crate::ui) const MISSING_INK: egui::Color32 = egui::Color32::from_rgb(156, 36, 28);

pub(in crate::ui) fn paint_recipe(
    ui: &mut egui::Ui,
    icons: &ItemIcons,
    inventory: &Inventory,
    rect: egui::Rect,
    recipe: &Recipe,
    times: u32,
    row_hovered: bool,
    hovered: &mut Option<(ItemId, Option<u16>)>,
) {
    use rpg_style::{BRASS, LEATHER_POCKET, PARCHMENT_BORDER, PARCHMENT_CARD, PARCHMENT_INK, PARCHMENT_INK_DIM, PARCHMENT_SELECTED};

    let painter = ui.painter();
    let craftable = times > 0;
    let fill = match (row_hovered, craftable) {
        (true, true) => egui::Color32::from_rgb(250, 234, 184),
        (false, true) => PARCHMENT_SELECTED,
        (true, false) => egui::Color32::from_rgb(238, 224, 192),
        (false, false) => PARCHMENT_CARD,
    };
    let round = egui::CornerRadius::same(5);
    painter.rect_filled(rect, round, fill);

    // Ruban marque-page doré sur les recettes faisables
    if craftable {
        let ribbon = egui::Rect::from_min_size(rect.min + egui::vec2(1.0, 4.0), egui::vec2(3.5_f32, (rect.height() - 8.0).max(0.0)));
        painter.rect_filled(ribbon, egui::CornerRadius::same(1), BRASS);
    }

    let border = if craftable { egui::Stroke::new(1.3_f32, BRASS) } else { egui::Stroke::new(1.0_f32, PARCHMENT_BORDER) };
    painter.rect_stroke(rect, round, border, egui::StrokeKind::Inside);

    // Médaillon sombre derrière l'icône résultat pour préserver le contraste sur parchemin clair
    let icon = egui::Rect::from_min_size(
        rect.min + egui::vec2(7.0_f32, (rect.height() - RECIPE_ICON_SIZE) * 0.5_f32),
        egui::vec2(RECIPE_ICON_SIZE, RECIPE_ICON_SIZE),
    );
    painter.rect_filled(icon, egui::CornerRadius::same(5), LEATHER_POCKET);
    painter.rect_stroke(icon, egui::CornerRadius::same(5), egui::Stroke::new(1.0_f32, PARCHMENT_BORDER), egui::StrokeKind::Inside);
    paint_stack(painter, icons, icon, ItemStack { item: recipe.result, count: recipe.count });
    let pointer = ui.ctx().pointer_hover_pos();
    if pointer.is_some_and(|p| icon.contains(p)) {
        *hovered = Some((recipe.result, None));
    }

    let left = icon.right() + 9.0_f32;
    let name_color = if craftable { PARCHMENT_INK } else { PARCHMENT_INK_DIM };
    painter.text(
        egui::pos2(left, rect.top() + 5.0_f32),
        egui::Align2::LEFT_TOP,
        recipe.result.name(),
        crate::ui_skin::strong_font(13.5_f32),
        name_color,
    );
    if craftable {
        let badge_txt = format!("×{times}");
        let galley = painter.layout_no_wrap(badge_txt, crate::ui_skin::strong_font(11.0_f32), GOLD_BRIGHT);
        let badge_r = egui::Rect::from_min_size(
            egui::pos2(rect.right() - galley.size().x - 18.0_f32, rect.top() + 5.0_f32),
            egui::vec2(galley.size().x + 10.0_f32, 16.0_f32),
        );
        painter.rect_filled(badge_r, egui::CornerRadius::same(8), PARCHMENT_INK);
        painter.galley_with_override_text_color(badge_r.center() - galley.size() * 0.5_f32, galley, GOLD_BRIGHT);
    } else if recipe.station.is_some() {
        painter.text(
            egui::pos2(rect.right() - 8.0_f32, rect.top() + 6.0_f32),
            egui::Align2::RIGHT_TOP,
            crafting().place_name(recipe.station),
            egui::FontId::proportional(10.5_f32),
            PARCHMENT_INK_DIM,
        );
    }

    let mut x = left;
    let y = rect.bottom() - INGREDIENT_ICON_SIZE - 5.0_f32;
    for ingredient in &recipe.ingredients {
        let have = inventory.count_ingredient(ingredient);
        // La variante que l'inventaire a le plus, sinon la première
        let shown = ingredient
            .options
            .iter()
            .copied()
            .max_by_key(|&item| (inventory.count(item), std::cmp::Reverse(ingredient.options.iter().position(|&o| o == item))))
            .unwrap_or(recipe.result);
        let small = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(INGREDIENT_ICON_SIZE, INGREDIENT_ICON_SIZE));
        icons.paint(painter, small, shown);
        let text = format!("{}/{}", have.min(999), ingredient.count);
        let color = if have >= ingredient.count as u32 { CRAFTABLE_INK } else { MISSING_INK };
        let galley = painter.layout_no_wrap(text, crate::ui_skin::strong_font(11.0_f32), color);
        let width = INGREDIENT_ICON_SIZE + 2.0_f32 + galley.size().x;
        painter.galley(egui::pos2(small.right() + 3.0_f32, small.center().y - galley.size().y / 2.0_f32), galley, color);
        if pointer.is_some_and(|p| egui::Rect::from_min_size(small.min, egui::vec2(width, INGREDIENT_ICON_SIZE)).contains(p)) {
            *hovered = Some((shown, None));
        }
        x += width + 9.0_f32;
    }
}
