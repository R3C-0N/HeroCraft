use super::*;

/// Grille des colonnes où l'on peut marcher dans un établissement et autour
#[derive(Debug, Clone)]
pub(in crate::villagers) struct NavGrid {
    pub(in crate::villagers) area: Rect,
    pub(in crate::villagers) blocked: Vec<bool>,
}

impl NavGrid {
    pub(in crate::villagers) fn new(area: Rect) -> Self {
        Self { area, blocked: vec![false; (area.width() * area.depth()) as usize] }
    }

    pub(in crate::villagers) fn index(&self, (x, z): Cell) -> Option<usize> {
        self.area.contains(x, z).then(|| ((z - self.area.z0) * self.area.width() + x - self.area.x0) as usize)
    }

    pub(in crate::villagers) fn set_rect(&mut self, r: Rect, blocked: bool) {
        for z in r.z0..r.z1 {
            for x in r.x0..r.x1 {
                self.set((x, z), blocked);
            }
        }
    }

    pub(in crate::villagers) fn set(&mut self, cell: Cell, blocked: bool) {
        if let Some(i) = self.index(cell) {
            self.blocked[i] = blocked;
        }
    }

    pub(in crate::villagers) fn walkable(&self, cell: Cell) -> bool {
        self.index(cell).is_some_and(|i| !self.blocked[i])
    }

    /// La colonne praticable la plus proche, à moins de 8 colonnes
    pub(in crate::villagers) fn nearest_walkable(&self, (x, z): Cell) -> Option<Cell> {
        for r in 0..=8_i32 {
            for dz in -r..=r {
                for dx in -r..=r {
                    if dx.abs().max(dz.abs()) == r && self.walkable((x + dx, z + dz)) {
                        return Some((x + dx, z + dz));
                    }
                }
            }
        }
        None
    }

    /// Ligne droite praticable de `a` à `b`
    pub(in crate::villagers) fn line_clear(&self, a: Cell, b: Cell) -> bool {
        let (dx, dz) = ((b.0 - a.0) as f32, (b.1 - a.1) as f32);
        let steps = (dx.abs().max(dz.abs()) * 3.0).ceil() as i32;
        (0..=steps).all(|i| {
            let t = if steps == 0 { 0.0 } else { i as f32 / steps as f32 };
            let (x, z) = (a.0 as f32 + 0.5 + dx * t, a.1 as f32 + 0.5 + dz * t);
            // Le corps a une largeur : les colonnes voisines de la ligne comptent aussi
            [(-0.3, -0.3), (0.3, -0.3), (-0.3, 0.3), (0.3, 0.3)]
                .iter()
                .all(|(ox, oz)| self.walkable(((x + ox).floor() as i32, (z + oz).floor() as i32)))
        })
    }

    /// Plus court chemin de `from` à `to` (déplacements en huit directions, sans couper les angles),
    /// réduit à ses tournants : les colonnes à rejoindre l'une après l'autre, `to` comprise
    pub(in crate::villagers) fn path(&self, from: Cell, to: Cell) -> Option<Vec<Cell>> {
        let start = self.nearest_walkable(from)?;
        let goal = self.nearest_walkable(to)?;
        let (si, gi) = (self.index(start)?, self.index(goal)?);
        let mut parent = vec![u32::MAX; self.blocked.len()];
        parent[si] = si as u32;
        let mut queue = VecDeque::from([start]);
        const DIRS: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)];
        while let Some(cell) = queue.pop_front() {
            if cell == goal {
                break;
            }
            let ci = self.index(cell)?;
            for (dx, dz) in DIRS {
                let next = (cell.0 + dx, cell.1 + dz);
                if !self.walkable(next)
                    || (dx != 0 && dz != 0 && !(self.walkable((cell.0 + dx, cell.1)) && self.walkable((cell.0, cell.1 + dz))))
                {
                    continue;
                }
                let ni = self.index(next)?;
                if parent[ni] == u32::MAX {
                    parent[ni] = ci as u32;
                    queue.push_back(next);
                }
            }
        }
        if parent[gi] == u32::MAX {
            return None;
        }
        let w = self.area.width();
        let cell_of = |i: usize| (self.area.x0 + i as i32 % w, self.area.z0 + i as i32 / w);
        let mut cells = vec![goal];
        let mut i = gi;
        while i != si {
            i = parent[i] as usize;
            cells.push(cell_of(i));
        }
        cells.reverse();
        // Ne garde que les tournants : de chaque point, le plus lointain visible en ligne droite
        let mut turns = Vec::new();
        let mut k = 0;
        while k + 1 < cells.len() {
            let mut far = k + 1;
            for j in (k + 2..cells.len()).rev().take(40) {
                if self.line_clear(cells[k], cells[j]) {
                    far = j;
                    break;
                }
            }
            turns.push(cells[far]);
            k = far;
        }
        Some(turns)
    }
}

/// Une ville ou un village et ce que ses habitants y connaissent
pub(in crate::villagers) struct Town {
    pub(in crate::villagers) nav: Arc<NavGrid>,
    pub(in crate::villagers) homes: Vec<Home>,
    /// Postes de travail de chaque lieu
    pub(in crate::villagers) work: HashMap<Workplace, Vec<Spot>>,
    /// Devant chaque étal, où se tient le client
    pub(in crate::villagers) customers: Vec<Spot>,
    /// Colonnes des rues et des places où flâner
    pub(in crate::villagers) wander: Vec<Cell>,
    /// Place centrale (fontaine, puits)
    pub(in crate::villagers) plaza: Cell,
    /// Zone de rassemblement autour de la fontaine ou du puits : des colonnes où se tenir, chacun
    /// la sienne, de la plus proche à la plus lointaine, et le centre vers lequel on se tourne
    pub(in crate::villagers) gathering: Vec<Cell>,
    pub(in crate::villagers) gathering_center: Cell,
    /// Seuil de la taverne, où les voyageurs passent la nuit
    pub(in crate::villagers) inn: Option<Home>,
    /// Nom de la ville ou du village
    pub(in crate::villagers) name: String,
    /// Du centre à la maison la plus éloignée, en blocs : une grande ville s'éveille dès qu'un
    /// joueur approche de ses murs, pas seulement de son centre
    pub(in crate::villagers) radius: f32,
    pub(in crate::villagers) active: bool,
}

/// Colonne de la porte d'une maison (au milieu du mur de la porte) et celle juste devant
pub(in crate::villagers) fn door_of(house: &crate::structures::House) -> Home {
    let f = &house.foot;
    let (cx, cz) = f.center();
    let door = match house.door {
        crate::structures::Side::North => (cx, f.z0),
        crate::structures::Side::South => (cx, f.z1 - 1),
        crate::structures::Side::West => (f.x0, cz),
        crate::structures::Side::East => (f.x1 - 1, cz),
    };
    let (dx, dz) = house.door.delta();
    Home { door, out: (door.0 + dx, door.1 + dz), floor: house.floor }
}

/// Colonne au milieu du bord `side` d'un rectangle, et celle juste au-delà
pub(in crate::villagers) fn edge_of(r: &Rect, side: crate::structures::Side) -> (Cell, Cell) {
    let (cx, cz) = r.center();
    let edge = match side {
        crate::structures::Side::North => (cx, r.z0),
        crate::structures::Side::South => (cx, r.z1 - 1),
        crate::structures::Side::West => (r.x0, cz),
        crate::structures::Side::East => (r.x1 - 1, cz),
    };
    let (dx, dz) = side.delta();
    (edge, (edge.0 + dx, edge.1 + dz))
}

impl Town {
    /// Lit le plan : où l'on marche, les maisons, les postes de travail, les rues
    pub(in crate::villagers) fn new(s: &Settlement) -> Town {
        use crate::structures::Side;
        let mut nav = NavGrid::new(s.bounds.expand(NAV_MARGIN));
        let mut homes = Vec::new();
        let mut work: HashMap<Workplace, Vec<Spot>> = HashMap::new();
        let mut customers = Vec::new();
        let mut wander = Vec::new();
        let mut plaza = None;
        let mut inn = None;
        let mut landmark: Option<Rect> = None;
        let mut doors = Vec::new();
        let mut gates = Vec::new();
        let mut passages = Vec::new();
        for piece in &s.pieces {
            match piece {
                Piece::House(h) => {
                    nav.set_rect(h.foot, true);
                    let home = door_of(h);
                    doors.push(home.door);
                    // Au seuil, il regarde la rue
                    let (dx, dz) = h.door.delta();
                    let spot = Spot { cell: home.out, look: (home.out.0 + dx, home.out.1 + dz), floor: Some(h.floor) };
                    match h.usage {
                        Use::Home => homes.push(home),
                        Use::Tavern => {
                            inn = Some(home);
                            work.entry(Workplace::Taverne).or_default().push(spot);
                        }
                        Use::Church => work.entry(Workplace::Eglise).or_default().push(spot),
                        Use::Barn => {}
                    }
                }
                Piece::Forge(f) => {
                    nav.set_rect(f.foot, true);
                    let (_, out) = edge_of(&f.foot, f.front);
                    work.entry(Workplace::Forge).or_default().push(Spot { cell: out, look: f.foot.center(), floor: Some(f.floor) });
                }
                Piece::Stall(st) => {
                    // Le comptoir et les poteaux arrêtent ; derrière, le marchand
                    let (front, before) = edge_of(&st.rect, st.front);
                    let (dx, dz) = st.front.delta();
                    let behind = (front.0 - dx, front.1 - dz);
                    for z in st.rect.z0..st.rect.z1 {
                        for x in st.rect.x0..st.rect.x1 {
                            let on_front = match st.front {
                                Side::North => z == st.rect.z0,
                                Side::South => z == st.rect.z1 - 1,
                                Side::West => x == st.rect.x0,
                                Side::East => x == st.rect.x1 - 1,
                            };
                            let corner = (x == st.rect.x0 || x == st.rect.x1 - 1) && (z == st.rect.z0 || z == st.rect.z1 - 1);
                            nav.set((x, z), on_front || corner);
                        }
                    }
                    let stand = if st.rect.contains(behind.0, behind.1) && behind != front { behind } else { before };
                    work.entry(Workplace::Etal).or_default().push(Spot { cell: stand, look: before, floor: None });
                    customers.push(Spot { cell: before, look: stand, floor: None });
                }
                Piece::Field { rect, .. } => {
                    nav.set_rect(*rect, true);
                    // Au bord du champ, côté place
                    let (cx, cz) = s.center;
                    let side = if (rect.center().0 - cx).abs() > (rect.center().1 - cz).abs() {
                        if rect.center().0 > cx { Side::West } else { Side::East }
                    } else if rect.center().1 > cz {
                        Side::North
                    } else {
                        Side::South
                    };
                    let (edge, out) = edge_of(rect, side);
                    work.entry(Workplace::Champ).or_default().push(Spot { cell: out, look: edge, floor: None });
                }
                Piece::Well { rect, .. }
                | Piece::Fountain { rect, .. }
                | Piece::Arena { rect, .. }
                | Piece::Ossuary { rect, .. }
                | Piece::Obelisk { rect, .. }
                | Piece::Sanctuary { rect, .. } => {
                    nav.set_rect(*rect, true);
                    let (_, out) = edge_of(rect, Side::South);
                    plaza.get_or_insert(out);
                    landmark.get_or_insert(*rect);
                }
                Piece::Tower { rect, .. } | Piece::Rampart { rect, .. } => nav.set_rect(*rect, true),
                Piece::Gate { rect, walk: false, .. } => gates.push(*rect),
                // Sous le chemin de ronde, le passage de la porte reste ouvert
                Piece::Gate { rect, walk: true, .. } => passages.push(*rect),
                Piece::Lamp { x, z, .. } | Piece::Ladder { x, z, .. } | Piece::Totem { x, z, .. } => nav.set((*x, *z), true),
                Piece::Terrace { rect, .. } => {
                    let (cx, cz) = rect.center();
                    nav.set_rect(Rect::new(cx - 1, cz - 1, cx + 1, cz + 1), true);
                }
                Piece::Pen { rect } => nav.set_rect(*rect, true),
                Piece::Paving { rect, .. } => {
                    for z in (rect.z0..rect.z1).step_by(2) {
                        for x in (rect.x0..rect.x1).step_by(2) {
                            wander.push((x, z));
                        }
                    }
                }
                _ => {}
            }
        }
        // Les portes de la ville et des maisons se franchissent
        for gate in gates.iter().chain(&passages) {
            nav.set_rect(*gate, false);
        }
        for door in doors {
            nav.set(door, false);
        }
        wander.retain(|c| nav.walkable(*c));
        let plaza = plaza.unwrap_or(s.center);
        let landmark = landmark.unwrap_or(Rect::around(plaza.0, plaza.1, 0));
        let gathering_center = landmark.center();
        let gathering = gathering_cells(&nav, landmark);
        // Les gardes : de part et d'autre de chaque porte de la ville, juste en dedans et tournés vers
        // dehors ; ou des deux côtés du puits du village. Chacun a sa colonne : ils ne s'empilent pas.
        let away = |cell: Cell| {
            let (dx, dz) = (cell.0 - s.center.0, cell.1 - s.center.1);
            (cell.0 + dx.signum() * 4, cell.1 + dz.signum() * 4)
        };
        let mut posts: Vec<Spot> = Vec::new();
        if gates.is_empty() {
            for side in [-2, 2] {
                let cell = nav.nearest_walkable((plaza.0 + side, plaza.1)).unwrap_or(plaza);
                if posts.iter().all(|p| p.cell != cell) {
                    posts.push(Spot { cell, look: away(cell), floor: None });
                }
            }
        } else {
            for g in &gates {
                let c = g.center();
                // Vers le centre (en dedans, le long de l'axe dominant), et le long du mur
                let (to_x, to_z) = (s.center.0 - c.0, s.center.1 - c.1);
                let inward = if to_x.abs() > to_z.abs() { (to_x.signum(), 0) } else { (0, to_z.signum()) };
                let along = if inward.0 == 0 { (1, 0) } else { (0, 1) };
                let half = if along == (1, 0) { g.width() } else { g.depth() } / 2 + 1;
                for side in [-1, 1] {
                    // Le premier pas libre en dedans, passé l'épaisseur du rempart et de son chemin de ronde
                    let beside = |d: i32| (c.0 + inward.0 * d + along.0 * half * side, c.1 + inward.1 * d + along.1 * half * side);
                    // (et relié à la place : un rempart en biais laisse des recoins fermés près des portes)
                    let free = (1..=6).map(beside).find(|&cell| nav.walkable(cell) && nav.path(cell, plaza).is_some());
                    let Some(cell) = free.or_else(|| nav.nearest_walkable(beside(1))) else { continue };
                    if posts.iter().all(|p| p.cell != cell) {
                        posts.push(Spot { cell, look: away(c), floor: None });
                    }
                }
            }
        }
        // Les gardes gardent leur poste libre des badauds
        let gathering = gathering.into_iter().filter(|c| posts.iter().all(|p| p.cell != *c)).collect();
        work.insert(Workplace::Rempart, posts);
        let radius =
            homes.iter().map(|h| (((h.door.0 - s.center.0).pow(2) + (h.door.1 - s.center.1).pow(2)) as f32).sqrt()).fold(0.0, f32::max);
        Town {
            nav: Arc::new(nav),
            homes,
            work,
            customers,
            wander,
            plaza,
            gathering,
            gathering_center,
            inn,
            name: town_name(s),
            radius,
            active: false,
        }
    }

    pub(in crate::villagers) fn random_street(&self, rng: &mut StdRng) -> Cell {
        if self.wander.is_empty() { self.plaza } else { self.wander[rng.gen_range(0..self.wander.len())] }
    }
}

/// Rayon de la zone de rassemblement autour de la fontaine ou du puits, en blocs
pub(in crate::villagers) const GATHERING_RADIUS: i32 = 6;

/// Colonnes praticables autour de `landmark` (fontaine, puits) jusqu'à `GATHERING_RADIUS` blocs de
/// son bord, de la plus proche à la plus lointaine
pub(in crate::villagers) fn gathering_cells(nav: &NavGrid, landmark: Rect) -> Vec<Cell> {
    let ring = |(x, z): Cell| {
        let dx = (landmark.x0 - x).max(x - (landmark.x1 - 1)).max(0);
        let dz = (landmark.z0 - z).max(z - (landmark.z1 - 1)).max(0);
        dx.max(dz)
    };
    let around = landmark.expand(GATHERING_RADIUS);
    let mut cells: Vec<Cell> = (around.z0..around.z1)
        .flat_map(|z| (around.x0..around.x1).map(move |x| (x, z)))
        .filter(|&c| ring(c) >= 1 && nav.walkable(c))
        .collect();
    let (cx, cz) = landmark.center();
    cells.sort_by_key(|&(x, z)| (ring((x, z)), (x - cx).abs() + (z - cz).abs(), x, z));
    cells
}

/// Direction (depuis le centre de la planète) du milieu de la colonne (x, z) d'une face
pub(in crate::villagers) fn cell_dir(geometry: &BlockGeometry, face: PlanetFace, (x, z): Cell) -> Vec3 {
    geometry.corner(face, x as f64 + 0.5, 0.0, z as f64 + 0.5).normalize().as_vec3()
}

/// Pieds posés sur le sol de la colonne, au-dessus du plancher `floor` s'il est donné (un seuil),
/// sinon près du relief naturel (sous les avant-toits)
pub(in crate::villagers) fn feet_at(
    geometry: &BlockGeometry,
    query: &mut TerrainQuery,
    face: PlanetFace,
    (x, z): Cell,
    floor: Option<i32>,
) -> Option<Vec3> {
    let column = query.column_sample(face, x, z);
    let from = floor.map_or(column.elevation.floor() as i32 + 3, |f| f + 1).clamp(1, WORLD_HEIGHT - 2);
    let top = query.support_top(face, x, z, from);
    (top > 0).then(|| geometry.corner(face, x as f64 + 0.5, top as f64, z as f64 + 0.5).as_vec3())
}

/// Route d'un voyageur le long d'un chemin, partant de l'établissement `from` : des points tous
/// les `ROUTE_SPACING` blocs
pub(in crate::villagers) fn route_along(road: &Road, from: Cell) -> Vec<Cell> {
    let mut points = road.points.clone();
    if road.from != from {
        points.reverse();
    }
    let mut route: Vec<Cell> = Vec::new();
    let mut carry = 0.0;
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let length = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        let mut t = carry;
        while t < length {
            let p = (a.0 + (b.0 - a.0) * t / length, a.1 + (b.1 - a.1) * t / length);
            route.push((p.0.floor() as i32, p.1.floor() as i32));
            t += ROUTE_SPACING;
        }
        carry = t - length;
    }
    if let Some(last) = points.last() {
        route.push((last.0.floor() as i32, last.1.floor() as i32));
    }
    route.dedup();
    route
}

/// Les chemins qui partent de l'établissement `s`
pub(in crate::villagers) fn roads_from<'a>(generator: &'a PlanetWorldGenerator, s: &Settlement) -> Vec<&'a Road> {
    generator.roads.touching(generator, s.face, s.bounds.expand(8)).into_iter().filter(|r| r.from == s.center || r.to == s.center).collect()
}

pub(in crate::villagers) fn other_end(road: &Road, from: Cell) -> Cell {
    if road.from == from { road.to } else { road.from }
}
