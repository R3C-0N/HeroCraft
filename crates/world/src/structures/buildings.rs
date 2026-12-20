use super::blocks::block::*;
use super::blocks::*;
use super::geometry::*;
use super::*;
use std::ops::Range;

// ---------------------------------------------------------------------------
// Pièces du plan
// ---------------------------------------------------------------------------

/// Matériaux d'un bâtiment
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style {
    pub wall: BlockId,
    pub corner: BlockId,
    pub floor: BlockId,
    pub foundation: BlockId,
    /// Escalier du toit en pente (`None` : toit plat en terrasse)
    pub roof: Option<BlockId>,
    /// Faîte du toit en pente, ou dalle du toit plat
    pub ridge: BlockId,
}

impl Style {
    /// Maison de village, selon la culture et le climat
    pub(in crate::structures) fn village(culture: Culture, biome: BiomeType, dice: &mut Dice) -> Style {
        match culture {
            Culture::Humains => Self::human_village(biome, dice),
            // Pierre taillée ou silex, angles de pierre dure, toit d'ardoise et faîte de basalte
            Culture::Nains => {
                let wall = if dice.chance(0.4) { b().flint_brick } else { b().cut_stone };
                Style {
                    wall,
                    corner: b().hard_stone,
                    floor: b().cut_stone,
                    foundation: b().hard_stone,
                    roof: Some(b().cobble_stairs),
                    ridge: b().basalt,
                }
            }
            // Bois clair, troncs aux angles, toit de feuillage vivant
            Culture::ElfesDesBois => Self::sylvan(dice),
            // Murs blanchis, angles de mithril, toit d'ardoise au faîte d'argent
            Culture::HautsElfes => Style {
                wall: b().white_brick,
                corner: b().silver_trim,
                floor: b().plank,
                foundation: b().cut_stone,
                roof: Some(b().cobble_stairs),
                ridge: b().silver_trim,
            },
            // Hutte basse de basalte et de pin, toit de tourbe au faîte de fer
            Culture::DemiOrques => Style {
                wall: b().basalt,
                corner: b().pine_log,
                floor: b().plank,
                foundation: b().hard_stone,
                roof: Some(b().peat),
                ridge: b().iron_trim,
            },
            // Pierre sombre et bois flotté, toit de silex au faîte de pierre du vide
            Culture::Revenants => Style {
                wall: b().hard_stone,
                corner: OAK_LOG,
                floor: b().plank,
                foundation: OAK_LOG,
                roof: Some(b().flint_brick),
                ridge: b().void_rock,
            },
            // Murs blancs et bouleau, toit de verre au faîte de cristal
            Culture::Sylphes => Style {
                wall: b().white_brick,
                corner: b().birch_log,
                floor: b().plank,
                foundation: b().cut_stone,
                roof: Some(b().glass),
                ridge: b().cut_crystal,
            },
            // Butte de terre coiffée d'herbe (`Form::Burrow`), porte cerclée de bronze
            Culture::Gnomes => {
                Style { wall: DIRT, corner: b().bronze_trim, floor: b().plank, foundation: b().cobble, roof: None, ridge: GRASS }
            }
            // Pierre blanche, angles de pierre taillée, faîte d'or
            Culture::Aasimars => Style {
                wall: b().white_brick,
                corner: b().cut_stone,
                floor: b().plank,
                foundation: b().cut_stone,
                roof: Some(b().cobble_stairs),
                ridge: b().gilding,
            },
            // Rondins sur plateforme, toit de tourbe au faîte de feuillage
            Culture::HommesBetes => {
                let wall = dice.pick(&[OAK_LOG, b().pine_log]);
                Style { wall, corner: OAK_LOG, floor: b().plank, foundation: OAK_LOG, roof: Some(b().peat), ridge: b().dark_leaf }
            }
        }
    }

    /// Maison de village humaine, selon le climat
    pub(in crate::structures) fn human_village(biome: BiomeType, dice: &mut Dice) -> Style {
        match biome {
            BiomeType::Desert | BiomeType::Savanna => Style {
                wall: b().white_brick,
                corner: b().white_brick,
                floor: b().plank,
                foundation: b().hard_stone,
                roof: None,
                ridge: b().white_brick,
            },
            BiomeType::Taiga | BiomeType::Tundra => Style {
                wall: b().pine_log,
                corner: b().plank,
                floor: b().plank,
                foundation: b().cobble,
                roof: Some(b().cobble_stairs),
                ridge: b().cobble,
            },
            BiomeType::Jungle => Style {
                wall: b().wood_panel,
                corner: b().birch_log,
                floor: b().plank,
                foundation: b().cobble,
                roof: Some(b().plank_stairs),
                ridge: b().plank,
            },
            _ => {
                if dice.chance(0.3) {
                    Style {
                        wall: b().white_brick,
                        corner: OAK_LOG,
                        floor: b().plank,
                        foundation: b().cobble,
                        roof: Some(b().plank_stairs),
                        ridge: b().plank,
                    }
                } else {
                    Style {
                        wall: b().plank,
                        corner: OAK_LOG,
                        floor: b().plank,
                        foundation: b().cobble,
                        roof: Some(b().plank_stairs),
                        ridge: b().plank,
                    }
                }
            }
        }
    }

    /// Maison des Elfes des bois : panneaux ou rondins de bouleau, troncs de chêne, feuillage
    pub(in crate::structures) fn sylvan(dice: &mut Dice) -> Style {
        let wall = dice.pick(&[b().wood_panel, b().birch_log, b().wood_panel]);
        let corner = if wall == b().birch_log { OAK_LOG } else { dice.pick(&[OAK_LOG, b().birch_log]) };
        let leaf = dice.pick(&[b().green_leaf, b().dark_leaf, b().light_leaf]);
        Style { wall, corner, floor: b().plank, foundation: OAK_LOG, roof: Some(leaf), ridge: leaf }
    }

    /// Maison de ville, selon la culture et le climat
    pub(in crate::structures) fn town(culture: Culture, biome: BiomeType, dice: &mut Dice) -> Style {
        match culture {
            Culture::Humains => {
                if matches!(biome, BiomeType::Desert | BiomeType::Savanna) {
                    return Style {
                        wall: b().white_brick,
                        corner: b().cut_stone,
                        floor: b().plank,
                        foundation: b().cut_stone,
                        roof: None,
                        ridge: b().white_brick,
                    };
                }
                match dice.range(0, 3) {
                    0 => Style {
                        wall: b().brick,
                        corner: b().cut_stone,
                        floor: b().plank,
                        foundation: b().cut_stone,
                        roof: Some(b().cobble_stairs),
                        ridge: b().cobble,
                    },
                    1 => Style {
                        wall: b().white_brick,
                        corner: OAK_LOG,
                        floor: b().plank,
                        foundation: b().cobble,
                        roof: Some(b().brick_stairs),
                        ridge: b().brick,
                    },
                    _ => Style {
                        wall: b().plank,
                        corner: b().cut_stone,
                        floor: b().wood_panel,
                        foundation: b().cobble,
                        roof: Some(b().brick_stairs),
                        ridge: b().brick,
                    },
                }
            }
            // Ville naine : pierre massive, angles de bronze ou de fer, terrasses de pierre
            Culture::Nains => match dice.range(0, 3) {
                0 => Style {
                    wall: b().cut_stone,
                    corner: b().bronze_trim,
                    floor: b().cut_stone,
                    foundation: b().hard_stone,
                    roof: Some(b().cobble_stairs),
                    ridge: b().basalt,
                },
                1 => Style {
                    wall: b().flint_brick,
                    corner: b().cut_stone,
                    floor: b().cut_stone,
                    foundation: b().hard_stone,
                    roof: Some(b().cobble_stairs),
                    ridge: b().bronze_trim,
                },
                _ => Style {
                    wall: b().hard_stone,
                    corner: b().iron_trim,
                    floor: b().cut_stone,
                    foundation: b().basalt,
                    roof: None,
                    ridge: b().cut_stone,
                },
            },
            Culture::ElfesDesBois => Self::sylvan(dice),
            // Cité des Hauts Elfes : blanc, mithril et or
            Culture::HautsElfes => {
                let ridge = if dice.chance(0.5) { b().gilding } else { b().silver_trim };
                let corner = if dice.chance(0.5) { b().silver_trim } else { b().cut_stone };
                Style { wall: b().white_brick, corner, floor: b().plank, foundation: b().cut_stone, roof: Some(b().cobble_stairs), ridge }
            }
            // Les autres peuples ne bâtissent pas de ville
            _ => Self::village(culture, biome, dice),
        }
    }
}

/// Façon de bâtir d'une culture : hauteur des maisons, forme des toits
#[derive(Debug, Clone, Copy)]
pub(in crate::structures) struct Habits {
    /// Chance qu'une maison ait un étage, au village et en ville
    pub(in crate::structures) upstairs: (f64, f64),
    /// Chance d'un toit à quatre pans
    pub(in crate::structures) hip: f64,
    /// Chance d'un porche
    pub(in crate::structures) porch: f64,
    /// Chance d'une forge, d'une chapelle et d'une taverne au village
    pub(in crate::structures) forge: f64,
    pub(in crate::structures) church: f64,
    pub(in crate::structures) tavern: f64,
    /// Largeur et profondeur des maisons du village (bornes incluse, exclue)
    pub(in crate::structures) width: (i32, i32),
    pub(in crate::structures) depth: (i32, i32),
    /// Forme des maisons
    pub(in crate::structures) form: Form,
    /// Hauteur des pilotis sous le plancher (0 : maisons posées au sol)
    pub(in crate::structures) stilts: i32,
    /// Le porche des maisons sur pilotis descend en marche jusqu'au sol (sinon, il faut sauter)
    pub(in crate::structures) steps: bool,
    /// Une grange aux abords des champs
    pub(in crate::structures) barn: bool,
}

impl Habits {
    /// Façon des quatre peuples bâtisseurs de villes
    pub(in crate::structures) const fn builders(upstairs: (f64, f64), hip: f64, porch: f64, forge: f64) -> Habits {
        Habits {
            upstairs,
            hip,
            porch,
            forge,
            church: 0.75,
            tavern: 0.6,
            width: (5, 9),
            depth: (5, 8),
            form: Form::Box,
            stilts: 0,
            steps: false,
            barn: true,
        }
    }

    pub(in crate::structures) fn of(culture: Culture) -> Habits {
        let builders = Habits::builders((0.0, 0.0), 0.0, 0.0, 0.0);
        match culture {
            Culture::Humains => Habits::builders((0.15, 0.55), 0.35, 0.3, 0.6),
            // Maisons basses et trapues, une forge partout
            Culture::Nains => Habits::builders((0.05, 0.25), 0.8, 0.1, 1.0),
            Culture::ElfesDesBois => Habits::builders((0.25, 0.5), 0.5, 0.6, 0.3),
            // Demeures élancées, toits pointus
            Culture::HautsElfes => Habits::builders((0.4, 0.85), 0.75, 0.35, 0.4),
            // Huttes basses et larges, une forge toujours, pas de chapelle ni de grange
            Culture::DemiOrques => Habits {
                upstairs: (0.0, 0.0),
                hip: 0.3,
                porch: 0.0,
                forge: 1.0,
                church: 0.0,
                tavern: 0.7,
                width: (6, 9),
                depth: (5, 7),
                barn: false,
                ..builders
            },
            // Maisons sur pilotis, un porche en marche devant chaque porte
            Culture::Revenants => Habits {
                upstairs: (0.1, 0.1),
                hip: 0.2,
                porch: 1.0,
                forge: 0.2,
                church: 0.0,
                tavern: 0.4,
                width: (5, 8),
                depth: (5, 7),
                stilts: 2,
                steps: true,
                barn: false,
                ..builders
            },
            // Tours fines à étage, toits pointus
            Culture::Sylphes => Habits {
                upstairs: (0.9, 0.9),
                hip: 0.9,
                porch: 0.15,
                forge: 0.1,
                church: 0.0,
                tavern: 0.3,
                width: (5, 7),
                depth: (5, 7),
                barn: false,
                ..builders
            },
            // Maisons enterrées dans des buttes, une maison de guilde pour taverne
            Culture::Gnomes => Habits {
                upstairs: (0.0, 0.0),
                hip: 0.0,
                porch: 0.0,
                forge: 0.5,
                church: 0.0,
                tavern: 0.7,
                width: (5, 8),
                depth: (5, 8),
                form: Form::Burrow,
                ..builders
            },
            // Demeures blanches, le sanctuaire tient lieu de chapelle
            Culture::Aasimars => {
                Habits { upstairs: (0.5, 0.5), hip: 0.6, porch: 0.5, forge: 0.2, church: 0.0, tavern: 0.3, barn: false, ..builders }
            }
            // Huttes sur plateformes à deux blocs, sans marche : on y monte d'un saut
            Culture::HommesBetes => Habits {
                upstairs: (0.0, 0.0),
                hip: 1.0,
                porch: 1.0,
                forge: 0.3,
                church: 0.0,
                tavern: 0.3,
                width: (5, 7),
                depth: (5, 7),
                stilts: 2,
                barn: false,
                ..builders
            },
        }
    }
}

/// Hauteur de la lumière d'un lampadaire au-dessus du sol : un socle, deux barrières, la lanterne
pub(in crate::structures) const LAMP_LIGHT: i32 = 3;

/// Matériaux des remparts, des tours et des lampadaires d'une culture
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Masonry {
    /// Corps du mur
    pub wall: BlockId,
    /// Pierres ou rondins semés dans le mur
    pub accent: BlockId,
    /// Créneaux, linteau des portes, haut des tours
    pub cap: BlockId,
    /// Plancher du haut des tours
    pub deck: BlockId,
    /// Poteau des lampadaires (une barrière), posé sur un socle de la pierre `accent`
    pub post: BlockId,
    /// Lumière au sommet des lampadaires
    pub light: BlockId,
    /// Palissade de pieux plutôt que mur crénelé
    pub palisade: bool,
    /// Flèche coiffant les tours (`None` : terrasse crénelée)
    pub spire: Option<BlockId>,
    /// Hauteur du rempart et des tours
    pub height: i32,
    pub tower_height: i32,
}

impl Masonry {
    pub fn of(culture: Culture) -> Masonry {
        match culture {
            Culture::Humains => Masonry {
                wall: b().cobble,
                accent: b().hard_stone,
                cap: b().cut_stone,
                deck: b().plank,
                post: b().oak_fence,
                light: b().lantern,
                palisade: false,
                spire: None,
                height: 5,
                tower_height: 9,
            },
            // Haut mur de pierre dure, cerclé de bronze
            Culture::Nains => Masonry {
                wall: b().hard_stone,
                accent: b().basalt,
                cap: b().cut_stone,
                deck: b().cut_stone,
                post: b().cut_stone_fence,
                light: b().lantern,
                palisade: false,
                spire: None,
                height: 6,
                tower_height: 10,
            },
            // Palissade de troncs, tours de guet coiffées de feuillage
            Culture::ElfesDesBois => Masonry {
                wall: OAK_LOG,
                accent: b().birch_log,
                cap: OAK_LOG,
                deck: b().plank,
                post: b().birch_fence,
                light: b().lantern,
                palisade: true,
                spire: Some(b().dark_leaf),
                height: 5,
                tower_height: 9,
            },
            // Mur blanc, couronne de mithril, flèches de cristal
            Culture::HautsElfes => Masonry {
                wall: b().white_brick,
                accent: b().cut_stone,
                cap: b().silver_trim,
                deck: b().plank,
                post: b().silver_fence,
                light: b().lantern,
                palisade: false,
                spire: Some(b().cut_crystal),
                height: 5,
                tower_height: 11,
            },
            // Palissade de pieux de pin autour du camp
            Culture::DemiOrques => Masonry {
                wall: b().pine_log,
                accent: b().basalt,
                cap: b().pine_log,
                deck: b().plank,
                post: b().pine_fence,
                light: b().lantern,
                palisade: true,
                spire: None,
                height: 4,
                tower_height: 7,
            },
            // Lanternes bleues des rivages
            Culture::Revenants => Masonry { post: b().oak_fence, light: b().glowbell_bloom, ..Masonry::of(Culture::Humains) },
            // Carillons de mithril
            Culture::Sylphes => Masonry { post: b().silver_fence, accent: b().cut_stone, ..Masonry::of(Culture::Humains) },
            Culture::Gnomes => Masonry { post: b().bronze_fence, accent: b().cobble, ..Masonry::of(Culture::Humains) },
            Culture::Aasimars => Masonry { post: b().silver_fence, accent: b().cut_stone, ..Masonry::of(Culture::HautsElfes) },
            Culture::HommesBetes => Masonry { post: b().oak_fence, accent: OAK_LOG, ..Masonry::of(Culture::ElfesDesBois) },
        }
    }

    /// Plus haut niveau (exclu) d'une tour au-dessus de son plancher
    pub(in crate::structures) fn tower_top(&self) -> i32 {
        self.tower_height + if self.spire.is_some() { 4 } else { 1 }
    }
}

/// Ce que contient un bâtiment
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    /// Maison : établi, fourneau, un étage et son échelle s'il y en a deux
    Home,
    /// Taverne : des tables dans la salle, une cheminée
    Tavern,
    /// Grange : grande porte, bottes de blé au sol
    Barn,
    /// Église ou chapelle : bancs, autel, clocher au fond
    Church,
}

/// Forme du toit en pente
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Roof {
    /// Deux pans et deux pignons
    Gable,
    /// Quatre pans, sans pignon
    Hip,
}

/// Forme d'un bâtiment
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// Murs droits et toit
    Box,
    /// Butte de terre coiffée d'herbe, creusée d'une salle, porte basse (maisons des Gnomes)
    Burrow,
}

/// Hauteur d'une butte au-dessus du plancher (son sommet est le bloc `floor + BURROW_HEIGHT - 1`)
pub(in crate::structures) const BURROW_HEIGHT: i32 = 6;

/// Un bâtiment : un rez-de-chaussée (et un étage si `storeys` vaut 2), une porte, des fenêtres, un
/// toit, et selon le cas une cheminée, un porche, un clocher
#[derive(Debug, Clone, Copy)]
pub struct House {
    /// Murs extérieurs
    pub foot: Rect,
    /// Altitude du premier bloc d'air au-dessus du plancher
    pub floor: i32,
    pub storeys: i32,
    /// Hauteur des murs
    pub height: i32,
    pub door: Side,
    /// Largeur de la porte (1, ou 3 pour une grange)
    pub door_width: i32,
    pub style: Style,
    pub roof: Roof,
    pub chimney: bool,
    pub porch: bool,
    pub usage: Use,
    pub form: Form,
    /// Hauteur des pilotis : le plancher est à tant de blocs au-dessus du sol, porté par des poteaux
    pub stilts: i32,
    /// Le porche d'une maison sur pilotis descend d'une marche vers le sol
    pub steps: bool,
}

impl House {
    /// Maison ordinaire
    pub(in crate::structures) fn home(foot: Rect, floor: i32, storeys: i32, door: Side, style: Style) -> House {
        House {
            foot,
            floor,
            storeys,
            height: if storeys > 1 { 7 } else { 4 },
            door,
            door_width: 1,
            style,
            roof: Roof::Gable,
            chimney: false,
            porch: false,
            usage: Use::Home,
            form: Form::Box,
            stilts: 0,
            steps: false,
        }
    }

    pub(in crate::structures) fn wall_height(&self) -> i32 {
        self.height
    }

    pub(in crate::structures) fn door_height(&self) -> i32 {
        match self.usage {
            Use::Barn | Use::Church => 3,
            // Porte d'un bloc d'une maison de gnome : seuls les petits s'y glissent
            Use::Home if self.form == Form::Burrow => 1,
            _ => 2,
        }
    }

    /// Hauteur de la butte au-dessus du plancher en (x, z) : au moins 4 sous la salle et ses murs,
    /// au plus 2 sur le talus qui l'entoure, 0 hors de la butte
    pub(in crate::structures) fn burrow_height(&self, x: i32, z: i32) -> i32 {
        let f = &self.foot;
        let (cx, cz) = ((f.x0 + f.x1 - 1) as f64 / 2.0, (f.z0 + f.z1 - 1) as f64 / 2.0);
        let (a, b) = (f.width() as f64 / 2.0 + 1.0, f.depth() as f64 / 2.0 + 1.0);
        let e = ((x as f64 - cx) / a).powi(2) + ((z as f64 - cz) / b).powi(2);
        let natural = if e >= 1.0 { 0 } else { (BURROW_HEIGHT as f64 * (1.0 - e).sqrt()).round() as i32 };
        if f.contains(x, z) { natural.max(4) } else { natural.min(2) }
    }

    /// Colonnes que le bâtiment peut changer : murs, avant-toits, porche
    pub(in crate::structures) fn rect(&self) -> Rect {
        // Avant-toits, ou seuil devant la porte
        let mut rect = self.foot.expand(1);
        if let Some(porch) = self.porch_rect() {
            rect = rect.union(&porch);
        }
        rect
    }

    /// Le faîte court le long de x (le toit descend vers le nord et le sud)
    pub(in crate::structures) fn ridge_along_x(&self) -> bool {
        self.foot.width() >= self.foot.depth()
    }

    /// Altitude du toit à cette colonne (avant-toits compris), plus haute altitude du toit, et le
    /// côté vers lequel il monte (`None` : faîte)
    pub(in crate::structures) fn roof_level(&self, x: i32, z: i32) -> (i32, i32, Option<Side>) {
        let base = self.floor + self.wall_height() - 1;
        // Rang depuis l'avant-toit le long de chaque axe, et rang du faîte
        let (zc0, zc1) = (self.foot.z0 - 1, self.foot.z1 + 1);
        let (xc0, xc1) = (self.foot.x0 - 1, self.foot.x1 + 1);
        let kz = (z - zc0).min(zc1 - 1 - z);
        let kx = (x - xc0).min(xc1 - 1 - x);
        let (nz, nx) = (zc1 - zc0, xc1 - xc0);
        let rise_z = if z - zc0 < zc1 - 1 - z { Side::South } else { Side::North };
        let rise_x = if x - xc0 < xc1 - 1 - x { Side::East } else { Side::West };
        let along_x = self.ridge_along_x();
        // Le pan qui compte : en travers du faîte pour deux pans ; le plus proche pour quatre
        let (k, n, rise) = match self.roof {
            Roof::Gable if along_x => (kz, nz, rise_z),
            Roof::Gable => (kx, nx, rise_x),
            Roof::Hip => {
                let across = if along_x { (kz, nz, rise_z) } else { (kx, nx, rise_x) };
                let along = if along_x { (kx, nx, rise_x) } else { (kz, nz, rise_z) };
                if along.0 < across.0 { along } else { across }
            }
        };
        let n_across = if along_x { nz } else { nx };
        let k_max = (n_across - 1) / 2;
        let rising = if n_across % 2 == 1 && k == k_max && n == n_across { None } else { Some(rise) };
        (base + k, base + k_max, rising)
    }

    pub(in crate::structures) fn top(&self) -> i32 {
        if self.form == Form::Burrow {
            return self.floor + BURROW_HEIGHT + if self.chimney { 2 } else { 0 };
        }
        let roof_top = match self.style.roof {
            Some(_) => self.roof_level(self.foot.x0, self.foot.z0).1 + 1,
            None => self.floor + self.wall_height() + 2,
        };
        let chimney = if self.chimney { roof_top + 2 } else { roof_top };
        match self.tower_rect() {
            Some(_) => chimney.max(self.floor + self.tower_height() + 3),
            None => chimney,
        }
    }

    /// Colonnes de la porte : la colonne du milieu du côté de la porte, et ses voisines si elle est large
    pub(in crate::structures) fn door_column(&self) -> (i32, i32) {
        let (cx, cz) = self.foot.center();
        match self.door {
            Side::North => (cx, self.foot.z0),
            Side::South => (cx, self.foot.z1 - 1),
            Side::West => (self.foot.x0, cz),
            Side::East => (self.foot.x1 - 1, cz),
        }
    }

    /// Distance (le long du mur) de la colonne à la porte, `None` si elle n'est pas sur le mur de la porte
    pub(in crate::structures) fn door_offset(&self, x: i32, z: i32) -> Option<i32> {
        let (dx, dz) = self.door_column();
        match self.door {
            Side::North | Side::South => (z == dz).then_some((x - dx).abs()),
            Side::West | Side::East => (x == dx).then_some((z - dz).abs()),
        }
    }

    /// Porche devant la porte : 3 de large, 2 de profondeur
    pub(in crate::structures) fn porch_rect(&self) -> Option<Rect> {
        if !self.porch {
            return None;
        }
        let (dx, dz) = self.door_column();
        Some(match self.door {
            Side::North => Rect::new(dx - 1, dz - 2, dx + 2, dz),
            Side::South => Rect::new(dx - 1, dz + 1, dx + 2, dz + 3),
            Side::West => Rect::new(dx - 2, dz - 1, dx, dz + 2),
            Side::East => Rect::new(dx + 1, dz - 1, dx + 3, dz + 2),
        })
    }

    /// Colonne de la cheminée : dans le mur du fond, à un bloc de l'angle
    pub(in crate::structures) fn chimney_column(&self) -> (i32, i32) {
        let f = &self.foot;
        match self.door.opposite() {
            Side::North => (f.x0 + 1, f.z0),
            Side::South => (f.x1 - 2, f.z1 - 1),
            Side::West => (f.x0, f.z1 - 2),
            Side::East => (f.x1 - 1, f.z0 + 1),
        }
    }

    /// Clocher d'une église : 3 × 3 au milieu du mur du fond, dans l'emprise de la nef
    pub(in crate::structures) fn tower_rect(&self) -> Option<Rect> {
        if self.usage != Use::Church {
            return None;
        }
        let (cx, cz) = self.foot.center();
        let f = &self.foot;
        Some(match self.door.opposite() {
            Side::North => Rect::new(cx - 1, f.z0, cx + 2, f.z0 + 3),
            Side::South => Rect::new(cx - 1, f.z1 - 3, cx + 2, f.z1),
            Side::West => Rect::new(f.x0, cz - 1, f.x0 + 3, cz + 2),
            Side::East => Rect::new(f.x1 - 3, cz - 1, f.x1, cz + 2),
        })
    }

    pub(in crate::structures) fn tower_height(&self) -> i32 {
        self.wall_height() + 7
    }

    pub(in crate::structures) fn block(&self, x: i32, y: i32, z: i32, ground: i32) -> Option<BlockId> {
        let f = self.floor;
        if self.chimney && (x, z) == self.chimney_column() && y >= f && y < self.top() {
            return Some(if y == self.top() - 1 {
                b().cobble_slab
            } else if self.form == Form::Burrow {
                b().brick
            } else {
                b().cobble
            });
        }
        if self.form == Form::Burrow {
            return self.burrow_block(x, y, z, ground);
        }
        if let Some(tower) = self.tower_rect()
            && tower.contains(x, z)
            && y >= f
        {
            return self.tower_block(&tower, x, y, z, ground);
        }
        let h = self.wall_height();
        let foot = &self.foot;
        let pitched = self.style.roof.is_some();

        if !foot.contains(x, z) {
            if let Some(porch) = self.porch_rect()
                && porch.contains(x, z)
                && y < f + 3
            {
                return self.porch_block(&porch, x, y, z, ground);
            }
            // Devant la porte : un seuil, et de l'air sur la hauteur de la porte même si le terrain monte
            let (ox, oz) = self.door.delta();
            if self.door_offset(x - ox, z - oz).is_some_and(|d| d <= self.door_width / 2) {
                if y == f - 1 {
                    return Some(self.style.foundation);
                }
                if y < f - 1 && self.stilts > 0 {
                    return None;
                }
                if y >= f && y < f + self.door_height() {
                    return Some(BlockId::AIR);
                }
            }
            // Avant-toit : seulement l'escalier du toit en pente
            if !pitched || !foot.expand(1).contains(x, z) {
                return None;
            }
            let (level, _, rising) = self.roof_level(x, z);
            if y == level {
                return Some(self.roof_block(rising));
            }
            return (y > level && y < ground).then_some(BlockId::AIR);
        }

        if y < f - 1 {
            if self.stilts > 0 {
                // Poteaux aux angles et tous les trois blocs le long des murs ; dessous, le vide
                let along = if z == foot.z0 || z == foot.z1 - 1 { x - foot.x0 } else { z - foot.z0 };
                let post = foot.on_corner(x, z) || (foot.on_edge(x, z) && along % 3 == 0);
                return (y >= ground && post).then_some(self.style.corner);
            }
            return (y >= ground).then_some(self.style.foundation);
        }
        if y == f - 1 {
            return Some(if foot.on_edge(x, z) { self.style.foundation } else { self.style.floor });
        }
        let edge = foot.on_edge(x, z);
        if y < f + h {
            let level = y - f;
            if edge {
                if foot.on_corner(x, z) {
                    return Some(self.style.corner);
                }
                let door_offset = self.door_offset(x, z);
                if door_offset.is_some_and(|d| d <= self.door_width / 2) && level < self.door_height() {
                    return Some(BlockId::AIR);
                }
                let along = if z == foot.z0 || z == foot.z1 - 1 { x - foot.x0 } else { z - foot.z0 };
                let door_near = door_offset.is_some_and(|d| d <= self.door_width / 2 + 1);
                let window = match self.usage {
                    // Hautes fenêtres étroites
                    Use::Church => along % 3 == 1 && (1..=3).contains(&level),
                    Use::Barn => false,
                    // Paires de vitres à hauteur d'yeux de chaque niveau
                    _ => matches!(along % 4, 1 | 2) && (level == 1 || level == 4),
                };
                if window && !door_near {
                    return Some(b().glass);
                }
                return Some(self.style.wall);
            }
            return Some(self.interior(x, z, level));
        }

        // Toit
        if pitched {
            let (level, _, rising) = self.roof_level(x, z);
            if y == level {
                return Some(self.roof_block(rising));
            }
            if y < level {
                // Pignons d'un toit à deux pans : le mur monte sous le toit aux deux bouts du faîte
                let gable = self.roof == Roof::Gable
                    && if self.ridge_along_x() { x == foot.x0 || x == foot.x1 - 1 } else { z == foot.z0 || z == foot.z1 - 1 };
                return Some(if gable { self.style.wall } else { BlockId::AIR });
            }
            return (y < ground).then_some(BlockId::AIR);
        }
        // Toit plat en terrasse, les angles montant d'un bloc au-dessus
        if y == f + h {
            return Some(self.style.ridge);
        }
        if y == f + h + 1 {
            return Some(if foot.on_corner(x, z) { self.style.corner } else { BlockId::AIR });
        }
        (y < ground).then_some(BlockId::AIR)
    }

    /// Torches posées au sol à l'intérieur (colonne, niveau au-dessus du plancher) : dans un coin du
    /// côté de la porte à chaque étage, dans les deux coins pour une taverne ou une église, et
    /// devant l'autel d'une église
    pub fn torches(&self) -> impl Iterator<Item = (i32, i32, i32)> + use<> {
        let foot = &self.foot;
        // Les deux coins intérieurs le long du mur de la porte
        let corners = match self.door {
            Side::North => [(foot.x0 + 1, foot.z0 + 1), (foot.x1 - 2, foot.z0 + 1)],
            Side::South => [(foot.x0 + 1, foot.z1 - 2), (foot.x1 - 2, foot.z1 - 2)],
            Side::West => [(foot.x0 + 1, foot.z0 + 1), (foot.x0 + 1, foot.z1 - 2)],
            Side::East => [(foot.x1 - 2, foot.z0 + 1), (foot.x1 - 2, foot.z1 - 2)],
        };
        let both = matches!(self.usage, Use::Tavern | Use::Church);
        let pick = (hash2(self.floor as u64 ^ 0x70C4, foot.x0, foot.z0) % 2) as usize;
        let storeys = if self.storeys > 1 { 2 } else { 1 };
        let in_corners = (0..storeys).flat_map(move |storey| {
            corners.into_iter().enumerate().filter(move |(i, _)| both || *i == pick).map(move |(_, (x, z))| (x, 4 * storey, z))
        });
        in_corners.chain(self.altar_column().map(|(x, z)| (x, 1, z)))
    }

    /// Colonne de l'autel d'une église : sur l'axe de la porte, devant le clocher
    pub(in crate::structures) fn altar_column(&self) -> Option<(i32, i32)> {
        if self.usage != Use::Church {
            return None;
        }
        let foot = &self.foot;
        let (dx, dz) = self.door_column();
        let inner_depth = match self.door {
            Side::North | Side::South => foot.depth(),
            _ => foot.width(),
        };
        let depth = inner_depth - 5;
        Some(match self.door {
            Side::North => (dx, foot.z0 + depth),
            Side::South => (dx, foot.z1 - 1 - depth),
            Side::West => (foot.x0 + depth, dz),
            Side::East => (foot.x1 - 1 - depth, dz),
        })
    }

    /// Intérieur, au niveau `level` au-dessus du plancher
    pub(in crate::structures) fn interior(&self, x: i32, z: i32, level: i32) -> BlockId {
        let foot = &self.foot;
        let back = self.door.opposite();
        if self.torches().any(|t| t == (x, level, z)) {
            return b().torch;
        }
        if self.storeys > 1 {
            let ladder = self.ladder_column();
            if (x, z) == ladder.0 && level < 4 {
                return facing(b().ladder, ladder.1);
            }
            if level == 3 {
                return self.style.floor;
            }
        }
        // Rang depuis le mur de la porte, et décalage depuis l'axe de la porte
        let (dx, dz) = self.door_column();
        let (depth, offset) = match self.door {
            Side::North => (z - foot.z0, x - dx),
            Side::South => (foot.z1 - 1 - z, x - dx),
            Side::West => (x - foot.x0, z - dz),
            Side::East => (foot.x1 - 1 - x, z - dz),
        };
        let inner_depth = match self.door {
            Side::North | Side::South => foot.depth(),
            _ => foot.width(),
        };
        if level == 0 {
            match self.usage {
                Use::Church => {
                    // Bancs de part et d'autre de l'allée, tournés vers l'autel ; l'autel devant le clocher
                    if depth == inner_depth - 5 && offset == 0 {
                        return b().cut_stone;
                    }
                    if depth >= 2 && depth < inner_depth - 5 && depth % 2 == 0 && offset != 0 {
                        return facing(b().plank_stairs, self.door);
                    }
                    return BlockId::AIR;
                }
                Use::Barn => {
                    let h = hash2(self.floor as u64 ^ 0xBA, x, z);
                    return if depth > 1 && h.is_multiple_of(4) { b().wheat } else { BlockId::AIR };
                }
                Use::Tavern => {
                    // Tables (une dalle haute) sur une grille, loin de la porte
                    if depth >= 2 && depth % 3 == 2 && offset.rem_euclid(3) == 1 && offset.abs() > 1 {
                        return BlockId(b().plank_slab.0 | (1 << BlockId::ROTATION_SHIFT));
                    }
                }
                Use::Home => {}
            }
            let (bx, bz) = match back {
                Side::North => (foot.x0 + 1, foot.z0 + 1),
                Side::South => (foot.x1 - 2, foot.z1 - 2),
                Side::West => (foot.x0 + 1, foot.z1 - 2),
                Side::East => (foot.x1 - 2, foot.z0 + 1),
            };
            if (x, z) == (bx, bz) {
                return b().workbench;
            }
            if foot.width() >= 6 && foot.depth() >= 6 {
                let (fx, fz) = match back {
                    Side::North => (foot.x1 - 2, foot.z0 + 1),
                    Side::South => (foot.x0 + 1, foot.z1 - 2),
                    Side::West => (foot.x0 + 1, foot.z0 + 1),
                    Side::East => (foot.x1 - 2, foot.z1 - 2),
                };
                if (x, z) == (fx, fz) {
                    return b().furnace;
                }
            }
        }
        BlockId::AIR
    }

    /// Clocher : murs creux montant au-dessus de la nef, abat-sons ouverts, toit pointu
    pub(in crate::structures) fn tower_block(&self, tower: &Rect, x: i32, y: i32, z: i32, ground: i32) -> Option<BlockId> {
        let level = y - self.floor;
        let th = self.tower_height();
        let (cx, cz) = tower.center();
        let middle = x == cx || z == cz;
        if level < th {
            if tower.on_edge(x, z) {
                if tower.on_corner(x, z) {
                    return Some(self.style.corner);
                }
                // Passage depuis la nef, du côté de la porte
                let toward_nave = match self.door {
                    Side::North => z == tower.z0,
                    Side::South => z == tower.z1 - 1,
                    Side::West => x == tower.x0,
                    Side::East => x == tower.x1 - 1,
                };
                if toward_nave && middle && level < 3 {
                    return Some(BlockId::AIR);
                }
                // Abat-sons : baies ouvertes en haut de chaque face
                if middle && (level == th - 3 || level == th - 2) {
                    return Some(BlockId::AIR);
                }
                return Some(self.style.wall);
            }
            return Some(if level == th - 4 { self.style.floor } else { BlockId::AIR });
        }
        match level - th {
            0 => Some(self.style.ridge),
            1 if (x, z) == (cx, cz) => Some(self.style.ridge),
            1 => Some(match self.style.roof {
                Some(stairs) if middle => roofing(
                    stairs,
                    if x < cx {
                        Side::East
                    } else if x > cx {
                        Side::West
                    } else if z < cz {
                        Side::South
                    } else {
                        Side::North
                    },
                ),
                _ => BlockId::AIR,
            }),
            2 if (x, z) == (cx, cz) => Some(b().cobble_slab),
            _ => (y < ground).then_some(BlockId::AIR),
        }
    }

    /// Porche : plancher, deux poteaux devant, un auvent de dalles. Sur pilotis, le porche est une
    /// plateforme portée par ses poteaux, ou un perron dont la rangée de devant descend d'une marche
    pub(in crate::structures) fn porch_block(&self, porch: &Rect, x: i32, y: i32, z: i32, ground: i32) -> Option<BlockId> {
        let f = self.floor;
        let outer = match self.door {
            Side::North => z == porch.z0,
            Side::South => z == porch.z1 - 1,
            Side::West => x == porch.x0,
            Side::East => x == porch.x1 - 1,
        };
        if self.stilts > 0 && self.steps {
            // Perron : la rangée du fond au niveau du plancher, celle de devant une marche plus bas
            let deck = if outer { f - 2 } else { f - 1 };
            if y < deck {
                return (y >= ground).then_some(self.style.foundation);
            }
            if y == deck {
                return Some(self.style.floor);
            }
            if y == f - 1 {
                return Some(BlockId::AIR);
            }
        } else if self.stilts > 0 && y < f - 1 {
            return (y >= ground && outer && porch.on_corner(x, z)).then_some(self.style.corner);
        }
        if y < f - 1 {
            return (y >= ground).then_some(self.style.foundation);
        }
        if y == f - 1 {
            return Some(self.style.floor);
        }
        let level = y - f;
        if level < 2 {
            return Some(if outer && porch.on_corner(x, z) { OAK_LOG } else { BlockId::AIR });
        }
        Some(b().plank_slab)
    }

    /// Butte de gnome : terre pleine coiffée d'herbe, une salle de trois blocs de haut sous la butte,
    /// une porte basse cerclée de bronze et des fenêtres rondes au-dessus du talus
    pub(in crate::structures) fn burrow_block(&self, x: i32, y: i32, z: i32, ground: i32) -> Option<BlockId> {
        let f = self.floor;
        let foot = &self.foot;
        let h = self.burrow_height(x, z);
        let (ox, oz) = self.door.delta();
        // Le tunnel de la porte traverse le talus
        let before_door = !foot.contains(x, z) && self.door_offset(x - ox, z - oz).is_some_and(|d| d <= self.door_width / 2);
        if before_door {
            if y == f - 1 {
                return Some(self.style.foundation);
            }
            if y >= f && y < f + self.door_height() {
                return Some(BlockId::AIR);
            }
        }
        if h == 0 {
            return None;
        }
        let top = f + h - 1;
        if y < f - 1 {
            return (y >= ground).then_some(DIRT);
        }
        if y > top {
            return (y < ground).then_some(BlockId::AIR);
        }
        if y == top {
            return Some(GRASS);
        }
        if y == f - 1 {
            return Some(if foot.contains(x, z) && !foot.on_edge(x, z) { self.style.floor } else { DIRT });
        }
        let level = y - f;
        if !foot.contains(x, z) {
            return Some(DIRT);
        }
        if foot.on_edge(x, z) {
            if let Some(d) = self.door_offset(x, z) {
                let door_h = self.door_height();
                if d <= self.door_width / 2 && level < door_h {
                    return Some(BlockId::AIR);
                }
                // Cadre de bronze autour de la porte
                if (d == self.door_width / 2 + 1 && level < door_h) || (d <= self.door_width / 2 + 1 && level == door_h) {
                    return Some(self.style.corner);
                }
            }
            let along = if z == foot.z0 || z == foot.z1 - 1 { x - foot.x0 } else { z - foot.z0 };
            let door_near = self.door_offset(x, z).is_some_and(|d| d <= self.door_width / 2 + 1);
            if level == 2 && along % 4 == 2 && !door_near && !foot.on_corner(x, z) {
                return Some(b().glass);
            }
            return Some(DIRT);
        }
        if level < 3 {
            return Some(self.interior(x, z, level));
        }
        Some(DIRT)
    }

    pub(in crate::structures) fn roof_block(&self, rising: Option<Side>) -> BlockId {
        match (self.style.roof, rising) {
            (Some(stairs), Some(side)) => roofing(stairs, side),
            _ => self.style.ridge,
        }
    }

    /// Échelle de l'étage : contre le mur du fond, à côté de l'angle opposé à l'établi
    pub(in crate::structures) fn ladder_column(&self) -> ((i32, i32), Side) {
        let foot = &self.foot;
        let back = self.door.opposite();
        let pos = match back {
            Side::North => (foot.x1 - 3, foot.z0 + 1),
            Side::South => (foot.x0 + 2, foot.z1 - 2),
            Side::West => (foot.x0 + 1, foot.z0 + 2),
            Side::East => (foot.x1 - 2, foot.z1 - 3),
        };
        (pos, back)
    }
}

/// Forge : un appentis ouvert, un mur du fond en pierre, l'âtre et sa cheminée, une enclume
#[derive(Debug, Clone, Copy)]
pub struct Forge {
    pub foot: Rect,
    pub floor: i32,
    /// Côté ouvert sur la rue
    pub front: Side,
}

impl Forge {
    pub(in crate::structures) fn top(&self) -> i32 {
        self.floor + 7
    }

    pub(in crate::structures) fn block(&self, x: i32, y: i32, z: i32, ground: i32) -> Option<BlockId> {
        let f = self.floor;
        let foot = &self.foot;
        if y < f - 1 {
            return (y >= ground).then_some(b().cobble);
        }
        if y == f - 1 {
            return Some(b().cobble);
        }
        let back = self.front.opposite();
        let on_back = match back {
            Side::North => z == foot.z0,
            Side::South => z == foot.z1 - 1,
            Side::West => x == foot.x0,
            Side::East => x == foot.x1 - 1,
        };
        let (cx, cz) = foot.center();
        let level = y - f;
        // Âtre et cheminée dans l'angle du fond
        let hearth = match back {
            Side::North => (foot.x0, foot.z0),
            Side::South => (foot.x1 - 1, foot.z1 - 1),
            Side::West => (foot.x0, foot.z1 - 1),
            Side::East => (foot.x1 - 1, foot.z0),
        };
        if (x, z) == hearth {
            return Some(if level < 6 {
                b().cobble
            } else if level == 6 {
                b().cobble_slab
            } else {
                return (y < ground).then_some(BlockId::AIR);
            });
        }
        if level < 3 {
            if on_back {
                // Le fourneau dans le mur du fond, à côté de l'âtre
                let next_to_hearth = (x - hearth.0).abs() + (z - hearth.1).abs() == 1;
                return Some(if level == 0 && next_to_hearth { b().furnace } else { b().cobble });
            }
            if foot.on_corner(x, z) {
                return Some(OAK_LOG);
            }
            if level == 0 && (x, z) == (cx, cz) {
                return Some(b().iron_trim);
            }
            if level == 0 && foot.on_edge(x, z) && !on_back && hash2(0xF0, x, z).is_multiple_of(3) {
                return Some(b().workbench);
            }
            return Some(BlockId::AIR);
        }
        if level == 3 {
            return Some(b().cobble_slab);
        }
        (y < ground).then_some(BlockId::AIR)
    }
}

/// Étal de marché : quatre poteaux, un auvent, un comptoir garni
#[derive(Debug, Clone, Copy)]
pub struct Stall {
    pub rect: Rect,
    pub front: Side,
    pub goods: BlockId,
}

impl Stall {
    pub(in crate::structures) fn block(&self, x: i32, y: i32, z: i32, ground: i32) -> Option<BlockId> {
        let r = &self.rect;
        let level = y - ground;
        let front_row = match self.front {
            Side::North => z == r.z0,
            Side::South => z == r.z1 - 1,
            Side::West => x == r.x0,
            Side::East => x == r.x1 - 1,
        };
        match level {
            -1 => Some(b().plank),
            0 | 1 if r.on_corner(x, z) => Some(OAK_LOG),
            0 => Some(if front_row { b().wood_panel } else { BlockId::AIR }),
            1 => Some(if front_row { self.goods } else { BlockId::AIR }),
            2 => Some(b().plank_slab),
            _ => None,
        }
    }
}

/// Bâtiment en ruine : murs à moitié effondrés, gravats, plancher troué
#[derive(Debug, Clone, Copy)]
pub struct RuinHouse {
    pub foot: Rect,
    pub floor: i32,
    pub height: i32,
    pub seed: u64,
}

impl RuinHouse {
    pub(in crate::structures) fn block(&self, x: i32, y: i32, z: i32, ground: i32) -> Option<BlockId> {
        let f = self.floor;
        let foot = &self.foot;
        let h = hash2(self.seed, x, z);
        let rubble = |h: u64| match h % 5 {
            0 | 1 => b().cobble,
            2 => STONE,
            3 => b().hard_stone,
            _ => b().gravel,
        };
        if y < f - 1 {
            return (y >= ground).then_some(b().cobble);
        }
        if y == f - 1 {
            // Plancher dallé, troué par endroits (le sol nu reparaît)
            return if unit(h) < 0.65 {
                Some(rubble(h >> 8))
            } else if y >= ground {
                Some(b().gravel)
            } else {
                None
            };
        }
        if foot.on_edge(x, z) {
            // Hauteur du mur : un profil irrégulier le long du pourtour, plus haut aux angles
            let along = (x - foot.x0) + (z - foot.z0);
            let a = unit(hash2(self.seed ^ 0x51, along.div_euclid(3), 0));
            let b = unit(hash2(self.seed ^ 0x51, along.div_euclid(3) + 1, 0));
            let t = along.rem_euclid(3) as f64 / 3.0;
            let profile = a + (b - a) * t;
            let corner_boost = if foot.on_corner(x, z) { 2 } else { 0 };
            let wall = ((self.height as f64 * profile).round() as i32 + corner_boost).min(self.height);
            let level = y - f;
            if level < wall {
                // Baie de fenêtre encore lisible
                if level == 1 && along % 4 == 2 && !foot.on_corner(x, z) {
                    return Some(BlockId::AIR);
                }
                return Some(rubble(h >> (8 + level as u64 % 16)));
            }
            return (y < ground).then_some(BlockId::AIR);
        }
        // Gravats éparpillés au sol
        if y == f && unit(h >> 3) < 0.10 {
            return Some(rubble(h >> 20));
        }
        (y < ground).then_some(BlockId::AIR)
    }

    pub(in crate::structures) fn top(&self) -> i32 {
        self.floor + self.height + 1
    }
}

/// Temple rond : une enceinte circulaire dont l'intérieur sert d'arène, et au fond, derrière un mur
/// courbe bombé vers l'arène, un sanctuaire fermé où l'autel se dresse sous un puits de lumière.
/// Une base haute fait le tour de l'enceinte (on n'entre que par l'avant) ; des colonnes posées
/// dessus, un peu plus hautes vers le fond, sont reliées par une couronne ; autour du sanctuaire,
/// le tour devient un mur plein qui monte jusqu'à la couronne.
///
/// Au présent, c'est une ruine : base et colonnes brisées, couronne et toit tombés, dalles envahies
/// d'herbe, la Pierre cachée sous l'autel. Dans le passé (`temples`), le même temple est intact et
/// tenu en guerre par un peuple. Les deux époques occupent exactement les mêmes colonnes.
#[derive(Debug, Clone, Copy)]
pub struct Temple {
    /// Colonne du centre de l'enceinte
    pub center: (i32, i32),
    /// Rayon de l'enceinte, base comprise
    pub radius: i32,
    /// Côté de l'entrée
    pub door: Side,
    /// Sol de l'arène (premier bloc d'air au-dessus du dallage)
    pub floor: i32,
    /// Sol naturel devant l'entrée (premier bloc d'air), là où descend l'escalier
    pub forecourt: i32,
    pub seed: u64,
}

impl Temple {
    /// Hauteur de la base qui fait le tour de l'enceinte
    pub(in crate::structures) const BASE: i32 = 3;
    /// Niveau de la couronne à l'entrée ; elle monte de `CROWN_RISE` vers le fond
    pub(in crate::structures) const CROWN_LOW: i32 = 5;
    pub(in crate::structures) const CROWN_RISE: i32 = 3;
    /// Demi-largeur de l'entrée et de la porte du sanctuaire
    pub(in crate::structures) const GATE: i32 = 1;
    /// Niveau du toit du sanctuaire, celui de la couronne au fond
    pub(in crate::structures) const ROOF: i32 = Self::CROWN_LOW + Self::CROWN_RISE;
    /// Marches de l'escalier de l'entrée, au plus
    pub(in crate::structures) const STEPS_MAX: i32 = 4;
    /// Hauteur du podium sur lequel se dresse le temple, au-dessus du sol naturel moyen
    pub(in crate::structures) const PODIUM: i32 = 2;
    /// Profondeur et demi-largeur du parvis, au pied de l'escalier
    pub(in crate::structures) const PARVIS_DEPTH: i32 = 5;
    pub(in crate::structures) const PARVIS_HALF: i32 = 5;

    /// Côté de l'entrée
    pub fn door(&self) -> Side {
        self.door
    }

    /// Colonnes de l'enceinte seule, sans l'escalier ni le parvis
    pub(in crate::structures) fn enclosure(&self) -> Rect {
        Rect::around(self.center.0, self.center.1, self.radius + 1)
    }

    /// Toutes les colonnes que le temple change : l'enceinte, et devant l'entrée la place de
    /// l'escalier le plus long et du parvis
    pub fn rect(&self) -> Rect {
        let far = -self.radius - Self::STEPS_MAX - Self::PARVIS_DEPTH;
        let (ax, az) = self.world(-Self::PARVIS_HALF, far);
        let (bx, bz) = self.world(Self::PARVIS_HALF, far);
        self.enclosure().union(&Rect::new(ax.min(bx), az.min(bz), ax.max(bx) + 1, az.max(bz) + 1))
    }

    /// Marches de l'escalier qui descend de l'entrée jusqu'au parvis
    pub(in crate::structures) fn steps(&self) -> i32 {
        (self.floor - self.forecourt).clamp(0, Self::STEPS_MAX)
    }

    /// Sol du parvis (premier bloc d'air au-dessus du dallage)
    pub(crate) fn parvis_floor(&self) -> i32 {
        self.floor - self.steps()
    }

    /// Colonne (x, z) dans le repère du temple : `u` en travers de l'axe, `v` le long de l'axe, de
    /// `-radius` (l'entrée) à `radius` (le fond)
    pub(in crate::structures) fn local(&self, x: i32, z: i32) -> (i32, i32) {
        let (a, b) = (x - self.center.0, z - self.center.1);
        let (dx, dz) = self.door.delta();
        (dz * a - dx * b, -(dx * a + dz * b))
    }

    /// Colonne du monde d'un point (u, v) du repère du temple
    pub(in crate::structures) fn world(&self, u: i32, v: i32) -> (i32, i32) {
        let (dx, dz) = self.door.delta();
        (self.center.0 - dx * v + dz * u, self.center.1 - dz * v - dx * u)
    }

    pub(in crate::structures) fn dist(u: i32, v: i32) -> f64 {
        ((u * u + v * v) as f64).sqrt()
    }

    /// Le cercle du mur du sanctuaire : centre sur l'axe, au-delà du fond, et rayon. Le mur est
    /// bombé vers l'arène et coupe l'axe au tiers de l'enceinte.
    pub(in crate::structures) fn wall_circle(&self) -> (f64, f64) {
        let r = self.radius as f64;
        let c = r + 8.0;
        (c, c - r / 3.0)
    }

    pub(in crate::structures) fn wall_dist(&self, u: i32, v: i32) -> f64 {
        let (c, _) = self.wall_circle();
        ((u * u) as f64 + (v as f64 - c).powi(2)).sqrt()
    }

    /// Le tour de l'enceinte (base, colonnes, couronne)
    pub(in crate::structures) fn on_ring(&self, u: i32, v: i32) -> bool {
        let d = Self::dist(u, v);
        let r = self.radius as f64;
        d > r - 1.5 && d <= r + 0.5
    }

    /// Dans l'enceinte, en deçà du tour
    pub(in crate::structures) fn inside(&self, u: i32, v: i32) -> bool {
        Self::dist(u, v) <= self.radius as f64 - 1.5
    }

    /// Dans la salle du sanctuaire (en deçà de son mur)
    pub(in crate::structures) fn in_sanctum_local(&self, u: i32, v: i32) -> bool {
        self.inside(u, v) && self.wall_dist(u, v) < self.wall_circle().1 - 0.75
    }

    /// Sur le mur courbe du sanctuaire
    pub(in crate::structures) fn on_sanctum_wall(&self, u: i32, v: i32) -> bool {
        self.inside(u, v) && (self.wall_dist(u, v) - self.wall_circle().1).abs() <= 0.75
    }

    /// Le tour autour du sanctuaire, qui devient un mur plein jusqu'à la couronne
    pub(in crate::structures) fn ring_of_sanctum(&self, u: i32, v: i32) -> bool {
        self.on_ring(u, v) && self.wall_dist(u, v) < self.wall_circle().1 + 0.75
    }

    /// La colonne (x, z) est dans la salle du sanctuaire
    pub fn in_sanctum(&self, x: i32, z: i32) -> bool {
        let (u, v) = self.local(x, z);
        self.in_sanctum_local(u, v)
    }

    /// Niveau de la couronne (et du toit du sanctuaire) au-dessus du sol de l'arène
    pub(in crate::structures) fn crown(&self, v: i32) -> i32 {
        let t = (v + self.radius) as f64 / (2 * self.radius) as f64;
        Self::CROWN_LOW + (Self::CROWN_RISE as f64 * t.clamp(0.0, 1.0)).round() as i32
    }

    /// Une colonne se dresse sur la base (une tous les trois blocs du tour)
    pub(in crate::structures) fn is_column(&self, u: i32, v: i32) -> bool {
        let s = (u as f64).atan2(v as f64) * self.radius as f64;
        (s.round() as i32).rem_euclid(3) == 0
    }

    /// L'entrée, percée dans le tour à l'avant
    pub(in crate::structures) fn is_gate(&self, u: i32, v: i32) -> bool {
        v < 0 && u.abs() <= Self::GATE
    }

    /// Point (u, v) de l'autel : au centre du sanctuaire, sur l'axe
    pub(in crate::structures) fn altar_local(&self) -> (i32, i32) {
        let (c, rw) = self.wall_circle();
        let front = (c - rw).ceil() as i32;
        (0, (front + self.radius - 1) / 2)
    }

    /// Colonne de l'autel
    pub(crate) fn altar(&self) -> (i32, i32) {
        let (u, v) = self.altar_local();
        self.world(u, v)
    }

    /// Centre de l'arène, entre l'entrée et le mur du sanctuaire
    pub fn arena_center(&self) -> (i32, i32) {
        let (c, rw) = self.wall_circle();
        let front = (c - rw).floor() as i32;
        self.world(0, (front - self.radius) / 2)
    }

    /// Colonne au bord du parvis, face à l'escalier de l'entrée
    pub fn approach(&self) -> (i32, i32) {
        self.world(0, -self.radius - self.steps() - Self::PARVIS_DEPTH)
    }

    /// Sol de l'escalier ou du parvis au point (u, v) devant l'entrée, et demi-largeur de cette
    /// rangée ; `None` hors de l'escalier et du parvis
    pub(in crate::structures) fn forecourt_at(&self, u: i32, v: i32) -> Option<(i32, i32)> {
        let k = -self.radius - v;
        let n = self.steps();
        let (level, half) = if (1..=n).contains(&k) {
            (self.floor - k, (2 + k).min(Self::PARVIS_HALF))
        } else if k > n && k <= n + Self::PARVIS_DEPTH {
            (self.floor - n, Self::PARVIS_HALF)
        } else {
            return None;
        };
        (u.abs() <= half).then_some((level, half))
    }

    /// Les deux braseros du parvis, de part et d'autre de l'axe : (u, v)
    pub(in crate::structures) fn parvis_braziers(&self) -> [(i32, i32); 2] {
        let v = -self.radius - self.steps() - 3;
        [(-(Self::PARVIS_HALF - 1), v), (Self::PARVIS_HALF - 1, v)]
    }

    /// Bloc de l'escalier ou du parvis dont le sol est à `level`
    pub(in crate::structures) fn forecourt_block(
        &self,
        u: i32,
        v: i32,
        y: i32,
        ground: i32,
        level: i32,
        half: i32,
        holder: Option<Culture>,
        h: u64,
    ) -> Option<BlockId> {
        let past = holder.is_some();
        let masonry = holder.map(Masonry::of);
        if y < level - 1 {
            return (y >= ground).then_some(b().hard_stone);
        }
        if y == level - 1 {
            let paved = if u.abs() <= Self::GATE {
                b().white_brick
            } else if u.abs() == half {
                b().cobble
            } else {
                b().cut_stone
            };
            if past {
                return Some(paved);
            }
            let roll = unit(mix(h ^ 0xF0));
            return Some(if roll < 0.3 {
                GRASS
            } else if roll < 0.42 {
                b().gravel
            } else {
                paved
            });
        }
        let [left, right] = self.parvis_braziers();
        let lift = y - level;
        if (u, v) == left || (u, v) == right {
            match lift {
                0 => return Some(masonry.map(|m| m.wall).unwrap_or(b().cobble)),
                1 if past => return Some(masonry.map(|m| m.light).unwrap_or(b().lantern)),
                _ => {}
            }
            // Au présent, le brasero de droite est renversé
            if !past && (u, v) == right && lift == 0 {
                return (y < ground).then_some(BlockId::AIR);
            }
        }
        if !past && lift == 0 && u == right.0 && (v == right.1 - 1 || v == right.1 - 2) {
            return Some(b().cobble);
        }
        (y < ground).then_some(BlockId::AIR)
    }

    /// Rayon de la mosaïque de l'arène
    pub(in crate::structures) fn mosaic_radius(&self) -> i32 {
        let (c, rw) = self.wall_circle();
        let front = (c - rw).floor() as i32;
        ((front + self.radius) / 2 - 2).min(7)
    }

    /// Dallage de l'arène en (u, v) : l'allée processionnelle sur l'axe, et autour du centre la
    /// mosaïque du peuple (cercle extérieur rouge, bande sombre, cercle d'ornement, huit rayons et
    /// l'emblème là où paraît le monstre). Au présent, elle est usée et fendue.
    pub(in crate::structures) fn arena_paving(&self, u: i32, v: i32, trim: BlockId, past: bool, h: u64) -> BlockId {
        let (_, av) = self.local(self.arena_center().0, self.arena_center().1);
        let w = v - av;
        let r = Self::dist(u, w);
        let m = self.mosaic_radius() as f64;
        let trim = if past { trim } else { b().cut_stone };
        let tile = if r <= 1.5 {
            trim
        } else if (m - 0.5..m + 0.5).contains(&r) {
            b().brick
        } else if (m - 1.5..m - 0.5).contains(&r) {
            b().basalt
        } else if (m - 2.5..m - 1.5).contains(&r) {
            trim
        } else if (r < m - 2.5 && (u == 0 || w == 0 || u.abs() == w.abs())) || (u.abs() <= Self::GATE && r >= m + 0.5) {
            // Les rayons de la mosaïque, et l'allée processionnelle autour d'elle
            b().white_brick
        } else {
            b().cut_stone
        };
        if past {
            return tile;
        }
        // La fente qui traverse la mosaïque
        let a = unit(mix(self.seed ^ 0xF1)) * std::f64::consts::PI;
        if r < m + 1.0 && (u as f64 * a.sin() - w as f64 * a.cos()).abs() < 0.6 {
            return b().gravel;
        }
        let roll = unit(h);
        if roll < 0.3 {
            GRASS
        } else if roll < 0.42 {
            b().gravel
        } else {
            tile
        }
    }

    /// Une rune dorée sur l'anneau d'ornement de la mosaïque, une case sur deux, quelques-unes
    /// effacées (pas sur l'allée ni dans la fente)
    pub(in crate::structures) fn rune_at(&self, u: i32, v: i32) -> bool {
        let (_, av) = self.local(self.arena_center().0, self.arena_center().1);
        let w = v - av;
        let r = Self::dist(u, w);
        let m = self.mosaic_radius() as f64;
        if !(m - 2.5..m - 1.5).contains(&r) || u.abs() <= Self::GATE {
            return false;
        }
        let a = unit(mix(self.seed ^ 0xF1)) * std::f64::consts::PI;
        if (u as f64 * a.sin() - w as f64 * a.cos()).abs() < 1.2 {
            return false;
        }
        (u + w).rem_euclid(2) == 0 && unit(mix(self.seed ^ 0x2B1 ^ ((u as u64) << 16) ^ (w as u64 & 0xFFFF))) < 0.8
    }

    /// Tambours de colonnes tombés au présent : extrémité (u, v), et s'ils sont couchés le long de
    /// l'axe ; dans l'arène, puis dehors autour de l'enceinte
    pub(in crate::structures) fn drums(&self) -> (Vec<Drum>, Vec<Drum>) {
        let r = self.radius as f64;
        let (c, rw) = self.wall_circle();
        let front = (c - rw).floor() as i32;
        let mut inside = Vec::new();
        let mut outside = Vec::new();
        for i in 0..12u64 {
            let h = mix(self.seed ^ 0xD0 ^ (i << 8));
            let along = h & 1 == 0;
            let a = unit(mix(h ^ 1)) * std::f64::consts::TAU;
            if i < 7 {
                let d = 3.0 + unit(mix(h ^ 2)) * (r - 6.0);
                let (u, v) = ((d * a.sin()).round() as i32, (d * a.cos()).round() as i32);
                // Pas sur l'allée, ni contre le mur du sanctuaire
                let cells = (0..3).map(|k| if along { (u, v + k) } else { (u + k, v) });
                if cells.clone().all(|(cu, cv)| cu.abs() > Self::GATE + 1 && self.inside(cu, cv) && cv < front - 1) {
                    inside.push((u, v, along));
                }
            } else {
                let d = r + 2.0 + unit(mix(h ^ 2)) * 1.5;
                let (u, v) = ((d * a.sin()).round() as i32, (d * a.cos()).round() as i32);
                if v > -self.radius || u.abs() > Self::PARVIS_HALF + 1 {
                    outside.push((u, v, along));
                }
            }
        }
        (inside, outside)
    }

    pub(in crate::structures) fn on_drum(drums: &[Drum], u: i32, v: i32) -> bool {
        drums.iter().any(|&(du, dv, along)| if along { u == du && (dv..dv + 3).contains(&v) } else { v == dv && (du..du + 3).contains(&u) })
    }

    /// Un brasero brûle au sommet de la colonne (u, v) dans le passé : une colonne sur quatre, sur
    /// le bord extérieur du tour
    pub(in crate::structures) fn has_brazier(&self, u: i32, v: i32) -> bool {
        if !self.on_ring(u, v) || self.ring_of_sanctum(u, v) || self.is_gate(u, v) || !self.is_column(u, v) {
            return false;
        }
        if Self::dist(u, v) <= self.radius as f64 - 0.5 {
            return false;
        }
        let s = ((u as f64).atan2(v as f64) * self.radius as f64).round() as i32;
        s.rem_euclid(12) == 6
    }

    /// Éclats du Néant semés au présent autour de la cache de la Pierre
    pub(in crate::structures) fn void_shard(&self, u: i32, v: i32) -> bool {
        let (au, av) = self.altar_local();
        let ring = (u - au).abs().max((v - av).abs());
        (2..=3).contains(&ring) && unit(hash2(self.seed ^ 0x5A, u, v)) < 0.3
    }

    /// Lanternes posées sur la base dans le passé : (u, v)
    pub(in crate::structures) fn ring_lights(&self) -> Vec<(i32, i32)> {
        let r = self.radius as f64 - 0.5;
        [40.0f64, 75.0, 110.0, -40.0, -75.0, -110.0]
            .iter()
            .map(|deg| {
                // angle compté depuis l'entrée
                let a = (180.0 - deg).to_radians();
                ((r * a.sin()).round() as i32, (r * a.cos()).round() as i32)
            })
            .filter(|&(u, v)| self.on_ring(u, v) && !self.ring_of_sanctum(u, v) && !self.is_column(u, v))
            .collect()
    }

    /// Retrait du point (u, v) depuis le bord du toit du sanctuaire (négatif : hors du toit)
    pub(in crate::structures) fn roof_inset(&self, u: i32, v: i32) -> f64 {
        let to_ring = self.radius as f64 + 0.5 - Self::dist(u, v);
        let to_wall = self.wall_dist(u, v) - (self.wall_circle().1 - 0.75);
        to_ring.min(-to_wall)
    }

    /// Toit du sanctuaire intact, au niveau `level` (au moins `ROOF`) : une dalle au niveau de la
    /// couronne bordée d'une corniche, deux gradins en retrait, et au sommet un lanternon autour du
    /// puits de lumière, coiffé de cristaux à ses coins. Le puits reste ouvert jusqu'au ciel.
    pub(in crate::structures) fn roof_block(&self, u: i32, v: i32, level: i32, trim: BlockId) -> Option<BlockId> {
        let inset = self.roof_inset(u, v);
        if inset < 0.0 {
            return None;
        }
        let (au, av) = self.altar_local();
        let (ru, rv) = ((u - au).abs(), (v - av).abs());
        if ru <= 1 && rv <= 1 {
            return None;
        }
        let tier = level - Self::ROOF;
        let lantern = ru.max(rv) == 2;
        match tier {
            0 => Some(if inset < 1.0 { trim } else { b().cut_stone }),
            1 if inset >= 2.0 => Some(b().cut_stone),
            2 if inset >= 4.0 || lantern => Some(b().cut_stone),
            3 if lantern => Some(if ru == 2 && rv == 2 { b().cut_crystal } else { trim }),
            _ => None,
        }
    }

    /// Bloc du temple à l'époque donnée : `holder` est le peuple qui le tient dans le passé, `None`
    /// au présent
    pub(in crate::structures) fn block_at(&self, holder: Option<Culture>, x: i32, y: i32, z: i32, ground: i32) -> Option<BlockId> {
        let (u, v) = self.local(x, z);
        let d = Self::dist(u, v);
        let h = hash2(self.seed ^ 0x7E3B, x, z);
        let past = holder.is_some();
        if d > self.radius as f64 + 0.5 {
            if let Some((level, half)) = self.forecourt_at(u, v) {
                return self.forecourt_block(u, v, y, ground, level, half, holder, h);
            }
            // Au présent, des tambours de colonnes ont roulé hors de l'enceinte
            if !past && y == ground && Self::on_drum(&self.drums().1, u, v) {
                return Some(b().cut_stone);
            }
            return None;
        }
        let f = self.floor;
        let masonry = holder.map(Masonry::of);
        let trim = holder.map(temple_trim).unwrap_or(b().gilding);
        if y < f - 2 {
            return (y >= ground).then_some(b().hard_stone);
        }
        let ring = self.on_ring(u, v);
        let gate = ring && self.is_gate(u, v);
        let sanct_ring = self.ring_of_sanctum(u, v);
        let sanct = self.in_sanctum_local(u, v);
        let sanct_wall = self.on_sanctum_wall(u, v);
        let altar = (u, v) == self.altar_local();
        if y < f {
            if y == f - 2 {
                return Some(b().cut_stone);
            }
            // Le dallage : allée processionnelle sur l'axe, mosaïque autour du centre de l'arène
            if ring || sanct || sanct_wall {
                return Some(b().cut_stone);
            }
            return Some(self.arena_paving(u, v, trim, past, h));
        }
        let level = y - f;
        // Au présent, un cercle de runes dorées encore lisible sur l'anneau d'ornement de la mosaïque
        if level == 0 && !past && !ring && !sanct && !sanct_wall && self.rune_at(u, v) {
            return Some(b().golden_rune);
        }
        let crown = self.crown(v);
        let broken = |max: i32, salt: u64| -> i32 { (unit(mix(h ^ salt)) * (max + 1) as f64) as i32 };
        // Le tour de l'enceinte
        if ring && !gate {
            if sanct_ring {
                // Mur plein autour du sanctuaire, jusqu'au toit
                if past && level >= Self::ROOF {
                    return self.roof_block(u, v, level, trim).or((y < ground).then_some(BlockId::AIR));
                }
                let top = if past { Self::ROOF } else { 1 + self.fallen(u, v, Self::ROOF - 1, 0x51) };
                if level < top {
                    if !past && d > self.radius as f64 - 0.5 && unit(mix(h ^ 0x1D ^ level as u64)) < 0.18 {
                        return Some(b().dark_leaf);
                    }
                    return Some(masonry.map(|m| m.wall).unwrap_or(b().cobble));
                }
                if !past && level == top && unit(mix(h ^ 0x30)) < 0.3 {
                    return Some(b().green_leaf);
                }
                return (y < ground).then_some(BlockId::AIR);
            }
            let column = self.is_column(u, v);
            if past {
                if level < Self::BASE {
                    return Some(masonry.map(|m| m.wall).unwrap_or(b().cobble));
                }
                if column && level < crown {
                    return Some(b().cut_stone);
                }
                if level == crown {
                    return Some(if d > self.radius as f64 - 0.5 { trim } else { b().cut_stone });
                }
                if level == crown + 1 && self.has_brazier(u, v) {
                    return Some(masonry.map(|m| m.light).unwrap_or(b().lantern));
                }
                if level == Self::BASE && self.ring_lights().contains(&(u, v)) {
                    return Some(masonry.map(|m| m.light).unwrap_or(b().lantern));
                }
            } else {
                // La base s'est effondrée par pans, les colonnes sont brisées, la couronne est tombée
                let chunk = ((u as f64).atan2(v as f64) * self.radius as f64 / 4.0).round() as i32;
                let base = (unit(hash2(self.seed ^ 0xBA5E, chunk, 0)) * (Self::BASE + 1) as f64) as i32;
                let outer = d > self.radius as f64 - 0.5;
                if level < base.max(1) {
                    // Le lierre couvre la face extérieure par plaques
                    if outer && unit(mix(h ^ 0x1D)) < 0.2 {
                        return Some(b().dark_leaf);
                    }
                    return Some(if unit(mix(h ^ 0x7)) < 0.3 { b().cobble } else { STONE });
                }
                let stump = if column { broken(crown, 0xC01) } else { 0 };
                if level < stump {
                    return Some(if outer && unit(mix(h ^ 0x1E ^ level as u64)) < 0.15 { b().dark_leaf } else { b().cut_stone });
                }
                // La mousse coiffe ce qui reste debout
                if level == base.max(1).max(stump) && unit(mix(h ^ 0x30)) < 0.3 {
                    return Some(b().green_leaf);
                }
            }
            return (y < ground).then_some(BlockId::AIR);
        }
        if gate {
            // Le linteau de l'entrée porte la couronne
            if past && level == crown {
                return Some(trim);
            }
            return (y < ground).then_some(BlockId::AIR);
        }
        // Le mur courbe du sanctuaire, sa porte face à l'arène
        if sanct_wall {
            let door = u.abs() <= Self::GATE && (1..=3).contains(&level);
            if level == 0 {
                return Some(b().cut_stone);
            }
            if door {
                return Some(BlockId::AIR);
            }
            if past && level >= Self::ROOF {
                return self.roof_block(u, v, level, trim).or((y < ground).then_some(BlockId::AIR));
            }
            let top = if past { Self::ROOF - 1 } else { 2 + self.fallen(u, v, Self::ROOF - 2, 0x52) };
            if level <= top {
                return Some(masonry.map(|m| m.wall).unwrap_or(b().cobble));
            }
            return (y < ground).then_some(BlockId::AIR);
        }
        if sanct {
            // Le sol surélevé d'un bloc
            if level == 0 {
                return Some(if altar && !past { BlockId::AIR } else { b().cut_stone });
            }
            if altar {
                match level {
                    1 => return Some(if past { b().gilding } else { b().cut_stone }),
                    2 => return Some(if past { BlockId::AIR } else { b().cut_crystal }),
                    _ => {}
                }
            }
            if past {
                // Le toit, ouvert au-dessus de l'autel en puits de lumière
                let (au, av) = self.altar_local();
                if level >= Self::ROOF {
                    return self.roof_block(u, v, level, trim).or((y < ground).then_some(BlockId::AIR));
                }
                // Deux lanternes de part et d'autre de l'autel
                if level == 1 && v == av && (u - au).abs() == 2 {
                    return Some(masonry.map(|m| m.light).unwrap_or(b().lantern));
                }
            } else if level == 1 && self.void_shard(u, v) {
                return Some(b().void_rock);
            } else if level == 1 && unit(mix(h ^ 0x13)) < 0.06 {
                return Some(b().cut_stone);
            }
            return (y < ground).then_some(BlockId::AIR);
        }
        // L'arène : au présent, des tambours de colonnes tombés et des pierres éparses
        if !past && level == 0 && (Self::on_drum(&self.drums().0, u, v) || unit(mix(h ^ 0x13)) < 0.03) {
            return Some(b().cut_stone);
        }
        // Une marche devant la porte du sanctuaire
        if level == 0 && u.abs() <= Self::GATE && self.wall_dist(u, v) - self.wall_circle().1 <= 1.75 {
            return Some(b().cobble_slab);
        }
        (y < ground).then_some(BlockId::AIR)
    }

    /// Hauteur restante d'un pan de mur effondré au point (u, v), de 0 à `max` : les pans de quatre
    /// blocs de long tombent ensemble, si bien que la ruine garde des murs et non des piquets
    pub(in crate::structures) fn fallen(&self, u: i32, v: i32, max: i32, salt: u64) -> i32 {
        let chunk = ((u as f64).atan2(v as f64 - self.radius as f64) * self.radius as f64 / 4.0).round() as i32;
        let a = unit(hash2(self.seed ^ salt, chunk, 0));
        (a * a * (max + 1) as f64) as i32
    }

    /// Bloc de la ruine, au présent
    pub(in crate::structures) fn block(&self, x: i32, y: i32, z: i32, ground: i32) -> Option<BlockId> {
        self.block_at(None, x, y, z, ground)
    }

    /// Bloc du temple intact, dans le passé, tenu par le peuple `holder`
    pub(crate) fn past_block(&self, holder: Culture, x: i32, y: i32, z: i32, ground: i32) -> Option<BlockId> {
        self.block_at(Some(holder), x, y, z, ground)
    }

    /// Blocs qui éclairent le temple intact : position (altitude comprise)
    pub(crate) fn past_light_spots(&self) -> Vec<(i32, i32, i32)> {
        let f = self.floor;
        let mut spots: Vec<(i32, i32, i32)> = self
            .ring_lights()
            .into_iter()
            .map(|(u, v)| {
                let (x, z) = self.world(u, v);
                (x, f + Self::BASE, z)
            })
            .collect();
        let (au, av) = self.altar_local();
        for du in [-2, 2] {
            let (x, z) = self.world(au + du, av);
            spots.push((x, f + 1, z));
        }
        let r = self.radius;
        for v in -r..=r {
            for u in -r..=r {
                if self.has_brazier(u, v) {
                    let (x, z) = self.world(u, v);
                    spots.push((x, f + self.crown(v) + 1, z));
                }
            }
        }
        for (u, v) in self.parvis_braziers() {
            let (x, z) = self.world(u, v);
            spots.push((x, self.parvis_floor() + 1, z));
        }
        spots
    }

    /// Emplacement de la Pierre du Néant : au présent, la cache creusée sous l'autel ; dans le
    /// passé, sur l'autel doré, sous le puits de lumière. Le générateur y laisse de l'air.
    pub fn stone_slot(&self, past: bool) -> (i32, i32, i32) {
        let (x, z) = self.altar();
        (x, if past { self.floor + 2 } else { self.floor }, z)
    }

    /// Plus haut bloc (exclu) que pose le temple, à l'une ou l'autre époque
    pub(crate) fn top(&self) -> i32 {
        self.floor + Self::ROOF + 5
    }
}

/// Tambour de colonne couché, long de trois blocs : extrémité (u, v) dans le repère du temple, et
/// s'il est couché le long de l'axe
pub(in crate::structures) type Drum = (i32, i32, bool);

/// Ornement de la corniche d'un temple tenu par `holder`
pub(in crate::structures) fn temple_trim(holder: Culture) -> BlockId {
    match holder {
        Culture::Nains | Culture::Gnomes => b().bronze_trim,
        Culture::HautsElfes | Culture::Aasimars | Culture::Sylphes => b().silver_trim,
        Culture::DemiOrques | Culture::Revenants => b().iron_trim,
        _ => b().gilding,
    }
}

/// Tour ronde en ruine
#[derive(Debug, Clone, Copy)]
pub struct RuinTower {
    pub center: (i32, i32),
    pub radius: i32,
    pub floor: i32,
    pub height: i32,
    pub seed: u64,
}

impl RuinTower {
    pub(in crate::structures) fn block(&self, x: i32, y: i32, z: i32, ground: i32) -> Option<BlockId> {
        let (dx, dz) = ((x - self.center.0) as f64, (z - self.center.1) as f64);
        let d = (dx * dx + dz * dz).sqrt();
        let r = self.radius as f64;
        if d > r + 0.5 {
            return None;
        }
        let f = self.floor;
        if y < f - 1 {
            return (y >= ground).then_some(b().cobble);
        }
        if y == f - 1 {
            return Some(if unit(hash2(self.seed, x, z)) < 0.7 { b().cobble } else { b().gravel });
        }
        if d > r - 0.5 {
            // Hauteur du mur selon l'angle : une brèche profonde d'un côté, un pan haut de l'autre
            let angle = dz.atan2(dx);
            let phase = unit(self.seed) * std::f64::consts::TAU;
            let profile = 0.5 + 0.5 * (angle + phase).cos();
            let jag = (hash2(self.seed ^ 0x44, x, z) % 3) as i32;
            let wall = (self.height as f64 * profile) as i32 + jag;
            let level = y - f;
            // Porte au pied de la brèche
            let door = (angle + phase - std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) < 0.35;
            if level < wall && !(door && level < 2) {
                // Meurtrières
                if level % 4 == 2 && hash2(self.seed ^ 0x45, x, z).is_multiple_of(4) {
                    return Some(BlockId::AIR);
                }
                return Some(if hash2(self.seed ^ 0x46, x, y).is_multiple_of(4) { STONE } else { b().cobble });
            }
            return (y < ground).then_some(BlockId::AIR);
        }
        if y == f && unit(hash2(self.seed ^ 0x47, x, z)) < 0.12 {
            return Some(b().gravel);
        }
        (y < ground).then_some(BlockId::AIR)
    }

    pub(in crate::structures) fn top(&self) -> i32 {
        self.floor + self.height + 3
    }
}

/// Une pièce du plan d'un établissement
#[derive(Debug, Clone, Copy)]
pub enum Piece {
    /// Rue ou place : le dessus du sol pavé, qui suit le terrain
    Paving {
        rect: Rect,
        block: BlockId,
    },
    /// Champ cultivé, bordé de rondins et irrigué par des rigoles
    Field {
        rect: Rect,
        crop: BlockId,
        rows_along_x: bool,
    },
    House(House),
    Forge(Forge),
    /// Étal de marché, qui suit le terrain
    Stall(Stall),
    /// Puits de 3 × 3 couvert d'un petit toit
    Well {
        rect: Rect,
        floor: i32,
    },
    /// Fontaine de 5 × 5, une colonne au milieu
    Fountain {
        rect: Rect,
        floor: i32,
    },
    /// Lampadaire : un poteau et une lumière
    Lamp {
        x: i32,
        z: i32,
        masonry: Masonry,
    },
    /// Pan de rempart d'un bloc d'épaisseur, crénelé (ou palissade de pieux), qui suit le terrain.
    /// `walk` : la rangée intérieure, sans créneaux, dont le dessus est le chemin de ronde
    Rampart {
        rect: Rect,
        masonry: Masonry,
        walk: bool,
    },
    /// Porte de ville percée dans le rempart (`walk` : sous le chemin de ronde, voir `Rampart`)
    Gate {
        rect: Rect,
        masonry: Masonry,
        walk: bool,
    },
    /// Échelle collée au mur `back` de sa colonne, du sol jusque sous l'altitude `top` (exclue)
    Ladder {
        x: i32,
        z: i32,
        back: Side,
        top: i32,
    },
    /// Tour d'angle du rempart
    Tower {
        rect: Rect,
        floor: i32,
        masonry: Masonry,
    },
    RuinHouse(RuinHouse),
    Temple(Temple),
    RuinTower(RuinTower),
    /// Arène des Demi-orques : un anneau de pierre dure ouvert aux quatre vents, un sol de sable
    Arena {
        rect: Rect,
        floor: i32,
    },
    /// Ossuaire des Revenants : un caveau de pierre du vide sur un socle, une lumière bleue au sommet
    Ossuary {
        rect: Rect,
        floor: i32,
    },
    /// Obélisque des Sylphes : une aiguille de cristal sur un socle, une lanterne à la pointe
    Obelisk {
        rect: Rect,
        floor: i32,
    },
    /// Sanctuaire des Aasimars : colonnade, toit blanc cerclé d'or, cristal au sommet, lumière au centre
    Sanctuary {
        rect: Rect,
        floor: i32,
    },
    /// Terrasse des Aasimars : une plateforme blanche portée par une colonne, qu'on atteint en volant.
    /// `floor` : sol au pied de la colonne ; la plateforme est à `floor + height`
    Terrace {
        rect: Rect,
        floor: i32,
        height: i32,
    },
    /// Mât totem : un tronc coiffé et cerclé d'ornements
    Totem {
        x: i32,
        z: i32,
        top: BlockId,
    },
    /// Enclos de chasse : une barrière de chêne et son passage
    Pen {
        rect: Rect,
    },
    /// Donjon royal : trois étages en retrait, fenêtres, couronne dorée et flèche
    Keep {
        rect: Rect,
        floor: i32,
        masonry: Masonry,
    },
    /// Douves : de l'eau jusqu'au ras du sol
    Moat {
        rect: Rect,
    },
    /// Hôtel de ville : une halle à deux niveaux, son beffroi au milieu de la façade sud
    TownHall {
        rect: Rect,
        floor: i32,
    },
}

impl Piece {
    /// Colonnes que la pièce peut changer
    pub fn rect(&self) -> Rect {
        match self {
            Piece::Paving { rect, .. }
            | Piece::Field { rect, .. }
            | Piece::Well { rect, .. }
            | Piece::Fountain { rect, .. }
            | Piece::Rampart { rect, .. }
            | Piece::Gate { rect, .. }
            | Piece::Tower { rect, .. } => *rect,
            Piece::House(house) => house.rect(),
            Piece::Forge(forge) => forge.foot,
            Piece::Stall(stall) => stall.rect,
            Piece::Lamp { x, z, .. } | Piece::Ladder { x, z, .. } => Rect::sized(*x, *z, 1, 1),
            Piece::RuinHouse(r) => r.foot,
            Piece::Temple(t) => t.rect(),
            Piece::RuinTower(t) => Rect::around(t.center.0, t.center.1, t.radius),
            Piece::Arena { rect, .. }
            | Piece::Ossuary { rect, .. }
            | Piece::Obelisk { rect, .. }
            | Piece::Sanctuary { rect, .. }
            | Piece::Terrace { rect, .. }
            | Piece::Pen { rect }
            | Piece::Keep { rect, .. }
            | Piece::Moat { rect }
            | Piece::TownHall { rect, .. } => *rect,
            Piece::Totem { x, z, .. } => Rect::sized(*x, *z, 1, 1),
        }
    }

    /// Altitudes que la pièce peut changer dans une colonne de sol naturel `ground`
    pub(in crate::structures) fn span(&self, ground: i32) -> Range<i32> {
        let span = |floor: i32, below: i32, top: i32| floor.min(ground) - below..top.max(ground);
        match self {
            Piece::Paving { .. } => ground - 1..ground,
            Piece::Field { .. } => ground - 1..ground + 1,
            Piece::Lamp { .. } => ground..ground + LAMP_LIGHT + 1,
            Piece::Ladder { top, .. } => ground..(*top).max(ground),
            Piece::Rampart { masonry, .. } | Piece::Gate { masonry, .. } => ground - 1..ground + masonry.height + 1,
            Piece::House(h) => span(h.floor, 1, h.top()),
            Piece::Forge(forge) => span(forge.floor, 1, forge.top()),
            Piece::Stall(_) => ground - 1..ground + 3,
            Piece::Well { floor, .. } => span(*floor, 5, floor + 4),
            Piece::Fountain { floor, .. } => span(*floor, 3, floor + 3),
            Piece::Tower { floor, masonry, .. } => span(*floor, 1, floor + masonry.tower_top()),
            Piece::RuinHouse(r) => span(r.floor, 1, r.top()),
            Piece::Temple(t) => span(t.parvis_floor(), 3, t.top()),
            Piece::RuinTower(t) => span(t.floor, 1, t.top()),
            Piece::Arena { floor, .. } => span(*floor, 3, floor + 4),
            Piece::Ossuary { floor, .. } => span(*floor, 3, floor + 7),
            Piece::Obelisk { floor, .. } => span(*floor, 3, floor + OBELISK_HEIGHT + 2),
            Piece::Sanctuary { floor, .. } => span(*floor, 3, floor + 15),
            Piece::Terrace { floor, height, .. } => (*floor).min(ground) - 1..(floor + height + 2).max(ground),
            Piece::Totem { .. } => ground..ground + TOTEM_HEIGHT + 1,
            Piece::Pen { .. } => ground..ground + 1,
            Piece::Keep { floor, .. } => span(*floor, 1, floor + KEEP_TOP),
            Piece::Moat { .. } => ground - MOAT_DEPTH..ground,
            Piece::TownHall { floor, .. } => span(*floor, 1, floor + HALL_TOP),
        }
    }

    pub(in crate::structures) fn block(&self, x: i32, y: i32, z: i32, ground: i32) -> Option<BlockId> {
        match self {
            Piece::Paving { block, .. } => (y == ground - 1).then_some(*block),
            Piece::Field { rect, crop, rows_along_x } => {
                if rect.on_edge(x, z) {
                    return (y == ground - 1).then_some(OAK_LOG);
                }
                let row = if *rows_along_x { z - rect.z0 } else { x - rect.x0 };
                if row % 4 == 0 {
                    return (y == ground - 1).then_some(WATER);
                }
                if y == ground - 1 {
                    Some(b().farmland)
                } else if y == ground {
                    Some(*crop)
                } else {
                    None
                }
            }
            Piece::House(house) => house.block(x, y, z, ground),
            Piece::Forge(forge) => forge.block(x, y, z, ground),
            Piece::Stall(stall) => stall.block(x, y, z, ground),
            Piece::Well { rect, floor } => {
                let f = *floor;
                let (cx, cz) = rect.center();
                if (x, z) == (cx, cz) {
                    if y >= f - 5 && y < f {
                        return Some(WATER);
                    }
                    return (y >= f && y < f + 3).then_some(BlockId::AIR).or((y == f + 3).then_some(b().plank_slab));
                }
                if y < f - 1 {
                    return (y >= ground).then_some(b().cobble);
                }
                if y == f - 1 || y == f {
                    return Some(b().cobble);
                }
                if y < f + 3 {
                    return Some(if rect.on_corner(x, z) { OAK_LOG } else { BlockId::AIR });
                }
                (y == f + 3).then_some(b().plank_slab)
            }
            Piece::Fountain { rect, floor } => {
                let f = *floor;
                let (cx, cz) = rect.center();
                if y < f - 2 {
                    return (y >= ground).then_some(b().cut_stone);
                }
                if (x, z) == (cx, cz) {
                    return match y - f {
                        -2..=1 => Some(b().cut_stone),
                        2 => Some(b().torch),
                        _ => (y < ground).then_some(BlockId::AIR),
                    };
                }
                if rect.on_edge(x, z) {
                    return if y < f + 1 { Some(b().cut_stone) } else { (y < ground).then_some(BlockId::AIR) };
                }
                if y == f - 2 {
                    return Some(b().cut_stone);
                }
                if y < f {
                    return Some(WATER);
                }
                (y < ground || y == f).then_some(BlockId::AIR)
            }
            Piece::Lamp { masonry, .. } => match y - ground {
                // Socle, fût de barrière, lanterne au sommet
                0 => Some(masonry.accent),
                1..LAMP_LIGHT => Some(masonry.post),
                LAMP_LIGHT => Some(masonry.light),
                _ => None,
            },
            Piece::Ladder { back, .. } => Some(facing(b().ladder, *back)),
            Piece::Rampart { masonry: m, walk, .. } => {
                let level = y - ground;
                if level < 0 {
                    return (level == -1).then_some(if m.palisade { m.wall } else { b().cobble });
                }
                // Chemin de ronde : le dessus plat de la rangée intérieure, sous le ciel
                if *walk && level >= m.height {
                    return Some(BlockId::AIR);
                }
                if m.palisade {
                    // Pieux jointifs, un sur deux dépassant en pointe
                    if level < m.height {
                        return Some(if (x + z).rem_euclid(5) == 0 { m.accent } else { m.wall });
                    }
                    return (level == m.height && (x + z) % 2 == 0).then_some(m.cap);
                }
                if level < m.height {
                    return Some(if (x * 7 + y * 3 + z * 5).rem_euclid(11) == 0 { m.accent } else { m.wall });
                }
                (level == m.height && (x + z) % 2 == 0).then_some(m.cap)
            }
            Piece::Gate { masonry: m, walk, .. } => {
                let level = y - ground;
                match level {
                    l if *walk && l >= m.height => Some(BlockId::AIR),
                    -1 => Some(if m.palisade { m.wall } else { b().cobble }),
                    0..=2 => Some(BlockId::AIR),
                    3 => Some(m.cap),
                    l if l < m.height => Some(m.wall),
                    l if l == m.height => ((x + z) % 2 == 0).then_some(m.cap),
                    _ => None,
                }
            }
            Piece::Tower { rect, floor, masonry: m } => {
                let f = *floor;
                let h = m.tower_height;
                if y < f - 1 {
                    return (y >= ground).then_some(m.wall);
                }
                if y == f - 1 {
                    return Some(m.wall);
                }
                let level = y - f;
                let (cx, cz) = rect.center();
                // Flèche : pyramide qui se resserre au-dessus du chemin de ronde, et sa pointe
                if let (Some(spire), true) = (m.spire, level >= h) {
                    let ring = (x - cx).abs().max((z - cz).abs());
                    let k = level - h;
                    let width = (rect.width() / 2 - k).max(0);
                    if ring <= width && k < 3 {
                        return Some(if k == 0 && rect.on_edge(x, z) { m.cap } else { spire });
                    }
                    if (x, z) == (cx, cz) && k == 3 {
                        return Some(spire);
                    }
                    return (y < ground).then_some(BlockId::AIR);
                }
                if rect.on_edge(x, z) {
                    if level < h {
                        // Meurtrières au milieu de chaque côté
                        if (level == 3 || level == 6) && !rect.on_corner(x, z) && (x == cx || z == cz) {
                            return Some(BlockId::AIR);
                        }
                        return Some(if level == h - 1 {
                            m.cap
                        } else if rect.on_corner(x, z) && m.palisade {
                            m.accent
                        } else {
                            m.wall
                        });
                    }
                    if level == h {
                        return Some(if (x + z) % 2 == 0 { m.cap } else { BlockId::AIR });
                    }
                    return (y < ground).then_some(BlockId::AIR);
                }
                if level == h - 1 {
                    return Some(m.deck);
                }
                if level < h + 1 {
                    return Some(BlockId::AIR);
                }
                (y < ground).then_some(BlockId::AIR)
            }
            Piece::RuinHouse(r) => r.block(x, y, z, ground),
            Piece::Temple(t) => t.block(x, y, z, ground),
            Piece::RuinTower(t) => t.block(x, y, z, ground),
            Piece::Arena { rect, floor } => arena_block(rect, *floor, x, y, z, ground),
            Piece::Ossuary { rect, floor } => ossuary_block(rect, *floor, x, y, z, ground),
            Piece::Obelisk { rect, floor } => obelisk_block(rect, *floor, x, y, z, ground),
            Piece::Sanctuary { rect, floor } => sanctuary_block(rect, *floor, x, y, z, ground),
            Piece::Terrace { rect, floor, height } => {
                let (cx, cz) = rect.center();
                let column = (x == cx || x == cx - 1) && (z == cz || z == cz - 1);
                let deck = floor + height;
                if y < deck {
                    return (column && y >= (*floor).min(ground) - 1).then_some(b().cut_stone);
                }
                if y == deck {
                    return Some(b().white_brick);
                }
                if y == deck + 1 {
                    if (x, z) == (cx, cz) {
                        return Some(b().cut_crystal);
                    }
                    return (rect.on_edge(x, z) && (x + z) % 2 == 0).then_some(b().gilding);
                }
                None
            }
            Piece::Totem { top, .. } => match y - ground {
                // Tronc, deux anneaux d'ornements, la coiffe
                3 | 5 => Some(*top),
                0..TOTEM_HEIGHT => Some(OAK_LOG),
                TOTEM_HEIGHT => Some(*top),
                _ => None,
            },
            Piece::Pen { rect } => {
                if y != ground || !rect.on_edge(x, z) {
                    return None;
                }
                // Passage au milieu du côté nord
                let (cx, _) = rect.center();
                Some(if z == rect.z0 && (x - cx).abs() <= 0 { BlockId::AIR } else { b().oak_fence })
            }
            Piece::Keep { rect, floor, masonry } => keep_block(rect, *floor, masonry, x, y, z, ground),
            Piece::Moat { .. } => (y >= ground - MOAT_DEPTH && y < ground).then_some(WATER),
            Piece::TownHall { rect, floor } => town_hall_block(rect, *floor, x, y, z, ground),
        }
    }
}

/// Plus haut niveau (exclu) du donjon royal au-dessus de son plancher
pub(in crate::structures) const KEEP_TOP: i32 = KEEP_TIERS[2].2 + 8;
/// Étages du donjon royal : retrait depuis le bord, premier et dernier niveau (exclu)
pub(in crate::structures) const KEEP_TIERS: [(i32, i32, i32); 3] = [(0, 0, 16), (4, 16, 28), (7, 28, 38)];
/// Profondeur des douves
pub(in crate::structures) const MOAT_DEPTH: i32 = 4;

/// Plus haut niveau (exclu) de l'hôtel de ville (la pointe de son beffroi)
pub(in crate::structures) const HALL_TOP: i32 = 33;
/// Hauteur des murs de la halle de l'hôtel de ville
pub(in crate::structures) const HALL_WALL: i32 = 9;

/// Bloc de l'hôtel de ville en (x, y, z) : halle de briques blanchies, chaînes d'angle et
/// bandeaux de pierre taillée, toit de briques à deux pans ; beffroi carré au milieu de la façade
/// sud (porte dorée, horloge, chambre des cloches ouverte, flèche à pointe dorée)
pub(in crate::structures) fn town_hall_block(rect: &Rect, floor: i32, x: i32, y: i32, z: i32, ground: i32) -> Option<BlockId> {
    let f = floor;
    if y < f - 1 {
        return (y >= ground).then_some(b().cut_stone);
    }
    if y == f - 1 {
        return Some(b().cut_stone);
    }
    let level = y - f;
    let (cx, _) = rect.center();
    let dx = x - cx;
    // Beffroi : 5 × 5 contre la façade sud
    let (bz0, bz1) = (rect.z1 - 5, rect.z1);
    if dx.abs() <= 2 && z >= bz0 && z < bz1 {
        let edge = dx.abs() == 2 || z == bz0 || z == bz1 - 1;
        let corner = dx.abs() == 2 && (z == bz0 || z == bz1 - 1);
        let front = z == bz1 - 1;
        let bz = z - (bz0 + 2);
        return match level {
            // Portail doré
            0..=2 if front && dx.abs() <= 1 => Some(BlockId::AIR),
            3 if front && dx.abs() <= 1 => Some(b().gilding),
            l if l < 18 => {
                if !edge {
                    return Some(if l == 4 || l == 12 || l == 17 { b().plank } else { BlockId::AIR });
                }
                if corner || l == 17 {
                    return Some(b().cut_stone);
                }
                // Horloge
                if (front || z == bz0) && dx.abs() <= 1 && (14..=16).contains(&l) {
                    return Some(if dx == 0 && l == 15 {
                        b().gilding
                    } else if dx == 0 || l == 15 {
                        b().bronze_trim
                    } else {
                        b().white_brick
                    });
                }
                if (l == 7 || l == 10) && !corner && (dx == 0 || bz == 0) {
                    return Some(b().glass);
                }
                Some(b().white_brick)
            }
            // Chambre des cloches : piliers d'angle, une lanterne au milieu
            18..=20 => Some(if corner {
                b().cut_stone
            } else if (dx, bz) == (0, 0) && level == 19 {
                b().lantern
            } else {
                BlockId::AIR
            }),
            21 => Some(if edge { b().cut_stone } else { b().plank }),
            22 if corner => Some(b().cut_stone),
            l => {
                let k = l - 22;
                let ring = dx.abs().max(bz.abs());
                if ring <= 2 - k / 3 && k < 9 {
                    return Some(b().brick);
                }
                if (dx, bz) == (0, 0) && (9..11).contains(&k) {
                    return Some(b().gilding);
                }
                (y < ground).then_some(BlockId::AIR)
            }
        };
    }
    // Halle : toit à deux pans le long de x
    let half_d = rect.depth() / 2;
    let dz = z - (rect.z0 + half_d);
    let edge = x == rect.x0 || x == rect.x1 - 1 || z == rect.z0 || z == rect.z1 - 1;
    let corner = (x == rect.x0 || x == rect.x1 - 1) && (z == rect.z0 || z == rect.z1 - 1);
    if level < HALL_WALL {
        if !edge {
            return Some(if level == 4 { b().plank } else { BlockId::AIR });
        }
        if corner || level == 4 || level == HALL_WALL - 1 {
            return Some(b().cut_stone);
        }
        let along = if z == rect.z0 || z == rect.z1 - 1 { dx } else { dz };
        if (level == 2 || level == 6) && along.rem_euclid(2) == 0 {
            return Some(b().glass);
        }
        return Some(b().white_brick);
    }
    let k = level - HALL_WALL;
    let reach = half_d - k;
    if reach >= 0 && dz.abs() <= reach && x >= rect.x0 && x < rect.x1 {
        // Pignons de brique blanche aux deux bouts, toit de brique ailleurs
        if (x == rect.x0 || x == rect.x1 - 1) && dz.abs() < reach {
            return Some(b().white_brick);
        }
        return Some(if dz.abs() == reach {
            b().brick
        } else if reach == 0 {
            b().brick_slab
        } else {
            BlockId::AIR
        });
    }
    (y < ground).then_some(BlockId::AIR)
}

/// Bloc du donjon royal en (x, y, z)
pub(in crate::structures) fn keep_block(rect: &Rect, floor: i32, m: &Masonry, x: i32, y: i32, z: i32, ground: i32) -> Option<BlockId> {
    let f = floor;
    if y < f - 1 {
        return (y >= ground).then_some(m.wall);
    }
    if y == f - 1 {
        return Some(m.cap);
    }
    let level = y - f;
    let (cx, cz) = rect.center();
    let half = rect.width() / 2;
    let (dx, dz) = (x - cx, z - cz);
    let ring = dx.abs().max(dz.abs());
    let corner = dx.abs() == dz.abs();
    // Flèche au-dessus du dernier étage, couronne dorée à son pied
    let (inset, _, last) = KEEP_TIERS[2];
    if level >= last {
        let k = level - last;
        let width = half - inset - 1 - k;
        if ring == half - inset && k == 0 {
            return Some(if (x + z) % 2 == 0 { b().gilding } else { BlockId::AIR });
        }
        if width >= 0 && ring <= width {
            return Some(b().flint_brick);
        }
        // Aiguille dorée à la pointe
        if (dx, dz) == (0, 0) && (-3..0).contains(&width) {
            return Some(b().gilding);
        }
        return (y < ground).then_some(BlockId::AIR);
    }
    for (t, &(inset, lo, hi)) in KEEP_TIERS.iter().enumerate() {
        if level < lo || level >= hi {
            continue;
        }
        let edge = half - inset;
        if ring > edge {
            // Terrasse de l'étage du dessous : créneaux sur son bord
            let below = half - KEEP_TIERS[t - 1].0;
            if ring == below && level == lo {
                return Some(if (x + z) % 2 == 0 { m.cap } else { BlockId::AIR });
            }
            return (y < ground).then_some(BlockId::AIR);
        }
        if level == hi - 1 {
            return Some(if ring == edge { m.cap } else { m.deck });
        }
        if ring < edge {
            // Planchers tous les cinq niveaux, le reste vide
            return Some(if level % 5 == 4 { m.deck } else { BlockId::AIR });
        }
        // Façade : portail au sud, chaînes d'angle, bandeau doré, fenêtres
        if t == 0 && dz == half && dx.abs() <= 1 && level < 4 {
            return Some(BlockId::AIR);
        }
        if t == 0 && dz == half && dx.abs() <= 2 && level == 4 {
            return Some(b().gilding);
        }
        if corner {
            return Some(m.accent);
        }
        if level == hi - 2 {
            return Some(b().gilding);
        }
        let along = if dx.abs() == edge { dz } else { dx };
        if level % 4 == 2 && level > 4 && along.rem_euclid(3) == 0 {
            return Some(b().glass);
        }
        return Some(m.wall);
    }
    None
}

/// Hauteur d'un mât totem (sa coiffe est au-dessus)
pub(in crate::structures) const TOTEM_HEIGHT: i32 = 7;
/// Hauteur de l'aiguille de cristal d'un obélisque (sa lanterne est au-dessus)
pub(in crate::structures) const OBELISK_HEIGHT: i32 = 8;

/// Distance d'une colonne au centre d'un rectangle, en blocs
pub(in crate::structures) fn from_center(rect: &Rect, x: i32, z: i32) -> f64 {
    let (cx, cz) = ((rect.x0 + rect.x1 - 1) as f64 / 2.0, (rect.z0 + rect.z1 - 1) as f64 / 2.0);
    ((x as f64 - cx).powi(2) + (z as f64 - cz).powi(2)).sqrt()
}

/// Arène : un disque de sable cerclé d'un muret de pierre dure, quatre entrées
pub(in crate::structures) fn arena_block(rect: &Rect, f: i32, x: i32, y: i32, z: i32, ground: i32) -> Option<BlockId> {
    let r = rect.width() as f64 / 2.0;
    let d = from_center(rect, x, z);
    if d > r {
        return None;
    }
    let ring = d > r - 1.0;
    if y < f - 1 {
        return (y >= ground).then_some(b().cobble);
    }
    if y == f - 1 {
        return Some(if ring { b().hard_stone } else { SAND });
    }
    let (cx, cz) = rect.center();
    let entrance = (x - cx).abs() <= 1 || (z - cz).abs() <= 1;
    if y == f && ring && !entrance {
        return Some(b().hard_stone);
    }
    (y < ground || y == f).then_some(BlockId::AIR)
}

/// Ossuaire : socle de pierre taillée, caveau de pierre du vide percé d'une niche au sud, coiffe et
/// lumière bleue
pub(in crate::structures) fn ossuary_block(rect: &Rect, f: i32, x: i32, y: i32, z: i32, ground: i32) -> Option<BlockId> {
    let (cx, cz) = rect.center();
    let ring = (x - cx).abs().max((z - cz).abs());
    if y < f - 1 {
        return (y >= ground).then_some(b().cut_stone);
    }
    let level = y - f;
    match level {
        -1 => Some(b().cut_stone),
        0 => Some(if ring <= 2 { b().cut_stone } else { BlockId::AIR }),
        1..=3 if ring <= 1 => {
            // Niche ouverte au sud, au milieu
            if x == cx && (z == cz || z == cz + 1) && level <= 2 {
                return Some(BlockId::AIR);
            }
            Some(b().void_rock)
        }
        4 if ring <= 1 => Some(b().cut_stone),
        5 if ring == 0 => Some(b().glowbell_bloom),
        _ => (y < ground).then_some(BlockId::AIR),
    }
}

/// Obélisque : socle de pierre taillée aux angles de mithril, aiguille de cristal, lanterne
pub(in crate::structures) fn obelisk_block(rect: &Rect, f: i32, x: i32, y: i32, z: i32, ground: i32) -> Option<BlockId> {
    let (cx, cz) = rect.center();
    let ring = (x - cx).abs().max((z - cz).abs());
    if y < f - 1 {
        return (y >= ground).then_some(b().cut_stone);
    }
    let level = y - f;
    match level {
        -1 => Some(b().cut_stone),
        0 if ring <= 1 => Some(b().cut_stone),
        1 if ring == 1 && x != cx && z != cz => Some(b().silver_trim),
        l if (1..=OBELISK_HEIGHT).contains(&l) && ring == 0 => Some(b().cut_crystal),
        l if l == OBELISK_HEIGHT + 1 && ring == 0 => Some(b().lantern),
        _ => (y < ground).then_some(BlockId::AIR),
    }
}

/// Sanctuaire : dallage, colonnes tous les trois blocs sur le pourtour, toit blanc cerclé d'or, un
/// étage plus étroit, une couronne d'or et une pointe de cristal ; une fleur de lumière au centre
pub(in crate::structures) fn sanctuary_block(rect: &Rect, f: i32, x: i32, y: i32, z: i32, ground: i32) -> Option<BlockId> {
    let (cx, cz) = rect.center();
    let ring = (x - cx).abs().max((z - cz).abs());
    if y < f - 1 {
        return (y >= ground).then_some(b().cut_stone);
    }
    let level = y - f;
    let column = rect.on_edge(x, z) && (x - rect.x0) % 3 == 0 && (z - rect.z0) % 3 == 0;
    let column = column || rect.on_corner(x, z);
    match level {
        -1 => Some(b().cut_stone),
        0 if (x, z) == (cx, cz) => Some(b().glowbell_bloom),
        0..=5 => Some(if column { b().cut_stone } else { BlockId::AIR }),
        6 => Some(b().white_brick),
        7 if rect.on_edge(x, z) => Some(b().gilding),
        7..=9 if ring <= 2 => Some(b().white_brick),
        10 | 11 if ring <= 1 => Some(b().gilding),
        12 | 13 if ring == 0 => Some(b().cut_crystal),
        _ => (y < ground).then_some(BlockId::AIR),
    }
}
