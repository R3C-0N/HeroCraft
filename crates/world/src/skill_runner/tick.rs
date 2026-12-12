use super::effects::{missing_health, teleport_spot};
use super::*;

impl SkillRunner {
    /// Avance de `dt` secondes : recharges, frappes arrivées à leur impact, effets qui durent
    pub fn tick(&mut self, dt: f32, catalog: &SkillCatalog, creatures: &mut CreatureWorld, players: &mut dyn SkillPlayers) -> SkillTick {
        let mut out = SkillTick::default();
        self.tick_weapons(dt);
        for left in self.cooldowns.values_mut() {
            *left -= dt;
        }
        self.cooldowns.retain(|_, left| *left > 0.0);
        for form in &mut self.forms {
            form.2 -= dt;
        }
        self.forms.retain(|f| f.2 > 0.0);
        for mark in &mut self.marks {
            mark.3 -= dt;
        }
        self.marks.retain(|m| m.3 > 0.0);
        for link in &mut self.links {
            link.left -= dt;
        }
        self.links.retain(|l| l.left > 0.0);
        for immunity in &mut self.immunities {
            immunity.left -= dt;
        }
        self.immunities.retain(|i| i.left > 0.0);
        // Une garde qui se ferme sans avoir rien paré : la recharge de sa compétence s'allonge
        for g in &mut self.guards {
            g.left -= dt;
        }
        let (closed, open): (Vec<Guarding>, Vec<Guarding>) = std::mem::take(&mut self.guards).into_iter().partition(|g| g.left <= 0.0);
        self.guards = open;
        for g in closed.into_iter().filter(|g| g.parried == 0 && !g.creative && g.guard.miss_factor() > 1.0) {
            let Some(cooldown) = catalog.get(&g.skill).and_then(|d| d.cast.as_ref()).map(|c| c.cooldown.at(g.rank)) else { continue };
            let extra = cooldown * (g.guard.miss_factor() - 1.0);
            if extra > 0.0 {
                *self.cooldowns.entry((g.player, g.skill.clone())).or_insert(0.0) += extra;
                out.missed.push((g.player, g.skill, extra));
            }
        }
        for buff in &mut self.buffs {
            buff.left -= dt;
            if buff.scaled
                && let Some(stats) = players.stats_mut(buff.player)
            {
                buff.scale = missing_health(stats);
            }
            // Régénération : des points de vie rendus chaque instant
            let regenerates = matches!(buff.stat, BuffStat::Regeneration | BuffStat::ManaRegen | BuffStat::StaminaRegen);
            if regenerates
                && buff.value > 0.0
                && let Some(stats) = players.stats_mut(buff.player)
            {
                match buff.stat {
                    BuffStat::Regeneration => stats.hp = (stats.hp + buff.value * REGENERATION_HP * dt).min(stats.max_hp),
                    BuffStat::ManaRegen => stats.mana = (stats.mana + buff.value * REGENERATION_MANA * dt).min(stats.max_mana),
                    _ => stats.stamina = (stats.stamina + buff.value * REGENERATION_STAMINA * dt).min(stats.max_stamina),
                }
                out.changed.push(buff.player);
            }
        }
        self.buffs.retain(|b| b.left > 0.0);
        // Ce que les pièges ont fait apparaître (mines de l'Éradication Ciblée) disparaît à son heure
        for (caster, id, seconds) in creatures.take_spawned() {
            let species = creatures
                .creatures()
                .iter()
                .find(|c| c.id == id)
                .and_then(|c| creatures.registry().get(c.species))
                .map(|s| s.id.clone())
                .unwrap_or_default();
            self.summoned.push(Summoned { caster, species, id, left: Some(seconds), on_end: Vec::new(), rank: 1, advance: None });
        }
        // Les murs qui avancent glissent droit devant, en repoussant les ennemis
        let block = creatures.block_size();
        for s in &mut self.summoned {
            let Some((dir, left, speed)) = &mut s.advance else { continue };
            let step = (*speed * dt).min(*left);
            *left -= step;
            creatures.slide(s.id, *dir * step * block);
            if let Some(at) = creatures.creatures().iter().find(|c| c.id == s.id).map(|c| c.position) {
                let ahead: Vec<CreatureId> = creatures
                    .creatures()
                    .iter()
                    .filter(|c| c.is_alive() && !c.tamed && c.summoner.is_none())
                    .filter(|c| {
                        let off = c.position - at;
                        let t = off.dot(*dir) / block;
                        (-0.5..=ADVANCE_REACH).contains(&t) && (off - *dir * off.dot(*dir)).length() / block <= ADVANCE_HALF_WIDTH
                    })
                    .map(|c| c.id)
                    .collect();
                for id in ahead {
                    let from = creatures.creatures().iter().find(|c| c.id == id).map_or(at, |c| c.position) - *dir * block;
                    creatures.shove(id, from, (*speed * 1.5).max(4.0));
                }
            }
            if *left <= 0.0 {
                s.advance = None;
            }
        }
        // Les invocations détruites sont oubliées ; celles dont la durée est passée disparaissent
        let alive: std::collections::HashSet<CreatureId> = creatures.creatures().iter().filter(|c| c.is_alive()).map(|c| c.id).collect();
        let mut ended = Vec::new();
        self.summoned.retain_mut(|s| {
            if !alive.contains(&s.id) {
                creatures.dismiss(s.id);
                return false;
            }
            if let Some(left) = &mut s.left {
                *left -= dt;
                if *left <= 0.0 {
                    creatures.dismiss(s.id);
                    ended.push((s.caster, s.rank, std::mem::take(&mut s.on_end)));
                    return false;
                }
            }
            true
        });
        for (caster, rank, effects) in ended {
            for entry in &effects {
                self.apply_to_player(entry, caster, rank, 1.0, "", caster, players);
            }
            if !effects.is_empty() {
                out.changed.push(caster);
            }
        }

        // Les défenses contre les tirs s'usent ; le monde des créatures les apprend
        for g in &mut self.wards {
            g.left -= dt;
        }
        self.wards.retain(|g| g.left > 0.0);
        let mut guards: Vec<crate::PlayerGuard> = Vec::new();
        for g in &self.wards {
            let at = match guards.iter().position(|o| o.key == g.player) {
                Some(i) => i,
                None => {
                    guards.push(crate::PlayerGuard { key: g.player, front: None, deflect: None });
                    guards.len() - 1
                }
            };
            guards[at].front = guards[at].front.or(g.front);
            guards[at].deflect = match (guards[at].deflect, g.deflect) {
                (Some(herocraft_common::ProjectileSize::Large), _) | (_, Some(herocraft_common::ProjectileSize::Large)) => {
                    Some(herocraft_common::ProjectileSize::Large)
                }
                (a, b) => a.or(b),
            };
        }
        creatures.set_guards(guards);
        // Les tirs en vol ont touché ou se sont arrêtés
        for contact in creatures.take_contacts() {
            match contact {
                crate::SkillContact::Hit { tag, creature, at } => {
                    let Some(flight) = self.flights.get_mut(&tag) else { continue };
                    flight.hits += 1;
                    let (p, factor, first) = (flight.pending.clone(), flight.damage_factor, flight.hits == 1);
                    if let Some(impact) = self.touch(catalog, &p, creature, at, factor, first, creatures, players, &mut out.changed) {
                        out.impacts.push(impact);
                    }
                }
                crate::SkillContact::Over { tag, .. } => {
                    let Some(flight) = self.flights.remove(&tag) else { continue };
                    let p = flight.pending;
                    // Perdu sans rien toucher : ce que la compétence fait quand elle manque
                    if flight.hits == 0
                        && let Some(cast) = catalog.get(&p.skill).and_then(|d| d.cast.as_ref())
                    {
                        for entry in &cast.on_miss {
                            self.apply_to_player(entry, p.caster, p.rank, p.power, &p.skill, p.caster, players);
                            out.changed.push(p.caster);
                        }
                    }
                }
            }
        }

        for p in &mut self.pending {
            p.left -= dt;
        }
        let (ready, waiting): (Vec<Pending>, Vec<Pending>) = std::mem::take(&mut self.pending).into_iter().partition(|p| p.left <= 0.0);
        self.pending = waiting;
        for p in ready {
            if let Some(impact) = self.strike(catalog, &p, creatures, players, &mut out.changed) {
                out.impacts.push(impact);
            }
        }

        for d in &mut self.delayed {
            d.left -= dt;
        }
        let (ready, waiting): (Vec<Delayed>, Vec<Delayed>) = std::mem::take(&mut self.delayed).into_iter().partition(|d| d.left <= 0.0);
        self.delayed = waiting;
        for d in ready {
            match d.what {
                Later::Teleport => self.teleport(catalog, &d, creatures, players),
                Later::FollowUp => {
                    if let Some(impact) = self.follow_up(catalog, &d, creatures, players, &mut out.changed) {
                        out.impacts.push(impact);
                    }
                }
            }
        }
        out.moves = std::mem::take(&mut self.moves);

        self.pulse_zones(dt, catalog, creatures, players, &mut out.changed);

        let block = creatures.block_size();
        let mut finished = Vec::new();
        let mut fell = Vec::new();
        for (i, o) in self.over_time.iter_mut().enumerate() {
            o.left -= dt;
            o.next -= dt;
            while o.next <= 0.0 && o.left > -OVER_TIME_STEP {
                o.next += OVER_TIME_STEP;
                let amount = o.per_second * OVER_TIME_STEP;
                match o.target {
                    SkillTarget::Creature(id) if amount < 0.0 => {
                        // Un saignement s'aggrave quand la bête bouge
                        let now = creatures.creatures().iter().find(|c| c.id == id).map(|c| c.position);
                        let moved = matches!((o.last, now), (Some(a), Some(b)) if a.distance(b) > 0.3 * block);
                        o.last = now;
                        let amount = if moved { amount * o.moving } else { amount };
                        let from = players.feet(o.caster).unwrap_or_else(|| {
                            creatures.creatures().iter().find(|c| c.id == id).map_or(Vec3::ZERO, |c| c.position + Vec3::ONE * block)
                        });
                        creatures.wound_with(id, from, o.caster, -amount, o.kind, 0.0);
                    }
                    SkillTarget::Creature(_) => {}
                    SkillTarget::Player(id) => {
                        if let Some(stats) = players.stats_mut(id) {
                            if amount > 0.0 {
                                stats.hp = (stats.hp + amount).min(stats.max_hp);
                            } else if stats.hp > 0.0 && stats.take_damage(-amount) {
                                fell.push(id);
                            }
                            out.changed.push(id);
                        }
                    }
                }
            }
            if o.left <= 0.0 {
                finished.push(i);
            }
        }
        for i in finished.into_iter().rev() {
            self.over_time.swap_remove(i);
        }
        // Tombé d'un saignement : un effet à la mort le sauve, sinon il meurt
        fell.dedup();
        for id in fell {
            match self.last_stand(id, creatures, players) {
                Some(impact) => out.impacts.push(impact),
                None => out.died.push(id),
            }
        }
        out.changed.sort_unstable();
        out.changed.dedup();
        out
    }

    /// La frappe du lancement `p` : zone posée devant le lanceur, effets sur chaque cible
    pub(in crate::skill_runner) fn strike(
        &mut self,
        catalog: &SkillCatalog,
        p: &Pending,
        creatures: &mut CreatureWorld,
        players: &mut dyn SkillPlayers,
        changed: &mut Vec<PlayerId>,
    ) -> Option<SkillImpact> {
        let def = catalog.get(&p.skill)?;
        let cast = def.cast.as_ref()?;
        let feet = players.feet(p.caster)?;
        let block = creatures.block_size();
        let reach = 1.0 + self.buff(p.caster, BuffStat::Range);
        // Un tir à tête chercheuse se pose sur la bête marquée la plus proche du point visé
        let mut aimed = p.aimed;
        if cast.homing {
            let target = aimed.unwrap_or(feet + p.aim * 12.0 * block);
            let range = match &cast.area {
                herocraft_common::skills::Area::Circle { distance, .. } => distance.at(p.rank) * reach * block,
                _ => f32::MAX,
            };
            let marked: Vec<CreatureId> = self.marks.iter().filter(|m| m.0 == p.caster).map(|m| m.1).collect();
            aimed = creatures
                .creatures()
                .iter()
                .filter(|c| c.is_alive() && marked.contains(&c.id) && c.position.distance(feet) <= range)
                .min_by(|a, b| a.position.distance(target).total_cmp(&b.position.distance(target)))
                .map(|c| c.position)
                .or(aimed);
        }
        let area = cast.area.place_scaled(p.rank, feet, p.aim, aimed, block, p.size, reach);
        let center = area.center(feet);
        let damage_factor = (1.0 + self.buff(p.caster, BuffStat::Damage)) * p.power;
        self.aims.insert(p.caster, p.aim);

        // Un vrai projectile : le tir part, ses touches viendront en vol
        if let Some(projectile) = &cast.projectile {
            let up = feet.normalize_or_zero();
            let from = feet + up * SHOT_HEIGHT * block;
            let (direction, range, radius) = match area {
                herocraft_common::skills::PlacedArea::Line { forward, length, half_width, .. } => {
                    (forward, length / block, half_width / block)
                }
                herocraft_common::skills::PlacedArea::Circle { center, .. } => {
                    let to = center + up * SHOT_HEIGHT * block - from;
                    (to.normalize_or_zero(), to.length() / block + 1.0, 0.5)
                }
                _ => (p.aim, 12.0, 0.5),
            };
            let tag = self.next_flight;
            self.next_flight += 1;
            let bounce = projectile.bounce.as_ref();
            creatures.launch_skill_shot(crate::SkillShot {
                caster: p.caster,
                tag,
                skill: p.skill.clone(),
                from,
                direction,
                speed: projectile.speed.at(p.rank),
                range,
                radius,
                pierce: projectile.pierce.at(p.rank),
                bounces: bounce.map_or(0, |b| b.count.at(p.rank).max(0.0).round() as u32),
                bounce_range: bounce.map_or(0.0, |b| b.range.at(p.rank)),
                through_terrain: projectile.through.contains(&herocraft_common::skills::Through::Terrain),
                through_obstacles: projectile.through.contains(&herocraft_common::skills::Through::Obstacles),
                size: projectile.size,
            });
            self.flights.insert(tag, Flight { pending: Pending { aimed, ..p.clone() }, hits: 0, damage_factor });
            for entry in &cast.self_effects {
                self.apply_to_player(entry, p.caster, p.rank, p.power, &p.skill, p.caster, players);
                changed.push(p.caster);
            }
            let summoned = self.summon(def.summons(), p, feet, center, &area, creatures);
            return Some(SkillImpact {
                caster: p.caster,
                skill: p.skill.clone(),
                rank: p.rank,
                center: from,
                creatures: Vec::new(),
                players: Vec::new(),
                summoned,
                parried: false,
                contact: false,
            });
        }

        // Dans une zone qui reste, les effets qui durent valent tant qu'on s'y trouve
        let staying: Vec<EffectEntry>;
        let effects = match &cast.zone {
            Some(zone) => {
                staying = cast.effects.iter().filter_map(|e| zone_entry(e, true)).collect();
                self.zones.push(Zone {
                    pending: Pending { aimed, crit: false, ..p.clone() },
                    feet,
                    follow: zone.follow,
                    left: zone.duration.at(p.rank),
                    next: ZONE_STEP,
                });
                &staying
            }
            None => &cast.effects,
        };
        let (mut touched_creatures, mut touched_players, creature_hits) =
            self.sweep(cast.targets, effects, p, feet, &area, damage_factor, creatures, players);
        changed.extend(&touched_players);
        for entry in &cast.self_effects {
            self.apply_to_player(entry, p.caster, p.rank, p.power, &p.skill, p.caster, players);
            changed.push(p.caster);
        }
        for g in self.guards.iter_mut().filter(|g| g.player == p.caster && g.skill == p.skill) {
            g.aim = p.aim;
        }
        let summoned = self.summon(def.summons(), p, feet, center, &area, creatures);
        touched_creatures.sort_unstable();
        touched_creatures.dedup();
        // Ce que la frappe déclenche : par ennemi touché, si elle manque, autour de ceux qu'elle tue
        let enemies: Vec<CreatureId> = touched_creatures.iter().copied().filter(|id| creature_hits.contains(&(*id, false))).collect();
        // Déplacements et seconde frappe : vers les ennemis de la zone, le plus proche d'abord
        let mut found: Vec<(CreatureId, f32)> = creature_hits
            .iter()
            .filter(|(_, tamed)| !tamed)
            .filter_map(|&(id, _)| creatures.creatures().iter().find(|c| c.id == id).map(|c| (id, c.position.distance(feet))))
            .collect();
        found.sort_by(|a, b| a.1.total_cmp(&b.1));
        let found: Vec<CreatureId> = found.into_iter().map(|f| f.0).collect();
        if let (Some(&first), Some(movement)) = (found.first(), cast.movement.as_ref()) {
            if let Some(teleport) = &movement.teleport {
                self.delayed.push(Delayed {
                    pending: p.clone(),
                    targets: vec![first],
                    left: teleport.delay.at(p.rank),
                    what: Later::Teleport,
                });
            }
            if let Some(grapple) = movement.grapple.as_ref().filter(|g| g.to == GrappleTo::Target)
                && let Some(to) = creatures.creatures().iter().find(|c| c.id == first).map(|c| c.position)
            {
                self.moves.push((p.caster, SkillMove::Pull { to, speed: grapple.speed.at(p.rank), stop: grapple.stop.at(p.rank) }));
            }
        }
        if let Some(follow) = cast.follow_up.as_ref().filter(|_| !found.is_empty()) {
            self.delayed.push(Delayed { pending: p.clone(), targets: found.clone(), left: follow.delay.at(p.rank), what: Later::FollowUp });
        }
        let triggered = if enemies.is_empty() { &cast.on_miss } else { &cast.on_hit };
        for _ in 0..enemies.len().max(1) {
            for entry in triggered {
                self.apply_to_player(entry, p.caster, p.rank, p.power, &p.skill, p.caster, players);
                changed.push(p.caster);
            }
        }
        let place = |creatures: &CreatureWorld, id: CreatureId| {
            creatures.creatures().iter().find(|c| c.id == id).map(|c| (c.position, c.is_alive()))
        };
        let spots: Vec<(Vec3, bool)> = enemies.iter().filter_map(|&id| place(creatures, id)).collect();
        if let Some(around) = &cast.on_kill {
            let corpses: Vec<Vec3> = spots.iter().filter(|s| !s.1).map(|s| s.0).collect();
            if !corpses.is_empty() {
                let (_, helped) = self.burst(around, p.caster, p.rank, &p.skill, &corpses, creatures, players);
                touched_players.extend(&helped);
                changed.extend(helped);
            }
        }
        let attacks = cast.effects.iter().any(|e| matches!(e.effect, Effect::Damage { .. }));
        // Une compétence de tir emporte la munition spéciale chargée
        if attacks
            && !enemies.is_empty()
            && cast.weapons.iter().any(|w| w.is_ranged())
            && let Some(special) = self.arsenal.take_special(p.caster)
        {
            self.apply_special(&special, p.caster, &enemies, creatures, players);
        }
        if attacks {
            let points: Vec<Vec3> = spots.iter().map(|s| s.0).collect();
            changed.extend(self.ride(p.caster, &points, creatures, players));
        }
        touched_players.sort_unstable();
        touched_players.dedup();
        Some(SkillImpact {
            caster: p.caster,
            skill: p.skill.clone(),
            rank: p.rank,
            center,
            creatures: touched_creatures,
            players: touched_players,
            summoned,
            parried: false,
            contact: false,
        })
    }

    /// Le tir en vol du lancement `p` touche la créature `id` au point `at` : ses effets sur elle,
    /// ce qu'une touche déclenche pour le lanceur, ce que fait sa mort
    pub(in crate::skill_runner) fn touch(
        &mut self,
        catalog: &SkillCatalog,
        p: &Pending,
        id: CreatureId,
        at: Vec3,
        damage_factor: f32,
        first: bool,
        creatures: &mut CreatureWorld,
        players: &mut dyn SkillPlayers,
        changed: &mut Vec<PlayerId>,
    ) -> Option<SkillImpact> {
        let cast = catalog.get(&p.skill)?.cast.as_ref()?;
        let feet = players.feet(p.caster).unwrap_or(at);
        if creatures.creatures().iter().find(|c| c.id == id)?.tamed {
            return None;
        }
        for entry in &cast.effects {
            if matches!(entry.to.unwrap_or(cast.targets), Targets::Enemies | Targets::All) {
                self.apply_to_creature(entry, p, id, feet, damage_factor, creatures);
            }
        }
        for entry in &cast.on_hit {
            self.apply_to_player(entry, p.caster, p.rank, p.power, &p.skill, p.caster, players);
            changed.push(p.caster);
        }
        // Le premier ennemi touché emporte le lanceur (téléportation, grappin) ; chacun reçoit la
        // seconde frappe
        if let (true, Some(movement)) = (first, cast.movement.as_ref()) {
            if let Some(teleport) = &movement.teleport {
                self.delayed.push(Delayed {
                    pending: p.clone(),
                    targets: vec![id],
                    left: teleport.delay.at(p.rank),
                    what: Later::Teleport,
                });
            }
            if let Some(grapple) = movement.grapple.as_ref().filter(|g| g.to == GrappleTo::Target)
                && let Some(to) = creatures.creatures().iter().find(|c| c.id == id).map(|c| c.position)
            {
                self.moves.push((p.caster, SkillMove::Pull { to, speed: grapple.speed.at(p.rank), stop: grapple.stop.at(p.rank) }));
            }
        }
        if let Some(follow) = &cast.follow_up {
            self.delayed.push(Delayed { pending: p.clone(), targets: vec![id], left: follow.delay.at(p.rank), what: Later::FollowUp });
        }
        let mut touched_players = Vec::new();
        let spot = creatures.creatures().iter().find(|c| c.id == id).map(|c| (c.position, c.is_alive()));
        if let (Some(around), Some((corpse, false))) = (&cast.on_kill, spot) {
            let (_, helped) = self.burst(around, p.caster, p.rank, &p.skill, &[corpse], creatures, players);
            touched_players.extend(&helped);
            changed.extend(helped);
        }
        let attacks = cast.effects.iter().any(|e| matches!(e.effect, Effect::Damage { .. }));
        // Le premier ennemi touché par un tir d'arme reçoit la munition spéciale chargée
        if attacks
            && first
            && cast.weapons.iter().any(|w| w.is_ranged())
            && let Some(special) = self.arsenal.take_special(p.caster)
        {
            self.apply_special(&special, p.caster, &[id], creatures, players);
        }
        if attacks {
            let points: Vec<Vec3> = spot.map(|s| s.0).into_iter().collect();
            changed.extend(self.ride(p.caster, &points, creatures, players));
        }
        Some(SkillImpact {
            caster: p.caster,
            skill: p.skill.clone(),
            rank: p.rank,
            center: at,
            creatures: vec![id],
            players: touched_players,
            summoned: Vec::new(),
            parried: false,
            contact: true,
        })
    }

    /// Téléporte le lanceur près de sa cible (`movement.teleport`), dans le repère de la cible vue
    /// de lui
    pub(in crate::skill_runner) fn teleport(
        &mut self,
        catalog: &SkillCatalog,
        d: &Delayed,
        creatures: &CreatureWorld,
        players: &mut dyn SkillPlayers,
    ) {
        let p = &d.pending;
        let Some(teleport) =
            catalog.get(&p.skill).and_then(|s| s.cast.as_ref()).and_then(|c| c.movement.as_ref()).and_then(|m| m.teleport.as_ref())
        else {
            return;
        };
        let (Some(feet), Some(&target)) = (players.feet(p.caster), d.targets.first()) else { return };
        let Some(at) = creatures.creatures().iter().find(|c| c.id == target).map(|c| c.position) else { return };
        let block = creatures.block_size();
        let (feet, look) = teleport_spot(teleport, p.rank, feet, at, p.aim, block);
        self.moves.push((p.caster, SkillMove::Teleport { feet, look }));
    }

    /// La seconde frappe (`follow_up`) sur les ennemis trouvés par la première, encore en vie
    pub(in crate::skill_runner) fn follow_up(
        &mut self,
        catalog: &SkillCatalog,
        d: &Delayed,
        creatures: &mut CreatureWorld,
        players: &mut dyn SkillPlayers,
        changed: &mut Vec<PlayerId>,
    ) -> Option<SkillImpact> {
        let p = &d.pending;
        let follow = catalog.get(&p.skill)?.cast.as_ref()?.follow_up.as_ref()?;
        let feet = players.feet(p.caster)?;
        let damage_factor = (1.0 + self.buff(p.caster, BuffStat::Damage)) * p.power;
        let alive: Vec<(CreatureId, Vec3)> = d
            .targets
            .iter()
            .filter_map(|&id| creatures.creatures().iter().find(|c| c.id == id && c.is_alive()).map(|c| (id, c.position)))
            .collect();
        let center = alive.first()?.1;
        for entry in &follow.effects {
            match entry.to.unwrap_or(Targets::Enemies) {
                Targets::Caster => {
                    self.apply_to_player(entry, p.caster, p.rank, p.power, &p.skill, p.caster, players);
                    changed.push(p.caster);
                }
                Targets::Enemies | Targets::All => {
                    for &(id, _) in &alive {
                        self.apply_to_creature(entry, p, id, feet, damage_factor, creatures);
                    }
                }
                Targets::Allies | Targets::Summons => {}
            }
        }
        let touched: Vec<CreatureId> = alive.iter().map(|a| a.0).collect();
        Some(SkillImpact {
            caster: p.caster,
            skill: p.skill.clone(),
            rank: p.rank,
            center,
            creatures: touched,
            players: Vec::new(),
            summoned: Vec::new(),
            parried: false,
            contact: false,
        })
    }

    /// Applique les effets `effects` à ceux qui se trouvent dans la zone `area` : les créatures et
    /// les joueurs touchés, et les créatures vivantes de la zone (identifiant, alliée ou non)
    #[allow(clippy::type_complexity)]
    pub(in crate::skill_runner) fn sweep(
        &mut self,
        targets: Targets,
        effects: &[EffectEntry],
        p: &Pending,
        feet: Vec3,
        area: &PlacedArea,
        damage_factor: f32,
        creatures: &mut CreatureWorld,
        players: &mut dyn SkillPlayers,
    ) -> (Vec<CreatureId>, Vec<PlayerId>, Vec<(CreatureId, bool)>) {
        let block = creatures.block_size();
        // Les cibles de la zone : créatures vivantes (les bêtes apprivoisées sont des alliées) et joueurs
        let in_area = |point: Vec3| area.contains(point, block);
        let found: Vec<(CreatureId, bool, bool)> = creatures
            .creatures()
            .iter()
            .filter(|c| c.is_alive() && in_area(c.position))
            .map(|c| (c.id, c.tamed, c.summoner == Some(p.caster)))
            .collect();
        let player_hits: Vec<PlayerId> = players
            .ids()
            .into_iter()
            .filter(|&id| id == p.caster && matches!(area, PlacedArea::Caster) || players.feet(id).is_some_and(in_area))
            .collect();
        let mut touched_creatures = Vec::new();
        let mut touched_players = Vec::new();
        for entry in effects {
            let to = entry.to.unwrap_or(targets);
            for &(id, tamed, mine) in &found {
                let applies = match to {
                    Targets::All => true,
                    Targets::Enemies => !tamed,
                    Targets::Allies => tamed,
                    Targets::Summons => mine,
                    Targets::Caster => false,
                };
                if applies {
                    self.apply_to_creature(entry, p, id, feet, damage_factor, creatures);
                    touched_creatures.push(id);
                }
            }
            for &id in &player_hits {
                let applies = match to {
                    Targets::Allies | Targets::All => true,
                    Targets::Caster => id == p.caster,
                    Targets::Enemies | Targets::Summons => false,
                };
                if applies {
                    self.apply_to_player(entry, p.caster, p.rank, p.power, &p.skill, id, players);
                    touched_players.push(id);
                }
            }
        }
        (touched_creatures, touched_players, found.into_iter().map(|(id, tamed, _)| (id, tamed)).collect())
    }

    /// Les zones qui restent posées rejouent leurs effets sur ceux qui s'y trouvent
    pub(in crate::skill_runner) fn pulse_zones(
        &mut self,
        dt: f32,
        catalog: &SkillCatalog,
        creatures: &mut CreatureWorld,
        players: &mut dyn SkillPlayers,
        changed: &mut Vec<PlayerId>,
    ) {
        let block = creatures.block_size();
        let mut zones = std::mem::take(&mut self.zones);
        for zone in &mut zones {
            zone.left -= dt;
            zone.next -= dt;
            if zone.next > 0.0 || zone.left <= 0.0 {
                continue;
            }
            zone.next += ZONE_STEP;
            let p = &zone.pending;
            let Some(cast) = catalog.get(&p.skill).and_then(|d| d.cast.as_ref()) else { continue };
            // Une aura suit son lanceur ; sinon la zone reste où elle a été posée
            let feet = if zone.follow { players.feet(p.caster).unwrap_or(zone.feet) } else { zone.feet };
            let area = cast.area.place_scaled(p.rank, feet, p.aim, p.aimed, block, p.size, 1.0);
            let effects: Vec<EffectEntry> = cast.effects.iter().filter_map(|e| zone_entry(e, false)).collect();
            let damage_factor = (1.0 + self.buff(p.caster, BuffStat::Damage)) * p.power;
            let (_, touched, _) = self.sweep(cast.targets, &effects, p, feet, &area, damage_factor, creatures, players);
            changed.extend(touched);
        }
        zones.retain(|z| z.left > 0.0);
        zones.append(&mut self.zones);
        self.zones = zones;
    }

    /// Zones encore posées : compétence, lanceur et secondes restantes
    pub fn zones(&self) -> impl Iterator<Item = (&str, PlayerId, f32)> + '_ {
        self.zones.iter().map(|z| (z.pending.skill.as_str(), z.pending.caster, z.left))
    }

    /// Les apparitions d'une frappe, une fois par lancement : en cercle autour de leur point,
    /// les plus anciennes du lanceur disparaissant au-delà de la limite
    pub(in crate::skill_runner) fn summon<'a>(
        &mut self,
        summons: impl Iterator<Item = &'a Effect>,
        p: &Pending,
        feet: Vec3,
        center: Vec3,
        area: &PlacedArea,
        creatures: &mut CreatureWorld,
    ) -> Vec<CreatureId> {
        let mut out = Vec::new();
        let block = creatures.block_size();
        for effect in summons {
            let Effect::Summon { species, count, at, duration, limit, copies, on_end, advance } = effect else { continue };
            let Some(index) = creatures.registry().find(species) else { continue };
            let left = duration.as_ref().map(|d| d.at(p.rank));
            // Une par cadavre de la zone, à sa place et à son allure ; le cadavre disparaît
            if *copies == Some(Copies::Corpse) {
                let corpses: Vec<(CreatureId, usize, Vec3, f32)> = creatures
                    .creatures()
                    .iter()
                    .filter(|c| !c.is_alive() && c.summoner.is_none() && area.contains(c.position, block))
                    .map(|c| (c.id, c.species, c.position, c.yaw))
                    .collect();
                for (corpse, kind, position, yaw) in corpses {
                    creatures.remove(corpse);
                    let id = creatures.summon(index, position, yaw, p.caster);
                    creatures.set_copy(id, kind as u32);
                    self.summoned.push(Summoned {
                        caster: p.caster,
                        species: species.clone(),
                        id,
                        left,
                        on_end: on_end.clone(),
                        rank: p.rank,
                        advance: None,
                    });
                    out.push(id);
                }
                continue;
            }
            let origin = match at {
                Center::Caster => feet,
                Center::Aimed => center,
            };
            // Le plan du sol au point d'apparition, orienté vers la visée
            let up = origin.normalize_or(Vec3::Y);
            let forward = (p.aim - up * p.aim.dot(up)).normalize_or(up.any_orthonormal_vector());
            let right = forward.cross(up);
            // Tournée vers la visée : un mur se dresse en travers
            let (east, north) = herocraft_common::tangent_frame(up);
            let yaw = forward.dot(east).atan2(forward.dot(north));
            let marching = advance.as_ref().map(|a| (forward, a.blocks.at(p.rank), a.speed.at(p.rank)));
            let n = count.at(p.rank).round().max(1.0) as usize;
            let radius = if n > 1 { SUMMON_SPACING * block * n as f32 / std::f32::consts::TAU } else { 0.0 };
            for i in 0..n {
                let angle = std::f32::consts::TAU * i as f32 / n as f32;
                let spot = origin + (forward * angle.cos() + right * angle.sin()) * radius;
                let id = creatures.summon(index, spot, yaw, p.caster);
                if *copies == Some(Copies::Caster) {
                    creatures.set_copy(id, herocraft_common::COPY_SUMMONER);
                }
                self.summoned.push(Summoned {
                    caster: p.caster,
                    species: species.clone(),
                    id,
                    left,
                    on_end: on_end.clone(),
                    rank: p.rank,
                    advance: marching,
                });
                out.push(id);
            }
            if let Some(limit) = limit {
                let limit = limit.at(p.rank).round().max(1.0) as usize;
                let mine: Vec<CreatureId> =
                    self.summoned.iter().filter(|s| s.caster == p.caster && s.species == *species).map(|s| s.id).collect();
                for &old in mine.iter().take(mine.len().saturating_sub(limit)) {
                    creatures.dismiss(old);
                    out.retain(|&id| id != old);
                }
                let gone = &mine[..mine.len().saturating_sub(limit)];
                self.summoned.retain(|s| !gone.contains(&s.id));
            }
        }
        out
    }
}
