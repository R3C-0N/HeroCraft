use super::*;

impl Villages {
    pub fn new(seed: u64, registry: &CreatureRegistry) -> Self {
        let mut species = SpeciesIds::default();
        for (index, s) in registry.iter().enumerate() {
            if s.humanoid {
                species.by_id.insert(s.id.clone(), index);
                for name in ["travaille", "discute", "sommeil"] {
                    if let Some(i) = s.pauses().position(|(n, _)| n == name) {
                        species.pauses.insert((index, name), i as u8);
                    }
                }
            }
        }
        let enabled = !professions().is_empty() && species.by_id.contains_key("villageois");
        Self { seed, enabled, species, rng: StdRng::seed_from_u64(seed ^ 0x7111_A6E5), ..Self::default() }
    }

    /// Fiche de la personne qu'incarne la créature `id`
    /// Nom de la ville où vit (ou séjourne) la personne qu'incarne la créature `id` ; `None` sur
    /// les routes
    pub(crate) fn town_of(&self, id: CreatureId) -> Option<&str> {
        let person = self.people.iter().find(|p| p.creature == Some(id))?;
        let key = match &person.role {
            Role::Resident { town, .. } => *town,
            Role::Traveller(trip) => trip.visiting?.0,
        };
        self.towns.get(&key).map(|t| t.name.as_str())
    }

    pub fn card(&self, id: CreatureId) -> Option<&Arc<VillagerCard>> {
        self.cards.get(&id)
    }

    /// Nombre d'habitants et de voyageurs connus (vivants)
    pub fn population(&self) -> (usize, usize) {
        let residents = self.people.iter().filter(|p| p.alive && matches!(p.role, Role::Resident { .. })).count();
        let travellers = self.people.iter().filter(|p| p.alive && matches!(p.role, Role::Traveller(_))).count();
        (residents, travellers)
    }

    pub(in crate::villagers) fn species_of(&self, profession: &Profession) -> usize {
        self.species.by_id.get(&profession.species).or_else(|| self.species.by_id.get("villageois")).copied().unwrap_or(0)
    }

    pub(crate) fn tick(
        &mut self,
        world: &mut CreatureWorld,
        query: &mut TerrainQuery,
        generator: &PlanetWorldGenerator,
        players: &[Vec3],
        dt: f32,
    ) {
        if !self.enabled {
            return;
        }
        // Les morts : une créature disparue ou tuée
        for person in &mut self.people {
            let Some(id) = person.creature else { continue };
            let alive = world.creatures().iter().find(|c| c.id == id).map(|c| c.is_alive());
            if alive != Some(true) {
                // Tuée (ou déjà disparue après sa chute) : seul ce module retire les créatures vivantes
                person.alive = false;
                person.creature = None;
                self.cards.remove(&id);
            }
        }
        self.scan_timer -= dt;
        if self.scan_timer <= 0.0 {
            self.scan_timer = SCAN_INTERVAL;
            self.scan(world, query, generator, players);
        }
        self.players.clear();
        self.players.extend_from_slice(players);
        self.outdoors.clear();
        for p in &self.people {
            if let (Role::Resident { town, .. }, Some(_), false, true) = (&p.role, p.creature, p.guard, p.alive) {
                *self.outdoors.entry(*town).or_insert(0) += 1;
            }
        }
        for i in 0..self.people.len() {
            if !self.people[i].alive {
                continue;
            }
            self.people[i].chat_cooldown = (self.people[i].chat_cooldown - dt).max(0.0);
            match self.people[i].role {
                Role::Resident { .. } => self.think_resident(i, world, query, dt),
                Role::Traveller(_) => self.think_traveller(i, world, query, generator, dt),
            }
        }
        // Les morts et les voyageurs oubliés s'en vont
        let mut index = 0;
        while index < self.people.len() {
            if self.people[index].alive {
                index += 1;
                continue;
            }
            if let Some(id) = self.people[index].creature {
                world.remove(id);
                self.cards.remove(&id);
            }
            self.people.swap_remove(index);
            // Les interlocuteurs pointaient par rang : on les oublie tous
            for p in &mut self.people {
                p.partner = None;
            }
        }
    }

    /// Distance (en blocs) d'un point de la planète au joueur le plus proche
    pub(in crate::villagers) fn nearest_player(geometry: &BlockGeometry, dir: Vec3, players: &[Vec3]) -> f32 {
        players.iter().map(|p| (dir * p.length()).distance(*p)).fold(f32::INFINITY, f32::min) / geometry.block_height as f32
    }

    /// Repère les établissements proches des joueurs, réveille ou endort leurs habitants, et fait
    /// prendre corps aux voyageurs proches
    pub(in crate::villagers) fn scan(
        &mut self,
        world: &mut CreatureWorld,
        query: &mut TerrainQuery,
        generator: &PlanetWorldGenerator,
        players: &[Vec3],
    ) {
        let geometry = *world.geometry();
        for p in players {
            let Some(block) = geometry.block_at_point(p.as_dvec3()) else { continue };
            let area = Rect::around(block.x, block.z, ACTIVE_RANGE_BLOCKS as i32 + 64);
            for s in generator.structures.touching(generator, block.face, area) {
                let key = (s.face, s.center.0, s.center.1);
                if s.kind != SettlementKind::Ruins && !self.towns.contains_key(&key) {
                    self.found_town(s, generator);
                }
            }
        }
        let keys: Vec<TownKey> = self.towns.keys().copied().collect();
        for key in keys {
            let town = &self.towns[&key];
            let distance = Self::nearest_player(&geometry, cell_dir(&geometry, key.0, (key.1, key.2)), players) - town.radius;
            if !town.active && distance < ACTIVE_RANGE_BLOCKS {
                self.activate(key, world, query);
            } else if town.active && distance > ACTIVE_RANGE_BLOCKS + INACTIVE_MARGIN_BLOCKS {
                self.deactivate(key, world);
            }
        }
        // Voyageurs : prendre corps près d'un joueur, s'effacer loin, être oublié très loin
        for i in 0..self.people.len() {
            let Role::Traveller(trip) = &self.people[i].role else { continue };
            let face = self.people[i].face;
            let position = match self.people[i].creature.and_then(|id| world.creatures().iter().find(|c| c.id == id)) {
                Some(c) => c.position.normalize_or_zero(),
                None => match trip.visiting {
                    Some((key, _)) => cell_dir(&geometry, face, self.towns.get(&key).map_or((key.1, key.2), |t| t.plaza)),
                    None => cell_dir(&geometry, face, trip.route[trip.k.min(trip.route.len() - 1)]),
                },
            };
            let distance = Self::nearest_player(&geometry, position, players);
            let visiting_inactive = trip.visiting.is_some_and(|(key, _)| self.towns.get(&key).is_none_or(|t| !t.active));
            let indoors = self.people[i].task == Task::Indoors;
            if distance > TRAVELLER_FORGET_BLOCKS {
                self.people[i].alive = false;
            } else if let Some(id) = self.people[i].creature {
                if distance > TRAVELLER_RELEASE_BLOCKS {
                    world.remove(id);
                    self.cards.remove(&id);
                    self.people[i].creature = None;
                    self.people[i].path.clear();
                }
            } else if distance < TRAVELLER_EMBODY_BLOCKS && !visiting_inactive && !indoors {
                let cell = match &self.people[i].role {
                    Role::Traveller(Trip { visiting: Some((key, _)), .. }) => {
                        self.towns.get(key).map_or((key.1, key.2), |t| t.random_street(&mut self.rng))
                    }
                    Role::Traveller(trip) => trip.route[trip.k.min(trip.route.len() - 1)],
                    _ => continue,
                };
                self.embody(i, cell, None, world, query);
            }
        }
    }

    /// Fonde la connaissance d'un établissement : son plan, ses habitants, et quelques voyageurs
    pub(in crate::villagers) fn found_town(&mut self, s: &Settlement, generator: &PlanetWorldGenerator) {
        let key = (s.face, s.center.0, s.center.1);
        let herd = VILLAGE_HERD_BASE | (self.towns.len() as u64);
        let town_seed = mix(self.seed ^ hash2(0x07A1_1A6E ^ ((face_index(s.face) as u64) << 48), s.center.0, s.center.1));
        let town = Town::new(s);
        let mut rng = StdRng::seed_from_u64(town_seed);
        let registry = professions();
        let origin = format!("Habitant {}", of_town(&town.name));
        // Les métiers dont le lieu est dans le plan, un poste après l'autre
        let mut jobs: Vec<(usize, Spot)> = Vec::new();
        for (index, profession) in registry.iter().enumerate() {
            if profession.traveller || profession.workplace == Workplace::Aucun {
                continue;
            }
            for spot in town.work.get(&profession.workplace).into_iter().flatten() {
                for _ in 0..profession.per_workplace {
                    jobs.push((index, *spot));
                }
            }
        }
        let idle: Vec<usize> =
            registry.iter().enumerate().filter(|(_, p)| !p.traveller && p.workplace == Workplace::Aucun).map(|(i, _)| i).collect();
        if town.homes.is_empty() || idle.is_empty() {
            self.towns.insert(key, town);
            return;
        }
        let capacity = town.homes.len() * 2 + 1;
        jobs.truncate(capacity);
        let extra: usize = (0..town.homes.len()).map(|_| rng.gen_range(0..=1)).sum();
        let count = (jobs.len() + extra).max(town.homes.len());
        let mut guards = 0;
        for n in 0..count {
            let (profession, work) = match jobs.get(n) {
                Some(&(p, spot)) => (p, Some(spot)),
                None => (idle[rng.gen_range(0..idle.len())], None),
            };
            let p = registry.get(profession).unwrap();
            let culture = s.resident_culture(n as u64);
            let card = card_for(culture, p, origin.clone(), &mut rng);
            let guard = p.workplace == Workplace::Rempart;
            if guard {
                guards += 1;
            }
            let species = self.species_of(p);
            self.people.push(Person {
                card,
                species,
                face: s.face,
                role: Role::Resident { town: key, home: n % town.homes.len(), work },
                guard,
                night_watch: guard && guards % 2 == 0,
                creature: None,
                alive: true,
                task: Task::Idle,
                timer: 0.0,
                path: VecDeque::new(),
                destination: None,
                partner: None,
                chat_cooldown: rng.gen_range(0.0..30.0),
                progress: (f32::INFINITY, 0.0),
                bias: rng.gen_range(-0.12..0.08),
                herd,
            });
        }
        self.towns.insert(key, town);

        // Des voyageurs : quelques-uns en visite, d'autres déjà en route sur les chemins qui partent d'ici
        let travellers = self.people.iter().filter(|p| matches!(p.role, Role::Traveller(_))).count();
        if travellers >= MAX_TRAVELLERS {
            return;
        }
        let roads = roads_from(generator, s);
        let visitors = rng.gen_range(0..=2);
        for _ in 0..visitors {
            if let Some(road) = roads.get(rng.gen_range(0..roads.len().max(1))) {
                // Arrivé par ce chemin : il en vient
                let from = other_end(road, s.center);
                let route = route_along(road, from);
                let k = route.len().saturating_sub(1);
                let visiting = Some((key, rng.gen_range(30.0..240.0)));
                self.add_traveller(s.face, from, s.center, route, k, visiting, &mut rng);
            }
        }
        for road in &roads {
            if rng.gen_bool(0.4) {
                let route = route_along(road, s.center);
                if route.len() > 4 {
                    let k = rng.gen_range(2..route.len() - 1);
                    self.add_traveller(s.face, s.center, other_end(road, s.center), route, k, None, &mut rng);
                }
            }
        }
    }

    pub(in crate::villagers) fn add_traveller(
        &mut self,
        face: PlanetFace,
        from: Cell,
        to: Cell,
        route: Vec<Cell>,
        k: usize,
        visiting: Option<(TownKey, f32)>,
        rng: &mut StdRng,
    ) {
        if route.is_empty() {
            return;
        }
        let registry = professions();
        let candidates: Vec<(usize, f32)> = registry.iter().enumerate().filter(|(_, p)| p.traveller).map(|(i, p)| (i, p.weight)).collect();
        let total: f32 = candidates.iter().map(|c| c.1).sum();
        if total <= 0.0 {
            return;
        }
        let mut roll = rng.gen_range(0.0..total);
        let index = candidates
            .iter()
            .find(|c| {
                roll -= c.1;
                roll < 0.0
            })
            .map_or(candidates[0].0, |c| c.0);
        let p = registry.get(index).unwrap();
        // Surtout des humains, qui voyagent le plus
        let culture = if rng.gen_bool(0.55) { Culture::Humains } else { Culture::ALL[rng.gen_range(1..Culture::ALL.len())] };
        let card = card_for(culture, p, "Voyageur".to_string(), rng);
        let species = self.species_of(p);
        let herd = TRAVELLER_HERD_BASE | self.rng.r#gen::<u32>() as u64;
        let walk_speed = 1.5;
        self.people.push(Person {
            card,
            species,
            face,
            role: Role::Traveller(Trip { from, to, route, k, frac: 0.0, visiting, walk_speed }),
            guard: false,
            night_watch: false,
            creature: None,
            alive: true,
            task: if visiting.is_some() { Task::Idle } else { Task::Travelling },
            timer: 0.0,
            path: VecDeque::new(),
            destination: None,
            partner: None,
            chat_cooldown: rng.gen_range(0.0..20.0),
            progress: (f32::INFINITY, 0.0),
            bias: rng.gen_range(-0.05..0.05),
            herd,
        });
    }

    /// Fait prendre corps à une personne sur la colonne `cell`
    pub(in crate::villagers) fn embody(
        &mut self,
        i: usize,
        cell: Cell,
        floor: Option<i32>,
        world: &mut CreatureWorld,
        query: &mut TerrainQuery,
    ) {
        let geometry = *world.geometry();
        let person = &mut self.people[i];
        let Some(feet) = feet_at(&geometry, query, person.face, cell, floor) else { return };
        let yaw = self.rng.gen_range(0.0..TAU);
        let id = world.spawn_managed(person.species, feet, yaw, person.herd);
        person.creature = Some(id);
        if let (Role::Resident { town, .. }, false) = (&person.role, person.guard) {
            *self.outdoors.entry(*town).or_insert(0) += 1;
        }
        person.path.clear();
        person.destination = None;
        person.partner = None;
        person.progress = (f32::INFINITY, 0.0);
        if person.task != Task::Travelling {
            person.task = Task::Idle;
        }
        person.timer = self.rng.gen_range(0.5..3.0);
        self.cards.insert(id, person.card.clone());
    }

    pub(in crate::villagers) fn release(&mut self, i: usize, world: &mut CreatureWorld) {
        if let Some(id) = self.people[i].creature.take() {
            world.remove(id);
            self.cards.remove(&id);
            if let (Role::Resident { town, .. }, false) = (&self.people[i].role, self.people[i].guard)
                && let Some(n) = self.outdoors.get_mut(town)
            {
                *n = n.saturating_sub(1);
            }
        }
        self.people[i].path.clear();
        self.people[i].partner = None;
    }

    pub(in crate::villagers) fn activate(&mut self, key: TownKey, world: &mut CreatureWorld, query: &mut TerrainQuery) {
        let Some(town) = self.towns.get_mut(&key) else { return };
        town.active = true;
        let sun = Self::sun_height(world, cell_dir(world.geometry(), key.0, (key.1, key.2)));
        for i in 0..self.people.len() {
            let Role::Resident { town: t, home, work } = self.people[i].role else { continue };
            if t != key || !self.people[i].alive {
                continue;
            }
            let person = &self.people[i];
            let out = (!self.is_night(person, sun) || person.night_watch) && self.room_outside(key, person.guard);
            if !out {
                // Chez lui : il sortira plus tard, quand une place se libère
                self.people[i].task = Task::Indoors;
                self.people[i].timer = self.rng.gen_range(0.0..INDOOR_TASK.end);
                continue;
            }
            let town = &self.towns[&key];
            let (cell, floor) = match work {
                Some(spot) if self.rng.gen_bool(0.7) => (spot.cell, spot.floor),
                _ if self.rng.gen_bool(0.3) => (town.homes[home].out, Some(town.homes[home].floor)),
                _ => (town.random_street(&mut self.rng), None),
            };
            self.people[i].task = Task::Idle;
            self.embody(i, cell, floor, world, query);
        }
    }

    pub(in crate::villagers) fn deactivate(&mut self, key: TownKey, world: &mut CreatureWorld) {
        if let Some(town) = self.towns.get_mut(&key) {
            town.active = false;
        }
        for i in 0..self.people.len() {
            if matches!(self.people[i].role, Role::Resident { town, .. } if town == key) {
                self.release(i, world);
                if self.people[i].task != Task::Indoors {
                    self.people[i].task = Task::Idle;
                }
            }
        }
    }

    /// La colonne `cell` d'une face est près d'un joueur
    pub(in crate::villagers) fn near_player(&self, geometry: &BlockGeometry, face: PlanetFace, cell: Cell) -> bool {
        Self::nearest_player(geometry, cell_dir(geometry, face, cell), &self.players) < NEAR_PLAYER_BLOCKS
    }

    /// Il reste de la place dehors pour un habitant de l'établissement `key` (un garde sort toujours)
    pub(in crate::villagers) fn room_outside(&self, key: TownKey, guard: bool) -> bool {
        guard || self.towns.get(&key).is_some_and(|t| self.outdoors.get(&key).copied().unwrap_or(0) < outdoor_cap(t.homes.len()))
    }

    pub(in crate::villagers) fn sun_height(world: &CreatureWorld, dir: Vec3) -> f32 {
        world.sun_dir().map_or(1.0, |sun| sun.dot(dir))
    }

    pub(in crate::villagers) fn is_night(&self, person: &Person, sun: f32) -> bool {
        sun < DUSK_HEIGHT + person.bias
    }

    /// Envoie la personne `i` vers la colonne `to` (par les rues), pour y faire `goal` ; `spot` :
    /// le poste où s'arrêter au bout. Renvoie faux s'il n'y a pas de chemin.
    pub(in crate::villagers) fn send(&mut self, i: usize, nav: &NavGrid, from: Cell, to: Cell, goal: Goal, spot: Option<Spot>) -> bool {
        let Some(path) = nav.path(from, to) else { return false };
        let person = &mut self.people[i];
        person.path = path.into();
        person.task = Task::Going(goal);
        person.destination = spot;
        person.progress = (f32::INFINITY, 0.0);
        true
    }

    /// Colonne où se tient une créature
    pub(in crate::villagers) fn cell_of(world: &CreatureWorld, position: Vec3) -> Option<(PlanetFace, Cell)> {
        world.geometry().block_at_point(position.as_dvec3()).map(|b| (b.face, (b.x, b.z)))
    }

    pub(in crate::villagers) fn set_pause(
        &self,
        world: &mut CreatureWorld,
        id: CreatureId,
        species: usize,
        name: Option<&'static str>,
        look: Option<Vec3>,
    ) {
        let pause = name.and_then(|n| self.species.pauses.get(&(species, n)).copied());
        if let Some(c) = world.creature_mut(id) {
            c.pause = pause;
            c.look = look;
            c.guide = None;
            c.walking = false;
        }
    }

    /// Fait avancer la personne `i` le long de son chemin. Renvoie vrai une fois au bout.
    pub(in crate::villagers) fn walk(&mut self, i: usize, world: &mut CreatureWorld, dt: f32) -> bool {
        let geometry = *world.geometry();
        let person = &mut self.people[i];
        let Some(id) = person.creature else { return false };
        let face = person.face;
        let Some(c) = world.creature_mut(id) else { return false };
        if c.guide.is_none() || c.arrived {
            c.arrived = false;
            match person.path.pop_front() {
                Some(next) => {
                    c.guide = Some(cell_dir(&geometry, face, next));
                    c.guide_pace = 1.0;
                    c.look = None;
                    person.progress = (f32::INFINITY, 0.0);
                }
                None => {
                    c.guide = None;
                    return true;
                }
            }
        }
        // Coincée : elle passe au point suivant, ou s'arrête là
        let distance = c.guide.map_or(0.0, |g| (g * c.position.length()).distance(c.position));
        let (best, since) = person.progress;
        if distance < best - 0.3 * geometry.block_height as f32 {
            person.progress = (distance, 0.0);
        } else {
            person.progress.1 = since + dt;
            if person.progress.1 > STUCK_TIME {
                c.guide = None;
                person.progress = (f32::INFINITY, 0.0);
                if person.path.is_empty() {
                    return true;
                }
            }
        }
        false
    }

    pub(in crate::villagers) fn think_resident(&mut self, i: usize, world: &mut CreatureWorld, query: &mut TerrainQuery, dt: f32) {
        let Role::Resident { town: key, home, work } = self.people[i].role else { return };
        let Some(town) = self.towns.get(&key) else { return };
        if !town.active {
            return;
        }
        let geometry = *world.geometry();
        let sun = Self::sun_height(world, cell_dir(&geometry, key.0, (key.1, key.2)));
        let night = self.is_night(&self.people[i], sun) && !self.people[i].night_watch;
        let home_spot = town.homes[home];
        let Some(id) = self.people[i].creature else {
            // La nuit chez lui, il sortira dès le matin
            if self.people[i].task == Task::Indoors && night {
                self.people[i].timer = self.people[i].timer.min(5.0);
            }
            // Chez lui : de jour, il sort sa tâche finie, s'il reste de la place dehors ; tout de
            // suite, quand un joueur passe près de chez lui
            if self.people[i].task == Task::Indoors && !night {
                let near = self.near_player(&geometry, key.0, home_spot.door);
                if near {
                    self.people[i].timer = self.people[i].timer.min(self.rng.gen_range(0.0..2.0));
                }
                self.people[i].timer -= dt;
                if self.people[i].timer > 0.0 {
                    return;
                }
                if !near && !self.room_outside(key, self.people[i].guard) {
                    self.people[i].timer = self.rng.gen_range(15.0..60.0);
                    return;
                }
                self.people[i].task = Task::Idle;
                self.embody(i, home_spot.out, Some(home_spot.floor), world, query);
            }
            return;
        };
        let Some(c) = world.creatures().iter().find(|c| c.id == id) else { return };
        let (position, busy) = (c.position, c.panic > 0.0 || c.is_hunting());
        let species = self.people[i].species;
        if busy {
            // Il fuit ou se bat : il reprendra ensuite ce qu'il faisait
            let person = &mut self.people[i];
            person.path.clear();
            person.task = Task::Idle;
            person.timer = 1.0;
            person.partner = None;
            return;
        }
        let Some((face, here)) = Self::cell_of(world, position) else { return };
        if face != key.0 {
            return;
        }
        let nav = self.towns[&key].nav.clone();
        if night && self.people[i].task != Task::Going(Goal::Home) {
            // Le soir : à la maison
            self.end_chat(i, world);
            let door = Spot { cell: home_spot.door, look: home_spot.door, floor: Some(home_spot.floor) };
            if self.send(i, &nav, here, home_spot.out, Goal::Home, Some(door)) {
                self.people[i].path.push_back(home_spot.door);
            } else {
                self.release(i, world);
                self.people[i].task = Task::Indoors;
            }
            return;
        }
        match self.people[i].task {
            Task::Going(goal) => {
                if self.walk(i, world, dt) {
                    self.arrive(i, goal, world);
                }
            }
            Task::Working | Task::Chatting | Task::Idle => {
                self.people[i].timer -= dt;
                if self.people[i].timer > 0.0 {
                    return;
                }
                self.end_chat(i, world);
                self.choose(i, key, here, work, world);
            }
            Task::Indoors => {
                self.release(i, world);
            }
            Task::Camping | Task::Travelling => self.people[i].task = Task::Idle,
        }
        let _ = species;
    }

    /// Au bout du chemin : il fait ce pour quoi il est venu
    pub(in crate::villagers) fn arrive(&mut self, i: usize, goal: Goal, world: &mut CreatureWorld) {
        let geometry = *world.geometry();
        let person = &self.people[i];
        let (Some(id), face, species) = (person.creature, person.face, person.species) else { return };
        let look = person.destination.map(|s| cell_dir(&geometry, face, s.look));
        match goal {
            Goal::Home => {
                self.release(i, world);
                self.people[i].task = Task::Indoors;
                self.people[i].timer = self.rng.gen_range(INDOOR_TASK);
            }
            Goal::Work => {
                let pause = if self.people[i].guard { None } else { Some("travaille") };
                self.set_pause(world, id, species, pause, look);
                let person = &mut self.people[i];
                person.task = Task::Working;
                person.timer = if person.guard { self.rng.gen_range(20.0..60.0) } else { self.rng.gen_range(30.0..90.0) };
            }
            Goal::Chat | Goal::Shop => {
                // Face à face : lui et son interlocuteur bavardent
                let partner = self.people[i].partner.filter(|&p| p < self.people.len());
                let partner_creature = partner.and_then(|p| self.people[p].creature);
                let partner_pos = partner_creature.and_then(|pid| world.creatures().iter().find(|c| c.id == pid)).map(|c| c.position);
                let duration = self.rng.gen_range(5.0..14.0);
                self.set_pause(world, id, species, Some("discute"), partner_pos.or(look));
                let me = world.creatures().iter().find(|c| c.id == id).map(|c| c.position);
                if let (Some(p), Some(pid)) = (partner, partner_creature) {
                    let pspecies = self.people[p].species;
                    self.set_pause(world, pid, pspecies, Some("discute"), me);
                    let other = &mut self.people[p];
                    if other.task != Task::Working {
                        other.task = Task::Chatting;
                    }
                    other.timer = other.timer.max(duration);
                    other.partner = Some(i);
                    other.chat_cooldown = 60.0;
                }
                let person = &mut self.people[i];
                person.task = Task::Chatting;
                person.timer = duration;
                person.chat_cooldown = self.rng.gen_range(40.0..90.0);
            }
            Goal::Camp => {
                if let Some(c) = world.creature_mut(id) {
                    c.sleeping = true;
                    c.walking = false;
                    c.guide = None;
                }
                self.set_pause(world, id, species, Some("sommeil"), None);
                if let Some(c) = world.creature_mut(id) {
                    c.sleeping = true;
                }
                self.people[i].task = Task::Camping;
            }
            Goal::Wander => {
                self.set_pause(world, id, species, None, look);
                let person = &mut self.people[i];
                person.task = Task::Idle;
                person.timer = self.rng.gen_range(2.0..8.0);
            }
        }
    }

    /// Fin d'une discussion : l'interlocuteur reprend ce qu'il faisait
    pub(in crate::villagers) fn end_chat(&mut self, i: usize, world: &mut CreatureWorld) {
        let Some(p) = self.people[i].partner.take() else { return };
        if p >= self.people.len() || self.people[p].partner != Some(i) {
            return;
        }
        self.people[p].partner = None;
        let Some(pid) = self.people[p].creature else { return };
        let geometry = *world.geometry();
        let other = &self.people[p];
        let (species, face) = (other.species, other.face);
        match other.task {
            Task::Working => {
                let look = other.destination.map(|s| cell_dir(&geometry, face, s.look));
                let pause = if other.guard { None } else { Some("travaille") };
                self.set_pause(world, pid, species, pause, look);
            }
            Task::Chatting => {
                self.set_pause(world, pid, species, None, None);
                self.people[p].task = Task::Idle;
                self.people[p].timer = self.rng.gen_range(1.0..4.0);
            }
            _ => {}
        }
    }

    /// Désœuvré : il choisit sa prochaine occupation
    pub(in crate::villagers) fn choose(&mut self, i: usize, key: TownKey, here: Cell, work: Option<Spot>, world: &mut CreatureWorld) {
        let nav = self.towns[&key].nav.clone();
        let roll: f64 = self.rng.r#gen();
        let person = &self.people[i];
        let guard = person.guard;
        // Un garde ne quitte pas l'entrée qu'il garde : il y revient (après une poursuite) et y reste
        if guard
            && let Some(spot) = work
            && self.send(i, &nav, here, spot.cell, Goal::Work, Some(spot))
        {
            return;
        }
        // Une tâche à l'intérieur : de temps en temps, et toujours quand la rue est trop peuplée
        let Role::Resident { home, .. } = self.people[i].role else { return };
        let crowded =
            !self.room_outside(key, false) && self.outdoors.get(&key).copied().unwrap_or(0) > outdoor_cap(self.towns[&key].homes.len());
        let near = self.near_player(world.geometry(), key.0, here);
        if !guard && !near && (crowded || self.rng.gen_bool(0.12)) {
            let home_spot = self.towns[&key].homes[home];
            let door = Spot { cell: home_spot.door, look: home_spot.door, floor: Some(home_spot.floor) };
            if self.send(i, &nav, here, home_spot.out, Goal::Home, Some(door)) {
                self.people[i].path.push_back(home_spot.door);
                return;
            }
        }
        if let Some(spot) = work.filter(|_| roll < 0.55)
            && self.send(i, &nav, here, spot.cell, Goal::Work, Some(spot))
        {
            return;
        }
        if roll < 0.8 && self.people[i].chat_cooldown <= 0.0 && self.find_chat(i, key, here, world) {
            return;
        }
        let town = &self.towns[&key];
        if roll < 0.88 && !town.customers.is_empty() {
            let spot = town.customers[self.rng.gen_range(0..town.customers.len())];
            // Le marchand de cet étal, s'il est là, le servira
            let merchant = self.people.iter().position(|p| {
                matches!(p.role, Role::Resident { work: Some(w), .. } if w.cell == spot.look)
                    && p.task == Task::Working
                    && p.creature.is_some()
            });
            if self.send(i, &nav, here, spot.cell, Goal::Shop, Some(spot)) {
                self.people[i].partner = merchant;
                return;
            }
        }
        if roll < 0.93
            && let Some(spot) = self.gathering_spot(i, key, world)
            && self.send(i, &nav, here, spot.cell, Goal::Wander, Some(spot))
        {
            return;
        }
        let target = self.towns[&key].random_street(&mut self.rng);
        if !self.send(i, &nav, here, target, Goal::Wander, None) {
            self.people[i].task = Task::Idle;
            self.people[i].timer = self.rng.gen_range(2.0..6.0);
        }
    }

    /// Une colonne libre de la zone de rassemblement de l'établissement `key` pour la personne `i` :
    /// ni occupée par quelqu'un, ni promise à quelqu'un qui s'y rend. Tirée parmi les plus proches de
    /// la fontaine encore libres, pour que la foule se forme autour d'elle, chacun sur son bloc.
    pub(in crate::villagers) fn gathering_spot(&mut self, i: usize, key: TownKey, world: &CreatureWorld) -> Option<Spot> {
        let town = self.towns.get(&key)?;
        let in_town = |p: &Person| match &p.role {
            Role::Resident { town, .. } => *town == key,
            Role::Traveller(t) => t.visiting.is_some_and(|(k, _)| k == key),
        };
        let mut taken: Vec<Cell> = Vec::new();
        for (j, p) in self.people.iter().enumerate() {
            if j == i || !p.alive || !in_town(p) {
                continue;
            }
            let Some(c) = p.creature.and_then(|id| world.creatures().iter().find(|c| c.id == id)) else { continue };
            if let Some((_, cell)) = Self::cell_of(world, c.position) {
                taken.push(cell);
            }
            // Le poste où il va, ou celui où il se tient
            if let Some(spot) = p.destination {
                taken.push(spot.cell);
            }
        }
        let free: Vec<Cell> = town.gathering.iter().copied().filter(|c| !taken.contains(c)).take(12).collect();
        let cell = *free.get(self.rng.gen_range(0..free.len().max(1)))?;
        Some(Spot { cell, look: town.gathering_center, floor: None })
    }

    /// Cherche un voisin désœuvré à qui parler ; s'il en trouve un, le rejoint
    pub(in crate::villagers) fn find_chat(&mut self, i: usize, key: TownKey, here: Cell, world: &mut CreatureWorld) -> bool {
        let block = world.geometry().block_height as f32;
        let Some(me) = self.people[i].creature.and_then(|id| world.creatures().iter().find(|c| c.id == id)).map(|c| c.position) else {
            return false;
        };
        let in_town = |p: &Person| match &p.role {
            Role::Resident { town, .. } => *town == key,
            Role::Traveller(t) => t.visiting.is_some_and(|(k, _)| k == key),
        };
        let partner = self
            .people
            .iter()
            .enumerate()
            .filter(|(j, p)| *j != i && p.alive && in_town(p) && p.task == Task::Idle && p.partner.is_none() && p.chat_cooldown <= 0.0)
            .filter_map(|(j, p)| {
                let pos = world.creatures().iter().find(|c| Some(c.id) == p.creature)?.position;
                let d = pos.distance(me) / block;
                (d < CHAT_RADIUS_BLOCKS).then_some((j, pos, d))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2));
        let Some((j, pos, _)) = partner else { return false };
        // Le voisin retenu a forcément une créature : sa position vient d'elle
        let Some(pid) = self.people[j].creature else { return false };
        let Some((_, there)) = Self::cell_of(world, pos) else { return false };
        // Il s'arrête à côté de lui, du côté d'où il vient
        let (dx, dz) = ((here.0 - there.0).signum(), (here.1 - there.1).signum());
        let stand = (there.0 + if dx == 0 && dz == 0 { 1 } else { dx }, there.1 + dz);
        let nav = self.towns[&key].nav.clone();
        if !self.send(i, &nav, here, stand, Goal::Chat, Some(Spot { cell: stand, look: there, floor: None })) {
            return false;
        }
        self.people[i].partner = Some(j);
        // Il l'attend en le regardant venir
        let species = self.people[j].species;
        self.set_pause(world, pid, species, None, Some(me));
        let other = &mut self.people[j];
        other.task = Task::Chatting;
        other.partner = Some(i);
        other.timer = 25.0;
        other.chat_cooldown = 60.0;
        true
    }

    pub(in crate::villagers) fn think_traveller(
        &mut self,
        i: usize,
        world: &mut CreatureWorld,
        query: &mut TerrainQuery,
        generator: &PlanetWorldGenerator,
        dt: f32,
    ) {
        let geometry = *world.geometry();
        let Role::Traveller(trip) = &self.people[i].role else { return };
        let trip = trip.clone();
        let face = self.people[i].face;
        let creature = self.people[i]
            .creature
            .and_then(|id| world.creatures().iter().find(|c| c.id == id))
            .map(|c| (c.position, c.panic > 0.0 || c.is_hunting()));
        // En visite
        if let Some((key, left)) = trip.visiting {
            let left = left - dt;
            if let Role::Traveller(t) = &mut self.people[i].role {
                t.visiting = Some((key, left));
            }
            let town_active = self.towns.get(&key).is_some_and(|t| t.active);
            let sun = Self::sun_height(world, cell_dir(&geometry, face, (key.1, key.2)));
            let night = sun < DUSK_HEIGHT + self.people[i].bias;
            if left <= 0.0 && !night {
                self.depart(i, key, world, generator);
                return;
            }
            let Some((position, busy)) = creature else {
                // Loin des joueurs ou à l'auberge : il sort le matin si la ville est animée
                if self.people[i].task == Task::Indoors && !night && town_active {
                    let inn = self.towns[&key].inn;
                    self.people[i].task = Task::Idle;
                    if let Some(inn) = inn {
                        self.embody(i, inn.out, Some(inn.floor), world, query);
                    }
                }
                return;
            };
            if busy {
                self.people[i].path.clear();
                self.people[i].task = Task::Idle;
                self.people[i].timer = 1.0;
                return;
            }
            let Some((_, here)) = Self::cell_of(world, position) else { return };
            let Some(town) = self.towns.get(&key) else { return };
            let nav = town.nav.clone();
            let inn = town.inn;
            if night && !matches!(self.people[i].task, Task::Going(Goal::Home) | Task::Going(Goal::Camp) | Task::Camping) {
                self.end_chat(i, world);
                match inn {
                    // Il dort à l'auberge
                    Some(inn) => {
                        let door = Spot { cell: inn.door, look: inn.door, floor: Some(inn.floor) };
                        if self.send(i, &nav, here, inn.out, Goal::Home, Some(door)) {
                            self.people[i].path.push_back(inn.door);
                        }
                    }
                    // Ou près de la place, à la belle étoile
                    None => {
                        let spot = self.towns[&key].random_street(&mut self.rng);
                        self.send(i, &nav, here, spot, Goal::Camp, None);
                    }
                }
                return;
            }
            if !night && self.people[i].task == Task::Camping {
                self.wake(i, world);
            }
            match self.people[i].task {
                Task::Going(goal) => {
                    if self.walk(i, world, dt) {
                        self.arrive(i, goal, world);
                    }
                }
                Task::Idle | Task::Chatting | Task::Working | Task::Travelling => {
                    self.people[i].timer -= dt;
                    if self.people[i].timer > 0.0 {
                        return;
                    }
                    self.end_chat(i, world);
                    let roll: f64 = self.rng.r#gen();
                    if roll < 0.5 && self.people[i].chat_cooldown <= 0.0 && self.find_chat(i, key, here, world) {
                        return;
                    }
                    let spot = if roll < 0.75 { self.gathering_spot(i, key, world) } else { None };
                    let (target, spot) = match spot {
                        Some(spot) => (spot.cell, Some(spot)),
                        None => (self.towns[&key].random_street(&mut self.rng), None),
                    };
                    if !self.send(i, &nav, here, target, Goal::Wander, spot) {
                        self.people[i].task = Task::Idle;
                        self.people[i].timer = 3.0;
                    }
                }
                Task::Indoors => self.release(i, world),
                Task::Camping => {}
            }
            return;
        }

        // Sur la route
        let here_dir = match creature {
            Some((p, _)) => p.normalize_or_zero(),
            None => cell_dir(&geometry, face, trip.route[trip.k.min(trip.route.len() - 1)]),
        };
        let night = Self::sun_height(world, here_dir) < CAMP_HEIGHT + self.people[i].bias;
        let Some((position, busy)) = creature else {
            // Loin des joueurs : il avance le long du chemin, sauf la nuit
            if !night {
                let person = &mut self.people[i];
                if let Role::Traveller(t) = &mut person.role {
                    t.frac += t.walk_speed * dt / ROUTE_SPACING as f32;
                    while t.frac >= 1.0 && t.k < t.route.len() {
                        t.frac -= 1.0;
                        t.k += 1;
                    }
                    if t.k >= t.route.len() {
                        self.arrive_at(i, generator);
                    }
                }
            }
            return;
        };
        if busy {
            self.people[i].task = Task::Travelling;
            if let Some(c) = self.people[i].creature.and_then(|id| world.creature_mut(id)) {
                c.guide = None;
            }
            return;
        }
        match self.people[i].task {
            Task::Camping => {
                if !night {
                    self.wake(i, world);
                    self.people[i].task = Task::Travelling;
                }
            }
            Task::Going(Goal::Camp) => {
                if self.walk(i, world, dt) {
                    self.arrive(i, Goal::Camp, world);
                }
            }
            _ if night => {
                // La nuit tombe : il s'écarte du chemin pour camper
                let k = trip.k.min(trip.route.len() - 1);
                let (a, b) = (trip.route[k.saturating_sub(1)], trip.route[(k + 1).min(trip.route.len() - 1)]);
                let (dx, dz) = ((b.0 - a.0) as f32, (b.1 - a.1) as f32);
                let length = (dx * dx + dz * dz).sqrt().max(1e-3);
                let side = if self.rng.gen_bool(0.5) { 1.0 } else { -1.0 };
                let camp = (
                    trip.route[k].0 + (-dz / length * CAMP_OFFSET_BLOCKS * side).round() as i32,
                    trip.route[k].1 + (dx / length * CAMP_OFFSET_BLOCKS * side).round() as i32,
                );
                let person = &mut self.people[i];
                person.path = VecDeque::from([camp]);
                person.task = Task::Going(Goal::Camp);
                person.destination = None;
                if let Some(c) = person.creature.and_then(|id| world.creature_mut(id)) {
                    c.guide = None;
                }
            }
            _ => {
                // En marche : d'un point du chemin au suivant
                self.people[i].task = Task::Travelling;
                let Some(id) = self.people[i].creature else { return };
                let Some(c) = world.creature_mut(id) else { return };
                let person = &mut self.people[i];
                let Role::Traveller(t) = &mut person.role else { return };
                if c.guide.is_none() || c.arrived {
                    if c.arrived {
                        t.k += 1;
                        person.progress = (f32::INFINITY, 0.0);
                    } else {
                        // Reprise après une fuite ou une halte : le point du chemin le plus proche devant lui
                        let near = (t.k.saturating_sub(12)..(t.k + 12).min(t.route.len())).min_by(|&a, &b| {
                            let da = cell_dir(&geometry, face, t.route[a]).distance(position.normalize_or_zero());
                            let db = cell_dir(&geometry, face, t.route[b]).distance(position.normalize_or_zero());
                            da.total_cmp(&db)
                        });
                        t.k = near.map_or(t.k, |n| n + 1).min(t.route.len());
                    }
                    c.arrived = false;
                    if t.k >= t.route.len() {
                        c.guide = None;
                        self.arrive_at(i, generator);
                        return;
                    }
                    c.guide = Some(cell_dir(&geometry, face, t.route[t.k]));
                    c.guide_pace = 1.0;
                    c.look = None;
                    c.pause = None;
                }
                // Coincé (un arbre, une maison posée sur le chemin) : il saute ce point
                let distance = c.guide.map_or(0.0, |g| (g * c.position.length()).distance(c.position));
                let (best, since) = person.progress;
                if distance < best - 0.3 * geometry.block_height as f32 {
                    person.progress = (distance, 0.0);
                } else {
                    person.progress.1 = since + dt;
                    if person.progress.1 > STUCK_TIME {
                        person.progress = (f32::INFINITY, 0.0);
                        c.arrived = true;
                    }
                }
            }
        }
    }

    pub(in crate::villagers) fn wake(&mut self, i: usize, world: &mut CreatureWorld) {
        if let Some(c) = self.people[i].creature.and_then(|id| world.creature_mut(id)) {
            c.sleeping = false;
            c.pause = None;
        }
        self.people[i].task = Task::Idle;
        self.people[i].timer = self.rng.gen_range(1.0..4.0);
    }

    /// Arrivé au bout du chemin : il visite l'établissement un moment
    pub(in crate::villagers) fn arrive_at(&mut self, i: usize, generator: &PlanetWorldGenerator) {
        let face = self.people[i].face;
        let Role::Traveller(t) = &mut self.people[i].role else { return };
        let key = (face, t.to.0, t.to.1);
        t.visiting = Some((key, self.rng.gen_range(90.0..300.0)));
        if !self.towns.contains_key(&key)
            && let Some(s) = generator.structures.at(generator, face, t.to.0, t.to.1)
            && s.kind != SettlementKind::Ruins
        {
            self.found_town(s, generator);
        }
        let person = &mut self.people[i];
        person.task = Task::Idle;
        person.timer = 0.5;
        person.path.clear();
    }

    /// Fin de la visite : il repart par un autre chemin que celui d'où il vient
    pub(in crate::villagers) fn depart(&mut self, i: usize, key: TownKey, world: &mut CreatureWorld, generator: &PlanetWorldGenerator) {
        let face = key.0;
        let Some(s) = generator.structures.at(generator, face, key.1, key.2) else {
            self.people[i].alive = false;
            return;
        };
        let roads = roads_from(generator, s);
        let Role::Traveller(t) = &self.people[i].role else { return };
        let came_from = t.from;
        let roads: Vec<&Road> = roads;
        let choices: Vec<&&Road> = roads.iter().filter(|r| other_end(r, s.center) != came_from).collect();
        let road = if choices.is_empty() { roads.first().copied() } else { Some(choices[self.rng.gen_range(0..choices.len())]).copied() };
        let Some(road) = road else {
            // Cul-de-sac : il reste encore
            if let Role::Traveller(t) = &mut self.people[i].role {
                t.visiting = Some((key, 120.0));
            }
            return;
        };
        let mut route = route_along(road, s.center);
        let to = other_end(road, s.center);
        self.end_chat(i, world);
        // Il quitte la ville par les rues jusqu'au départ du chemin, puis suit la route
        let here = self.people[i]
            .creature
            .and_then(|id| world.creatures().iter().find(|c| c.id == id))
            .and_then(|c| Self::cell_of(world, c.position))
            .map(|(_, cell)| cell);
        if let (Some(here), Some(town), Some(&start)) = (here, self.towns.get(&key), route.first())
            && let Some(mut streets) = town.nav.path(here, start)
        {
            streets.extend(route);
            route = streets;
        }
        let person = &mut self.people[i];
        if let Role::Traveller(t) = &mut person.role {
            *t = Trip { from: s.center, to, route, k: 0, frac: 0.0, visiting: None, walk_speed: t.walk_speed };
        }
        person.task = Task::Travelling;
        person.path.clear();
        if let Some(c) = person.creature.and_then(|id| world.creature_mut(id)) {
            c.guide = None;
            c.arrived = false;
            c.pause = None;
            c.look = None;
        }
    }
}
