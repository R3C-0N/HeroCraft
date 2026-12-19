use super::*;

impl CreatureWorld {
    /// Monde sans sauvegarde : chaque zone est peuplée d'après `seed`, la graine de la planète
    pub fn new(base_radius: f64, seed: u64, registry: Arc<CreatureRegistry>) -> Self {
        let mut spawn_table: HashMap<BiomeType, Vec<SpawnCandidate>> = HashMap::new();
        for (index, species) in registry.iter().enumerate() {
            for rule in &species.spawn {
                match BiomeType::from_name(&rule.biome) {
                    Some(biome) if rule.weight > 0.0 => spawn_table.entry(biome).or_default().push((index, rule.weight, rule.chance)),
                    Some(_) => {}
                    None => log::warn!("Créature {} : biome « {} » inconnu.", species.id, rule.biome),
                }
            }
        }
        let resolve = |species: &CreatureSpecies, ids: &[String], what: &str| -> Vec<usize> {
            ids.iter()
                .filter_map(|id| {
                    let found = registry.find(id);
                    if found.is_none() {
                        log::warn!("Créature {} : {what} « {id} » inconnue.", species.id);
                    }
                    found
                })
                .collect()
        };
        let prey_table =
            registry.iter().map(|species| resolve(species, species.attack.as_ref().map_or(&[][..], |a| &a.prey[..]), "proie")).collect();
        let fear_table = registry.iter().map(|species| resolve(species, &species.afraid_of, "bête crainte")).collect();
        let villages = crate::villagers::Villages::new(seed, &registry);
        let food_table = registry
            .iter()
            .map(|species| {
                let food = species.breeding.as_ref().map_or(&[][..], |b| &b.food[..]);
                food.iter()
                    .filter_map(|id| {
                        let found = items().find(id).or_else(|| blocks().find(id).map(ItemId::from));
                        if found.is_none() {
                            log::warn!("Créature {} : nourriture « {id} » inconnue.", species.id);
                        }
                        found
                    })
                    .collect()
            })
            .collect();
        let lay_table = registry
            .iter()
            .map(|species| {
                let lays = species.breeding.as_ref()?.lays.as_ref()?;
                let item = items().find(&lays.item).or_else(|| blocks().find(&lays.item).map(ItemId::from));
                if item.is_none() {
                    log::warn!("Créature {} : ponte « {} » inconnue.", species.id, lays.item);
                }
                Some((item?, lays.minutes))
            })
            .collect();
        let geometry = BlockGeometry::new(base_radius);
        let half = ZONE_BLOCKS as f64 / 2.0;
        let mut groups: HashMap<(PlanetFace, i32, i32), Vec<(ZoneKey, Vec3)>> = HashMap::new();
        for zone in ZoneKey::all() {
            let (x, z) = ((zone.x * ZONE_BLOCKS) as f64 + half, (zone.z * ZONE_BLOCKS) as f64 + half);
            let center = geometry.corner(zone.face, x, 0.0, z).normalize().as_vec3();
            groups.entry((zone.face, zone.x / ZONE_GROUP, zone.z / ZONE_GROUP)).or_default().push((zone, center));
        }
        let group_half = (ZONE_GROUP * ZONE_BLOCKS) as f64 / 2.0;
        let mut zone_groups: Vec<(Vec3, Vec<(ZoneKey, Vec3)>)> = groups
            .into_iter()
            .map(|((face, gx, gz), zones)| {
                let (x, z) = ((gx * ZONE_GROUP * ZONE_BLOCKS) as f64 + group_half, (gz * ZONE_GROUP * ZONE_BLOCKS) as f64 + group_half);
                (geometry.corner(face, x, 0.0, z).normalize().as_vec3(), zones)
            })
            .collect();
        // Ordre fixe (celui de `ZoneKey::all`) : les zones s'éveillent toujours dans le même ordre
        zone_groups.sort_by_key(|(_, zones)| zones[0].0.index());
        Self {
            registry,
            spawn_table,
            prey_table,
            fear_table,
            villages,
            next_managed_id: MANAGED_ID_BASE,
            food_table,
            lay_table,
            laid: Vec::new(),
            shots: Vec::new(),
            projectiles: Vec::new(),
            projectile_events: Vec::new(),
            contacts: Vec::new(),
            guards: Vec::new(),
            next_projectile: 0,
            spawned: Vec::new(),
            wanted: Vec::new(),
            murders: Vec::new(),
            assaults: Vec::new(),
            geometry,
            seed,
            creatures: Vec::new(),
            id_index: FxHashMap::default(),
            spatial: FxHashMap::default(),
            spatial_cell: 32.0 * geometry.block_height as f32,
            awake: HashSet::new(),
            sleeping: HashMap::new(),
            zone_groups,
            next_id: MANUAL_ID_BASE,
            rng: StdRng::seed_from_u64(seed),
            sun_dir: None,
            climate: None,
            populate: true,
            save_path: None,
            columns: Default::default(),
        }
    }

    /// Monde enregistré dans le dossier de sauvegarde `dir` : reprend les zones déjà peuplées (bêtes
    /// tuées comprises, qui ne reviennent pas) et y enregistrera la population avec `save`
    pub fn with_save_dir(base_radius: f64, seed: u64, registry: Arc<CreatureRegistry>, dir: impl AsRef<std::path::Path>) -> Self {
        let mut world = Self::new(base_radius, seed, registry);
        let path = dir.as_ref().join(POPULATION_FILE);
        match PopulationSave::load(&path) {
            Ok(Some(save)) => {
                world.next_id = save.next_id.max(MANUAL_ID_BASE);
                world.sleeping = save.into_map();
                world.save_path = Some(path);
            }
            Ok(None) => world.save_path = Some(path),
            // Fichier illisible : on ne l'écrase pas, la population sera retirée sans être gardée
            Err(e) => log::warn!("Population de {} illisible ({e}) : elle ne sera pas enregistrée.", path.display()),
        }
        world
    }

    pub fn registry(&self) -> &Arc<CreatureRegistry> {
        &self.registry
    }

    /// Les bêtes éveillées (celles des zones proches d'un joueur)
    /// Taille d'un bloc, en unités du monde
    pub fn block_size(&self) -> f32 {
        self.geometry.block_height as f32
    }

    pub fn creatures(&self) -> &[Creature] {
        &self.creatures
    }

    /// Créature `id` dans les zones éveillées, en O(1)
    pub fn get(&self, id: CreatureId) -> Option<&Creature> {
        self.id_index.get(&id).and_then(|&i| self.creatures.get(i))
    }

    /// Créature `id` mutable dans les zones éveillées, en O(1)
    pub fn get_mut(&mut self, id: CreatureId) -> Option<&mut Creature> {
        let &i = self.id_index.get(&id)?;
        self.creatures.get_mut(i)
    }

    /// Vrai si la créature `id` est présente dans les zones éveillées, en O(1)
    pub fn contains(&self, id: CreatureId) -> bool {
        self.id_index.contains_key(&id)
    }

    /// Créatures des zones éveillées à au plus `radius` unités de `center`, via la grille spatiale 3D
    pub fn iter_near(&self, center: Vec3, radius: f32) -> impl Iterator<Item = &Creature> {
        let valid = center.is_finite() && radius.is_finite() && radius >= 0.0 && self.spatial_cell > 0.0;
        let (min_c, max_c, r2) = if valid {
            let pad = radius + 1e-3 * self.spatial_cell;
            (self.spatial_key(center - Vec3::splat(pad)), self.spatial_key(center + Vec3::splat(pad)), radius * radius)
        } else {
            (IVec3::ONE, IVec3::ZERO, 0.0)
        };
        (min_c.z..=max_c.z)
            .flat_map(move |z| (min_c.y..=max_c.y).flat_map(move |y| (min_c.x..=max_c.x).map(move |x| IVec3::new(x, y, z))))
            .filter_map(|cell| self.spatial.get(&cell))
            .flatten()
            .filter_map(|&id| self.get(id))
            .filter(move |c| c.position.distance_squared(center) <= r2)
    }

    #[inline]
    pub(in crate::creatures) fn spatial_key(&self, pos: Vec3) -> IVec3 {
        (pos / self.spatial_cell).floor().as_ivec3()
    }

    pub(in crate::creatures) fn push_creature(&mut self, creature: Creature) {
        let idx = self.creatures.len();
        let id = creature.id;
        let key = self.spatial_key(creature.position);
        self.creatures.push(creature);
        self.id_index.insert(id, idx);
        self.spatial.entry(key).or_default().push(id);
    }

    pub(in crate::creatures) fn swap_remove_creature(&mut self, index: usize) -> Creature {
        let removed = self.creatures.swap_remove(index);
        self.id_index.remove(&removed.id);
        if let Some(moved) = self.creatures.get(index) {
            self.id_index.insert(moved.id, index);
        }
        removed
    }

    pub(in crate::creatures) fn rebuild_index(&mut self) {
        self.id_index.clear();
        self.id_index.reserve(self.creatures.len());
        for (i, c) in self.creatures.iter().enumerate() {
            self.id_index.insert(c.id, i);
        }
    }

    pub(in crate::creatures) fn rebuild_spatial(&mut self) {
        for bucket in self.spatial.values_mut() {
            bucket.clear();
        }
        for c in &self.creatures {
            let key = self.spatial_key(c.position);
            self.spatial.entry(key).or_default().push(c.id);
        }
        self.spatial.retain(|_, v| !v.is_empty());
    }

    /// Règle l'heure : la direction du soleil, vue du centre de la planète
    pub fn set_sun_dir(&mut self, sun_dir: Vec3) {
        self.sun_dir = Some(sun_dir.normalize_or_zero());
    }

    /// Règle la météo et le temps du ciel (saisons) : à appeler à chaque image avec `set_sun_dir`
    pub fn set_climate(&mut self, model: &crate::weather::WeatherModel, time: f64) {
        match &mut self.climate {
            Some((m, t)) => {
                m.forced = model.forced;
                *t = time;
            }
            None => self.climate = Some((model.clone(), time)),
        }
    }

    /// Enregistre la population : zones déjà peuplées, bêtes endormies et éveillées. Sans effet pour
    /// un monde sans sauvegarde.
    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = &self.save_path else { return Ok(()) };
        let mut zones = self.sleeping.clone();
        for zone in &self.awake {
            zones.entry(*zone).or_default();
        }
        for c in self.creatures.iter().filter(|c| c.is_alive() && !c.managed) {
            if let (Some(zone), Some(sleeping)) = (self.zone_of(c.position), self.sleeping_creature(c)) {
                zones.entry(zone).or_default().push(sleeping);
            }
        }
        PopulationSave { next_id: self.next_id, zones: zones.into_iter().collect() }.save(path)
    }

    /// Fait apparaître une créature de l'espèce de rang `species` aux pieds `feet`, et renvoie son
    /// identifiant. Elle s'endort avec sa zone si aucun joueur n'est près.
    pub fn spawn(&mut self, species: usize, feet: Vec3) -> CreatureId {
        self.spawn_in_herd(species, feet, None)
    }

    /// Comme `spawn`, mais dans le troupeau `herd` (`None` : elle en commence un nouveau)
    pub(crate) fn spawn_in_herd(&mut self, species: usize, feet: Vec3, herd: Option<u64>) -> CreatureId {
        let id = CreatureId(self.next_id);
        self.next_id += 1;
        let health = self.registry.get(species).map_or(1.0, |s| s.health);
        let yaw = self.rng.gen_range(0.0..TAU);
        self.wake_creature(id, species, herd.unwrap_or(id.0), feet, yaw, health, false, None);
        id
    }

    pub(in crate::creatures) fn wake_creature(
        &mut self,
        id: CreatureId,
        species: usize,
        herd: u64,
        feet: Vec3,
        yaw: f32,
        health: f32,
        tamed: bool,
        age: Option<f32>,
    ) {
        let timer = self.rng.gen_range(0.5..3.0);
        let breeding = self.registry.get(species).and_then(|s| s.breeding.as_ref());
        let growth_seconds = breeding.map_or(600.0, |b| b.growth_minutes * 60.0);
        let lay_in = self.next_laying(species);
        let detour_side = if self.rng.gen_bool(0.5) { 1.0 } else { -1.0 };
        self.push_creature(Creature {
            id,
            species,
            herd,
            position: feet,
            yaw,
            target_yaw: yaw,
            vertical_speed: 0.0,
            push: Vec3::ZERO,
            walking: false,
            pause: None,
            timer,
            health,
            hurt: 0.0,
            panic: 0.0,
            panic_speed: PANIC_SPEED,
            dead_for: None,
            sleeping: false,
            detour_side,
            seeking_shelter: 0.0,
            swimming: false,
            sink: 0.0,
            hunting: false,
            pace: 1.0,
            anger: 0.0,
            attack_cooldown: 0.0,
            striking: 0.0,
            sated: 0.0,
            charge: Charge::Idle,
            managed: false,
            hidden: false,
            guide: None,
            guide_pace: 1.0,
            arrived: false,
            look: None,
            tamed,
            age,
            growth_seconds,
            lay_in,
            love: 0.0,
            breed_cooldown: 0.0,
            hearts: 0.0,
            mate: None,
            quarry: None,
            chase_from: None,
            calm: 0.0,
            slow: 0.0,
            slow_time: 0.0,
            haste: 0.0,
            haste_time: 0.0,
            shield: 0.0,
            shield_time: 0.0,
            stun: 0.0,
            flight: None,
            landed: None,
            guard_broken: 0.0,
            blind: 0.0,
            shreds: Vec::new(),
            taunted: None,
            summoner: None,
            appearing: 0.0,
            appear_total: 0.0,
            vanish: None,
            bleed: 0.0,
            bleed_left: 0.0,
            bleed_next: 0.0,
            copy: None,
        });
    }
}

impl CreatureWorld {
    /// Avance la simulation de `dt` secondes autour des joueurs debout dont les pieds sont `players`
    /// (voir `tick_with_presences`), et renvoie les coups que les bêtes agressives leur ont portés
    pub fn tick(&mut self, dt: f32, generator: &PlanetWorldGenerator, edits: &TerrainEdits, players: &[Vec3]) -> Vec<PlayerHit> {
        let presences: Vec<PlayerPresence> = players.iter().copied().map(PlayerPresence::standing).collect();
        self.tick_with_presences(dt, generator, edits, &presences)
    }

    /// Avance la simulation de `dt` secondes autour des joueurs `players`, en tenant compte de leur
    /// posture (accroupi ou debout) : éveille les zones qui s'en approchent (en les peuplant la
    /// première fois), endort les autres, et renvoie les coups que les bêtes agressives leur ont portés
    /// (`PlayerHit::player` : rang dans `presences`)
    pub fn tick_with_presences(
        &mut self,
        dt: f32,
        generator: &PlanetWorldGenerator,
        edits: &TerrainEdits,
        presences: &[PlayerPresence],
    ) -> Vec<PlayerHit> {
        self.tick_players(dt, generator, edits, presences, &[])
    }

    /// Comme `tick_with_presences`, chaque joueur reconnu par sa clé `keys[k]` (celle de `hit_by`) :
    /// les gardes poursuivent le joueur recherché, pas son voisin. Sans clé, un joueur a la clé 0.
    pub fn tick_players(
        &mut self,
        dt: f32,
        generator: &PlanetWorldGenerator,
        edits: &TerrainEdits,
        presences: &[PlayerPresence],
        keys: &[PlayerId],
    ) -> Vec<PlayerHit> {
        let players: Vec<Vec3> = presences.iter().map(|p| p.feet).collect();
        let players = players.as_slice();
        // Une image très longue (fenêtre en arrière-plan) ne fait pas traverser les murs
        let dt = dt.min(MAX_STEP);
        // Une bête morte reste à terre le temps qu'on la dépèce
        // Un piège déclenché disparaît une fois son animation jouée
        let before = self.creatures.len();
        self.creatures.retain(|c| c.dead_for.is_none_or(|t| t < CORPSE_TIME) && c.vanish.is_none_or(|t| t > 0.0));
        if self.creatures.len() != before {
            self.rebuild_index();
        }

        let columns = std::mem::take(&mut self.columns);
        let mut query = TerrainQuery::with_columns(generator, edits, columns);
        self.update_zones(&mut query, players);
        let mut villages = std::mem::take(&mut self.villages);
        villages.tick(self, &mut query, generator, players, dt);
        self.villages = villages;
        let hidden: Vec<bool> = presences.iter().map(|p| p.hidden).collect();
        let mut hits = self.hunt(dt, players, keys, &hidden);
        hits.extend(self.fly(dt, &mut query, players, keys));
        self.scare();
        self.rear(dt);

        let herds = herd_pulls(&self.creatures, self.geometry.block_height as f32);
        let mut walker = Walker { geometry: self.geometry, query: &mut query, sun_dir: self.sun_dir, climate: self.climate.as_ref() };
        for (creature, herd) in self.creatures.iter_mut().zip(herds) {
            if let Some(species) = self.registry.get(creature.species) {
                // Les joueurs invisibles passent inaperçus ; aveuglée, elle ne remarque que le plus proche
                let nearest = presences
                    .iter()
                    .copied()
                    .filter(|p| !p.hidden)
                    .filter(|p| {
                        creature.blind <= 0.0 || p.feet.distance(creature.position) <= BLIND_SIGHT * self.geometry.block_height as f32
                    })
                    .min_by(|a, b| a.feet.distance_squared(creature.position).total_cmp(&b.feet.distance_squared(creature.position)));
                let food = self.food_table.get(creature.species).map_or(&[][..], |f| &f[..]);
                walker.step(creature, species, food, nearest, herd, &mut self.rng, dt);
            }
        }
        if dt > 0.0 {
            walker.collide(&mut self.creatures, &self.registry, players);
        }
        self.land();
        self.rebuild_spatial();

        let mut columns = query.into_columns();
        if columns.len() > MAX_CACHED_COLUMNS {
            columns.clear();
        }
        self.columns = columns;
        hits
    }

    /// La zone où se trouve ce point
    pub(in crate::creatures) fn zone_of(&self, p: Vec3) -> Option<ZoneKey> {
        self.geometry.block_at_point(p.as_dvec3()).map(|b| ZoneKey::of_column(b.face, b.x, b.z))
    }

    /// Éveille les zones proches d'un joueur, endort les autres avec leurs bêtes, et range dans sa
    /// zone endormie toute bête qui est sortie des zones éveillées
    pub(in crate::creatures) fn update_zones(&mut self, query: &mut TerrainQuery, players: &[Vec3]) {
        let block = self.geometry.block_height as f32;
        let wake = (CREATURE_RANGE_BLOCKS + ZONE_HALF_DIAGONAL) * block;
        let sleep = wake + SLEEP_MARGIN_BLOCKS * block;
        // Distance du joueur le plus proche au centre de chaque zone, à l'altitude du joueur
        let mut to_wake = Vec::new();
        let mut keep = HashSet::new();
        // Un groupe dont le centre est loin de tous les joueurs n'a aucune zone assez proche (marge
        // de 1,5 pour l'étirement des cases vers les coins des faces)
        let group_reach = sleep + 1.5 * ZONE_GROUP_HALF_DIAGONAL * block;
        let near_groups =
            self.zone_groups.iter().filter(|(center, _)| players.iter().any(|p| (*center * p.length()).distance(*p) <= group_reach));
        for &(zone, center) in near_groups.flat_map(|(_, zones)| zones) {
            let nearest = players.iter().map(|p| (center * p.length()).distance(*p)).fold(f32::INFINITY, f32::min);
            if nearest <= sleep && self.awake.contains(&zone) {
                keep.insert(zone);
            } else if nearest <= wake {
                to_wake.push(zone);
            }
        }
        // Une zone qui s'endort reste peuplée, même vide : elle ne sera plus jamais tirée
        for zone in self.awake.difference(&keep) {
            self.sleeping.entry(*zone).or_default();
        }
        self.awake = keep;
        for zone in to_wake {
            let creatures = match self.sleeping.remove(&zone) {
                Some(creatures) => creatures,
                None => self.populate_zone(zone, query),
            };
            for c in creatures {
                match self.registry.find(&c.species) {
                    Some(species) => {
                        self.wake_creature(c.id, species, c.herd.unwrap_or(c.id.0), c.position, c.yaw, c.health, c.tamed, c.age)
                    }
                    None => log::warn!("Créature {} : espèce « {} » inconnue, laissée de côté.", c.id, c.species),
                }
            }
            self.awake.insert(zone);
        }

        // Les bêtes hors des zones éveillées s'endorment là où elles sont (les mourantes disparaissent)
        let mut index = 0;
        while index < self.creatures.len() {
            let c = &self.creatures[index];
            let zone = self.zone_of(c.position);
            if c.managed || zone.is_some_and(|z| self.awake.contains(&z)) {
                index += 1;
                continue;
            }
            let c = self.swap_remove_creature(index);
            let (Some(zone), Some(sleeping), true) = (zone, self.sleeping_creature(&c), c.is_alive()) else { continue };
            if let Some(population) = self.sleeping.get_mut(&zone) {
                population.push(sleeping);
            } else {
                let mut population = self.populate_zone(zone, query);
                population.push(sleeping);
                self.sleeping.insert(zone, population);
            }
        }
    }

    /// La bête telle qu'elle sera gardée endormie
    pub(in crate::creatures) fn sleeping_creature(&self, c: &Creature) -> Option<SleepingCreature> {
        if c.summoner.is_some() {
            return None;
        }
        let species = self.registry.get(c.species)?.id.clone();
        Some(SleepingCreature {
            id: c.id,
            species,
            herd: Some(c.herd),
            position: c.position,
            yaw: c.yaw,
            health: c.health,
            tamed: c.tamed,
            age: c.age,
        })
    }

    /// Bêtes que la graine du monde destine à cette zone : au plus un groupe, d'une espèce de son
    /// biome, posé sur le relief. Le tirage ne dépend que de la graine et de la zone.
    pub(in crate::creatures) fn populate_zone(&self, zone: ZoneKey, query: &mut TerrainQuery) -> Vec<SleepingCreature> {
        let mut population = Vec::new();
        if !self.populate {
            return population;
        }
        let mut rng = StdRng::seed_from_u64(zone.seed(self.seed));
        if !rng.gen_bool(ZONE_GROUP_CHANCE) {
            return population;
        }
        // Centre du groupe assez loin du bord pour que tout le groupe reste dans la zone
        let span = GROUP_SPREAD..ZONE_BLOCKS - GROUP_SPREAD;
        let (cx, cz) = (zone.x * ZONE_BLOCKS + rng.gen_range(span.clone()), zone.z * ZONE_BLOCKS + rng.gen_range(span));
        if surface_feet(&self.geometry, query, zone.face, cx, cz).is_none() {
            return population;
        }
        let biome = query.column_sample(zone.face, cx, cz).biome;
        let Some(candidates) = self.spawn_table.get(&biome) else { return population };
        let Some(species) = pick_species(candidates, &mut rng) else { return population };
        let Some(info) = self.registry.get(species) else { return population };

        let group = rng.gen_range(info.min_group..=info.max_group);
        for n in 0..group {
            let (dx, dz) = (rng.gen_range(-GROUP_SPREAD..=GROUP_SPREAD), rng.gen_range(-GROUP_SPREAD..=GROUP_SPREAD));
            let yaw = rng.gen_range(0.0..TAU);
            if let Some(feet) = surface_feet(&self.geometry, query, zone.face, cx + dx, cz + dz) {
                let id = CreatureId((zone.index() << 16) | n as u64);
                // Le groupe d'une zone forme un troupeau
                let herd = Some(zone.index() << 16);
                population.push(SleepingCreature {
                    id,
                    species: info.id.clone(),
                    herd,
                    position: feet,
                    yaw,
                    health: info.health,
                    tamed: false,
                    age: None,
                });
            }
        }
        population
    }
}

impl CreatureWorld {
    /// Les créatures qui craignent une espèce s'enfuient quand une bête de cette espèce s'approche
    pub(in crate::creatures) fn scare(&mut self) {
        let radius = FEAR_RADIUS_BLOCKS * self.geometry.block_height as f32;
        let threats: Vec<(usize, Vec3)> =
            self.creatures.iter().filter(|c| c.is_alive() && !c.hidden).map(|c| (c.species, c.position)).collect();
        for c in &mut self.creatures {
            let fears = &self.fear_table[c.species];
            if fears.is_empty() || !c.is_alive() || c.hidden || c.hunting {
                continue;
            }
            let nearest = threats
                .iter()
                .filter(|(species, p)| fears.contains(species) && p.distance(c.position) <= radius)
                .min_by(|a, b| a.1.distance_squared(c.position).total_cmp(&b.1.distance_squared(c.position)));
            let Some(&(_, threat)) = nearest else { continue };
            let up = c.position.normalize_or_zero();
            let (east, north) = tangent_frame(up);
            let away = c.position - threat;
            let away = away - up * away.dot(up);
            if away.length_squared() > 1e-12 {
                c.target_yaw = away.dot(east).atan2(away.dot(north)).rem_euclid(TAU);
            }
            c.panic = FEAR_TIME;
            c.panic_speed = PANIC_SPEED;
            c.walking = true;
            c.sleeping = false;
            c.guide = None;
        }
    }

    /// Fait apparaître une créature menée par les villages, dans le troupeau `herd`
    pub(crate) fn spawn_managed(&mut self, species: usize, feet: Vec3, yaw: f32, herd: u64) -> CreatureId {
        let id = CreatureId(self.next_managed_id);
        self.next_managed_id += 1;
        let health = self.registry.get(species).map_or(1.0, |s| s.health);
        self.wake_creature(id, species, herd, feet, yaw, health, false, None);
        if let Some(c) = self.creatures.last_mut() {
            c.managed = true;
            c.timer = 0.0;
        }
        id
    }

    /// Fait apparaître une entité invoquée par le joueur `summoner` (compétence) : apprivoisée,
    /// donc alliée, et oubliée plutôt qu'endormie quand plus personne n'est près
    pub fn summon(&mut self, species: usize, feet: Vec3, yaw: f32, summoner: PlayerId) -> CreatureId {
        let id = CreatureId(self.next_id);
        self.next_id += 1;
        let health = self.registry.get(species).map_or(1.0, |s| s.health);
        let herd = id.0;
        self.wake_creature(id, species, herd, feet, yaw, health, true, None);
        let appear = self.registry.get(species).and_then(|s| s.model.animations.get("apparition")).map_or(0.0, |a| a.cycle);
        if let Some(c) = self.creatures.last_mut() {
            c.summoner = Some(summoner);
            c.appearing = appear;
            c.appear_total = appear;
        }
        id
    }

    /// Donne à la créature invoquée `id` l'allure d'une autre (`CreatureState::copy`)
    pub(crate) fn set_copy(&mut self, id: CreatureId, copy: u32) {
        if let Some(c) = self.get_mut(id) {
            c.copy = Some(copy);
        }
    }

    /// Tirs de créatures partis depuis le dernier appel, pour les montrer aux joueurs
    pub fn take_shots(&mut self) -> Vec<CreatureShotEvent> {
        std::mem::take(&mut self.shots)
    }

    /// Fait disparaître une entité invoquée (fin de sa durée, ou remplacée par une plus récente)
    pub(crate) fn dismiss(&mut self, id: CreatureId) {
        if let Some(&index) = self.id_index.get(&id)
            && self.creatures[index].summoner.is_some()
        {
            self.swap_remove_creature(index);
        }
    }

    /// Fait apparaître une créature que le jeu mène lui-même (`send_to`) : ni rangée dans une zone,
    /// ni enregistrée (les soldats de la vision)
    pub fn spawn_led(&mut self, species: usize, feet: Vec3, yaw: f32) -> CreatureId {
        self.spawn_managed(species, feet, yaw, 0)
    }

    /// Envoie la créature menée `id` vers `toward` (direction depuis le centre de la planète), à
    /// `pace` fois sa marche
    pub fn send_to(&mut self, id: CreatureId, toward: Vec3, pace: f32) {
        if let Some(c) = self.get_mut(id).filter(|c| c.managed) {
            c.guide = Some(toward.normalize_or_zero());
            c.guide_pace = pace;
            c.arrived = false;
            c.sleeping = false;
            c.timer = 0.0;
        }
    }

    /// Retire une créature posée pour un temps (les soldats figés du tutoriel de la vision)
    pub fn despawn(&mut self, id: CreatureId) {
        self.remove(id);
    }

    /// Retire une créature (elle rentre chez elle pour de bon, ou s'éloigne de tous les joueurs)
    pub(crate) fn remove(&mut self, id: CreatureId) {
        if let Some(&index) = self.id_index.get(&id) {
            self.swap_remove_creature(index);
        }
    }

    pub(crate) fn creature_mut(&mut self, id: CreatureId) -> Option<&mut Creature> {
        self.get_mut(id)
    }

    pub(crate) fn geometry(&self) -> &BlockGeometry {
        &self.geometry
    }

    pub(crate) fn sun_dir(&self) -> Option<Vec3> {
        self.sun_dir
    }

    /// Fiche de l'habitant ou du voyageur qu'incarne la créature `id`, si c'en est un
    pub fn villager_card(&self, id: CreatureId) -> Option<&std::sync::Arc<herocraft_common::VillagerCard>> {
        self.villages.card(id)
    }
}
