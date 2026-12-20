use super::*;

/// Tempérament d'une bête envers les joueurs : apprivoisée, une bête craintive ne fuit plus, elle
/// regarde
pub(in crate::creatures) fn tamed_temperament(c: &Creature, temperament: Temperament) -> Temperament {
    match temperament {
        Temperament::Craintif if c.tamed => Temperament::Placide,
        t => t,
    }
}

/// Hauteur du soleil `sun_dir` vue de `p` (sinus de son élévation), ou `None` sans horloge
pub(in crate::creatures) fn sun_height(sun_dir: Option<Vec3>, p: Vec3) -> Option<f32> {
    sun_dir.map(|sun| sun.dot(p.normalize_or_zero()))
}

/// Pieds d'une créature posée au milieu du dessus de la colonne (x, z), si ce dessus est un sol où
/// elle peut vivre (herbe, terre, sable, neige : ni eau, ni feuillage, ni roche nue)
pub(in crate::creatures) fn surface_feet(
    geometry: &BlockGeometry,
    query: &mut TerrainQuery,
    face: PlanetFace,
    x: i32,
    z: i32,
) -> Option<Vec3> {
    let top = query.support_top(face, x, z, WORLD_HEIGHT - 1);
    if top <= 0 || top >= WORLD_HEIGHT - 2 {
        return None;
    }
    let surface = query.block(BlockPos::new(face, x, top - 1, z));
    if ![BlockId::GRASS, BlockId::DIRT, BlockId::SAND, BlockId::SNOW].contains(&surface) {
        return None;
    }
    Some(geometry.corner(face, x as f64 + 0.5, top as f64, z as f64 + 0.5).as_vec3())
}

/// Espèce tirée au poids parmi les candidates d'un biome, ou aucune si elle n'a pas eu sa chance
pub(in crate::creatures) fn pick_species(candidates: &[SpawnCandidate], rng: &mut StdRng) -> Option<usize> {
    let total: f32 = candidates.iter().map(|&(_, weight, _)| weight).sum();
    if total <= 0.0 {
        return None;
    }
    let mut roll = rng.gen_range(0.0..total);
    let &(species, _, chance) = candidates.iter().find(|&&(_, weight, _)| {
        if roll < weight {
            true
        } else {
            roll -= weight;
            false
        }
    })?;
    (chance >= 1.0 || rng.gen_bool(chance.clamp(0.0, 1.0) as f64)).then_some(species)
}

/// Ce qu'une bête sait de son troupeau autour d'elle
#[derive(Clone, Copy, Default)]
pub(in crate::creatures) struct HerdPull {
    /// Cap vers le centre de ses voisines, et distance à ce centre en blocs
    pub(in crate::creatures) toward: Option<(f32, f32)>,
    /// Cap moyen des voisines qui marchent
    pub(in crate::creatures) heading: Option<f32>,
}

/// Pour chaque créature, la position et l'allure des autres bêtes vivantes de son troupeau
pub(in crate::creatures) fn herd_pulls(creatures: &[Creature], block: f32) -> Vec<HerdPull> {
    let radius = HERD_RADIUS_BLOCKS * block;
    let heading_of = |c: &Creature| {
        let (east, north) = tangent_frame(c.position.normalize_or_zero());
        north * c.yaw.cos() + east * c.yaw.sin()
    };
    creatures
        .iter()
        .map(|c| {
            if !c.is_alive() || c.managed {
                return HerdPull::default();
            }
            let (mut sum, mut count, mut heading, mut walkers) = (Vec3::ZERO, 0, Vec3::ZERO, 0);
            for o in creatures {
                if o.id == c.id || o.herd != c.herd || !o.is_alive() || o.position.distance(c.position) > radius {
                    continue;
                }
                sum += o.position;
                count += 1;
                if o.walking && o.panic <= 0.0 && !o.hunting {
                    heading += heading_of(o);
                    walkers += 1;
                }
            }
            if count == 0 {
                return HerdPull::default();
            }
            let up = c.position.normalize_or_zero();
            let (east, north) = tangent_frame(up);
            let yaw_of = |v: Vec3| {
                let v = v - up * v.dot(up);
                (v.length_squared() > 1e-12).then(|| v.dot(east).atan2(v.dot(north)).rem_euclid(TAU))
            };
            let offset = sum / count as f32 - c.position;
            let distance = (offset - up * offset.dot(up)).length() / block;
            HerdPull { toward: yaw_of(offset).map(|yaw| (yaw, distance)), heading: if walkers > 0 { yaw_of(heading) } else { None } }
        })
        .collect()
}

/// Sol sous un point du chemin
#[derive(Clone, Copy, PartialEq, Debug)]
pub(in crate::creatures) enum Footing {
    Dry,
    Water,
}

/// Ce qu'une créature voit devant elle dans une direction
#[derive(Clone, Copy, Debug)]
pub(in crate::creatures) struct Path {
    /// Points sondés franchissables d'affilée, de 0 (bloquée tout de suite) à `LOOKAHEAD_STEPS`
    pub(in crate::creatures) clear: usize,
    /// Une partie du chemin franchissable passe dans l'eau
    pub(in crate::creatures) wet: bool,
    /// Altitude du sol juste devant le museau, s'il est franchissable
    pub(in crate::creatures) first: Option<f32>,
}

impl Path {
    /// Note d'un chemin : le plus long d'abord, puis au sec si `avoid_water`
    pub(in crate::creatures) fn score(&self, avoid_water: bool) -> usize {
        self.clear * 2 + usize::from(!avoid_water || !self.wet)
    }
}

/// Portée de la recherche d'un abri sous l'orage, en blocs
const SHELTER_RANGE_BLOCKS: i32 = 12;
/// Temps qu'une bête passe au plus à chercher un abri avant de se coucher où elle est, en secondes
const SHELTER_SEARCH_SECONDS: f32 = 12.0;
/// Hauteur libre sous un abri, au-dessus des pieds, en blocs
const SHELTER_HEADROOM_BLOCKS: f32 = 1.5;

/// Déplacement d'une créature sur le terrain
pub(in crate::creatures) struct Walker<'q, 'a> {
    pub(in crate::creatures) geometry: BlockGeometry,
    pub(in crate::creatures) query: &'q mut TerrainQuery<'a>,
    pub(in crate::creatures) sun_dir: Option<Vec3>,
    pub(in crate::creatures) climate: Option<&'q (crate::weather::WeatherModel, f64)>,
}

impl Walker<'_, '_> {
    pub(in crate::creatures) fn block(&self) -> f32 {
        self.geometry.block_height as f32
    }

    /// Altitude des pieds, en blocs depuis le fond du monde
    pub(in crate::creatures) fn altitude(&self, p: Vec3) -> f32 {
        ((p.length() as f64 - self.geometry.base_radius) / self.geometry.block_height) as f32
    }

    /// La météo garde la bête couchée : l'orage ou une forte averse (elle se tapit là où elle est,
    /// sauf les espèces toujours éveillées), ou l'hiver pour une espèce qui hiberne
    pub(in crate::creatures) fn weather_keeps_asleep(&self, p: Vec3, species: &CreatureSpecies) -> bool {
        let Some((model, time)) = self.climate else { return false };
        let altitude = self.altitude(p) as f64 - crate::generator::SEA_LEVEL_BLOCKS;
        let sample = model.sample(p.as_dvec3(), altitude, *time);
        let hibernating = species.hibernation && sample.season == crate::weather::Season::Winter && sample.season_strength > 0.3;
        hibernating || self.storm_shelters(p, species)
    }

    /// Le mauvais temps fait s'abriter la bête : l'orage, une forte averse, un blizzard ou une
    /// tempête de sable (sauf les espèces toujours éveillées)
    pub(in crate::creatures) fn storm_shelters(&self, p: Vec3, species: &CreatureSpecies) -> bool {
        let Some((model, time)) = self.climate else { return false };
        if species.activity == herocraft_common::Activity::Always {
            return false;
        }
        let altitude = self.altitude(p) as f64 - crate::generator::SEA_LEVEL_BLOCKS;
        let sample = model.sample(p.as_dvec3(), altitude, *time);
        sample.storm > 0.3 || (sample.precipitation > 0.8 && !sample.snow) || sample.blizzard > 0.3 || sample.dust > 0.4
    }

    /// Quelque chose couvre la colonne de `p` au-dessus des pieds (feuillage, toit, surplomb)
    pub(in crate::creatures) fn covered(&mut self, p: Vec3, altitude: f32) -> bool {
        let Some(column) = self.geometry.block_at_point(p.as_dvec3()) else { return false };
        let top = self.query.support_top(column.face, column.x, column.z, WORLD_HEIGHT - 1);
        top as f32 > altitude + SHELTER_HEADROOM_BLOCKS
    }

    /// Cap vers l'abri le plus proche (sous un arbre, un toit) quand la bête est à découvert ;
    /// `None` si elle est déjà à l'abri ou qu'il n'y en a pas à sa portée
    pub(in crate::creatures) fn shelter_yaw(&mut self, from: Vec3, height: f32) -> Option<f32> {
        let altitude = self.altitude(from);
        if self.covered(from, altitude) {
            return None;
        }
        let up = from.normalize_or_zero();
        let (east, north) = tangent_frame(up);
        let block = self.block();
        for r in (2..=SHELTER_RANGE_BLOCKS).step_by(2) {
            for i in 0..SHORE_DIRECTIONS {
                let yaw = i as f32 * TAU / SHORE_DIRECTIONS as f32;
                let p = from + (north * yaw.cos() + east * yaw.sin()) * r as f32 * block;
                if !matches!(self.footing(p, altitude, height), Some((_, Footing::Dry))) {
                    continue;
                }
                if self.covered(p, altitude) {
                    return Some(yaw);
                }
            }
        }
        None
    }

    /// Altitude du sol sous `p` pour des pieds à `altitude` : dessus du plus haut bloc porteur qui ne
    /// dépasse pas les pieds de plus d'une marche, et la colonne où il est
    pub(in crate::creatures) fn ground(&mut self, p: Vec3, altitude: f32) -> Option<(BlockPos, f32)> {
        let column = self.geometry.block_at_point(p.as_dvec3())?;
        let from_y = (altitude + STEP_BLOCKS).floor() as i32 - 1;
        let top = self.query.support_top(column.face, column.x, column.z, from_y);
        Some((BlockPos { y: top, ..column }, top as f32))
    }

    /// Rien de solide dans la colonne `column` entre les altitudes `altitude` et `altitude + height`
    /// Les corps solides se repoussent : chaque bête qui bouge sort de ce qu'elle enfonce (une autre
    /// bête, un mur, un joueur), de la part que lui donne la résistance de l'obstacle (entière contre
    /// un obstacle fixe, moitié contre un autre qui bouge)
    pub(in crate::creatures) fn collide(&mut self, creatures: &mut [Creature], registry: &CreatureRegistry, players: &[Vec3]) {
        let block = self.block();
        // Pieds, cap, corps à l'échelle, fixe
        let bodies: Vec<Option<(Vec3, f32, Collider, bool)>> = creatures
            .iter()
            .map(|c| {
                let species = registry.get(c.species)?;
                if !c.is_alive() || c.hidden || c.vanish.is_some() {
                    return None;
                }
                let mut body = species.collider();
                let scale = c.scale();
                body.half_width *= scale;
                body.half_length *= scale;
                body.height *= scale;
                (body.resistance > 0.0).then_some((c.position, c.yaw, body, species.walk_speed <= 0.0 || c.sleeping))
            })
            .collect();
        for (i, c) in creatures.iter_mut().enumerate() {
            let Some((feet, _, me, fixed)) = bodies[i] else { continue };
            let Some(species) = registry.get(c.species) else { continue };
            // Une bête endormie ne se laisse pas bousculer : on la contourne
            if fixed || c.sleeping {
                continue;
            }
            let mut shift = Vec3::ZERO;
            for (j, other) in bodies.iter().enumerate() {
                let Some((at, yaw, body, anchored)) = *other else { continue };
                if j == i || at.distance(feet) > (body.half_width + body.half_length + me.radius()) * block {
                    continue;
                }
                if let Some(out) = body.separation(at, yaw, block, feet, me.radius(), me.height) {
                    shift += out * body.resistance * if anchored { 1.0 } else { 0.5 };
                }
            }
            for &player in players {
                if let Some(out) = PLAYER_COLLIDER.separation(player, 0.0, block, feet, me.radius(), me.height) {
                    shift += out * PLAYER_COLLIDER.resistance * 0.5;
                }
            }
            if shift != Vec3::ZERO {
                self.nudge(c, species, shift);
            }
        }
    }

    /// Déplace la bête de `offset` dans le plan du sol, si son corps y passe
    pub(in crate::creatures) fn nudge(&mut self, c: &mut Creature, species: &CreatureSpecies, offset: Vec3) {
        let altitude = self.altitude(c.position);
        let target = (c.position + offset).normalize_or_zero() * c.position.length();
        let free = match self.ground(target, altitude) {
            Some((column, ground)) => ground <= altitude + 1e-3 && self.fits(column, altitude, species.body.height),
            None => false,
        };
        if free {
            c.position = target;
        }
    }

    pub(in crate::creatures) fn fits(&mut self, column: BlockPos, altitude: f32, height: f32) -> bool {
        let (bottom, top) = ((altitude + 1e-3).floor() as i32, (altitude + height - 1e-3).floor() as i32);
        (bottom..=top).all(|y| {
            let pos = BlockPos { y, ..column };
            !pos.is_valid() || !self.query.block(pos).is_solid()
        })
    }

    /// Réaction de la créature au joueur le plus proche, selon son tempérament. Renvoie vrai si elle
    /// s'en occupe, et laisse alors son humeur de côté.
    pub(in crate::creatures) fn react(&self, c: &mut Creature, temperament: Temperament, player: PlayerPresence, rng: &mut StdRng) -> bool {
        let flee_radius = if player.crouching { FLEE_RADIUS_CROUCHING_BLOCKS } else { FLEE_RADIUS_BLOCKS };
        let player = player.feet;
        let up = c.position.normalize_or_zero();
        let (east, north) = tangent_frame(up);
        let towards = player - c.position;
        let towards = towards - up * towards.dot(up);
        let distance = towards.length() / self.block();
        // Joueur juste au-dessus ou au-dessous d'elle : pas de direction où regarder ni fuir
        if distance < 0.25 {
            return false;
        }
        let yaw_to_player = towards.dot(east).atan2(towards.dot(north)).rem_euclid(TAU);
        match temperament {
            Temperament::Indifferent => false,
            Temperament::Craintif if distance < flee_radius => {
                // À l'opposé du joueur, un peu de travers pour ne pas filer toutes en ligne
                c.panic = FLEE_TIME;
                c.panic_speed = PANIC_SPEED;
                c.walking = true;
                c.target_yaw = (yaw_to_player + PI + rng.gen_range(-0.4..0.4)).rem_euclid(TAU);
                true
            }
            Temperament::Placide if distance < WATCH_RADIUS_BLOCKS => {
                c.walking = false;
                c.target_yaw = yaw_to_player;
                // Une fois le joueur parti, elle reprend vite sa promenade
                c.timer = c.timer.min(1.5);
                true
            }
            Temperament::Curieux if distance < FOLLOW_RADIUS_BLOCKS => {
                // Elle s'arrête près de lui, et ne repart que s'il s'éloigne franchement
                let stop = if c.walking { FOLLOW_STOP_BLOCKS } else { FOLLOW_RESUME_BLOCKS };
                c.walking = distance > stop;
                c.target_yaw = yaw_to_player;
                c.timer = c.timer.min(1.5);
                true
            }
            _ => false,
        }
    }

    /// Marche vers `goal` et s'arrête à `stop` blocs de lui (dans le plan tangent). Renvoie la
    /// distance en blocs, ou rien si `goal` est juste au-dessus ou au-dessous d'elle.
    pub(in crate::creatures) fn approach(&self, c: &mut Creature, goal: Vec3, stop: f32) -> Option<f32> {
        let up = c.position.normalize_or_zero();
        let (east, north) = tangent_frame(up);
        let towards = goal - c.position;
        let towards = towards - up * towards.dot(up);
        let distance = towards.length() / self.block();
        if distance < 0.25 {
            c.walking = false;
            return None;
        }
        c.target_yaw = towards.dot(east).atan2(towards.dot(north)).rem_euclid(TAU);
        // Elle ne repart que si le but s'éloigne franchement
        let stop = if c.walking { stop } else { stop + 1.0 };
        c.walking = distance > stop;
        c.pause = None;
        c.timer = c.timer.min(1.5);
        Some(distance)
    }

    /// Où poser les pieds à la place de `p`, en venant de pieds à `altitude` : rien si un mur
    /// barre la route, si c'est une falaise, de la lave, ou si le corps n'y tient pas
    pub(in crate::creatures) fn footing(&mut self, p: Vec3, altitude: f32, height: f32) -> Option<(f32, Footing)> {
        let (column, ground) = self.ground(p, altitude)?;
        if ground < altitude - MAX_DROP_BLOCKS {
            return None;
        }
        let below = self.query.block(BlockPos { y: column.y - 1, ..column });
        if below == BlockId::LAVA || !self.fits(column, ground, height) {
            return None;
        }
        Some((ground, if below.is_liquid() { Footing::Water } else { Footing::Dry }))
    }

    /// Sonde le chemin depuis `from` (pieds à `altitude`) dans la direction `heading`, à partir de
    /// `reach` blocs devant le centre du corps
    pub(in crate::creatures) fn path(&mut self, from: Vec3, altitude: f32, heading: Vec3, reach: f32, height: f32) -> Path {
        let block = self.block();
        let mut path = Path { clear: 0, wet: false, first: None };
        let mut alt = altitude;
        for k in 0..LOOKAHEAD_STEPS {
            let p = from + heading * (reach + k as f32 * PROBE_SPACING) * block;
            let Some((ground, footing)) = self.footing(p, alt, height) else { break };
            if k == 0 {
                path.first = Some(ground);
            }
            alt = ground;
            path.wet |= footing == Footing::Water;
            path.clear += 1;
        }
        path
    }

    /// Nouveau cap pour contourner ce qui gêne sur le chemin `current` : le plus petit écart qui
    /// mène plus loin (ou au sec), du côté habituel d'abord. Bloquée de partout, elle fait demi-tour.
    pub(in crate::creatures) fn detour(
        &mut self,
        c: &mut Creature,
        altitude: f32,
        reach: f32,
        height: f32,
        current: Path,
        avoid_water: bool,
        rng: &mut StdRng,
    ) -> Option<f32> {
        let up = c.position.normalize_or_zero();
        let (east, north) = tangent_frame(up);
        let perfect = LOOKAHEAD_STEPS * 2 + 1;
        // (écart signé, note) du meilleur cap trouvé : il doit faire mieux que le cap actuel
        let mut best: Option<(f32, usize)> = None;
        'search: for angle in DETOUR_ANGLES {
            for side in [c.detour_side, -c.detour_side] {
                let yaw = c.yaw + side * angle;
                let score = self.path(c.position, altitude, north * yaw.cos() + east * yaw.sin(), reach, height).score(avoid_water);
                if score > best.map_or(current.score(avoid_water), |(_, s)| s) {
                    best = Some((side * angle, score));
                    if score == perfect {
                        break 'search;
                    }
                }
            }
        }
        match best {
            Some((offset, _)) => {
                c.detour_side = offset.signum();
                Some((c.yaw + offset).rem_euclid(TAU))
            }
            // Cul-de-sac : demi-tour, un peu de travers, et elle essaiera l'autre côté la prochaine fois
            None if current.clear == 0 => {
                c.detour_side = -c.detour_side;
                Some((c.yaw + PI + rng.gen_range(-0.8..0.8)).rem_euclid(TAU))
            }
            None => None,
        }
    }

    /// Cap vers la rive la plus proche où elle peut sortir de l'eau, depuis des pieds à `altitude`
    pub(in crate::creatures) fn shore_yaw(&mut self, from: Vec3, altitude: f32, height: f32) -> Option<f32> {
        let up = from.normalize_or_zero();
        let (east, north) = tangent_frame(up);
        let block = self.block();
        for r in 1..=SHORE_RANGE_BLOCKS {
            for i in 0..SHORE_DIRECTIONS {
                let yaw = i as f32 * TAU / SHORE_DIRECTIONS as f32;
                let p = from + (north * yaw.cos() + east * yaw.sin()) * r as f32 * block;
                if matches!(self.footing(p, altitude, height), Some((_, Footing::Dry))) {
                    return Some(yaw);
                }
            }
        }
        None
    }

    /// Une créature menée par les villages : elle marche vers son but, ou, arrêtée, regarde ce
    /// qu'on lui a dit de regarder (sinon le joueur qui passe, selon son tempérament)
    pub(in crate::creatures) fn follow_guide(
        &self,
        c: &mut Creature,
        species: &CreatureSpecies,
        nearest_player: Option<PlayerPresence>,
        rng: &mut StdRng,
        dt: f32,
    ) {
        c.timer -= dt;
        let up = c.position.normalize_or_zero();
        let (east, north) = tangent_frame(up);
        let flat_to = |dir: Vec3| {
            let to = dir * c.position.length() - c.position;
            to - up * to.dot(up)
        };
        let yaw_of = |v: Vec3| v.dot(east).atan2(v.dot(north)).rem_euclid(TAU);
        if c.sleeping {
            c.walking = false;
            return;
        }
        if let Some(dir) = c.guide {
            let flat = flat_to(dir);
            if flat.length() / self.block() < GUIDE_ARRIVAL_BLOCKS {
                c.guide = None;
                c.arrived = true;
                c.walking = false;
                c.pace = 1.0;
            } else {
                let was_walking = c.walking;
                c.walking = true;
                c.pace = c.guide_pace;
                c.pause = None;
                if c.timer <= 0.0 || !was_walking {
                    c.target_yaw = yaw_of(flat);
                    c.timer = GUIDE_AIM_INTERVAL;
                }
            }
            return;
        }
        c.walking = false;
        match c.look {
            Some(dir) => {
                let flat = flat_to(dir.normalize_or_zero());
                if flat.length() / self.block() > 0.05 {
                    c.target_yaw = yaw_of(flat);
                }
            }
            None => {
                if let Some(player) = nearest_player {
                    self.react(c, species.temperament, player, rng);
                }
            }
        }
    }

    pub(in crate::creatures) fn step(
        &mut self,
        c: &mut Creature,
        species: &CreatureSpecies,
        food: &[ItemId],
        nearest_player: Option<PlayerPresence>,
        herd: HerdPull,
        rng: &mut StdRng,
        dt: f32,
    ) {
        let block = self.block();
        let base_radius = self.geometry.base_radius as f32;
        let radius_of = move |altitude: f32| base_radius + altitude * block;

        if c.hidden {
            return;
        }
        c.hurt = (c.hurt - dt).max(0.0);
        if let Some(t) = c.dead_for.as_mut() {
            *t += dt;
        } else if c.hunting {
            // La chasse décide du cap et de l'allure
        } else if c.panic > 0.0 {
            // Fuite : elle court droit devant, jusqu'à se calmer
            c.panic -= dt;
            if c.panic <= 0.0 {
                c.start_pause(species, rng);
            }
        } else if c.swimming {
            // À l'eau : elle nage vers la rive la plus proche, qu'elle cherche de temps en temps (on ne
            // dort pas en nageant)
            c.sleeping = false;
            c.walking = true;
            c.timer -= dt;
            if c.timer <= 0.0 {
                c.timer = SHORE_SEARCH_INTERVAL;
                let altitude = self.altitude(c.position);
                if let Some(yaw) = self.shore_yaw(c.position, altitude, species.body.height) {
                    c.target_yaw = yaw;
                }
            }
        } else if c.managed {
            self.follow_guide(c, species, nearest_player, rng, dt);
        } else if let Some(mate) = c.mate.filter(|_| !c.sleeping) {
            // Amoureuse : elle va droit vers son partenaire
            self.approach(c, mate, 0.0);
        } else if let Some(player) = nearest_player.filter(|p| {
            !c.sleeping && p.holding.is_some_and(|item| food.contains(&item)) && p.feet.distance(c.position) < LURE_RADIUS_BLOCKS * block
        }) {
            // Le joueur tient sa nourriture : elle le suit au lieu de fuir
            self.approach(c, player.feet, LURE_STOP_BLOCKS);
        } else if !c.sleeping && nearest_player.is_some_and(|player| self.react(c, tamed_temperament(c, species.temperament), player, rng))
        {
            // Éveillée, elle s'occupe du joueur ; endormie, elle ne le remarque pas (un coup la réveille)
        } else {
            // Humeur : marcher un moment dans une direction, puis s'arrêter brouter. Au sein d'un
            // troupeau, elle revient vers les autres si elle s'en écarte, et suit celles qui marchent.
            // Hors de ses heures, elle s'endort là où elle est, et au retour de ses heures se réveille.
            // Chacune le fait à la fin de son humeur du moment : un troupeau s'endort et s'éveille peu
            // à peu.
            let gap = herd.toward.map_or(0.0, |(_, distance)| distance);
            let straying = gap > HERD_STRAY_BLOCKS && !c.sleeping;
            c.timer -= dt;
            // Seule loin des autres, elle n'attend pas la fin de sa pause pour les rejoindre
            if straying && !c.walking {
                c.timer = c.timer.min(0.5);
            }
            if c.timer <= 0.0 {
                let awake = sun_height(self.sun_dir, c.position).is_none_or(|height| species.activity.is_awake(height))
                    && !self.weather_keeps_asleep(c.position, species);
                // Au repos, elle emboîte volontiers le pas des voisines qui marchent
                let follow = herd.heading.filter(|_| awake && !c.sleeping && !c.walking && rng.gen_bool(HERD_FOLLOW_CHANCE));
                // Surprise par le mauvais temps à découvert, elle gagne d'abord un abri tout proche
                let shelter =
                    if !awake && !c.sleeping && c.seeking_shelter < SHELTER_SEARCH_SECONDS && self.storm_shelters(c.position, species) {
                        self.shelter_yaw(c.position, species.body.height)
                    } else {
                        None
                    };
                if awake {
                    c.seeking_shelter = 0.0;
                }
                if let Some(yaw) = shelter {
                    c.walking = true;
                    c.pause = None;
                    c.target_yaw = yaw;
                    c.timer = rng.gen_range(1.5..3.0);
                    c.seeking_shelter += c.timer;
                } else if !awake {
                    c.sleeping = true;
                    c.walking = false;
                    // Couchée : l'animation `sommeil` de sa fiche, si elle en a une
                    c.pause = species.pauses().position(|(name, _)| name == "sommeil").map(|i| i as u8);
                    c.target_yaw = c.yaw;
                    c.timer = rng.gen_range(SLEEP_CHECK.0..SLEEP_CHECK.1);
                } else if c.sleeping {
                    // Elle s'étire un moment avant de repartir
                    c.sleeping = false;
                    c.walking = false;
                    c.pause = None;
                    c.timer = rng.gen_range(1.0..3.0);
                } else if !straying && follow.is_none() && (c.walking || rng.gen_bool(0.4)) {
                    c.start_pause(species, rng);
                    if rng.gen_bool(0.5) {
                        c.target_yaw = c.yaw + rng.gen_range(-1.0..1.0);
                    }
                } else {
                    c.walking = true;
                    c.timer = rng.gen_range(1.0..4.0);
                    c.target_yaw = match (herd.toward, follow) {
                        // Écartée : droit vers le centre du troupeau
                        (Some((toward, distance)), _) if distance > HERD_LOOSE_BLOCKS => toward + rng.gen_range(-0.3..0.3),
                        // Dans le troupeau : le cap de celles qui marchent
                        (_, Some(heading)) => heading + rng.gen_range(-0.4..0.4),
                        _ => c.yaw + rng.gen_range(-PI / 2.0..PI / 2.0),
                    };
                }
                c.target_yaw = c.target_yaw.rem_euclid(TAU);
            }
        }

        // Elle se tourne peu à peu vers le cap visé, par le plus court
        let turn = angle_between(c.yaw, c.target_yaw);
        let max_turn = TURN_SPEED * dt;
        c.yaw = (c.yaw + turn.clamp(-max_turn, max_turn)).rem_euclid(TAU);
        let turn = angle_between(c.yaw, c.target_yaw);

        // Pesanteur : posée sur le sol, poussée dessus si un bloc l'a recouverte, sinon elle saute ou tombe
        let up = c.position.normalize_or_zero();
        let mut altitude = self.altitude(c.position);
        let Some((column, ground)) = self.ground(c.position, altitude) else { return };
        if altitude <= ground + 1e-4 && c.vertical_speed <= 0.0 {
            altitude = ground;
            c.vertical_speed = 0.0;
            if let Some(flight) = c.flight.take() {
                c.landed = Some(((flight.peak - ground).max(0.0), flight.slam));
            }
        } else {
            c.vertical_speed -= GRAVITY * dt;
            let next = altitude + c.vertical_speed * dt;
            if c.vertical_speed > 0.0 && !self.fits(column, next, species.body.height) {
                // La tête cogne un plafond
                c.vertical_speed = 0.0;
            } else {
                altitude = next.max(ground);
            }
            if altitude <= ground {
                c.vertical_speed = 0.0;
            }
        }
        c.position = up * radius_of(altitude);
        if let Some(flight) = c.flight.as_mut() {
            // En vol, elle ne marche ni ne frappe
            flight.peak = flight.peak.max(altitude);
            c.stun = c.stun.max(0.1);
            if c.vertical_speed == 0.0
                && altitude <= ground + 1e-4
                && let Some(flight) = c.flight.take()
            {
                c.landed = Some(((flight.peak - ground).max(0.0), flight.slam));
            }
        }
        let on_ground = altitude <= ground + 1e-4 && c.vertical_speed <= 0.0;
        let swimming = on_ground && self.query.block(BlockPos { y: column.y - 1, ..column }).is_liquid();
        if swimming && !c.swimming {
            // Tout juste à l'eau : elle cherche la rive sans attendre
            c.timer = 0.0;
        }
        c.swimming = swimming;
        c.sink = if swimming { (species.body.height * SWIM_SINK).min(1.0) * block } else { 0.0 };

        // Déplacement dans le plan : recul d'un coup, et marche (ralentie le temps de se tourner)
        let (east, north) = tangent_frame(up);
        c.push = (c.push - up * c.push.dot(up)) * (-KNOCKBACK_DAMPING * dt).exp();
        if c.push.length_squared() < 1e-4 {
            c.push = Vec3::ZERO;
        }
        let mut velocity = c.push;
        let pace = if c.panic > 0.0 { c.panic_speed } else { c.pace } * if c.swimming { SWIM_SPEED } else { 1.0 };
        let status = if c.stun > 0.0 { 0.0 } else { 1.0 - c.slow };
        let speed = species.walk_speed * pace * status * turn.cos().max(0.0);
        if c.walking && c.dead_for.is_none() && speed > 0.0 {
            // Elle regarde quelques pas devant elle : le sol juste devant le museau décide si elle
            // avance, la suite si elle doit déjà obliquer pour contourner un mur, une falaise ou l'eau
            let heading = north * c.yaw.cos() + east * c.yaw.sin();
            let reach = speed * dt + species.body.half_length;
            let path = self.path(c.position, altitude, heading, reach, species.body.height);
            // Au calme et à pied sec, elle longe l'eau plutôt que d'y entrer, si elle le peut
            let avoid_water = c.panic <= 0.0 && !c.swimming;
            if turn.abs() < FACING_TOLERANCE
                && path.score(avoid_water) < LOOKAHEAD_STEPS * 2 + 1
                && let Some(yaw) = self.detour(c, altitude, reach, species.body.height, path, avoid_water, rng)
            {
                c.target_yaw = yaw;
            }
            if let Some(ahead) = path.first {
                // Une marche devant : elle saute dessus (et sort ainsi de l'eau)
                if on_ground && ahead > altitude + 1e-3 {
                    c.vertical_speed = JUMP_SPEED;
                }
                velocity += heading * speed;
            }
        }
        if velocity == Vec3::ZERO {
            return;
        }
        // Elle n'entre dans une colonne que si son corps y passe à son altitude : une marche se
        // franchit en sautant par-dessus
        let target = (c.position + velocity * dt * block).normalize_or_zero() * radius_of(altitude);
        let free = match self.ground(target, altitude) {
            Some((column, ground)) => {
                let below = self.query.block(BlockPos { y: column.y - 1, ..column });
                ground <= altitude + 1e-3 && below != BlockId::LAVA && self.fits(column, altitude, species.body.height)
            }
            None => false,
        };
        if free {
            c.position = target;
        } else {
            c.push = Vec3::ZERO;
        }
    }
}

/// Angle signé pour aller du cap `from` au cap `to` par le plus court, dans [-π, π]
pub(in crate::creatures) fn angle_between(from: f32, to: f32) -> f32 {
    (to - from + PI).rem_euclid(TAU) - PI
}
