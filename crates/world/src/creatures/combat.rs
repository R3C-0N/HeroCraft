use super::*;

impl CreatureWorld {
    /// Donne `item` à manger à la créature `id`. Une bête sauvage s'apprivoise une fois sur trois
    /// (`Breeding::taming_chance`) ; apprivoisée et adulte, elle devient amoureuse et cherche un partenaire apprivoisé de
    /// son espèce ; petite, elle grandit plus vite. Refusé si ce n'est pas sa nourriture, si elle est
    /// déjà amoureuse ou vient d'avoir un petit.
    pub fn feed(&mut self, id: CreatureId, item: ItemId) -> Feeding {
        let Some(&idx) = self.id_index.get(&id) else { return Feeding::Refused };
        if !self.creatures[idx].is_alive() {
            return Feeding::Refused;
        }
        let species = self.creatures[idx].species;
        if !self.food_table.get(species).is_some_and(|food| food.contains(&item)) {
            return Feeding::Refused;
        }
        // Un repas la réveille et la calme
        let c = &mut self.creatures[idx];
        c.sleeping = false;
        c.panic = 0.0;
        if let Some(age) = c.age.as_mut() {
            *age += c.growth_seconds * MEAL_GROWTH;
            c.hearts = HEARTS_TIME * 0.5;
            return Feeding::Grew;
        }
        if !c.tamed {
            let chance = self.registry.get(species).and_then(|s| s.breeding.as_ref()).map_or(1.0, |b| b.taming_chance);
            if !self.rng.gen_bool(chance.clamp(0.0, 1.0) as f64) {
                return Feeding::Taming;
            }
            let c = &mut self.creatures[idx];
            c.tamed = true;
            c.hearts = HEARTS_TIME;
            return Feeding::Tamed;
        }
        if c.love > 0.0 || c.breed_cooldown > 0.0 {
            return Feeding::Refused;
        }
        c.love = LOVE_TIME;
        Feeding::InLove
    }

    /// Nom de l'espèce de la créature `id`
    pub fn species_name(&self, id: CreatureId) -> Option<&str> {
        let c = self.get(id)?;
        self.registry.get(c.species).map(|s| s.name.as_str())
    }

    /// Délai avant la prochaine ponte d'une bête de l'espèce `species`, en secondes (infini si
    /// elle ne pond pas)
    pub(in crate::creatures) fn next_laying(&mut self, species: usize) -> f32 {
        match self.lay_table.get(species).copied().flatten() {
            Some((_, [min, max])) if max > min => self.rng.gen_range(min..max) * 60.0,
            Some((_, [min, _])) => min * 60.0,
            None => f32::INFINITY,
        }
    }

    /// Œufs pondus depuis le dernier appel : où, et quel objet (à faire tomber au sol)
    pub fn take_laid(&mut self) -> Vec<(Vec3, ItemId)> {
        std::mem::take(&mut self.laid)
    }

    /// Ce que mange l'espèce de rang `species` (vide : elle ne s'élève pas)
    pub fn food_of(&self, species: usize) -> &[ItemId] {
        self.food_table.get(species).map_or(&[], |f| &f[..])
    }

    /// Avance l'âge des petits et l'humeur d'élevage ; chaque bête amoureuse va vers le partenaire
    /// amoureux de son espèce le plus proche, et le couple réuni donne un petit, apprivoisé, de leur
    /// troupeau
    pub(in crate::creatures) fn rear(&mut self, dt: f32) {
        let block = self.geometry.block_height as f32;
        // Les bêtes apprivoisées et adultes qui pondent laissent leur œuf à leurs pieds
        let mut layers = Vec::new();
        for (i, c) in self.creatures.iter_mut().enumerate() {
            if c.tamed && c.age.is_none() && c.is_alive() && c.lay_in.is_finite() {
                c.lay_in -= dt;
                if c.lay_in <= 0.0 {
                    layers.push(i);
                }
            }
        }
        for i in layers {
            let (species, position) = (self.creatures[i].species, self.creatures[i].position);
            if let Some((item, _)) = self.lay_table[species] {
                self.laid.push((position, item));
            }
            self.creatures[i].lay_in = self.next_laying(species);
        }
        for c in self.creatures.iter_mut() {
            c.love = (c.love - dt).max(0.0);
            c.breed_cooldown = (c.breed_cooldown - dt).max(0.0);
            c.hearts = (c.hearts - dt).max(0.0);
            if let Some(age) = c.age.as_mut() {
                *age += dt;
                if *age >= c.growth_seconds {
                    c.age = None;
                }
            }
            c.mate = None;
        }
        let lovers: Vec<usize> =
            (0..self.creatures.len()).filter(|&i| self.creatures[i].love > 0.0 && self.creatures[i].is_alive()).collect();
        let mut births = Vec::new();
        for (k, &i) in lovers.iter().enumerate() {
            if self.creatures[i].love <= 0.0 {
                // Elle vient d'avoir un petit avec une autre
                continue;
            }
            let here = self.creatures[i].position;
            let partner = lovers[k + 1..]
                .iter()
                .chain(&lovers[..k])
                .copied()
                .filter(|&j| self.creatures[j].love > 0.0 && self.creatures[j].species == self.creatures[i].species)
                .map(|j| (j, self.creatures[j].position.distance(here) / block))
                .filter(|&(_, d)| d <= MATE_RADIUS_BLOCKS)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            let Some((j, distance)) = partner else { continue };
            if distance <= MATE_DISTANCE_BLOCKS {
                let there = self.creatures[j].position;
                for n in [i, j] {
                    let c = &mut self.creatures[n];
                    c.love = 0.0;
                    c.breed_cooldown = BREED_COOLDOWN;
                    c.hearts = HEARTS_TIME;
                }
                births.push((self.creatures[i].species, self.creatures[i].herd, (here + there) * 0.5));
            } else {
                self.creatures[i].mate = Some(self.creatures[j].position);
            }
        }
        for (species, herd, feet) in births {
            let id = CreatureId(self.next_id);
            self.next_id += 1;
            let health = self.registry.get(species).map_or(1.0, |s| s.health);
            let yaw = self.rng.gen_range(0.0..TAU);
            self.wake_creature(id, species, herd, feet, yaw, health, true, Some(0.0));
        }
    }

    /// Un joueur dont la tête est en `from` frappe la créature `id` : elle perd de la vie, se réveille
    /// et est repoussée à l'opposé. Une bête paisible (ou une meute trop maigre) s'enfuit, et les
    /// bêtes de son troupeau proches fuient aussi, moins longtemps et moins vite ; une bête agressive
    /// riposte, avec toute sa meute. Renvoie faux si elle n'existe pas ou est déjà morte.
    pub fn hit(&mut self, id: CreatureId, from: Vec3) -> bool {
        self.hit_by(id, from, PlayerId(0))
    }

    /// Comme `hit`, par le joueur de clé `player` (celle passée à `tick_players`) : s'il frappe un
    /// habitant, les gardes de sa ville s'en prennent à lui un moment ; s'il le tue, ceux des
    /// environs le recherchent longtemps
    pub(crate) fn hit_by(&mut self, id: CreatureId, from: Vec3, player: PlayerId) -> bool {
        self.wound(id, from, player, PLAYER_HIT_DAMAGE).is_some()
    }

    /// Comme `hit_by`, avec `damage` points de dégâts (une compétence) : `Some(vrai)` si le coup
    /// l'a tuée, `None` si elle n'existe pas ou est déjà morte
    pub fn wound(&mut self, id: CreatureId, from: Vec3, player: PlayerId, damage: f32) -> Option<bool> {
        self.wound_with(id, from, player, damage, DamageKind::Physical, 0.0)
    }

    /// Comme `wound`, pour un coup de type `kind` qui ignore la part `pierce` de l'armure
    pub(crate) fn wound_with(
        &mut self,
        id: CreatureId,
        from: Vec3,
        player: PlayerId,
        damage: f32,
        kind: DamageKind,
        pierce: f32,
    ) -> Option<bool> {
        let damage = damage * (1.0 - self.guard_against(id, from));
        let victim = self
            .get(id)
            .filter(|c| c.is_alive())
            .map(|c| (c.herd, c.position, c.managed && self.registry.get(c.species).is_some_and(|s| s.humanoid)));
        let who =
            self.villages.card(id).map(|card| (card.name.clone(), card.profession.clone(), self.villages.town_of(id).map(str::to_string)));
        let killed = self.strike(id, from, damage, kind, pierce, true)?;
        if let Some((herd, position, true)) = victim {
            // Le premier coup (pas ceux qui suivent tant que les gardes lui en veulent) est signalé
            // à son auteur : il sait pourquoi on l'attaque
            let already = self.is_wanted(player, herd);
            match who {
                Some((victim, profession, town)) if killed => self.murders.push(Murder { player, victim, profession, town }),
                Some((victim, profession, town)) if !already => self.assaults.push(Assault { player, victim, profession, town }),
                _ => {}
            }
            let (time, radius) = if killed { (WANTED_TIME, WANTED_RADIUS_BLOCKS) } else { (ANGER_TIME, ALARM_RADIUS_BLOCKS * 2.0) };
            let radius = radius * self.geometry.block_height as f32;
            let registry = &self.registry;
            let mut herds: Vec<u64> = self
                .creatures
                .iter()
                .filter(|o| {
                    o.is_alive()
                        && o.position.distance(position) <= radius
                        && registry.get(o.species).and_then(|s| s.attack.as_ref()).is_some_and(|a| a.defends_herd)
                })
                .map(|o| o.herd)
                .collect();
            herds.push(herd);
            herds.sort_unstable();
            herds.dedup();
            for herd in herds {
                match self.wanted.iter_mut().find(|w| w.0 == player && w.1 == herd) {
                    Some(w) => w.2 = w.2.max(time),
                    None => self.wanted.push((player, herd, time)),
                }
            }
        }
        Some(killed)
    }

    /// Ralentit la créature `id` de `strength` (0 à 1) pendant `duration` secondes ; un ralenti plus
    /// fort ou plus long que celui qu'elle subit le remplace
    /// La créature `id` frappe plus vite (`value` : 0,5 pour +50 %) pendant `duration` secondes
    pub fn haste(&mut self, id: CreatureId, value: f32, duration: f32) {
        if let Some(c) = self.get_mut(id).filter(|c| c.is_alive()) {
            c.haste = c.haste.max(value.max(0.0));
            c.haste_time = c.haste_time.max(duration);
        }
    }

    /// Un bouclier de `amount` points sur la créature `id` pendant `duration` secondes
    pub fn shield(&mut self, id: CreatureId, amount: f32, duration: f32) {
        if let Some(c) = self.get_mut(id).filter(|c| c.is_alive()) {
            c.shield = c.shield.max(amount.max(0.0));
            c.shield_time = c.shield_time.max(duration);
        }
    }

    /// Fait glisser la créature `id` de `delta` dans le plan du sol, à la même altitude (le mur
    /// du Rempart Tellurique qui avance)
    pub fn slide(&mut self, id: CreatureId, delta: Vec3) {
        if let Some(c) = self.get_mut(id).filter(|c| c.is_alive()) {
            let radius = c.position.length();
            let up = c.position.normalize_or_zero();
            let flat = delta - up * delta.dot(up);
            c.position = (c.position + flat).normalize_or_zero() * radius;
        }
    }

    /// Entités qu'un piège a fait apparaître depuis le dernier appel : invocateur, identifiant et
    /// secondes avant qu'elles disparaissent
    pub(crate) fn take_spawned(&mut self) -> Vec<(PlayerId, CreatureId, f32)> {
        std::mem::take(&mut self.spawned)
    }

    /// Rend `amount` points de vie à la créature `id`, sans dépasser ceux de son espèce
    pub fn heal(&mut self, id: CreatureId, amount: f32) {
        let Some(&index) = self.id_index.get(&id) else { return };
        if let Some(c) = self.creatures.get_mut(index).filter(|c| c.is_alive()) {
            let full = self.registry.get(c.species).map_or(c.health, |s| s.health);
            c.health = (c.health + amount.max(0.0)).min(full.max(c.health));
        }
    }

    pub fn slow(&mut self, id: CreatureId, strength: f32, duration: f32) {
        if let Some(c) = self.get_mut(id).filter(|c| c.is_alive()) {
            c.slow = c.slow.max(strength.clamp(0.0, 1.0));
            c.slow_time = c.slow_time.max(duration);
        }
    }

    /// Étourdit la créature `id` pendant `duration` secondes : elle ne bouge ni ne frappe
    pub fn stun(&mut self, id: CreatureId, duration: f32) {
        if let Some(c) = self.get_mut(id).filter(|c| c.is_alive()) {
            c.stun = c.stun.max(duration);
        }
    }

    /// Aveugle la créature `id` pendant `duration` secondes : elle ne voit plus qu'à `BLIND_SIGHT` blocs
    pub(crate) fn blind(&mut self, id: CreatureId, duration: f32) {
        if let Some(c) = self.get_mut(id).filter(|c| c.is_alive()) {
            c.blind = c.blind.max(duration);
        }
    }

    /// La créature `id` ne poursuit plus que le joueur de clé `key` pendant `duration` secondes
    pub fn taunt(&mut self, id: CreatureId, key: PlayerId, duration: f32) {
        if let Some(c) = self.get_mut(id).filter(|c| c.is_alive()) {
            c.taunted = Some((key, duration));
            c.sleeping = false;
        }
    }

    /// Facteur des dégâts de type `kind` que laisse passer la créature de rang `index` : son armure
    /// (moins ce qui en est brisé, et la part `pierce` que le coup ignore) contre les coups
    /// physiques, sa résistance contre les coups magiques
    pub(in crate::creatures) fn mitigation(&self, index: usize, kind: DamageKind, pierce: f32) -> f32 {
        let c = &self.creatures[index];
        let Some(species) = self.registry.get(c.species) else { return 1.0 };
        match kind {
            DamageKind::Physical => {
                let broken: f32 = c.shreds.iter().map(|s| s.0).sum();
                armor_factor(species.armor * (1.0 - broken.clamp(0.0, 1.0)) * (1.0 - pierce.clamp(0.0, 1.0)))
            }
            DamageKind::Magical => armor_factor(species.resist),
        }
    }

    /// Armure de la créature `id` en ce moment, bris déduits (0 si elle n'existe pas)
    pub fn armor(&self, id: CreatureId) -> f32 {
        let Some(c) = self.get(id) else { return 0.0 };
        let broken: f32 = c.shreds.iter().map(|s| s.0).sum();
        self.registry.get(c.species).map_or(0.0, |s| s.armor * (1.0 - broken.clamp(0.0, 1.0)))
    }

    /// Brise l'armure de la créature `id` : `amount` en moins (1 : toute) pendant `seconds`
    /// secondes, sans dépasser `max` brisé en tout. Renvoie vrai si de l'armure a cédé.
    pub fn shred(&mut self, id: CreatureId, amount: f32, seconds: f32, max: f32) -> bool {
        let Some(&index) = self.id_index.get(&id) else { return false };
        if !self.creatures[index].is_alive() {
            return false;
        }
        let armored = self.registry.get(self.creatures[index].species).is_some_and(|s| s.armor > 0.0);
        let c = &mut self.creatures[index];
        let broken: f32 = c.shreds.iter().map(|s| s.0).sum();
        let amount = amount.min(max.min(1.0) - broken).max(0.0);
        // Un nouveau bris prolonge ceux d'avant : l'armure rongée coup après coup reste rongée
        for s in &mut c.shreds {
            s.1 = s.1.max(seconds);
        }
        if amount <= 0.0 || seconds <= 0.0 {
            return false;
        }
        c.shreds.push((amount, seconds));
        armored
    }

    /// Ralenti et étourdissement que le coup `hit` laisse au joueur touché (`attack.slow`,
    /// `attack.stun`), sauf ceux dont il est immunisé (`ignores`)
    pub fn afflict(&self, hit: &PlayerHit, stats: &mut herocraft_common::CharacterStats, ignores: &[Status]) {
        let Some(attack) = self.registry.get(hit.species).and_then(|s| s.attack.as_ref()) else { return };
        if let Some([strength, seconds]) = attack.slow.filter(|_| !ignores.contains(&Status::Slow)) {
            stats.apply_slow(strength, seconds);
        }
        if let Some(seconds) = attack.stun.filter(|_| !ignores.contains(&Status::Stun)) {
            stats.apply_stun(seconds);
        }
    }

    /// Recul que le coup `hit` donne au joueur aux pieds `feet` : direction (le long du sol, à
    /// l'opposé de la bête) et vitesse en blocs par seconde (`attack.knockback`)
    pub fn knockback(&self, hit: &PlayerHit, feet: Vec3) -> Option<(Vec3, f32)> {
        let strength = self.registry.get(hit.species).and_then(|s| s.attack.as_ref()).and_then(|a| a.knockback).filter(|k| *k > 0.0)?;
        let from = self.position(hit.creature_id)?;
        let up = feet.normalize_or_zero();
        let away = feet - from;
        let away = (away - up * away.dot(up)).normalize_or_zero();
        (away != Vec3::ZERO).then_some((away, strength))
    }

    /// Position de la créature `id`, vivante ou non
    pub fn position(&self, id: CreatureId) -> Option<Vec3> {
        self.get(id).map(|c| c.position)
    }

    /// La garde de la créature `id` tombe pendant `duration` secondes (Brise-Garde)
    pub fn break_guard(&mut self, id: CreatureId, duration: f32) {
        if let Some(c) = self.get_mut(id).filter(|c| c.is_alive()) {
            c.guard_broken = c.guard_broken.max(duration);
        }
    }

    /// Part des dégâts d'un coup venu de `from` que la garde de la créature `id` retire : celle de
    /// son espèce si le coup arrive de face, et qu'elle n'est ni étourdie ni brisée
    pub(crate) fn guard_against(&self, id: CreatureId, from: Vec3) -> f32 {
        let Some(c) = self.get(id).filter(|c| c.is_alive()) else { return 0.0 };
        let Some(guard) = self.registry.get(c.species).and_then(|s| s.guard) else { return 0.0 };
        if c.stun > 0.0 || c.guard_broken > 0.0 {
            return 0.0;
        }
        if herocraft_common::in_front(herocraft_common::yaw_direction(c.position, c.yaw), c.position, from, guard.arc) {
            guard.block.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// La garde de la créature `id` tient en ce moment (elle n'est ni étourdie ni brisée)
    pub fn guarding(&self, id: CreatureId) -> bool {
        self.get(id).is_some_and(|c| {
            c.is_alive() && c.stun <= 0.0 && c.guard_broken <= 0.0 && self.registry.get(c.species).is_some_and(|s| s.guard.is_some())
        })
    }

    /// Aveuglée en ce moment
    pub fn is_blind(&self, id: CreatureId) -> bool {
        self.get(id).is_some_and(|c| c.blind > 0.0)
    }

    /// La créature `id` perd `damage` points de vie par saignement, sans reculer ni fuir
    pub(in crate::creatures) fn bleed_out(&mut self, id: CreatureId, damage: f32) {
        let Some(c) = self.get_mut(id).filter(|c| c.is_alive()) else { return };
        c.hurt = CREATURE_HURT_TIME;
        c.health -= damage;
        if c.health <= 0.0 {
            c.dead_for = Some(0.0);
            c.walking = false;
            c.hunting = false;
        }
    }

    /// Repousse la créature `id` loin de `from` à `speed` blocs par seconde (négative : l'attire)
    pub(crate) fn shove(&mut self, id: CreatureId, from: Vec3, speed: f32) {
        let Some(c) = self.get_mut(id).filter(|c| c.is_alive()) else { return };
        let up = c.position.normalize_or_zero();
        let away = c.position - from;
        let away = (away - up * away.dot(up)).normalize_or_zero();
        c.push = away * speed;
        c.vertical_speed = c.vertical_speed.max(KNOCKBACK_HOP * speed.abs().min(KNOCKBACK_SPEED) / KNOCKBACK_SPEED);
    }

    /// Projette la créature `id` à `height` blocs en l'air : elle reste étourdie tant qu'elle vole,
    /// et se blesse en retombant de haut
    pub fn launch(&mut self, id: CreatureId, height: f32) {
        let Some(c) = self.get_mut(id).filter(|c| c.is_alive() && c.summoner.is_none()) else { return };
        c.vertical_speed = (2.0 * GRAVITY * height.max(0.0)).sqrt();
        c.push = Vec3::ZERO;
        let flight = c.flight.get_or_insert(Flight { peak: f32::MIN, slam: None });
        flight.slam = None;
    }

    /// Rabat la créature `id` au sol : à l'atterrissage, elle perd `damage` points de vie, portés par
    /// le joueur `player`
    pub fn slam(&mut self, id: CreatureId, player: PlayerId, damage: f32) {
        let Some(c) = self.get_mut(id).filter(|c| c.is_alive() && c.summoner.is_none()) else { return };
        c.vertical_speed = -SLAM_SPEED;
        c.push = Vec3::ZERO;
        c.flight.get_or_insert(Flight { peak: f32::MIN, slam: None }).slam = Some((player, damage));
    }

    /// La créature `id` vole, projetée par une compétence
    pub fn is_airborne(&self, id: CreatureId) -> bool {
        self.get(id).is_some_and(|c| c.flight.is_some())
    }

    /// Les bêtes retombées d'un vol se blessent : la chute au-delà de `LAUNCH_SAFE_FALL` blocs, et le
    /// coup qui les a rabattues
    pub(in crate::creatures) fn land(&mut self) {
        let block = self.geometry.block_height as f32;
        let landed: Vec<_> =
            self.creatures.iter_mut().filter_map(|c| c.landed.take().map(|(fall, slam)| (c.id, c.position, fall, slam))).collect();
        for (id, at, fall, slam) in landed {
            let (player, hit) = slam.unwrap_or((PlayerId(0), 0.0));
            let damage = hit + (fall - LAUNCH_SAFE_FALL).max(0.0) * LAUNCH_FALL_DAMAGE;
            if damage > 0.0 {
                // Frappée d'en haut : elle ne recule pas
                self.wound(id, at + at.normalize_or_zero() * block, player, damage);
                if let Some(c) = self.get_mut(id) {
                    c.push = Vec3::ZERO;
                }
            }
        }
    }

    /// Les meurtres d'habitants depuis le dernier appel, à annoncer dans le chat
    pub fn take_murders(&mut self) -> Vec<Murder> {
        std::mem::take(&mut self.murders)
    }

    /// Les coups portés aux habitants depuis le dernier appel, à signaler à leur auteur
    pub fn take_assaults(&mut self) -> Vec<Assault> {
        std::mem::take(&mut self.assaults)
    }

    /// Le joueur de clé `player` est recherché par les gardes du troupeau `herd`
    pub(crate) fn is_wanted(&self, player: PlayerId, herd: u64) -> bool {
        self.wanted.iter().any(|w| w.0 == player && w.1 == herd)
    }

    /// Dépèce la bête morte `id` (encore à terre) : elle disparaît, et renvoie son espèce (rang
    /// dans le registre) et ses pieds, où tombe son butin. `None` si elle n'existe pas ou vit encore.
    pub fn skin(&mut self, id: CreatureId) -> Option<(usize, Vec3)> {
        let &index = self.id_index.get(&id)?;
        if self.creatures[index].is_alive() {
            return None;
        }
        let c = self.swap_remove_creature(index);
        Some((c.species, c.position))
    }

    /// Bêtes vivantes de l'espèce de la créature de rang `index` autour d'elle, elle comprise
    pub(in crate::creatures) fn pack_count(&self, index: usize) -> usize {
        let c = &self.creatures[index];
        let radius = PACK_RADIUS * self.geometry.block_height as f32;
        self.iter_near(c.position, radius).filter(|o| o.is_alive() && o.species == c.species).count()
    }

    /// Coup de `damage` sur la créature `id`, porté depuis `from` (par un joueur ou par un
    /// prédateur). Renvoie `Some(vrai)` s'il l'a tuée, `None` si elle n'existe pas ou est déjà morte.
    pub(in crate::creatures) fn strike(
        &mut self,
        id: CreatureId,
        from: Vec3,
        damage: f32,
        kind: DamageKind,
        pierce: f32,
        by_player: bool,
    ) -> Option<bool> {
        let &index = self.id_index.get(&id)?;
        if !self.creatures[index].is_alive() {
            return None;
        }
        let damage = damage * self.mitigation(index, kind, pierce);
        let species = self.creatures[index].species;
        let attack = self.registry.get(species).and_then(|s| s.attack.as_ref());
        let fights_back = by_player && attack.is_some_and(|a| a.mode != AttackMode::Pack || self.pack_count(index) >= a.pack_size as usize);
        if fights_back && attack.is_some_and(|a| a.mode == AttackMode::Pack) {
            // Toute la meute prend la défense de la bête frappée
            let (position, radius) = (self.creatures[index].position, PACK_RADIUS * self.geometry.block_height as f32);
            for other in
                self.creatures.iter_mut().filter(|o| o.is_alive() && o.species == species && o.position.distance(position) <= radius)
            {
                other.anger = ANGER_TIME;
            }
        }

        if self.registry.get(species).and_then(|s| s.obstacle).is_some_and(|o| o.invulnerable) {
            self.creatures[index].hurt = CREATURE_HURT_TIME;
            return Some(false);
        }
        let c = &mut self.creatures[index];
        // Le bouclier d'une compétence encaisse d'abord
        let absorbed = damage.min(c.shield).max(0.0);
        c.shield -= absorbed;
        let damage = damage - absorbed;
        // Une entité invoquée encaisse sans reculer ni fuir
        if c.summoner.is_some() {
            c.hurt = CREATURE_HURT_TIME;
            c.health -= damage;
            if c.health <= 0.0 {
                c.dead_for = Some(0.0);
                c.walking = false;
                c.hunting = false;
                return Some(true);
            }
            return Some(false);
        }
        let up = c.position.normalize_or_zero();
        let (east, north) = tangent_frame(up);
        let away = c.position - from;
        let away = (away - up * away.dot(up)).normalize_or_zero();
        // Frappée d'aplomb : elle recule droit devant elle
        let away = if away == Vec3::ZERO { north * c.yaw.cos() + east * c.yaw.sin() } else { away };
        c.push = away * KNOCKBACK_SPEED;
        c.vertical_speed = c.vertical_speed.max(KNOCKBACK_HOP);
        c.hurt = CREATURE_HURT_TIME;
        c.health -= damage;
        c.sleeping = false;
        if c.health <= 0.0 {
            c.dead_for = Some(0.0);
            c.walking = false;
            c.hunting = false;
            return Some(true);
        }
        if fights_back {
            c.anger = ANGER_TIME;
        } else {
            c.panic = PANIC_TIME;
            c.panic_speed = PANIC_SPEED;
            c.walking = true;
            c.hunting = false;
            c.pace = 1.0;
            c.charge = Charge::Idle;
            c.target_yaw = away.dot(east).atan2(away.dot(north)).rem_euclid(TAU);
        }
        if !fights_back {
            // Les bêtes de son troupeau s'affolent avec elle
            let (herd, center) = (c.herd, c.position);
            self.alarm_herd(id, herd, center, from);
        }
        Some(false)
    }

    /// Les bêtes du troupeau `herd` proches de `center` (sauf la victime `victim`) s'enfuient loin
    /// de l'attaquant en `from`, sans prendre de coup : fuite courte et modérée
    pub(in crate::creatures) fn alarm_herd(&mut self, victim: CreatureId, herd: u64, center: Vec3, from: Vec3) {
        let radius = ALARM_RADIUS_BLOCKS * self.geometry.block_height as f32;
        let registry = &self.registry;
        for c in &mut self.creatures {
            if c.id == victim || c.herd != herd || !c.is_alive() || c.hidden || c.position.distance(center) > radius {
                continue;
            }
            if c.anger > 0.0 && registry.get(c.species).is_some_and(|s| s.attack.is_some()) {
                continue;
            }
            // Déjà en fuite plus longue (frappée elle-même, ou déjà alertée) : elle la garde
            if c.panic >= ALARM_TIME {
                continue;
            }
            let up = c.position.normalize_or_zero();
            let (east, north) = tangent_frame(up);
            let away = c.position - from;
            let away = (away - up * away.dot(up)).normalize_or_zero();
            if away != Vec3::ZERO {
                let jitter = self.rng.gen_range(-0.35..0.35);
                c.target_yaw = (away.dot(east).atan2(away.dot(north)) + jitter).rem_euclid(TAU);
            }
            c.panic = ALARM_TIME;
            c.panic_speed = ALARM_SPEED;
            c.walking = true;
        }
    }

    /// Les bêtes agressives choisissent leur cible, s'en approchent et frappent celles à portée.
    /// Renvoie les coups portés aux joueurs ; ceux portés aux proies sont appliqués ici.
    pub(in crate::creatures) fn hunt(&mut self, dt: f32, players: &[Vec3], keys: &[PlayerId], hidden: &[bool]) -> Vec<PlayerHit> {
        let block = self.geometry.block_height as f32;
        for w in &mut self.wanted {
            w.2 -= dt;
        }
        self.wanted.retain(|w| w.2 > 0.0);
        // Identifiant, espèce, pieds, vivante et visible, en chasse, apprivoisée, invoquée
        let snapshot: Vec<(CreatureId, usize, Vec3, bool, bool, bool, bool)> = self
            .creatures
            .iter()
            .map(|c| (c.id, c.species, c.position, c.is_alive() && !c.hidden, c.hunting, c.tamed, c.summoner.is_some()))
            .collect();
        let mut player_hits = Vec::new();
        let mut blasts = Vec::new();
        let mut spawns: Vec<(herocraft_common::BurstSpawn, Vec3, PlayerId)> = Vec::new();
        let mut launches: Vec<Launch> = Vec::new();
        // Les aimants (Piège Magnétique) tirent à eux les ennemis proches
        let magnets: Vec<(CreatureId, Vec3, f32, f32, bool)> = self
            .creatures
            .iter()
            .filter(|c| c.is_alive() && c.appearing <= 0.0)
            .filter_map(|c| {
                self.registry.get(c.species)?.magnet.map(|m| (c.id, c.position, m.radius * block, m.speed, c.summoner.is_some()))
            })
            .collect();
        for &(magnet, at, radius, speed, allied) in &magnets {
            for c in self.creatures.iter_mut().filter(|c| c.is_alive() && c.id != magnet) {
                let foe = if allied { !c.tamed } else { c.summoner.is_some() };
                let to = at - c.position;
                let up = c.position.normalize_or_zero();
                let flat = to - up * to.dot(up);
                let distance = flat.length();
                if foe && distance <= radius && distance > 0.3 * block {
                    c.push = flat / distance * speed * (distance / radius).clamp(0.3, 1.0);
                }
            }
        }
        // Coups portés aux proies : proie, d'où, dégâts, rang du prédateur
        let mut bites = Vec::new();
        // Pertes de sang de l'instant : qui, combien
        let mut bleeding = Vec::new();
        // Ennemis qu'un piège fait saigner : qui, par seconde, combien de temps
        let mut cuts = Vec::new();
        // Ennemis immobilisés par un piège, et pour combien de temps
        let mut stuns = Vec::new();
        let Self { creatures, registry, prey_table, rng, wanted, shots, .. } = self;
        for (index, c) in creatures.iter_mut().enumerate() {
            if c.bleed_left > 0.0 && c.is_alive() {
                c.bleed_left -= dt;
                c.bleed_next -= dt;
                if c.bleed_next <= 0.0 {
                    c.bleed_next += 1.0;
                    bleeding.push((c.id, c.bleed));
                }
            }
            c.stun = (c.stun - dt).max(0.0);
            c.guard_broken = (c.guard_broken - dt).max(0.0);
            c.blind = (c.blind - dt).max(0.0);
            c.shreds.retain_mut(|s| {
                s.1 -= dt;
                s.1 > 0.0
            });
            if let Some(t) = c.taunted.as_mut() {
                t.1 -= dt;
            }
            c.taunted = c.taunted.filter(|t| t.1 > 0.0);
            c.slow_time = (c.slow_time - dt).max(0.0);
            if c.slow_time <= 0.0 {
                c.slow = 0.0;
            }
            c.haste_time = (c.haste_time - dt).max(0.0);
            if c.haste_time <= 0.0 {
                c.haste = 0.0;
            }
            c.shield_time = (c.shield_time - dt).max(0.0);
            if c.shield_time <= 0.0 {
                c.shield = 0.0;
            }
            // Étourdie, elle ne frappe pas ; pressée, elle recharge plus vite
            c.attack_cooldown = (c.attack_cooldown - dt * (1.0 + c.haste)).max(c.stun);
            c.striking = (c.striking - dt).max(0.0);
            c.anger = (c.anger - dt).max(0.0);
            c.sated = (c.sated - dt).max(0.0);
            // Un piège déclenché ne fait plus rien
            if let Some(t) = c.vanish.as_mut() {
                *t -= dt;
                c.hunting = false;
                continue;
            }
            // Une entité invoquée ne fait rien avant d'être en place
            if c.appearing > 0.0 {
                c.appearing = (c.appearing - dt).max(0.0);
                c.hunting = false;
                c.walking = false;
                continue;
            }
            let Some(species) = registry.get(c.species) else { continue };
            let Some(attack) = &species.attack else { continue };
            // Endormie, elle ne chasse pas, sauf si un coup l'a réveillée en colère
            if !c.is_alive() || c.hidden || c.panic > 0.0 || (c.sleeping && c.anger <= 0.0) {
                c.hunting = false;
                continue;
            }
            // Revenue du bout de sa laisse : elle regagne son poste sans chercher querelle
            let leashed = attack.engage.is_some() || attack.leash.is_some();
            if leashed && c.calm > 0.0 {
                c.calm = (c.calm - dt).max(0.0);
                c.stop_hunting(rng);
                continue;
            }
            c.sleeping = false;
            let (mut kin, mut alerted) = (0, false);
            for &(id, kind, position, alive, hunting, _, _) in &snapshot {
                if alive && kind == c.species && position.distance(c.position) <= PACK_RADIUS * block {
                    kin += 1;
                    alerted |= hunting && id != c.id;
                }
            }
            // Provoquée, elle est aussi en colère
            let angry = c.anger > 0.0 || c.taunted.is_some();
            let pack_mode = attack.mode == AttackMode::Pack;
            if (pack_mode && kin < attack.pack_size as usize) || (attack.provoked_only && !angry) {
                c.stop_hunting(rng);
                continue;
            }

            // La cible la plus proche à portée de vue : un joueur, ou une proie s'il a faim
            let range = attack.sight * block * if c.hunting || angry || (pack_mode && alerted) { PURSUIT_FACTOR } else { 1.0 };
            // Aveuglée, elle ne voit plus qu'à quelques pas
            let range = if c.blind > 0.0 { range.min(BLIND_SIGHT * block) } else { range };
            // Une bête tenue en laisse ne prend pour cible que ce qui l'approche (`engage`), mais
            // ne lâche pas celle qu'elle poursuit déjà
            let engage = attack.engage.map_or(range, |e| e * block);
            let quarry = c.quarry.filter(|_| c.hunting && leashed);
            let mut target: Option<(Target, Vec3, f32)> = None;
            let mut kept: Option<(Target, Vec3, f32)> = None;
            let mut consider = |candidate: Target, position: Vec3| {
                let distance = position.distance(c.position);
                if quarry == Some(candidate) && distance <= range {
                    kept = Some((candidate, position, distance));
                } else if distance <= range.min(engage) && target.is_none_or(|(_, _, best)| distance < best) {
                    target = Some((candidate, position, distance));
                }
            };
            let summoned = c.summoner.is_some();
            for (k, &player) in players.iter().enumerate() {
                // Une invocation ne s'en prend jamais aux joueurs
                if summoned {
                    break;
                }
                let key = keys.get(k).copied().unwrap_or(PlayerId(0));
                // Invisible, il passe sous son nez
                if hidden.get(k).copied().unwrap_or(false) {
                    continue;
                }
                // Un humanoïde (garde, voyageur armé) ne s'en prend qu'au joueur qui a frappé l'un des
                // siens (`wanted`), jamais à son voisin ; une bête en colère, à tous
                if attack.hunts_players || (angry && !species.humanoid) || wanted.iter().any(|w| w.0 == key && w.1 == c.herd) {
                    consider(Target::Player(k), player);
                }
            }
            if c.sated <= 0.0 && !angry {
                for &(id, kind, position, alive, _, tamed, _) in &snapshot {
                    if alive && prey_table[c.species].contains(&kind) && !(summoned && tamed) {
                        consider(Target::Creature(id), position);
                    }
                }
            }
            // Une invocation s'en prend aux bêtes agressives ; une bête agressive, aux invocations
            let hostile = |kind: usize| registry.get(kind).and_then(|s| s.attack.as_ref()).is_some_and(|a| a.hunts_players);
            for &(id, kind, position, alive, _, tamed, ally) in &snapshot {
                let foe = if summoned { !tamed && hostile(kind) } else { attack.hunts_players && ally };
                if alive && foe && id != c.id {
                    consider(Target::Creature(id), position);
                }
            }
            // Une invocation qui provoque (`taunt`) attire à elle les bêtes agressives proches
            let taunter = (attack.hunts_players && !summoned)
                .then(|| {
                    snapshot
                        .iter()
                        .filter(|e| e.3 && e.6)
                        .filter_map(|e| {
                            let reach = registry.get(e.1)?.taunt? * block;
                            let distance = e.2.distance(c.position);
                            (distance <= reach).then_some((Target::Creature(e.0), e.2, distance))
                        })
                        .min_by(|a, b| a.2.total_cmp(&b.2))
                })
                .flatten();
            // Provoquée par un joueur (compétence) : c'est lui qu'elle poursuit, où qu'il soit
            let provoker = c.taunted.filter(|_| !summoned).and_then(|(key, _)| {
                let k = (0..players.len()).find(|&k| keys.get(k).copied().unwrap_or(PlayerId(0)) == key)?;
                (!hidden.get(k).copied().unwrap_or(false)).then(|| (Target::Player(k), players[k], players[k].distance(c.position)))
            });
            let Some((target, goal, _)) = provoker.or(taunter).or(kept).or(target) else {
                c.stop_hunting(rng);
                c.quarry = None;
                c.chase_from = None;
                continue;
            };
            if leashed {
                let from = *c.chase_from.get_or_insert(c.position);
                if attack.leash.is_some_and(|l| c.position.distance(from) > l * block) {
                    // Trop loin de là où elle a commencé : elle lâche et y revient
                    c.stop_hunting(rng);
                    c.quarry = None;
                    c.chase_from = None;
                    c.calm = CALM_TIME;
                    continue;
                }
                c.quarry = Some(target);
            }
            c.hunting = true;

            let up = c.position.normalize_or_zero();
            let (east, north) = tangent_frame(up);
            let yaw_to = |v: Vec3| v.dot(east).atan2(v.dot(north)).rem_euclid(TAU);
            let to = goal - c.position;
            let flat = to - up * to.dot(up);
            let flat_distance = flat.length() / block;
            let toward = yaw_to(flat);
            let in_reach =
                flat_distance <= species.body.half_length + attack.reach + TARGET_RADIUS && (to.dot(up) / block).abs() <= MAX_STRIKE_HEIGHT;
            // Trop loin pour frapper, assez près pour tirer
            let shot = attack.shot.as_ref().filter(|s| !in_reach && flat_distance <= s.range);
            let mut strikes = false;
            match attack.mode {
                AttackMode::Charge => {
                    c.charge = match c.charge {
                        Charge::Idle if in_reach => {
                            // Au contact, elle frappe sans prendre d'élan
                            c.walking = false;
                            c.target_yaw = toward;
                            strikes = angle_between(c.yaw, toward).abs() < STRIKE_ANGLE;
                            Charge::Idle
                        }
                        Charge::Idle => {
                            c.walking = false;
                            c.target_yaw = toward;
                            Charge::Aiming(CHARGE_AIM)
                        }
                        Charge::Aiming(t) => {
                            c.walking = false;
                            c.target_yaw = toward;
                            if t > dt { Charge::Aiming(t - dt) } else { Charge::Running(CHARGE_RUN) }
                        }
                        // Lancée, elle ne corrige plus son cap
                        Charge::Running(t) if in_reach && c.attack_cooldown <= 0.0 => {
                            strikes = true;
                            Charge::Resting(CHARGE_REST + t.min(0.0))
                        }
                        Charge::Running(t) => {
                            c.walking = true;
                            c.pace = attack.chase_speed;
                            if t > dt { Charge::Running(t - dt) } else { Charge::Resting(CHARGE_REST) }
                        }
                        Charge::Resting(t) => {
                            c.walking = false;
                            c.pace = 1.0;
                            if t > dt { Charge::Resting(t - dt) } else { Charge::Idle }
                        }
                    };
                    if matches!(c.charge, Charge::Resting(_)) {
                        c.walking = false;
                    }
                }
                // Un piège se déclenche dès qu'on marche dessus, de quelque côté que ce soit
                AttackMode::Solo | AttackMode::Pack if attack.burst.is_some() => {
                    c.walking = false;
                    strikes = in_reach;
                }
                AttackMode::Solo | AttackMode::Pack => {
                    if in_reach || shot.is_some() {
                        c.walking = false;
                        c.target_yaw = toward;
                        strikes = angle_between(c.yaw, toward).abs() < STRIKE_ANGLE;
                    } else {
                        c.walking = true;
                        c.pace = attack.chase_speed;
                        c.target_yaw = if pack_mode && flat_distance > FLANK_DISTANCE {
                            // Chaque bête de la meute vise son propre côté de la cible
                            let angle = (c.id.0 as f32 * 2.399_963).rem_euclid(TAU);
                            let (goal_east, goal_north) = tangent_frame(goal.normalize_or_zero());
                            yaw_to(goal + (goal_north * angle.cos() + goal_east * angle.sin()) * FLANK_OFFSET * block - c.position)
                        } else {
                            toward
                        };
                    }
                }
            }
            if strikes && c.attack_cooldown <= 0.0 {
                c.attack_cooldown = attack.cooldown;
                // Le temps d'un cycle de son animation d'attaque
                c.striking = species.model.animations.get("attaque").map_or(STRIKE_ANIMATION, |a| a.cycle);
                if let Some(burst) = &attack.burst {
                    // Il explose sur tout ennemi proche, puis disparaît le temps de son animation
                    let reach = burst.radius * block;
                    for &(id, _, position, alive, _, tamed, ally) in &snapshot {
                        let foe = if summoned { !tamed } else { ally };
                        if alive && foe && id != c.id && position.distance(c.position) <= reach {
                            blasts.push((id, c.position, attack.damage, attack.kind));
                            if burst.stun > 0.0 {
                                stuns.push((id, burst.stun));
                            }
                            if burst.bleed > 0.0 && burst.bleed_seconds > 0.0 {
                                cuts.push((id, burst.bleed, burst.bleed_seconds));
                            }
                        }
                    }
                    if !summoned {
                        for (player, feet) in players.iter().enumerate() {
                            if feet.distance(c.position) <= reach {
                                player_hits.push(PlayerHit {
                                    player,
                                    creature_id: c.id,
                                    species: c.species,
                                    damage: attack.damage,
                                    kind: attack.kind,
                                });
                            }
                        }
                    }
                    if let (Some(spawn), Some(summoner)) = (&burst.spawn, c.summoner) {
                        spawns.push((spawn.clone(), c.position, summoner));
                    }
                    shots.push(CreatureShotEvent { creature_id: c.id, species: c.species as u32, from: c.position, to: c.position });
                    c.vanish = Some(c.striking.max(0.1));
                    continue;
                }
                if let Some(shot) = shot {
                    let from = c.position + up * shot.height * block;
                    let aim = goal + up * TARGET_RADIUS * block;
                    shots.push(CreatureShotEvent { creature_id: c.id, species: c.species as u32, from, to: aim });
                    let homing = match target {
                        Target::Player(k) => projectiles::Homing::Player(keys.get(k).copied().unwrap_or(PlayerId(0))),
                        Target::Creature(id) => projectiles::Homing::Creature(id),
                    };
                    launches.push((c.id, c.species, summoned, from, aim, Some(homing), shot.damage.unwrap_or(attack.damage), attack.kind));
                    continue;
                }
                // Un petit bond vers la cible
                if species.walk_speed > 0.0 {
                    c.push += flat.normalize_or_zero() * LUNGE_SPEED;
                    if c.vertical_speed == 0.0 {
                        c.vertical_speed = LUNGE_HOP;
                    }
                }
                match target {
                    Target::Player(player) => player_hits.push(PlayerHit {
                        player,
                        creature_id: c.id,
                        species: c.species,
                        damage: attack.damage,
                        kind: attack.kind,
                    }),
                    Target::Creature(prey) => bites.push((prey, c.position, attack.damage, attack.kind, index)),
                }
            }
        }
        for (id, from, damage, kind) in blasts {
            self.strike(id, from, damage, kind, 0.0, false);
        }
        for (shooter, species, allied, from, aim, homing, damage, kind) in launches {
            let Some(shot) = self.registry.get(species).and_then(|s| s.attack.as_ref()).and_then(|a| a.shot.clone()) else { continue };
            self.launch_creature_shot(shooter, species, allied, from, aim, homing, &shot, damage, kind);
        }
        // Ce que les pièges déclenchés font apparaître, en cercle serré autour d'eux
        for (spawn, at, summoner) in spawns {
            let Some(kind) = self.registry.find(&spawn.species) else { continue };
            let (east, north) = tangent_frame(at.normalize_or_zero());
            for k in 0..spawn.count.max(1) {
                let angle = TAU * k as f32 / spawn.count.max(1) as f32;
                let spot = at + (north * angle.cos() + east * angle.sin()) * SPAWN_RING * block;
                let id = self.summon(kind, spot, angle, summoner);
                self.spawned.push((summoner, id, spawn.seconds));
            }
        }
        for (id, duration) in stuns {
            self.stun(id, duration);
        }
        for (id, per_second, seconds) in cuts {
            if let Some(c) = self.get_mut(id).filter(|c| c.is_alive()) {
                (c.bleed, c.bleed_left, c.bleed_next) = (per_second, seconds, 1.0);
            }
        }
        for (id, damage) in bleeding {
            self.bleed_out(id, damage);
        }
        for (prey, from, damage, kind, hunter) in bites {
            // Un garde reste sur le qui-vive ; une bête repue laisse les proies un moment
            let defends = self
                .registry
                .get(self.creatures[hunter].species)
                .and_then(|s| s.attack.as_ref())
                .is_some_and(|a| a.defends_herd || !a.hunts_players);
            let attacker = self.creatures[hunter].id;
            if self.strike(prey, from, damage, kind, 0.0, false) == Some(true)
                && !defends
                && let Some(c) = self.get_mut(attacker)
            {
                c.sated = SATED_TIME;
            }
            // Un mur incandescent brûle qui le frappe
            let thorns = self.get(prey).and_then(|c| self.registry.get(c.species)).and_then(|s| s.obstacle).and_then(|o| o.thorns);
            if let Some(thorns) = thorns {
                let at = self.get(prey).map_or(from, |c| c.position);
                self.strike(attacker, at, thorns.damage, DamageKind::Magical, 0.0, false);
                if thorns.burn > 0.0
                    && thorns.seconds > 0.0
                    && let Some(c) = self.get_mut(attacker).filter(|c| c.is_alive())
                {
                    (c.bleed, c.bleed_left, c.bleed_next) = (thorns.burn, thorns.seconds, 1.0);
                }
            }
        }
        player_hits
    }
}
