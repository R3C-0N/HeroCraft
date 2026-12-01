use std::sync::OnceLock;

use super::blocks::block::*;
use super::buildings::*;
use super::geometry::*;
use super::map::*;
use super::*;

// ---------------------------------------------------------------------------
// Choix du site et dessin du plan
// ---------------------------------------------------------------------------

/// Sol naturel d'une colonne : altitude du premier bloc d'air au-dessus du relief
pub(in crate::structures) fn ground_at(generator: &PlanetWorldGenerator, face: PlanetFace, x: i32, z: i32) -> (i32, BiomeType) {
    let column = generator.sample_block_column(face, x, z);
    (column.elevation.floor() as i32, column.biome)
}

/// Relève le terrain du carré de demi-côté `radius` autour de (x, z), par pas de `step` colonnes.
/// Faux si une colonne est sous la mer, d'un biome que `kind` refuse, ou si le relief est trop accidenté.
pub(in crate::structures) fn site_fits(
    generator: &PlanetWorldGenerator,
    face: PlanetFace,
    x: i32,
    z: i32,
    radius: i32,
    step: i32,
    kind: SettlementKind,
) -> bool {
    site_fits_relief(generator, face, x, z, radius, step, kind, kind.max_relief())
}

/// `site_fits`, avec un écart d'altitude admis donné
pub(in crate::structures) fn site_fits_relief(
    generator: &PlanetWorldGenerator,
    face: PlanetFace,
    x: i32,
    z: i32,
    radius: i32,
    step: i32,
    kind: SettlementKind,
    max_relief: i32,
) -> bool {
    let (mut min, mut max) = (i32::MAX, i32::MIN);
    let mut dz = -radius;
    while dz <= radius {
        let mut dx = -radius;
        while dx <= radius {
            let (g, biome) = ground_at(generator, face, x + dx, z + dz);
            if !kind.accepts(biome) || (g as f64) <= SEA_LEVEL_BLOCKS + 1.0 {
                return false;
            }
            min = min.min(g);
            max = max.max(g);
            if max - min > max_relief {
                return false;
            }
            dx += step;
        }
        dz += step;
    }
    true
}

/// Plancher d'un bâtiment posé sur `foot` : l'altitude moyenne du sol sous lui. `None` si la pente
/// dépasse `max_relief`.
pub(in crate::structures) fn floor_for(generator: &PlanetWorldGenerator, face: PlanetFace, foot: &Rect, max_relief: i32) -> Option<i32> {
    let (cx, cz) = foot.center();
    let points = [(cx, cz), (foot.x0, foot.z0), (foot.x1 - 1, foot.z0), (foot.x0, foot.z1 - 1), (foot.x1 - 1, foot.z1 - 1)];
    let grounds: Vec<i32> = points.iter().map(|&(x, z)| ground_at(generator, face, x, z).0).collect();
    let (lo, hi) = (*grounds.iter().min()?, *grounds.iter().max()?);
    if hi - lo > max_relief || (lo as f64) <= SEA_LEVEL_BLOCKS + 1.0 {
        return None;
    }
    let mean = grounds.iter().sum::<i32>() as f64 / grounds.len() as f64;
    Some(mean.round() as i32)
}

/// Plan en cours de dessin
pub(in crate::structures) struct Planner<'a> {
    pub(in crate::structures) generator: &'a PlanetWorldGenerator,
    pub(in crate::structures) face: PlanetFace,
    /// Colonnes où le plan doit rester (la case, moins une marge)
    pub(in crate::structures) area: Rect,
    pub(in crate::structures) pieces: Vec<Piece>,
    /// Emprises déjà prises (bâtiments, rues), contre lesquelles un nouveau bâtiment ne doit pas buter
    pub(in crate::structures) taken: Vec<Rect>,
    /// Bouts de rues où s'attachent les chemins (voir `Settlement::exits`)
    pub(in crate::structures) exits: Vec<((i32, i32), Side)>,
    /// Culture de la ville ou du village (`None` : ruines)
    pub(in crate::structures) culture: Option<Culture>,
}

impl<'a> Planner<'a> {
    pub(in crate::structures) fn free(&self, rect: &Rect) -> bool {
        self.area.contains(rect.x0, rect.z0)
            && self.area.contains(rect.x1 - 1, rect.z1 - 1)
            && !self.taken.iter().any(|t| t.intersects(rect))
    }

    pub(in crate::structures) fn take(&mut self, piece: Piece, keep_clear: i32) {
        self.taken.push(piece.rect().expand(keep_clear));
        self.pieces.push(piece);
    }

    /// Pose un bâtiment (son plancher est calculé ici) ; sans son porche s'il gêne
    pub(in crate::structures) fn try_building(&mut self, house: House) -> bool {
        self.try_building_spaced(house, 1)
    }

    /// Pose un bâtiment en gardant `clear` colonnes libres autour de son emprise (avant-toits compris)
    pub(in crate::structures) fn try_building_spaced(&mut self, mut house: House, clear: i32) -> bool {
        // Les avant-toits peuvent toucher la rue, pas les murs
        let room = |h: &House| h.rect().union(&h.foot.expand(1));
        if house.porch && !self.free(&room(&house)) {
            // Une maison sur pilotis à perron ne se passe pas de ses marches
            if house.steps {
                return false;
            }
            house.porch = false;
        }
        if !self.free(&room(&house)) {
            return false;
        }
        let Some(floor) = floor_for(self.generator, self.face, &house.foot, 5) else {
            return false;
        };
        house.floor = floor + house.stilts;
        self.take(Piece::House(house), clear);
        true
    }

    /// Pose une forge si la place est libre
    pub(in crate::structures) fn try_forge(&mut self, foot: Rect, front: Side) -> bool {
        if !self.free(&foot.expand(1)) {
            return false;
        }
        let Some(floor) = floor_for(self.generator, self.face, &foot, 4) else {
            return false;
        };
        self.take(Piece::Forge(Forge { foot, floor, front }), 1);
        true
    }

    /// Emprise d'un bâtiment collé à une rue, et le côté de sa porte : `side` est le côté de la rue
    /// où il se trouve, `at` la colonne de la rue en face de laquelle il se centre, `gap` la distance
    /// de l'axe de la rue au mur de la porte, `w` sa largeur le long de la rue et `d` sa profondeur
    pub(in crate::structures) fn along(at: (i32, i32), street_along_x: bool, side: i32, gap: i32, w: i32, d: i32) -> (Rect, Side) {
        if street_along_x {
            let z0 = if side > 0 { at.1 + gap } else { at.1 - gap - d + 1 };
            (Rect::sized(at.0 - w / 2, z0, w, d), if side > 0 { Side::North } else { Side::South })
        } else {
            let x0 = if side > 0 { at.0 + gap } else { at.0 - gap - d + 1 };
            (Rect::sized(x0, at.1 - w / 2, d, w), if side > 0 { Side::West } else { Side::East })
        }
    }

    /// Bâtiment collé à une rue (voir `along`) ; `house` en donne tout sauf l'emprise et la porte.
    /// Un porche recule le bâtiment de deux blocs, et saute s'il ne trouve pas sa place
    pub(in crate::structures) fn house_along(
        &mut self,
        at: (i32, i32),
        street_along_x: bool,
        side: i32,
        street_half: i32,
        w: i32,
        d: i32,
        house: House,
    ) -> bool {
        let gap = street_half + 2;
        if house.porch {
            let (foot, door) = Self::along(at, street_along_x, side, gap + 2, w, d);
            if self.try_building(House { foot, door, ..house }) {
                return true;
            }
        }
        let (foot, door) = Self::along(at, street_along_x, side, gap, w, d);
        self.try_building(House { foot, door, porch: false, ..house })
    }

    pub(in crate::structures) fn finish(self, kind: SettlementKind, center: (i32, i32), biome: BiomeType) -> Option<Settlement> {
        if self.pieces.is_empty() {
            return None;
        }
        let bounds = self.pieces.iter().map(|p| p.rect()).reduce(|a, b| a.union(&b))?;
        // Les pièces qui suivent le terrain restent à quelques blocs du relief : le plus haut bloc est
        // celui d'un bâtiment
        let top = self.pieces.iter().map(piece_floor_top).max()?;
        Some(Settlement {
            kind,
            face: self.face,
            center,
            biome,
            culture: self.culture,
            bounds,
            top,
            pieces: self.pieces,
            exits: self.exits,
            size: None,
            index: OnceLock::new(),
        })
    }
}

/// Plus haut bloc d'une pièce posée sur un plancher fixe (les pièces qui suivent le terrain n'en ont pas)
pub(in crate::structures) fn piece_floor_top(piece: &Piece) -> i32 {
    match piece {
        Piece::House(h) => h.top(),
        Piece::Forge(f) => f.top(),
        Piece::Well { floor, .. } => floor + 4,
        Piece::Fountain { floor, .. } => floor + 3,
        Piece::Tower { floor, masonry, .. } => floor + masonry.tower_top(),
        Piece::RuinHouse(r) => r.top(),
        Piece::Temple(t) => t.top(),
        Piece::RuinTower(t) => t.top(),
        Piece::Arena { floor, .. } => floor + 1,
        Piece::Ossuary { floor, .. } => floor + 6,
        Piece::Obelisk { floor, .. } => floor + OBELISK_HEIGHT + 2,
        Piece::Sanctuary { floor, .. } => floor + 14,
        Piece::Terrace { floor, height, .. } => floor + height + 2,
        Piece::Keep { floor, .. } => floor + KEEP_TOP,
        Piece::TownHall { floor, .. } => floor + HALL_TOP,
        _ => i32::MIN,
    }
}

/// Graine propre à une case
pub(in crate::structures) fn cell_seed(generator: &PlanetWorldGenerator, face: PlanetFace, cx: i32, cz: i32) -> u64 {
    mix(generator.planet.seed ^ 0x5717_c7ae_0000_0000 ^ ((face_index(face) as u64) << 40) ^ hash2(0xC311, cx, cz))
}

/// Écart minimal, en blocs, entre deux établissements voisins
pub(in crate::structures) const MIN_GAP: i32 = 48;

/// Cases où la région (rx, rz) d'une face essaie, dans l'ordre, de poser sa ville ou son village :
/// tirées dans le centre de la région, jamais côte à côte (le plan d'une case candidate ne dépend
/// ainsi d'aucune autre candidate)
pub(in crate::structures) fn region_candidates(generator: &PlanetWorldGenerator, face: PlanetFace, rx: i32, rz: i32) -> Vec<(i32, i32)> {
    let mut dice = Dice(mix(generator.planet.seed ^ 0x9E61_0A5E_0000_0000 ^ ((face_index(face) as u64) << 40) ^ hash2(0x2E61, rx, rz)));
    // Région rognée par le bord de la face (si la face n'en contient pas un nombre entier)
    let (x0, z0) = (rx * REGION_CELLS, rz * REGION_CELLS);
    let (x1, z1) = ((x0 + REGION_CELLS).min(CELLS_PER_FACE), (z0 + REGION_CELLS).min(CELLS_PER_FACE));
    let margin = |lo: i32, hi: i32| REGION_MARGIN.min((hi - lo - 1) / 2);
    let (mx, mz) = (margin(x0, x1), margin(z0, z1));
    let mut found: Vec<(i32, i32)> = Vec::with_capacity(REGION_CANDIDATES);
    for _ in 0..REGION_CANDIDATES * 8 {
        if found.len() == REGION_CANDIDATES {
            break;
        }
        let c = (dice.range(x0 + mx, x1 - mx), dice.range(z0 + mz, z1 - mz));
        if found.iter().all(|f| (f.0 - c.0).abs() > 1 || (f.1 - c.1).abs() > 1) {
            found.push(c);
        }
    }
    found
}

/// Cases autour d'un site de ville ou de village où rien d'autre ne se pose : une capitale déborde
/// de sa case de 210 blocs au plus
pub(in crate::structures) const TOWN_REACH_CELLS: i32 = 2;

/// Ce que la graine destine à une case : le rang de ville ou de village de sa région qu'elle
/// essaie (`Some(rang)`), des ruines (`None`), ou rien (`Err`)
pub(in crate::structures) fn cell_role(generator: &PlanetWorldGenerator, face: PlanetFace, cx: i32, cz: i32) -> Result<Option<usize>, ()> {
    let candidates = region_candidates(generator, face, cx.div_euclid(REGION_CELLS), cz.div_euclid(REGION_CELLS));
    if let Some(rank) = candidates.iter().position(|&c| c == (cx, cz)) {
        return Ok(Some(rank));
    }
    // Rien autour des sites de villes et villages : ils ne dépendent ainsi d'aucune case voisine
    if candidates.iter().any(|c| (c.0 - cx).abs() <= TOWN_REACH_CELLS && (c.1 - cz).abs() <= TOWN_REACH_CELLS) {
        return Err(());
    }
    if unit(cell_seed(generator, face, cx, cz) ^ 0x2A1E) < RUINS_CHANCE { Ok(None) } else { Err(()) }
}

/// Dessine l'établissement d'une case, s'il y en a un
pub(in crate::structures) fn plan_cell(generator: &PlanetWorldGenerator, face: PlanetFace, cx: i32, cz: i32) -> Option<Settlement> {
    herocraft_common::prof_scope!("world::structures::plan_cell");
    match cell_role(generator, face, cx, cz) {
        Err(()) => None,
        Ok(None) => plan_site(generator, face, cx, cz, SettlementKind::Ruins, None, None),
        Ok(Some(rank)) => {
            let (rx, rz) = (cx.div_euclid(REGION_CELLS), cz.div_euclid(REGION_CELLS));
            // La région de la capitale la garde dans la case choisie, et rien ailleurs
            if let Some(capital) = generator.structures.capital(generator).filter(|c| c.face == face && c.region == (rx, rz)) {
                return if capital.cell == (cx, cz) {
                    plan_site(generator, face, cx, cz, SettlementKind::Town, None, Some(TownSize::Capitale))
                } else {
                    None
                };
            }
            // Une région réservée à une race garde son village dans la case choisie, et rien ailleurs
            if let Some(pin) = generator.structures.pins(generator).iter().find(|pin| pin.face == face && pin.region == (rx, rz)) {
                return if pin.cell == (cx, cz) {
                    plan_site(generator, face, cx, cz, SettlementKind::Village, Some(pin.culture), None)
                } else {
                    None
                };
            }
            // La région a déjà sa ville ou son village dans une case candidate précédente
            let earlier = region_candidates(generator, face, rx, rz);
            if earlier[..rank].iter().any(|&(px, pz)| generator.structures.cell(generator, face, px, pz).is_some()) {
                return None;
            }
            let mut dice = Dice(cell_seed(generator, face, cx, cz));
            let wanted = if unit(dice.next()) < 0.46 { SettlementKind::Town } else { SettlementKind::Village };
            let size = if unit(dice.next()) < 0.4 { TownSize::GrandeVille } else { TownSize::PetiteVille };
            plan_site(generator, face, cx, cz, wanted, None, (wanted == SettlementKind::Town).then_some(size))
        }
    }
}

/// Cherche dans la case un site pour un établissement `wanted` et en dessine le plan. `forced` :
/// la culture du village, imposée (sinon tirée du climat et du royaume).
pub(in crate::structures) fn plan_site(
    generator: &PlanetWorldGenerator,
    face: PlanetFace,
    cx: i32,
    cz: i32,
    wanted: SettlementKind,
    forced: Option<Culture>,
    size: Option<TownSize>,
) -> Option<Settlement> {
    let mut dice = Dice(cell_seed(generator, face, cx, cz));
    if wanted != SettlementKind::Ruins {
        // Les tirages de la ville ou du village et de sa taille (voir `plan_cell`)
        dice.next();
        dice.next();
    }
    let cell = Rect::sized(cx * CELL, cz * CELL, CELL, CELL);
    // Les établissements des cases voisines qui passent avant celle-ci (rang tiré de leur graine) :
    // le site doit rester à distance d'eux. Le rang décroît strictement le long de ces appels, qui
    // finissent donc toujours, et le plan ne dépend pas de l'ordre de lecture
    let rank = |cx: i32, cz: i32| (mix(cell_seed(generator, face, cx, cz) ^ 0x7A11), cx, cz);
    let mine = rank(cx, cz);
    let neighbours: Vec<Rect> = [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)]
        .into_iter()
        .map(|(dx, dz)| (cx + dx, cz + dz))
        .filter(|&(nx, nz)| (0..CELLS_PER_FACE).contains(&nx) && (0..CELLS_PER_FACE).contains(&nz) && rank(nx, nz) > mine)
        .filter_map(|(nx, nz)| generator.structures.cell(generator, face, nx, nz).map(|s| s.bounds))
        .collect();
    // Un site refusé à une grande ville peut accueillir une petite ville, puis un village (jamais
    // une capitale, qui cherche ailleurs)
    let kinds: Vec<(SettlementKind, Option<TownSize>)> = match (wanted, size) {
        (SettlementKind::Town, Some(TownSize::Capitale)) => vec![(SettlementKind::Town, Some(TownSize::Capitale))],
        (SettlementKind::Town, Some(TownSize::GrandeVille)) => {
            vec![
                (SettlementKind::Town, Some(TownSize::GrandeVille)),
                (SettlementKind::Town, Some(TownSize::PetiteVille)),
                (SettlementKind::Village, None),
            ]
        }
        (SettlementKind::Town, _) => vec![(SettlementKind::Town, Some(TownSize::PetiteVille)), (SettlementKind::Village, None)],
        (kind, _) => vec![(kind, None)],
    };
    for (kind, size) in kinds {
        // Une ville déborde de sa case : son centre y reste, son plan tient dans sa région
        let (radius, margin) = match size {
            Some(s) => (s.reach(), 8),
            None => (kind.radius(), kind.radius() + 4),
        };
        for _ in 0..10 {
            let x = dice.range(cell.x0 + margin, cell.x1 - margin);
            let z = dice.range(cell.z0 + margin, cell.z1 - margin);
            let reach = Rect::around(x, z, radius + MIN_GAP);
            if neighbours.iter().any(|n| n.intersects(&reach)) {
                continue;
            }
            let (g, biome) = ground_at(generator, face, x, z);
            if !kind.accepts(biome) || (g as f64) <= SEA_LEVEL_BLOCKS + 1.0 {
                continue;
            }
            let fits = match size {
                Some(s) => site_fits_relief(generator, face, x, z, s.half(), 12, kind, s.max_relief()),
                None => site_fits(generator, face, x, z, kind.radius(), if kind == SettlementKind::Ruins { 7 } else { 8 }, kind),
            };
            if !fits {
                continue;
            }
            let culture = match kind {
                SettlementKind::Ruins => None,
                _ => Some(forced.unwrap_or_else(|| settlement_culture(generator, face, (x, z), biome, kind == SettlementKind::Town))),
            };
            let area = match size {
                Some(s) => Rect::around(x, z, s.reach() + 4),
                None => cell.expand(-2),
            };
            let planner = Planner { generator, face, area, pieces: Vec::new(), taken: Vec::new(), exits: Vec::new(), culture };
            let settlement = match kind {
                SettlementKind::Town => plan_town_sized(planner, (x, z), biome, &mut dice, size.unwrap_or(TownSize::PetiteVille)),
                SettlementKind::Village => plan_village(planner, (x, z), biome, &mut dice),
                SettlementKind::Ruins => plan_ruins(planner, (x, z), biome, &mut dice),
            };
            if settlement.is_some() {
                return settlement;
            }
        }
    }
    None
}

/// Une région réservée au village d'une race : chaque race a ainsi au moins un village sur la planète
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pin {
    pub face: PlanetFace,
    pub region: (i32, i32),
    /// La case candidate de la région où le village se pose
    pub cell: (i32, i32),
    pub culture: Culture,
}

/// Réserve une région à chaque race. Pour chacune, à son tour, les régions encore libres sont
/// rangées selon le goût de la race pour leur climat (relevé au centre de leurs cases candidates),
/// puis essayées dans l'ordre jusqu'à ce que l'une accueille son village. Le calcul ne lit aucune
/// autre case candidate que celles qu'il essaie : il ne dépend que de la graine.
pub(in crate::structures) fn plan_pins(generator: &PlanetWorldGenerator) -> Vec<Pin> {
    herocraft_common::prof_scope!("world::structures::plan_pins");
    let seed = generator.planet.seed ^ 0x9105_7A1E_0000_0000;
    // Climat de chaque région : celui de sa première case candidate sur la terre ferme
    let mut regions: Vec<(PlanetFace, (i32, i32), BiomeType)> = Vec::new();
    for face in PlanetFace::ALL {
        for rz in 0..REGIONS_PER_FACE {
            for rx in 0..REGIONS_PER_FACE {
                let land = region_candidates(generator, face, rx, rz).into_iter().find_map(|(cx, cz)| {
                    let (g, biome) = ground_at(generator, face, cx * CELL + CELL / 2, cz * CELL + CELL / 2);
                    ((g as f64) > SEA_LEVEL_BLOCKS + 1.0 && SettlementKind::Village.accepts(biome)).then_some(biome)
                });
                if let Some(biome) = land {
                    regions.push((face, (rx, rz), biome));
                }
            }
        }
    }
    let mut pins: Vec<Pin> = Vec::new();
    // Les races sans ville d'abord : elles sont plus rares
    let order = Culture::ALL.into_iter().filter(|c| !c.builds_towns()).chain(Culture::TOWN_BUILDERS);
    for culture in order {
        let mut choices: Vec<(f64, u64, PlanetFace, (i32, i32))> = regions
            .iter()
            .filter(|(face, region, _)| !pins.iter().any(|p| p.face == *face && p.region == *region))
            .map(|&(face, region, biome)| {
                let tie = hash2(seed ^ ((face_index(face) as u64) << 40) ^ culture as u64, region.0, region.1);
                (culture.affinity(biome), tie, face, region)
            })
            .collect();
        choices.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        for (_, _, face, (rx, rz)) in choices {
            let site = region_candidates(generator, face, rx, rz)
                .into_iter()
                .find(|&(cx, cz)| plan_site(generator, face, cx, cz, SettlementKind::Village, Some(culture), None).is_some());
            if let Some(cell) = site {
                pins.push(Pin { face, region: (rx, rz), cell, culture });
                break;
            }
        }
    }
    pins
}

/// La capitale de la planète : la première région, dans un ordre tiré de la graine, qui n'est pas
/// réservée au village d'une race et où une capitale trouve sa place
pub(in crate::structures) fn plan_capital(generator: &PlanetWorldGenerator) -> Option<Capital> {
    herocraft_common::prof_scope!("world::structures::plan_capital");
    let seed = generator.planet.seed ^ 0xCA91_7A1E_0000_0000;
    let pins = generator.structures.pins(generator);
    let mut regions: Vec<(u64, PlanetFace, (i32, i32))> = Vec::new();
    for face in PlanetFace::ALL {
        for rz in 0..REGIONS_PER_FACE {
            for rx in 0..REGIONS_PER_FACE {
                if pins.iter().any(|p| p.face == face && p.region == (rx, rz)) {
                    continue;
                }
                regions.push((hash2(seed ^ ((face_index(face) as u64) << 40), rx, rz), face, (rx, rz)));
            }
        }
    }
    regions.sort_by_key(|&(h, face, region)| (h, face_index(face), region));
    for (_, face, (rx, rz)) in regions {
        for (cx, cz) in region_candidates(generator, face, rx, rz) {
            // Le centre de la case doit être sur la terre ferme, sinon inutile de chercher
            let (g, biome) = ground_at(generator, face, cx * CELL + CELL / 2, cz * CELL + CELL / 2);
            if (g as f64) <= SEA_LEVEL_BLOCKS + 1.0 || !SettlementKind::Town.accepts(biome) {
                continue;
            }
            if plan_site(generator, face, cx, cz, SettlementKind::Town, None, Some(TownSize::Capitale)).is_some() {
                return Some(Capital { face, region: (rx, rz), cell: (cx, cz) });
            }
        }
    }
    None
}

/// Culture d'une ville ou d'un village dont le centre est en `center`, au climat `biome` : tirée
/// de sa propre graine (le plan n'en dépend pas), penchant vers celle de son royaume, un carré de
/// `REALM_REGIONS` × `REALM_REGIONS` régions
pub(in crate::structures) fn settlement_culture(
    generator: &PlanetWorldGenerator,
    face: PlanetFace,
    center: (i32, i32),
    biome: BiomeType,
    town: bool,
) -> Culture {
    let seed = generator.planet.seed ^ 0xC017_0BE5_0000_0000 ^ ((face_index(face) as u64) << 40);
    let realm_size = REALM_REGIONS * REGION_BLOCKS;
    let realm = hash2(seed ^ 0x8EA1, center.0.div_euclid(realm_size), center.1.div_euclid(realm_size));
    let realm = Culture::ALL[(realm % Culture::ALL.len() as u64) as usize];
    Culture::choose(biome, realm, unit(hash2(seed ^ 0xC1, center.0, center.1)), town)
}

/// Côté d'un royaume, en régions : ses villes penchent vers une même culture
pub(in crate::structures) const REALM_REGIONS: i32 = 3;

/// Pavé des rues d'une culture
pub(in crate::structures) fn street_block(culture: Culture, biome: BiomeType, town: bool) -> BlockId {
    match culture {
        Culture::Humains if town => b().cobble,
        Culture::Humains if matches!(biome, BiomeType::Desert | BiomeType::Savanna | BiomeType::Beach) => b().cobble,
        Culture::Humains => b().gravel,
        Culture::Nains => {
            if town {
                b().cut_stone
            } else {
                b().cobble
            }
        }
        Culture::ElfesDesBois => b().gravel,
        Culture::HautsElfes => {
            if town {
                b().cut_stone
            } else {
                b().gravel
            }
        }
        Culture::DemiOrques | Culture::HommesBetes => b().gravel,
        Culture::Revenants => {
            if biome == BiomeType::Beach {
                SAND
            } else {
                b().gravel
            }
        }
        Culture::Sylphes | Culture::Aasimars => b().cut_stone,
        Culture::Gnomes => b().cobble,
    }
}

/// Maison ordinaire tirée au sort : toit à deux ou quatre pans, cheminée, porche
pub(in crate::structures) fn random_home(dice: &mut Dice, storeys: i32, style: Style, porch: f64, hip: f64) -> House {
    let mut house = House::home(Rect::sized(0, 0, 1, 1), 0, storeys, Side::North, style);
    if style.roof.is_some() && dice.chance(hip) {
        house.roof = Roof::Hip;
    }
    house.chimney = dice.chance(0.35);
    house.porch = dice.chance(porch);
    house
}

/// Bâtiment particulier d'un village ou d'une ville, avec sa largeur (le long de la rue) et sa profondeur
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::structures) enum Special {
    Church,
    Tavern,
    Forge,
}

impl Special {
    /// Une ville a toujours une grande église, un village parfois une petite chapelle
    pub(in crate::structures) fn size(self, dice: &mut Dice, town: bool) -> (i32, i32) {
        match self {
            Special::Church => (if town || dice.chance(0.5) { 7 } else { 5 }, 9),
            Special::Tavern => (dice.range(7, 10), 7),
            Special::Forge => (dice.range(5, 7), 5),
        }
    }

    pub(in crate::structures) fn house(self, dice: &mut Dice, style: Style) -> Option<House> {
        let mut house = House::home(Rect::sized(0, 0, 1, 1), 0, 1, Side::North, style);
        match self {
            Special::Church => {
                house.usage = Use::Church;
                house.height = 6;
                if house.style.roof.is_none() {
                    house.style.roof = Some(b().cobble_stairs);
                    house.style.ridge = b().cobble;
                }
            }
            Special::Tavern => {
                house.usage = Use::Tavern;
                house.storeys = 2;
                house.height = 7;
                house.chimney = true;
                house.porch = true;
                if house.style.roof.is_some() && dice.chance(0.5) {
                    house.roof = Roof::Hip;
                }
            }
            Special::Forge => return None,
        }
        Some(house)
    }
}

/// Mélange une liste
pub(in crate::structures) fn shuffle<T>(dice: &mut Dice, items: &mut [T]) {
    for i in (1..items.len()).rev() {
        let j = dice.range(0, i as i32 + 1) as usize;
        items.swap(i, j);
    }
}

/// Le cœur d'un village, au milieu de la place : un puits, ou le monument de sa culture. Rend le
/// demi-côté de la place.
pub(in crate::structures) fn plan_village_heart(p: &mut Planner, culture: Culture, center: (i32, i32), dice: &mut Dice) -> Option<i32> {
    let (x, z) = center;
    let (radius, heart): (i32, fn(Rect, i32) -> Piece) = match culture {
        Culture::DemiOrques => (6, |rect, floor| Piece::Arena { rect, floor }),
        Culture::Revenants => (2, |rect, floor| Piece::Ossuary { rect, floor }),
        Culture::Sylphes => (2, |rect, floor| Piece::Obelisk { rect, floor }),
        Culture::Aasimars => (6, |rect, floor| Piece::Sanctuary { rect, floor }),
        _ => (1, |rect, floor| Piece::Well { rect, floor }),
    };
    let rect = Rect::around(x, z, radius);
    let floor = floor_for(p.generator, p.face, &rect, 4)?;
    p.take(heart(rect, floor), 0);
    // Les Hommes-bêtes dressent quatre mâts totems aux angles de la place
    if culture == Culture::HommesBetes {
        let tops = [b().gilding, b().bronze_trim, b().silver_trim, b().iron_trim];
        for (i, (dx, dz)) in [(-3, -3), (3, -3), (-3, 3), (3, 3)].into_iter().enumerate() {
            let top = tops[(i + dice.range(0, 4) as usize) % tops.len()];
            p.take(Piece::Totem { x: x + dx, z: z + dz, top }, 0);
        }
    }
    Some(match culture {
        Culture::DemiOrques | Culture::Aasimars => radius + 2,
        _ => 3,
    })
}

/// Maison du village selon les habitudes de la culture : forme, pilotis, perron
pub(in crate::structures) fn village_home(dice: &mut Dice, habits: &Habits, style: Style) -> House {
    let storeys = if dice.chance(habits.upstairs.0) { 2 } else { 1 };
    let mut house = random_home(dice, storeys, style, habits.porch, habits.hip);
    house.form = habits.form;
    house.stilts = habits.stilts;
    house.steps = habits.steps;
    if habits.form == Form::Burrow {
        // Toujours une cheminée d'atelier
        house.chimney = true;
        house.porch = false;
    }
    house
}

/// Palissade de pieux autour du camp (Demi-orques) : un anneau à deux blocs de tout ce qui est bâti,
/// percé d'une porte flanquée de deux mâts totems là où chaque chemin le traverse. Aucun bâtiment
/// ne touche ainsi la palissade.
pub(in crate::structures) fn plan_palisade(p: &mut Planner, center: (i32, i32), arms: &[Side], masonry: Masonry) {
    let (x, z) = center;
    let built = p.pieces.iter().filter(|piece| !matches!(piece, Piece::Paving { .. })).map(|piece| piece.rect()).reduce(|a, b| a.union(&b));
    let Some(built) = built else { return };
    let ring = built.expand(2);
    // Une porte de trois blocs sur chaque chemin
    let mut gates: Vec<Rect> = Vec::new();
    for &arm in arms {
        let gate = match arm {
            Side::North => Rect::new(x - 1, ring.z0, x + 2, ring.z0 + 1),
            Side::South => Rect::new(x - 1, ring.z1 - 1, x + 2, ring.z1),
            Side::West => Rect::new(ring.x0, z - 1, ring.x0 + 1, z + 2),
            Side::East => Rect::new(ring.x1 - 1, z - 1, ring.x1, z + 2),
        };
        gates.push(gate);
        // Le chemin traverse la porte et sort d'un bloc au-delà
        let (dx, dz) = arm.delta();
        let reach = match arm {
            Side::North => z - ring.z0 + 1,
            Side::South => ring.z1 - z,
            Side::West => x - ring.x0 + 1,
            Side::East => ring.x1 - x,
        };
        let (p0, p1) = ((x + dx * 4, z + dz * 4), (x + dx * reach, z + dz * reach));
        let along_x = dz == 0;
        let road = Rect::new(
            p0.0.min(p1.0) - (!along_x) as i32,
            p0.1.min(p1.1) - along_x as i32,
            p0.0.max(p1.0) + 1 + (!along_x) as i32,
            p0.1.max(p1.1) + 1 + along_x as i32,
        );
        p.pieces.push(Piece::Paving { rect: road, block: b().gravel });
        // La sortie du chemin passe au-delà de la palissade
        if let Some(exit) = p.exits.iter_mut().find(|e| e.1 == arm) {
            let out = (x + dx * (reach + 1), z + dz * (reach + 1));
            let farther = (out.0 - x).abs() + (out.1 - z).abs() > (exit.0.0 - x).abs() + (exit.0.1 - z).abs();
            if farther {
                exit.0 = out;
            }
        }
        // Deux mâts totems de part et d'autre, dehors
        let flank = match arm {
            Side::North | Side::South => [(x - 2, gate.z0 + dz), (x + 2, gate.z0 + dz)],
            Side::West | Side::East => [(gate.x0 + dx, z - 2), (gate.x0 + dx, z + 2)],
        };
        for (tx, tz) in flank {
            let rect = Rect::sized(tx, tz, 1, 1);
            if p.area.expand(2).contains(tx, tz) && !p.taken.iter().any(|t| t.intersects(&rect)) {
                p.pieces.push(Piece::Totem { x: tx, z: tz, top: b().iron_trim });
            }
        }
    }
    // Les quatre côtés, coupés aux portes
    let sides = [
        Rect::new(ring.x0, ring.z0, ring.x1, ring.z0 + 1),
        Rect::new(ring.x0, ring.z1 - 1, ring.x1, ring.z1),
        Rect::new(ring.x0, ring.z0 + 1, ring.x0 + 1, ring.z1 - 1),
        Rect::new(ring.x1 - 1, ring.z0 + 1, ring.x1, ring.z1 - 1),
    ];
    for side in sides {
        let along_x = side.depth() == 1;
        let mut cuts: Vec<(i32, i32)> =
            gates.iter().filter(|g| g.intersects(&side)).map(|g| if along_x { (g.x0, g.x1) } else { (g.z0, g.z1) }).collect();
        cuts.sort();
        let (lo, hi) = if along_x { (side.x0, side.x1) } else { (side.z0, side.z1) };
        let mut start = lo;
        for (c0, c1) in cuts.into_iter().chain(std::iter::once((hi, hi))) {
            if c0 > start {
                let rect = if along_x { Rect::new(start, side.z0, c0, side.z1) } else { Rect::new(side.x0, start, side.x1, c0) };
                p.taken.push(rect);
                p.pieces.push(Piece::Rampart { rect, masonry, walk: false });
            }
            start = start.max(c1);
        }
    }
    for gate in gates {
        p.taken.push(gate);
        p.pieces.push(Piece::Gate { rect: gate, masonry, walk: false });
    }
}

pub(in crate::structures) fn plan_village(mut p: Planner, center: (i32, i32), biome: BiomeType, dice: &mut Dice) -> Option<Settlement> {
    let (x, z) = center;
    let culture = p.culture.unwrap_or(Culture::Humains);
    let (habits, masonry) = (Habits::of(culture), Masonry::of(culture));
    let plaza = plan_village_heart(&mut p, culture, center, dice)?;
    let path = street_block(culture, biome, false);
    p.take(Piece::Paving { rect: Rect::around(x, z, plaza), block: path }, 0);

    // Deux à quatre chemins partent de la place
    let mut arms: Vec<Side> = Side::ALL.into_iter().filter(|_| dice.chance(0.8)).collect();
    if arms.len() < 2 {
        arms = vec![Side::West, Side::East];
    }
    // Une chapelle, une taverne et une forge (chacune pas toujours), posées en premier le long des chemins
    let mut specials: Vec<Special> = [(Special::Church, habits.church), (Special::Tavern, habits.tavern), (Special::Forge, habits.forge)]
        .into_iter()
        .filter(|&(_, p)| dice.chance(p))
        .map(|(s, _)| s)
        .collect();
    shuffle(dice, &mut specials);
    let mut houses = 0;
    for &arm in &arms {
        let length = dice.range(18, p.area.width().min(2 * SettlementKind::Village.radius()) / 2 + 1);
        let (dx, dz) = arm.delta();
        let along_x = dz == 0;
        // Le chemin, large de 3
        let (a, b) = ((x + dx * (plaza + 1), z + dz * (plaza + 1)), (x + dx * length, z + dz * length));
        let road = Rect::new(
            a.0.min(b.0) - (!along_x) as i32,
            a.1.min(b.1) - along_x as i32,
            a.0.max(b.0) + 1 + (!along_x) as i32,
            a.1.max(b.1) + 1 + along_x as i32,
        );
        p.take(Piece::Paving { rect: road, block: path }, 0);
        p.exits.push(((x + dx * (length + 1), z + dz * (length + 1)), arm));
        // Bâtiments des deux côtés, porte sur le chemin
        let mut t = plaza + 4;
        while t + 3 <= length {
            for side in [-1, 1] {
                let at = (x + dx * t, z + dz * t);
                if let Some(&special) = specials.first() {
                    let (w, d) = special.size(dice, false);
                    let style = Style::village(culture, biome, dice);
                    let placed = match special.house(dice, style) {
                        Some(mut house) => {
                            // La taverne bâtit comme les maisons : butte, pilotis
                            house.form = habits.form;
                            house.stilts = habits.stilts;
                            house.steps = habits.steps;
                            if habits.form == Form::Burrow {
                                house.storeys = 1;
                                house.height = 4;
                                house.porch = false;
                            } else if habits.stilts > 0 {
                                house.porch = true;
                            }
                            p.house_along(at, along_x, side, 1, w, d, house)
                        }
                        None => {
                            let (foot, door) = Planner::along(at, along_x, side, 3, w, d);
                            p.try_forge(foot, door)
                        }
                    };
                    if placed {
                        specials.remove(0);
                        continue;
                    }
                }
                if !dice.chance(0.85) {
                    continue;
                }
                let (w, d) = (dice.range(habits.width.0, habits.width.1), dice.range(habits.depth.0, habits.depth.1));
                let style = Style::village(culture, biome, dice);
                let house = village_home(dice, &habits, style);
                if p.house_along(at, along_x, side, 1, w, d, house) {
                    houses += 1;
                }
            }
            // Un lampadaire au bord du chemin, de loin en loin
            if t % 2 == 1 && dice.chance(0.5) {
                let side = if dice.chance(0.5) { 2 } else { -2 };
                let lamp = if along_x { (x + dx * t, z + side) } else { (x + side, z + dz * t) };
                let rect = Rect::sized(lamp.0, lamp.1, 1, 1);
                if p.free(&rect) {
                    p.take(Piece::Lamp { x: lamp.0, z: lamp.1, masonry }, 0);
                }
            }
            t += dice.range(7, 10);
        }
    }
    if houses < 2 {
        return None;
    }
    if masonry.palisade && !culture.builds_towns() {
        plan_palisade(&mut p, center, &arms, masonry);
    }
    // Terrasses des Aasimars, hautes sur leur colonne, aux abords
    if culture == Culture::Aasimars {
        let r = SettlementKind::Village.radius();
        let mut placed = 0;
        for _ in 0..24 {
            if placed >= 3 {
                break;
            }
            let rect = Rect::sized(x + dice.range(-r, r - 6), z + dice.range(-r, r - 6), 6, 6);
            if !p.free(&rect.expand(1)) {
                continue;
            }
            let (cx, cz) = rect.center();
            let column = Rect::new(cx - 1, cz - 1, cx + 1, cz + 1);
            let Some(floor) = floor_for(p.generator, p.face, &column, 3) else { continue };
            p.take(Piece::Terrace { rect, floor, height: dice.range(10, 15) }, 1);
            placed += 1;
        }
    }
    // Enclos de chasse des Hommes-bêtes
    if culture == Culture::HommesBetes {
        let r = SettlementKind::Village.radius();
        let mut placed = 0;
        for _ in 0..24 {
            if placed >= 2 {
                break;
            }
            let (w, d) = (dice.range(8, 13), dice.range(7, 11));
            let rect = Rect::sized(x + dice.range(-r, r - w), z + dice.range(-r, r - d), w, d);
            if !p.free(&rect.expand(1)) || floor_for(p.generator, p.face, &rect, 3).is_none() {
                continue;
            }
            p.take(Piece::Pen { rect }, 1);
            placed += 1;
        }
    }
    // Champs aux abords, sur le terrain le plus plat
    let crops = [b().wheat, b().wheat, b().carrot, b().potato, b().squash];
    let fields = dice.range(1, 4);
    let mut placed = 0;
    for _ in 0..fields * 4 {
        if placed >= fields {
            break;
        }
        let (w, d) = (dice.range(7, 12), dice.range(6, 10));
        let r = SettlementKind::Village.radius();
        let fx = x + dice.range(-r, r - w);
        let fz = z + dice.range(-r, r - d);
        let rect = Rect::sized(fx, fz, w, d);
        if !p.free(&rect.expand(1)) || floor_for(p.generator, p.face, &rect, 2).is_none() {
            continue;
        }
        p.take(Piece::Field { rect, crop: dice.pick(&crops), rows_along_x: dice.chance(0.5) }, 1);
        placed += 1;
    }
    // Une grange aux abords, grande porte tournée vers la place
    if placed > 0 && habits.barn && dice.chance(0.7) {
        let r = SettlementKind::Village.radius();
        for _ in 0..16 {
            let (w, d) = if dice.chance(0.5) { (7, 9) } else { (9, 7) };
            let foot = Rect::sized(x + dice.range(-r, r - w), z + dice.range(-r, r - d), w, d);
            let (bcx, bcz) = foot.center();
            let door = if (bcx - x).abs() > (bcz - z).abs() {
                if bcx > x { Side::West } else { Side::East }
            } else if bcz > z {
                Side::North
            } else {
                Side::South
            };
            let mut style = Style::village(culture, biome, dice);
            if style.roof.is_none() {
                style.roof = Some(b().plank_stairs);
                style.ridge = b().plank;
            }
            style.wall = b().plank;
            let mut barn = House::home(foot, 0, 1, door, style);
            barn.usage = Use::Barn;
            barn.height = 5;
            barn.door_width = 3;
            if p.try_building(barn) {
                break;
            }
        }
    }
    p.finish(SettlementKind::Village, center, biome)
}

/// Taille d'une ville fortifiée : le côté de son enceinte, en multiples de celui du bourg d'origine
/// (85 blocs). Chaque quartier de la taille du bourg a sa petite place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TownSize {
    /// La ville d'origine : 85 blocs de côté, une grand-place
    Bourg,
    /// Deux fois le côté du bourg : quatre quartiers
    PetiteVille,
    /// Quatre fois le côté du bourg : seize quartiers, trois portes par côté
    GrandeVille,
    /// Huit fois le côté du bourg : soixante-quatre quartiers et une citadelle au centre
    Capitale,
}

impl TownSize {
    pub const ALL: [TownSize; 4] = [TownSize::Bourg, TownSize::PetiteVille, TownSize::GrandeVille, TownSize::Capitale];

    pub fn name(&self) -> &'static str {
        match self {
            TownSize::Bourg => "bourg",
            TownSize::PetiteVille => "petite-ville",
            TownSize::GrandeVille => "grande-ville",
            TownSize::Capitale => "capitale",
        }
    }

    /// Largeur de l'enceinte, en largeurs de bourg
    pub fn scale(&self) -> f64 {
        match self {
            TownSize::Bourg => 1.0,
            TownSize::PetiteVille => 1.5,
            TownSize::GrandeVille => 3.0,
            TownSize::Capitale => 4.0,
        }
    }

    /// Demi-largeur moyenne de l'enceinte, en blocs
    pub fn half(&self) -> i32 {
        (42.0 * self.scale()).round() as i32
    }

    /// Distance au centre que le plan ne dépasse jamais (l'enceinte ondule, les grandes rues
    /// sortent un peu des portes)
    pub fn reach(&self) -> i32 {
        (self.half() as f64 * 1.22) as i32 + 8
    }

    /// Écart d'altitude admis sur le site
    pub(in crate::structures) fn max_relief(&self) -> i32 {
        match self {
            TownSize::Bourg => 16,
            TownSize::PetiteVille => 20,
            TownSize::GrandeVille => 30,
            TownSize::Capitale => 34,
        }
    }
}

/// Écart entre deux rues d'une ville
pub(in crate::structures) const TOWN_STEP: i32 = 14;

/// Une enceinte carrée de demi-côté `half` autour de `center` : tours d'angle (et tous les
/// `TOWN_STEP × 3` blocs si `towers`), portes aux décalages `gates` sur chaque côté, double rangée
/// de remparts dont l'intérieure porte le chemin de ronde. Ses abords sont réservés.
pub(in crate::structures) fn plan_enclosure(
    p: &mut Planner,
    center: (i32, i32),
    half: i32,
    masonry: Masonry,
    gates: &[i32],
    towers: bool,
) -> Option<()> {
    let (x, z) = center;
    let walls = Rect::new(x - half, z - half, x + half + 1, z + half + 1);
    for (tx, tz) in [(walls.x0, walls.z0), (walls.x1 - 1, walls.z0), (walls.x0, walls.z1 - 1), (walls.x1 - 1, walls.z1 - 1)] {
        let rect = Rect::around(tx, tz, 2);
        let floor = floor_for(p.generator, p.face, &rect, 6)?;
        p.take(Piece::Tower { rect, floor, masonry }, 0);
    }
    if towers {
        // Au milieu d'un pâté sur trois, entre deux rues
        let mut o = -half + 3 * TOWN_STEP / 2;
        while o < half {
            for (tx, tz) in [(x + o, walls.z0), (x + o, walls.z1 - 1), (walls.x0, z + o), (walls.x1 - 1, z + o)] {
                let rect = Rect::around(tx, tz, 2);
                if let Some(floor) = floor_for(p.generator, p.face, &rect, 6) {
                    p.take(Piece::Tower { rect, floor, masonry }, 0);
                }
            }
            o += 3 * TOWN_STEP;
        }
    }
    for &o in gates {
        for (gate, walk) in [
            (Rect::new(x + o - 1, walls.z0, x + o + 2, walls.z0 + 1), false),
            (Rect::new(x + o - 1, walls.z1 - 1, x + o + 2, walls.z1), false),
            (Rect::new(walls.x0, z + o - 1, walls.x0 + 1, z + o + 2), false),
            (Rect::new(walls.x1 - 1, z + o - 1, walls.x1, z + o + 2), false),
            (Rect::new(x + o - 1, walls.z0 + 1, x + o + 2, walls.z0 + 2), true),
            (Rect::new(x + o - 1, walls.z1 - 2, x + o + 2, walls.z1 - 1), true),
            (Rect::new(walls.x0 + 1, z + o - 1, walls.x0 + 2, z + o + 2), true),
            (Rect::new(walls.x1 - 2, z + o - 1, walls.x1 - 1, z + o + 2), true),
        ] {
            p.take(Piece::Gate { rect: gate, masonry, walk }, 0);
        }
    }
    for rect in [
        Rect::new(walls.x0, walls.z0, walls.x1, walls.z0 + 1),
        Rect::new(walls.x0, walls.z1 - 1, walls.x1, walls.z1),
        Rect::new(walls.x0, walls.z0, walls.x0 + 1, walls.z1),
        Rect::new(walls.x1 - 1, walls.z0, walls.x1, walls.z1),
    ] {
        p.pieces.push(Piece::Rampart { rect, masonry, walk: false });
    }
    for rect in [
        Rect::new(walls.x0 + 1, walls.z0 + 1, walls.x1 - 1, walls.z0 + 2),
        Rect::new(walls.x0 + 1, walls.z1 - 2, walls.x1 - 1, walls.z1 - 1),
        Rect::new(walls.x0 + 1, walls.z0 + 1, walls.x0 + 2, walls.z1 - 1),
        Rect::new(walls.x1 - 2, walls.z0 + 1, walls.x1 - 1, walls.z1 - 1),
    ] {
        p.pieces.push(Piece::Rampart { rect, masonry, walk: true });
    }
    for side in [
        Rect::new(walls.x0 - 2, walls.z0 - 2, walls.x1 + 2, walls.z0 + 2),
        Rect::new(walls.x0 - 2, walls.z1 - 2, walls.x1 + 2, walls.z1 + 2),
        Rect::new(walls.x0 - 2, walls.z0 - 2, walls.x0 + 2, walls.z1 + 2),
        Rect::new(walls.x1 - 2, walls.z0 - 2, walls.x1 + 2, walls.z1 + 2),
    ] {
        p.taken.push(side);
    }
    Some(())
}

/// Une place de demi-côté `TOWN_STEP - 2` au carrefour `at` : une fontaine ou un puits au milieu,
/// parfois des étals tournés vers lui. Rend la place.
pub(in crate::structures) fn plan_town_square(
    p: &mut Planner,
    at: (i32, i32),
    street: BlockId,
    fountain: bool,
    stalls: i32,
    dice: &mut Dice,
) -> Option<Rect> {
    let (x, z) = at;
    if fountain {
        let rect = Rect::around(x, z, 2);
        let floor = floor_for(p.generator, p.face, &rect, 3)?;
        p.take(Piece::Fountain { rect, floor }, 0);
    } else {
        let rect = Rect::around(x, z, 1);
        let floor = floor_for(p.generator, p.face, &rect, 3)?;
        p.take(Piece::Well { rect, floor }, 0);
    }
    // Étals tournés vers le milieu (posés avant le pavage de la place)
    let mut spots: [(i32, i32); 8] = [(-7, -7), (7, -7), (-7, 7), (7, 7), (-4, -9), (4, 9), (9, -4), (-9, 4)];
    shuffle(dice, &mut spots);
    let goods = [b().wheat, b().carrot, b().potato, b().squash, b().plank, b().cut_crystal];
    for &(ox, oz) in &spots[..stalls.clamp(0, 8) as usize] {
        let (rect, front) = if ox.abs() > oz.abs() {
            (Rect::sized(x + ox - (ox > 0) as i32, z + oz - 1, 2, 3), if ox > 0 { Side::West } else { Side::East })
        } else {
            (Rect::sized(x + ox - 1, z + oz - (oz > 0) as i32, 3, 2), if oz > 0 { Side::North } else { Side::South })
        };
        p.pieces.push(Piece::Stall(Stall { rect, front, goods: dice.pick(&goods) }));
    }
    let plaza = Rect::around(x, z, TOWN_STEP - 2);
    p.pieces.push(Piece::Paving { rect: plaza, block: street });
    p.taken.push(plaza.expand(1));
    Some(plaza)
}

/// Les morceaux de `lane` hors de `hole` (deux au plus : `lane` est une rue droite)
pub(in crate::structures) fn lane_around(lane: Rect, hole: &Rect) -> Vec<Rect> {
    if !lane.intersects(hole) {
        return vec![lane];
    }
    let mut parts = Vec::new();
    if lane.width() > lane.depth() {
        parts.push(Rect::new(lane.x0, lane.z0, hole.x0, lane.z1));
        parts.push(Rect::new(hole.x1, lane.z0, lane.x1, lane.z1));
    } else {
        parts.push(Rect::new(lane.x0, lane.z0, lane.x1, hole.z0));
        parts.push(Rect::new(lane.x0, hole.z1, lane.x1, lane.z1));
    }
    parts.retain(|r| r.width() > 0 && r.depth() > 0);
    parts
}

pub(in crate::structures) fn plan_town_sized(
    mut p: Planner,
    center: (i32, i32),
    biome: BiomeType,
    dice: &mut Dice,
    size: TownSize,
) -> Option<Settlement> {
    if size != TownSize::Bourg {
        return plan_town_organic(p, center, biome, dice, size);
    }
    let (x, z) = center;
    // Le damier : rues tous les 14 blocs, remparts à `half` blocs du centre
    const STEP: i32 = TOWN_STEP;
    let half = size.half();
    let scale: i32 = (half / 42).max(1);
    let walls = Rect::new(x - half, z - half, x + half + 1, z + half + 1);
    let culture = p.culture.unwrap_or(Culture::Humains);
    let (habits, masonry) = (Habits::of(culture), Masonry::of(culture));
    let street = street_block(culture, biome, true);

    // Portes : au milieu de chaque côté, et à mi-chemin des angles pour les plus grandes villes
    let gates: Vec<i32> = if scale >= 4 { vec![-half / 2, 0, half / 2] } else { vec![0] };
    plan_enclosure(&mut p, center, half, masonry, &gates, scale >= 2)?;
    for &o in &gates {
        p.exits.extend([
            ((x + o, walls.z0 - 1), Side::North),
            ((x + o, walls.z1), Side::South),
            ((walls.x0 - 1, z + o), Side::West),
            ((walls.x1, z + o), Side::East),
        ]);
    }
    // Échelles vers le chemin de ronde, au bout des rues qui butent contre le rempart (sur le bord
    // de la rue, qui garde deux blocs de passage)
    let mut offset = -half + STEP;
    while offset < half {
        if !gates.contains(&offset) {
            for (ladder, wall, back) in [
                ((walls.x0 + 2, z + offset + 1), (walls.x0 + 1, z + offset + 1), Side::West),
                ((walls.x1 - 3, z + offset + 1), (walls.x1 - 2, z + offset + 1), Side::East),
                ((x + offset + 1, walls.z0 + 2), (x + offset + 1, walls.z0 + 1), Side::North),
                ((x + offset + 1, walls.z1 - 3), (x + offset + 1, walls.z1 - 2), Side::South),
            ] {
                let top = ground_at(p.generator, p.face, wall.0, wall.1).0 + masonry.height;
                if ground_at(p.generator, p.face, ladder.0, ladder.1).0 < top {
                    p.pieces.push(Piece::Ladder { x: ladder.0, z: ladder.1, back, top });
                }
            }
        }
        offset += STEP;
    }

    // Le cœur de la ville : la grand-place et sa fontaine, ou, dans une capitale, la citadelle et
    // son donjon
    let mut plazas: Vec<Rect> = Vec::new();
    let mut citadel: Option<Rect> = None;
    if size == TownSize::Capitale {
        const INNER: i32 = 2 * STEP - 2;
        let keep = Rect::around(x, z, 5);
        let floor = floor_for(p.generator, p.face, &keep, 6)?;
        let tall = Masonry { tower_height: masonry.tower_height + 10, ..masonry };
        p.take(Piece::Tower { rect: keep, floor, masonry: tall }, 1);
        plan_enclosure(&mut p, center, INNER, masonry, &[0], false)?;
        let court = Rect::around(x, z, INNER - 2);
        p.pieces.push(Piece::Paving { rect: court, block: street });
        let hole = Rect::around(x, z, INNER);
        p.taken.push(hole.expand(2));
        citadel = Some(hole);
    } else {
        let stalls = dice.range(4, 7);
        plazas.push(plan_town_square(&mut p, center, street, true, stalls, dice)?);
    }
    // Une petite place au milieu de la plupart des quartiers
    if scale >= 2 {
        for i in 0..scale {
            for j in 0..scale {
                let at = (x - half + 3 * STEP + 6 * STEP * i, z - half + 3 * STEP + 6 * STEP * j);
                if scale > 2 && !dice.chance(0.55) {
                    continue;
                }
                let fountain = dice.chance(0.5);
                let stalls = if dice.chance(0.6) { dice.range(2, 6) } else { 0 };
                if let Some(plaza) = plan_town_square(&mut p, at, street, fountain, stalls, dice) {
                    plazas.push(plaza);
                }
            }
        }
    }
    // Rues pavées (elles contournent la citadelle)
    let mut offset = -(half / STEP) * STEP;
    while offset <= half {
        if offset.abs() < half {
            let street_x = Rect::new(walls.x0 + 1, z + offset - 1, walls.x1 - 1, z + offset + 2);
            let street_z = Rect::new(x + offset - 1, walls.z0 + 1, x + offset + 2, walls.z1 - 1);
            for lane in [street_x, street_z] {
                let parts = match &citadel {
                    Some(hole) => lane_around(lane, hole),
                    None => vec![lane],
                };
                for part in parts {
                    p.pieces.push(Piece::Paving { rect: part, block: street });
                    p.taken.push(part);
                }
            }
        }
        offset += STEP;
    }
    // Un bâtiment par pâté de maisons : les églises sur les places, des tavernes et des forges
    // ailleurs, des maisons partout autour
    let mut blocks = Vec::new();
    let mut bz = -half;
    while bz < half {
        let mut bx = -half;
        while bx < half {
            // Pâté de 11 × 11 entre deux rues de 3 de large
            let block = Rect::new(x + bx + 2, z + bz + 2, x + bx + STEP - 1, z + bz + STEP - 1);
            if !plazas.iter().any(|pl| block.intersects(pl)) && !citadel.is_some_and(|c| block.intersects(&c.expand(1))) {
                blocks.push(block);
            }
            bx += STEP;
        }
        bz += STEP;
    }
    // Les pâtés qui donnent sur une place d'abord : les églises en prennent
    let near_plaza = |b: &Rect| {
        let (bcx, bcz) = b.center();
        plazas.iter().any(|pl| {
            let (px, pz) = pl.center();
            b.expand(4).intersects(pl) && ((bcx - px).abs() < STEP || (bcz - pz).abs() < STEP)
        })
    };
    let (mut first, mut rest): (Vec<Rect>, Vec<Rect>) = blocks.into_iter().partition(near_plaza);
    shuffle(dice, &mut first);
    shuffle(dice, &mut rest);
    let districts = scale * scale;
    let mut specials = vec![Special::Church; (1 + (districts - 1) / 3) as usize];
    let mut others = Vec::new();
    for _ in 0..districts {
        others.push(Special::Tavern);
        others.push(Special::Forge);
        if dice.chance(0.5) {
            others.push(Special::Tavern);
        }
    }
    shuffle(dice, &mut others);
    // Les églises d'abord, autour des places ; les autres, semés ensuite dans tout le reste
    let churches = specials.len();
    let mut blocks: Vec<Rect> = first.into_iter().chain(rest).collect();
    if districts > 1 {
        let tail = blocks.split_off(churches.min(blocks.len()));
        let mut tail = tail;
        shuffle(dice, &mut tail);
        blocks.extend(tail);
    }
    specials.extend(others);
    let mut houses = 0;
    for block in blocks {
        // Porte sur la rue la plus proche du centre
        let (bcx, bcz) = block.center();
        let door = if (bcx - x).abs() > (bcz - z).abs() {
            if bcx > x { Side::West } else { Side::East }
        } else if bcz > z {
            Side::North
        } else {
            Side::South
        };
        let style = Style::town(culture, biome, dice);
        // Emprise de `w` (le long de la rue) sur `d`, contre la rue de la porte, au hasard le long d'elle
        let place = |dice: &mut Dice, w: i32, d: i32, back: i32| {
            let along = dice.range(0, 10 - w);
            let deep = back.min(10 - d - 1);
            match door {
                Side::North => Rect::sized(block.x0 + 1 + along, block.z0 + 1 + deep, w, d),
                Side::South => Rect::sized(block.x0 + 1 + along, block.z1 - 1 - deep - d, w, d),
                Side::West => Rect::sized(block.x0 + 1 + deep, block.z0 + 1 + along, d, w),
                Side::East => Rect::sized(block.x1 - 1 - deep - d, block.z0 + 1 + along, d, w),
            }
        };
        if let Some(&special) = specials.first() {
            let (w, d) = special.size(dice, true);
            let placed = match special.house(dice, style) {
                Some(house) => {
                    let back = if house.porch { 2 } else { 0 };
                    let foot = place(dice, w, d, back);
                    p.try_building(House { foot, door, ..house })
                }
                None => {
                    let foot = place(dice, w, d, 0);
                    p.try_forge(foot, door)
                }
            };
            if placed {
                specials.remove(0);
                continue;
            }
        }
        if !dice.chance(0.9) {
            continue;
        }
        let storeys = if dice.chance(habits.upstairs.1) { 2 } else { 1 };
        // Maison de 5 à 9 de côté, avant-toits compris dans le pâté
        let (w, d) = (dice.range(5, 10), dice.range(5, 10));
        let mut house = random_home(dice, storeys, style, 0.2 * habits.porch / 0.3, habits.hip);
        let back = if house.porch { 2 } else { dice.range(0, 2) };
        house.foot = place(dice, w, d, back);
        house.door = door;
        if p.try_building(house) {
            houses += 1;
        }
    }
    if houses < 6 {
        return None;
    }
    // Lampadaires aux carrefours, au coin des rues (pas au milieu des places ni dans la citadelle)
    let mut lx = -(half / STEP) * STEP + STEP;
    while lx < half {
        let mut lz = -(half / STEP) * STEP + STEP;
        while lz < half {
            let (ax, az) = (x + lx + 1, z + lz + 1);
            let in_square = plazas.iter().any(|pl| pl.center() == (x + lx, z + lz));
            let in_citadel = citadel.is_some_and(|c| c.expand(2).contains(ax, az));
            if !in_square && !in_citadel && dice.chance(0.7) {
                p.pieces.push(Piece::Lamp { x: ax, z: az, masonry });
            }
            lz += STEP;
        }
        lx += STEP;
    }
    p.finish(SettlementKind::Town, center, biome)
}

/// Ce que porte une colonne du plan d'une ville aux formes libres
pub(in crate::structures) mod cell {
    pub(in crate::structures) const OUT: u8 = 0;
    pub(in crate::structures) const IN: u8 = 1;
    pub(in crate::structures) const WALL: u8 = 2;
    pub(in crate::structures) const WALK: u8 = 3;
    pub(in crate::structures) const GATE: u8 = 4;
    pub(in crate::structures) const GATE_WALK: u8 = 5;
    pub(in crate::structures) const ROAD: u8 = 6;
    pub(in crate::structures) const SQUARE: u8 = 7;
    pub(in crate::structures) const BUILT: u8 = 8;
    pub(in crate::structures) const RESERVED: u8 = 9;
    /// Sous l'avant-toit d'un bâtiment, ou devant sa porte : pas de mur, mais rien d'autre non plus
    pub(in crate::structures) const EAVES: u8 = 10;
    /// Passage d'une porte de ville
    pub(in crate::structures) const GATEHOUSE: u8 = 11;
}

/// Plan colonne par colonne d'une ville aux formes libres, autour de son centre
pub(in crate::structures) struct TownMask {
    pub(in crate::structures) x0: i32,
    pub(in crate::structures) z0: i32,
    pub(in crate::structures) n: i32,
    pub(in crate::structures) cells: Vec<u8>,
}

impl TownMask {
    pub(in crate::structures) fn get(&self, x: i32, z: i32) -> u8 {
        let (i, j) = (x - self.x0, z - self.z0);
        if i < 0 || j < 0 || i >= self.n || j >= self.n {
            return cell::OUT;
        }
        self.cells[(j * self.n + i) as usize]
    }

    pub(in crate::structures) fn set(&mut self, x: i32, z: i32, v: u8) {
        let (i, j) = (x - self.x0, z - self.z0);
        if i >= 0 && j >= 0 && i < self.n && j < self.n {
            self.cells[(j * self.n + i) as usize] = v;
        }
    }

    /// Les colonnes que `keep` retient, en rectangles (rangées fusionnées quand elles se suivent)
    pub(in crate::structures) fn runs(&self, keep: impl Fn(u8) -> bool) -> Vec<Rect> {
        let mut done: Vec<Rect> = Vec::new();
        let mut open: Vec<Rect> = Vec::new();
        for j in 0..self.n {
            let mut row = Vec::new();
            let mut i = 0;
            while i < self.n {
                if keep(self.cells[(j * self.n + i) as usize]) {
                    let start = i;
                    while i < self.n && keep(self.cells[(j * self.n + i) as usize]) {
                        i += 1;
                    }
                    row.push((self.x0 + start, self.x0 + i));
                } else {
                    i += 1;
                }
            }
            let z = self.z0 + j;
            let mut next = Vec::new();
            for (a, b) in row {
                if let Some(k) = open.iter().position(|r| r.x0 == a && r.x1 == b) {
                    let mut r = open.swap_remove(k);
                    r.z1 = z + 1;
                    next.push(r);
                } else {
                    next.push(Rect::new(a, z, b, z + 1));
                }
            }
            done.append(&mut open);
            open = next;
        }
        done.append(&mut open);
        done
    }

    /// Trace une rue de demi-largeur `r` le long de `points`, en changeant les colonnes selon `paint`
    pub(in crate::structures) fn stroke(&mut self, points: &[(f64, f64)], r: f64, paint: impl Fn(u8) -> Option<u8>) {
        for w in points.windows(2) {
            let ((ax, az), (bx, bz)) = (w[0], w[1]);
            let len = ((bx - ax).powi(2) + (bz - az).powi(2)).sqrt();
            let steps = (len * 2.0).ceil().max(1.0) as i32;
            for s in 0..=steps {
                let t = s as f64 / steps as f64;
                let (px, pz) = (ax + (bx - ax) * t, az + (bz - az) * t);
                let reach = r.ceil() as i32 + 1;
                for dz in -reach..=reach {
                    for dx in -reach..=reach {
                        let (cx, cz) = (px.floor() as i32 + dx, pz.floor() as i32 + dz);
                        let (ex, ez) = (cx as f64 + 0.5 - px, cz as f64 + 0.5 - pz);
                        if ex * ex + ez * ez <= r * r
                            && let Some(v) = paint(self.get(cx, cz))
                        {
                            self.set(cx, cz, v);
                        }
                    }
                }
            }
        }
    }
}

/// Un tracé qui serpente doucement de `a` à `b` (`amp` : écart maximal à la ligne droite)
pub(in crate::structures) fn wobbly(a: (f64, f64), b: (f64, f64), amp: f64, dice: &mut Dice) -> Vec<(f64, f64)> {
    let (dx, dz) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dz * dz).sqrt().max(1.0);
    let (nx, nz) = (-dz / len, dx / len);
    let (f1, p1, p2) =
        (1.0 + unit(dice.next()) * 1.5, unit(dice.next()) * std::f64::consts::TAU, unit(dice.next()) * std::f64::consts::TAU);
    let n = (len / 4.0).ceil() as i32;
    (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            let off = amp
                * (std::f64::consts::PI * t).sin()
                * (0.65 * (t * std::f64::consts::PI * 2.0 * f1 + p1).sin() + 0.35 * (t * std::f64::consts::PI * 5.0 + p2).sin());
            (a.0 + dx * t + nx * off, a.1 + dz * t + nz * off)
        })
        .collect()
}

/// Côté vers lequel pointe la direction (dx, dz)
pub(in crate::structures) fn side_toward(dx: f64, dz: f64) -> Side {
    if dx.abs() > dz.abs() {
        if dx > 0.0 { Side::East } else { Side::West }
    } else if dz > 0.0 {
        Side::South
    } else {
        Side::North
    }
}

/// Une ville aux formes libres : une enceinte qui ondule, des grandes rues qui serpentent du
/// centre aux portes, des rues en anneau et des ruelles entre elles, des maisons alignées sur les
/// rues, des places aux carrefours ; la citadelle royale au cœur d'une capitale.
pub(in crate::structures) fn plan_town_organic(
    mut p: Planner,
    center: (i32, i32),
    biome: BiomeType,
    dice: &mut Dice,
    size: TownSize,
) -> Option<Settlement> {
    use cell::*;
    use std::f64::consts::{PI, TAU};
    let (x, z) = center;
    let (fx, fz) = (x as f64 + 0.5, z as f64 + 0.5);
    let culture = p.culture.unwrap_or(Culture::Humains);
    let (habits, masonry) = (Habits::of(culture), Masonry::of(culture));
    let street = street_block(culture, biome, true);
    let capital = size == TownSize::Capitale;
    let big_r = size.half() as f64;

    // Contour : un cercle déformé par trois ondulations
    let waves: Vec<(f64, f64, f64)> = [(2.0, 0.07, 0.11), (3.0, 0.04, 0.07), (5.0, 0.015, 0.03)]
        .iter()
        .map(|&(k, lo, hi)| (k, lo + (hi - lo) * unit(dice.next()), unit(dice.next()) * TAU))
        .collect();
    let rad = |t: f64| big_r * (1.0 + waves.iter().map(|&(k, a, ph)| a * (k * t + ph).sin()).sum::<f64>());
    let ext = (big_r * 1.3) as i32 + 12;
    let n = 2 * ext + 1;
    let mut m = TownMask { x0: x - ext, z0: z - ext, n, cells: vec![OUT; (n * n) as usize] };
    // Colonnes prises par un étal, une fontaine, un puits ou l'hôtel de ville, et celles devant
    // une porte (rien ne s'y pose)
    let mut occupied: std::collections::HashSet<(i32, i32)> = Default::default();
    let mark = |set: &mut std::collections::HashSet<(i32, i32)>, r: &Rect| {
        for cz in r.z0..r.z1 {
            for cx in r.x0..r.x1 {
                set.insert((cx, cz));
            }
        }
    };
    for cz in z - ext..=z + ext {
        for cx in x - ext..=x + ext {
            let (dx, dz) = (cx as f64 + 0.5 - fx, cz as f64 + 0.5 - fz);
            if (dx * dx + dz * dz).sqrt() <= rad(dz.atan2(dx)) {
                m.set(cx, cz, IN);
            }
        }
    }
    // Les deux rangées du rempart : la plus à l'extérieur, puis celle du chemin de ronde
    let dirs = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    for (from, to, next_to) in [(IN, WALL, OUT), (IN, WALK, WALL)] {
        let mut hits = Vec::new();
        for cz in z - ext..=z + ext {
            for cx in x - ext..=x + ext {
                if m.get(cx, cz) == from && dirs.iter().any(|&(dx, dz)| m.get(cx + dx, cz + dz) == next_to) {
                    hits.push((cx, cz));
                }
            }
        }
        for (cx, cz) in hits {
            m.set(cx, cz, to);
        }
    }

    // Portes : réparties autour de l'enceinte ; celle du sud, dans une capitale, ouvre l'avenue royale
    let gate_count = match size {
        TownSize::PetiteVille => 4,
        TownSize::GrandeVille => 6,
        _ => 8,
    };
    let turn = unit(dice.next()) * TAU;
    let gates: Vec<f64> = (0..gate_count)
        .map(|i| {
            if capital {
                PI / 2.0 + TAU * i as f64 / gate_count as f64 + if i == 0 { 0.0 } else { (unit(dice.next()) - 0.5) * 0.25 }
            } else {
                turn + TAU * i as f64 / gate_count as f64 + (unit(dice.next()) - 0.5) * 0.35
            }
        })
        .collect();
    let near_gate = |t: f64, margin: f64| gates.iter().any(|&g| ((t - g + PI).rem_euclid(TAU) - PI).abs() < margin);

    // Le cœur : la citadelle royale ou la grand-place
    if capital {
        for cz in z - CITADEL - 11..=z + CITADEL + 11 {
            for cx in x - CITADEL - 11..=x + CITADEL + 11 {
                let ring = (cx - x).abs().max((cz - z).abs());
                m.set(cx, cz, if ring <= CITADEL + 6 { RESERVED } else { SQUARE });
            }
        }
        plan_citadel(&mut p, center, masonry, street, culture, biome, dice)?;
    }
    // Places : disques un peu irréguliers, une fontaine ou un puits au milieu, des étals autour
    let mut squares: Vec<((i32, i32), i32, bool)> = Vec::new();
    if !capital {
        squares.push((center, 15, true));
    }
    let rings: &[f64] = match size {
        TownSize::PetiteVille => &[0.5],
        TownSize::GrandeVille => &[0.36, 0.68],
        _ => &[0.36, 0.58, 0.8],
    };
    for (k, &f) in rings.iter().enumerate() {
        for &g in &gates {
            if dice.chance(if k == 0 { 0.6 } else { 0.4 }) {
                let r = f * rad(g);
                let at = ((fx + r * g.cos()) as i32, (fz + r * g.sin()) as i32);
                squares.push((at, dice.range(6, 9), dice.chance(0.5)));
            }
        }
    }
    let mut plazas: Vec<Rect> = Vec::new();
    for &((sx, sz), r, fountain) in &squares {
        let wob = unit(dice.next()) * TAU;
        for dz in -r - 2..=r + 2 {
            for dx in -r - 2..=r + 2 {
                let t = (dz as f64).atan2(dx as f64);
                let rr = r as f64 * (1.0 + 0.15 * (3.0 * t + wob).sin());
                if ((dx * dx + dz * dz) as f64).sqrt() <= rr && m.get(sx + dx, sz + dz) == IN {
                    m.set(sx + dx, sz + dz, SQUARE);
                }
            }
        }
        // La grand-place : l'hôtel de ville au nord, sa fontaine devant lui
        let main = (sx, sz) == center;
        if main {
            let hall = Rect::sized(sx - 9, sz - 14, 19, 13);
            let floor = floor_for(p.generator, p.face, &hall, 6)?;
            p.take(Piece::TownHall { rect: hall, floor }, 1);
            mark(&mut occupied, &hall.expand(1));
        }
        let (sx, sz) = if main { (sx, sz + 6) } else { (sx, sz) };
        let piece = if fountain { Rect::around(sx, sz, 2) } else { Rect::around(sx, sz, 1) };
        let Some(floor) = floor_for(p.generator, p.face, &piece, 5) else { continue };
        p.take(if fountain { Piece::Fountain { rect: piece, floor } } else { Piece::Well { rect: piece, floor } }, 0);
        mark(&mut occupied, &piece);
        plazas.push(Rect::around(sx, sz, r));
        // Étals tournés vers le milieu de la place
        let goods = [b().wheat, b().carrot, b().potato, b().squash, b().plank, b().cut_crystal];
        // Le marché : sur la grand-place, ou sur la première place d'une capitale
        let market = main || (capital && plazas.len() == 1);
        let stalls = if market {
            dice.range(4, 8)
        } else if dice.chance(0.6) {
            dice.range(2, 5)
        } else {
            0
        };
        let mut placed = 0;
        for _ in 0..stalls * 6 {
            if placed == stalls {
                break;
            }
            let t = unit(dice.next()) * TAU;
            let d = if market && !capital { 5.0 + unit(dice.next()) * 2.0 } else { (r as f64 * 0.6).max(4.0) };
            let (ox, oz) = ((t.cos() * d) as i32, (t.sin() * d) as i32);
            let (rect, front) = if ox.abs() > oz.abs() {
                (Rect::sized(sx + ox - (ox > 0) as i32, sz + oz - 1, 2, 3), if ox > 0 { Side::West } else { Side::East })
            } else {
                (Rect::sized(sx + ox - 1, sz + oz - (oz > 0) as i32, 3, 2), if oz > 0 { Side::North } else { Side::South })
            };
            if p.free(&rect.expand(1)) {
                p.take(Piece::Stall(Stall { rect, front, goods: dice.pick(&goods) }), 0);
                mark(&mut occupied, &rect);
                placed += 1;
            }
        }
    }

    // Grandes rues : du centre aux portes, un peu au-delà du rempart
    let mut exits = Vec::new();
    let mut gatehouses: Vec<Rect> = Vec::new();
    for (i, &g) in gates.iter().enumerate() {
        let r = rad(g) + 6.0;
        let end = (fx + r * g.cos(), fz + r * g.sin());
        let line = wobbly((fx, fz), end, big_r * 0.06, dice);
        let half_width = if capital && i == 0 { 2.5 } else { 1.6 };
        m.stroke(&line, half_width, |c| match c {
            IN | OUT => Some(ROAD),
            WALL => Some(GATE),
            WALK => Some(GATE_WALK),
            _ => None,
        });
        exits.push(((end.0 as i32, end.1 as i32), side_toward(g.cos(), g.sin())));
        // La porte : un passage droit de trois blocs de large, voûté, là où la rue passe le rempart
        let Some(&(px, pz)) = line.iter().find(|&&(px, pz)| {
            let (dx, dz) = (px - fx, pz - fz);
            (dx * dx + dz * dz).sqrt() >= rad(dz.atan2(dx)) - 1.5
        }) else {
            continue;
        };
        let (px, pz) = (px.floor() as i32, pz.floor() as i32);
        let wide = if capital && i == 0 { 2 } else { 1 };
        let rect = if g.cos().abs() >= g.sin().abs() {
            Rect::new(px - 2, pz - wide, px + 3, pz + wide + 1)
        } else {
            Rect::new(px - wide, pz - 2, px + wide + 1, pz + 3)
        };
        for cz in rect.z0..rect.z1 {
            for cx in rect.x0..rect.x1 {
                m.set(cx, cz, GATEHOUSE);
            }
        }
        gatehouses.push(rect);
    }
    // La rue a pu entamer le rempart à côté de la porte : il est refermé
    for cz in z - ext..=z + ext {
        for cx in x - ext..=x + ext {
            match m.get(cx, cz) {
                GATE => m.set(cx, cz, WALL),
                GATE_WALK => m.set(cx, cz, WALK),
                _ => {}
            }
        }
    }
    // Rues en anneau, et celle qui longe le rempart
    let mut ring_lines: Vec<f64> = rings.to_vec();
    ring_lines.push(-1.0);
    for &f in &ring_lines {
        let ph = unit(dice.next()) * TAU;
        let steps = (big_r * f.abs().max(0.9) * TAU / 4.0) as i32;
        let line: Vec<(f64, f64)> = (0..=steps)
            .map(|i| {
                let t = TAU * i as f64 / steps as f64;
                let r = if f < 0.0 { rad(t) - 5.0 } else { f * rad(t) + big_r * 0.025 * (4.0 * t + ph).sin() };
                (fx + r * t.cos(), fz + r * t.sin())
            })
            .collect();
        m.stroke(&line, 1.5, |c| (c == IN).then_some(ROAD));
    }
    // Ruelles entre deux anneaux (et entre le premier et le centre)
    let mut bands: Vec<(f64, f64)> = Vec::new();
    let mut inner = if capital { 0.28 } else { 0.12 };
    for &f in rings.iter().chain([&0.97]) {
        bands.push((inner, f));
        inner = f;
    }
    for &(a, b) in &bands {
        let count = ((a + b) * 0.5 * big_r * TAU / 22.0).round() as i32;
        for _ in 0..count {
            let t = unit(dice.next()) * TAU;
            if near_gate(t, 0.15) {
                continue;
            }
            let t2 = t + (unit(dice.next()) - 0.5) * 0.2;
            let from = (fx + a * rad(t) * t.cos(), fz + a * rad(t) * t.sin());
            let to = (
                fx + (b * rad(t2) - if b > 0.9 { 5.0 } else { 0.0 }) * t2.cos(),
                fz + (b * rad(t2) - if b > 0.9 { 5.0 } else { 0.0 }) * t2.sin(),
            );
            let line = wobbly(from, to, 3.0, dice);
            m.stroke(&line, 1.1, |c| (c == IN).then_some(ROAD));
        }
    }

    // Tours le long du rempart, loin des portes
    let perimeter = TAU * big_r;
    let tower_count = (perimeter / 36.0).round() as i32;
    for i in 0..tower_count {
        let t = TAU * (i as f64 + 0.5) / tower_count as f64 + turn;
        if near_gate(t, 9.0 / big_r) {
            continue;
        }
        let r = rad(t) - 1.0;
        let rect = Rect::around((fx + r * t.cos()).floor() as i32, (fz + r * t.sin()).floor() as i32, 2);
        if let Some(floor) = floor_for(p.generator, p.face, &rect, 6) {
            p.take(Piece::Tower { rect, floor, masonry }, 0);
        }
    }
    // Échelles vers le chemin de ronde, entre les tours
    for i in 0..2 * tower_count {
        let t = TAU * (i as f64 * 0.5 + 0.25) / tower_count as f64 + turn;
        if near_gate(t, 8.0 / big_r) {
            continue;
        }
        let mut prev = None;
        let mut r = rad(t) - 8.0;
        while r < rad(t) + 2.0 {
            let c = ((fx + r * t.cos()).floor() as i32, (fz + r * t.sin()).floor() as i32);
            if m.get(c.0, c.1) == WALK {
                break;
            }
            prev = Some(c);
            r += 0.5;
        }
        let Some((lx, lz)) = prev else { continue };
        if !matches!(m.get(lx, lz), IN | ROAD) {
            continue;
        }
        let Some(&(dx, dz)) = dirs.iter().find(|&&(dx, dz)| m.get(lx + dx, lz + dz) == WALK) else { continue };
        let back = match (dx, dz) {
            (1, _) => Side::East,
            (-1, _) => Side::West,
            (_, 1) => Side::South,
            _ => Side::North,
        };
        let top = ground_at(p.generator, p.face, lx + dx, lz + dz).0 + masonry.height;
        if ground_at(p.generator, p.face, lx, lz).0 < top {
            p.pieces.push(Piece::Ladder { x: lx, z: lz, back, top });
            m.set(lx, lz, BUILT);
        }
    }
    // Portes, remparts, pavés
    for &rect in &gatehouses {
        p.pieces.push(Piece::Gate { rect, masonry, walk: false });
    }
    for rect in m.runs(|c| c == WALL) {
        p.pieces.push(Piece::Rampart { rect, masonry, walk: false });
    }
    for rect in m.runs(|c| c == WALK) {
        p.pieces.push(Piece::Rampart { rect, masonry, walk: true });
    }
    for rect in m.runs(|c| c == ROAD || c == SQUARE) {
        p.pieces.push(Piece::Paving { rect, block: street });
    }
    p.exits.extend(exits);

    // Un bâtiment posé : son emprise est bâtie, ses avant-toits et son seuil restent libres de murs
    let claim = |m: &mut TownMask, used: &Rect, foot: &Rect| {
        for cz in used.z0..used.z1 {
            for cx in used.x0..used.x1 {
                if foot.contains(cx, cz) {
                    m.set(cx, cz, BUILT);
                } else if m.get(cx, cz) == IN {
                    m.set(cx, cz, EAVES);
                }
            }
        }
    };
    // Maisons alignées sur les rues, la porte sur la rue ; celles des places d'abord
    let mut fronts = Vec::new();
    for cz in z - ext..=z + ext {
        for cx in x - ext..=x + ext {
            let c = m.get(cx, cz);
            if c != ROAD && c != SQUARE {
                continue;
            }
            for &(dx, dz) in &dirs {
                if m.get(cx + dx, cz + dz) == IN {
                    fronts.push(((cx, cz), (dx, dz), c == SQUARE));
                }
            }
        }
    }
    let (mut first, mut rest): (Vec<_>, Vec<_>) = fronts.into_iter().partition(|f| f.2);
    shuffle(dice, &mut first);
    shuffle(dice, &mut rest);
    let districts = (size.scale() * size.scale()).round() as i32;
    let mut specials = vec![Special::Church; (1 + (districts - 1) / 3) as usize];
    let mut others = Vec::new();
    for _ in 0..districts {
        others.push(Special::Tavern);
        others.push(Special::Forge);
        if dice.chance(0.5) {
            others.push(Special::Tavern);
        }
    }
    shuffle(dice, &mut others);
    specials.extend(others);
    let mut houses = 0;
    for (k, ((rx, rz), (dx, dz), _)) in first.into_iter().chain(rest).enumerate() {
        if m.get(rx + dx, rz + dz) != IN {
            continue;
        }
        // Les églises sur les places ; les autres bâtiments publics semés dans toute la ville
        let special = specials.first().copied().filter(|s| *s == Special::Church || k % 7 == 0);
        let door = match (dx, dz) {
            (1, _) => Side::West,
            (-1, _) => Side::East,
            (_, 1) => Side::North,
            _ => Side::South,
        };
        let style = Style::town(culture, biome, dice);
        let (w, d, house) = match special {
            Some(s) => {
                let (w, d) = s.size(dice, true);
                (w, d, s.house(dice, style))
            }
            None => {
                if !dice.chance(0.92) {
                    continue;
                }
                let storeys = if dice.chance(habits.upstairs.1) { 2 } else { 1 };
                (dice.range(5, 10), dice.range(5, 9), Some(random_home(dice, storeys, style, 0.2 * habits.porch / 0.3, habits.hip)))
            }
        };
        let back = match &house {
            Some(h) if h.porch => 2,
            Some(_) if special.is_none() => dice.range(0, 2),
            _ => 0,
        };
        let shift = dice.range(-1, 2);
        let foot = match door {
            Side::West => Rect::sized(rx + 1 + back, rz - w / 2 + shift, d, w),
            Side::East => Rect::sized(rx - back - d, rz - w / 2 + shift, d, w),
            Side::North => Rect::sized(rx - w / 2 + shift, rz + 1 + back, w, d),
            Side::South => Rect::sized(rx - w / 2 + shift, rz - back - d, w, d),
        };
        let fits = (foot.z0..foot.z1).all(|cz| (foot.x0..foot.x1).all(|cx| m.get(cx, cz) == IN && !occupied.contains(&(cx, cz))));
        let clear = |r: &Rect| (r.z0..r.z1).all(|cz| (r.x0..r.x1).all(|cx| matches!(m.get(cx, cz), IN | ROAD | SQUARE | BUILT | EAVES)));
        if !fits || !clear(&foot.expand(1)) {
            continue;
        }
        let front = {
            let probe = House::home(foot, 0, 1, door, style);
            let (dx, dz) = probe.door_column();
            let (ox, oz) = door.delta();
            (dx + ox, dz + oz)
        };
        if occupied.contains(&front) || !matches!(m.get(front.0, front.1), IN | ROAD | SQUARE | EAVES) {
            continue;
        }
        let before = p.pieces.len();
        let placed = match house {
            Some(h) => p.try_building_spaced(House { foot, door, ..h }, 0),
            None => p.try_forge(foot, door),
        };
        if !placed {
            continue;
        }
        let used = p.pieces[before..].iter().map(|piece| piece.rect()).reduce(|a, b| a.union(&b)).unwrap_or(foot);
        claim(&mut m, &used, &foot);
        occupied.insert(front);
        if special.is_some() {
            specials.remove(0);
        } else {
            houses += 1;
        }
    }
    // Arrière-cours : de petites maisons derrière les premières, la porte vers la rue la plus proche
    let mut spots: Vec<(i32, i32)> = Vec::new();
    for cz in (z - ext..=z + ext).step_by(3) {
        for cx in (x - ext..=x + ext).step_by(3) {
            if m.get(cx, cz) == IN {
                spots.push((cx, cz));
            }
        }
    }
    shuffle(dice, &mut spots);
    for (cx, cz) in spots {
        if m.get(cx, cz) != IN {
            continue;
        }
        // La rue la plus proche dans l'une des quatre directions
        let Some((dist, (dx, dz))) = dirs
            .iter()
            .filter_map(|&(dx, dz)| (1..16).find(|&k| matches!(m.get(cx + dx * k, cz + dz * k), ROAD | SQUARE)).map(|k| (k, (dx, dz))))
            .min_by_key(|e| e.0)
        else {
            continue;
        };
        let _ = dist;
        let door = match (dx, dz) {
            (1, _) => Side::East,
            (-1, _) => Side::West,
            (_, 1) => Side::South,
            _ => Side::North,
        };
        let (w, d) = (dice.range(5, 8), dice.range(5, 8));
        let foot = Rect::sized(cx - w / 2, cz - d / 2, w, d);
        let fits = (foot.z0..foot.z1).all(|cz| (foot.x0..foot.x1).all(|cx| m.get(cx, cz) == IN && !occupied.contains(&(cx, cz))));
        let clear = (foot.z0 - 1..foot.z1 + 1)
            .all(|cz| (foot.x0 - 1..foot.x1 + 1).all(|cx| matches!(m.get(cx, cz), IN | ROAD | SQUARE | BUILT | EAVES)));
        if !fits || !clear {
            continue;
        }
        let style = Style::town(culture, biome, dice);
        let storeys = if dice.chance(habits.upstairs.1) { 2 } else { 1 };
        let mut house = random_home(dice, storeys, style, 0.0, habits.hip);
        house.foot = foot;
        house.door = door;
        let front = {
            let (dx, dz) = house.door_column();
            let (ox, oz) = door.delta();
            (dx + ox, dz + oz)
        };
        if occupied.contains(&front) || !matches!(m.get(front.0, front.1), IN | ROAD | SQUARE | EAVES) {
            continue;
        }
        let before = p.pieces.len();
        if p.try_building_spaced(house, 0) {
            let used = p.pieces[before].rect();
            claim(&mut m, &used, &foot);
            occupied.insert(front);
            if m.get(front.0, front.1) == IN {
                m.set(front.0, front.1, EAVES);
            }
            houses += 1;
        }
    }
    if houses < 12 {
        return None;
    }
    // Lampadaires au bord des rues, de loin en loin
    let seed = dice.next();
    for cz in z - ext..=z + ext {
        for cx in x - ext..=x + ext {
            if m.get(cx, cz) == ROAD
                && !occupied.contains(&(cx, cz))
                && hash2(seed, cx, cz).is_multiple_of(40)
                && dirs.iter().any(|&(dx, dz)| matches!(m.get(cx + dx, cz + dz), IN | BUILT))
            {
                p.pieces.push(Piece::Lamp { x: cx, z: cz, masonry });
            }
        }
    }
    let _ = plazas;
    let mut town = p.finish(SettlementKind::Town, center, biome)?;
    town.size = Some(size);
    Some(town)
}

/// Demi-côté de l'enceinte de la citadelle royale
pub(in crate::structures) const CITADEL: i32 = 34;

/// La citadelle royale au cœur d'une capitale : douves, haute enceinte flanquée de tours à
/// flèches, châtelet d'entrée au sud, cour d'honneur, chapelle, caserne et donjon royal à trois
/// étages couronné d'or
pub(in crate::structures) fn plan_citadel(
    p: &mut Planner,
    center: (i32, i32),
    masonry: Masonry,
    street: BlockId,
    culture: Culture,
    biome: BiomeType,
    dice: &mut Dice,
) -> Option<()> {
    const C: i32 = CITADEL;
    let (x, z) = center;
    let spire = Some(masonry.spire.unwrap_or(b().flint_brick));
    let royal = Masonry { height: masonry.height + 4, tower_height: masonry.tower_height + 8, spire, ..masonry };
    let turret = Masonry { tower_height: royal.tower_height + 12, ..royal };
    let gatehouse = Masonry { tower_height: royal.tower_height + 4, ..royal };
    // Donjon et ses quatre tourelles
    let keep = Rect::around(x, z - 7, 10);
    let floor = floor_for(p.generator, p.face, &keep, 10)?;
    for (tx, tz) in [(keep.x0, keep.z0), (keep.x1 - 1, keep.z0), (keep.x0, keep.z1 - 1), (keep.x1 - 1, keep.z1 - 1)] {
        p.take(Piece::Tower { rect: Rect::around(tx, tz, 2), floor, masonry: turret }, 0);
    }
    p.take(Piece::Keep { rect: keep, floor, masonry: royal }, 1);
    // Tours de l'enceinte : angles, milieux des côtés, châtelet d'entrée
    let mut towers: Vec<((i32, i32), Masonry)> = vec![
        ((x - C, z - C), royal),
        ((x + C, z - C), royal),
        ((x - C, z + C), royal),
        ((x + C, z + C), royal),
        ((x - C, z), royal),
        ((x + C, z), royal),
        ((x, z - C), royal),
    ];
    towers.push(((x - 6, z + C), gatehouse));
    towers.push(((x + 6, z + C), gatehouse));
    for ((tx, tz), m) in towers {
        let rect = Rect::around(tx, tz, 3);
        let floor = floor_for(p.generator, p.face, &rect, 8)?;
        p.take(Piece::Tower { rect, floor, masonry: m }, 0);
    }
    // Porte et pont-levis au sud
    p.take(Piece::Gate { rect: Rect::new(x - 2, z + C, x + 3, z + C + 1), masonry: royal, walk: false }, 0);
    p.take(Piece::Gate { rect: Rect::new(x - 2, z + C - 1, x + 3, z + C), masonry: royal, walk: true }, 0);
    p.pieces.push(Piece::Paving { rect: Rect::new(x - 2, z + C + 1, x + 3, z + C + 7), block: b().plank });
    for (lx, lz) in [(x - 3, z + C + 7), (x + 3, z + C + 7), (x - 3, z + C + 1), (x + 3, z + C + 1)] {
        p.pieces.push(Piece::Lamp { x: lx, z: lz, masonry });
    }
    // Enceinte : rangée crénelée et chemin de ronde
    let walls = Rect::new(x - C, z - C, x + C + 1, z + C + 1);
    for (rect, walk) in [
        (Rect::new(walls.x0, walls.z0, walls.x1, walls.z0 + 1), false),
        (Rect::new(walls.x0, walls.z1 - 1, walls.x1, walls.z1), false),
        (Rect::new(walls.x0, walls.z0, walls.x0 + 1, walls.z1), false),
        (Rect::new(walls.x1 - 1, walls.z0, walls.x1, walls.z1), false),
        (Rect::new(walls.x0 + 1, walls.z0 + 1, walls.x1 - 1, walls.z0 + 2), true),
        (Rect::new(walls.x0 + 1, walls.z1 - 2, walls.x1 - 1, walls.z1 - 1), true),
        (Rect::new(walls.x0 + 1, walls.z0 + 1, walls.x0 + 2, walls.z1 - 1), true),
        (Rect::new(walls.x1 - 2, walls.z0 + 1, walls.x1 - 1, walls.z1 - 1), true),
    ] {
        p.pieces.push(Piece::Rampart { rect, masonry: royal, walk });
    }
    // Douves bordées de pierre taillée
    let (o, i) = (Rect::around(x, z, C + 5), Rect::around(x, z, C + 1));
    let ring = |outer: Rect, inner: Rect| {
        [
            Rect::new(outer.x0, outer.z0, outer.x1, inner.z0),
            Rect::new(outer.x0, inner.z1, outer.x1, outer.z1),
            Rect::new(outer.x0, inner.z0, inner.x0, inner.z1),
            Rect::new(inner.x1, inner.z0, outer.x1, inner.z1),
        ]
    };
    for rect in ring(o, i) {
        p.pieces.push(Piece::Moat { rect });
    }
    for rect in ring(Rect::around(x, z, C + 1), Rect::around(x, z, C)).into_iter().chain(ring(Rect::around(x, z, C + 6), o)) {
        p.pieces.push(Piece::Paving { rect, block: b().cut_stone });
    }
    // Cour d'honneur : deux fontaines, l'allée bordée de lanternes, la chapelle et la caserne
    for fx in [x - 13, x + 13] {
        let rect = Rect::around(fx, z + 19, 2);
        if let Some(floor) = floor_for(p.generator, p.face, &rect, 3) {
            p.take(Piece::Fountain { rect, floor }, 0);
        }
    }
    for k in 0..5 {
        for lx in [x - 3, x + 3] {
            p.pieces.push(Piece::Lamp { x: lx, z: z + 7 + 5 * k, masonry });
        }
    }
    let style = Style::town(culture, biome, dice);
    if let Some(chapel) = Special::Church.house(dice, style) {
        p.try_building(House { foot: Rect::sized(x + 19, z - 10, 9, 7), door: Side::West, ..chapel });
    }
    if let Some(hall) = Special::Tavern.house(dice, style) {
        p.try_building(House { foot: Rect::sized(x - 28, z - 10, 9, 8), door: Side::East, porch: false, ..hall });
    }
    p.pieces.push(Piece::Paving { rect: Rect::around(x, z, C - 2), block: street });
    p.taken.push(Rect::around(x, z, C + 6));
    Some(())
}

/// Dessine, pour un aperçu, une ville de taille `size` centrée en `center`, sans tenir compte des
/// cases ni des autres établissements (le jeu ne pose encore que des bourgs)
pub fn preview_town(
    generator: &PlanetWorldGenerator,
    face: PlanetFace,
    center: (i32, i32),
    size: TownSize,
    culture: Culture,
    seed: u64,
) -> Option<Settlement> {
    let (_, biome) = ground_at(generator, face, center.0, center.1);
    let area = Rect::around(center.0, center.1, size.half() + 8);
    let planner = Planner { generator, face, area, pieces: Vec::new(), taken: Vec::new(), exits: Vec::new(), culture: Some(culture) };
    let mut dice = Dice(mix(seed ^ 0x7031_5A1E));
    plan_town_sized(planner, center, biome, &mut dice, size)
}

pub(in crate::structures) fn plan_ruins(mut p: Planner, center: (i32, i32), biome: BiomeType, dice: &mut Dice) -> Option<Settlement> {
    let (x, z) = center;
    let seed = dice.next();
    match dice.range(0, 3) {
        0 => {
            // Temple rond de 12 ou 13 blocs de rayon, son arène et son sanctuaire
            let radius = dice.range(12, 14);
            // L'entrée regarde vers l'intérieur de la case, pour que l'escalier et le parvis y tiennent
            let pick = dice.range(0, 4) as usize;
            let (ax, az) = p.area.center();
            let toward = |side: &Side| {
                let (dx, dz) = side.delta();
                dx * (ax - x) + dz * (az - z)
            };
            let best = Side::ALL.iter().map(toward).max().unwrap_or(0);
            let doors: Vec<Side> = Side::ALL.into_iter().filter(|s| toward(s) == best).collect();
            let door = doors[pick % doors.len()];
            let temple = Temple { center, radius, door, floor: 0, forecourt: 0, seed };
            let floor = floor_for(p.generator, p.face, &temple.enclosure(), 8)? + 1 + Temple::PODIUM;
            // Le sol naturel au milieu du parvis le plus long fixe le nombre de marches
            let (px, pz) = temple.world(0, -radius - Temple::STEPS_MAX - Temple::PARVIS_DEPTH / 2);
            let forecourt = ground_at(p.generator, p.face, px, pz).0 + 1;
            p.take(Piece::Temple(Temple { floor, forecourt, ..temple }), 0);
        }
        1 => {
            // Vieille tour, avec une maison effondrée à son pied
            let radius = dice.range(3, 5);
            let tower = Rect::around(x, z, radius);
            let floor = floor_for(p.generator, p.face, &tower, 8)?;
            let height = dice.range(8, 15);
            p.take(Piece::RuinTower(RuinTower { center, radius, floor, height, seed }), 1);
            let (w, d) = (dice.range(5, 8), dice.range(5, 8));
            let foot = Rect::sized(x + radius + 2, z - d / 2, w, d);
            if p.free(&foot)
                && let Some(floor) = floor_for(p.generator, p.face, &foot, 6)
            {
                p.take(Piece::RuinHouse(RuinHouse { foot, floor, height: dice.range(2, 5), seed: seed ^ 1 }), 1);
            }
        }
        _ => {
            // Hameau abandonné : deux à quatre maisons effondrées
            let mut count = 0;
            for i in 0..8 {
                if count >= 4 {
                    break;
                }
                let (w, d) = (dice.range(5, 9), dice.range(5, 9));
                let fx = x + dice.range(-10, 11 - w);
                let fz = z + dice.range(-10, 11 - d);
                let foot = Rect::sized(fx, fz, w, d);
                if !p.free(&foot.expand(1)) {
                    continue;
                }
                let Some(floor) = floor_for(p.generator, p.face, &foot, 6) else { continue };
                p.take(Piece::RuinHouse(RuinHouse { foot, floor, height: dice.range(2, 6), seed: seed ^ (i as u64 + 7) }), 1);
                count += 1;
            }
            if count < 2 {
                return None;
            }
        }
    }
    p.finish(SettlementKind::Ruins, center, biome)
}
