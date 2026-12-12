use super::*;

impl SkillRunner {
    pub fn new() -> Self {
        Self::default()
    }

    /// Les armes des joueurs
    pub fn arsenal(&self) -> &Arsenal {
        &self.arsenal
    }

    pub fn arsenal_mut(&mut self) -> &mut Arsenal {
        &mut self.arsenal
    }

    /// Le joueur `player`, de voie `class`, tient `item` en main (`None` : mains nues)
    pub fn hold(&mut self, player: PlayerId, item: Option<herocraft_common::ItemId>, class: herocraft_common::PlayerClass) {
        self.arsenal.hold(player, item, class);
    }

    /// Avance les armes de `dt` secondes, à la vitesse d'attaque de chacun (appelé par `tick` ; le
    /// client en ligne l'appelle seul pour prévoir son chargeur)
    pub fn tick_weapons(&mut self, dt: f32) {
        let speeds: HashMap<PlayerId, f32> =
            self.buffs.iter().filter(|b| b.stat == BuffStat::AttackSpeed).fold(HashMap::new(), |mut m, b| {
                *m.entry(b.player).or_insert(1.0) += b.value * b.scale;
                m
            });
        self.arsenal.tick(dt, |p| speeds.get(&p).copied().unwrap_or(1.0));
    }

    /// Le tir `fired` du joueur `caster` part de ses pieds `feet` dans la direction `aim`, avec
    /// `damage` points (arme et munition, avant renforcements) : il frappe la première bête ennemie
    /// de son couloir, et y porte sa munition spéciale
    pub fn shoot(
        &mut self,
        caster: PlayerId,
        feet: Vec3,
        aim: Vec3,
        damage: f32,
        fired: Fired,
        creatures: &mut CreatureWorld,
        players: &mut dyn SkillPlayers,
    ) -> ShotHit {
        use herocraft_common::skills::{Area, Ranked};
        use herocraft_common::weapons::{SHOT_RANGE_BLOCKS, SHOT_WIDTH_BLOCKS};
        let block = creatures.block_size();
        let reach = 1.0 + self.buff(caster, BuffStat::Range);
        let line = Area::Line { length: Ranked::One(SHOT_RANGE_BLOCKS), width: Ranked::One(SHOT_WIDTH_BLOCKS) };
        let area = line.place_scaled(1, feet, aim, None, block, 1.0, reach);
        let target = creatures
            .creatures()
            .iter()
            .filter(|c| c.is_alive() && !c.tamed && c.summoner.is_none() && area.contains(c.position, block))
            .min_by(|a, b| a.position.distance(feet).total_cmp(&b.position.distance(feet)))
            .map(|c| (c.id, c.position));
        let up = feet.normalize_or_zero();
        let flat = (aim - up * aim.dot(up)).normalize_or_zero();
        let to = target.map_or(feet + flat * SHOT_RANGE_BLOCKS * reach * block, |t| t.1);
        let special = fired.special.as_ref().map(|s| s.skill.clone());
        if let Some((id, at)) = target {
            let chance = self.critical_chance(caster, id);
            let critical = chance > 0.0 && self.roll() < chance;
            let factor = if critical { CRITICAL_FACTOR } else { 1.0 };
            creatures.wound(id, feet, caster, damage * fired.power * self.hit_factor(caster, id, creatures) * factor);
            if let Some(special) = &fired.special {
                self.apply_special(special, caster, &[id], creatures, players);
            }
            self.ride(caster, &[at], creatures, players);
        }
        ShotHit { target: target.map(|t| t.0), to, special }
    }

    /// Les effets d'une munition spéciale sur les bêtes `targets` : sur elles seules, ou sur tous les
    /// ennemis dans son rayon autour de chacune
    pub(in crate::skill_runner) fn apply_special(
        &mut self,
        special: &Special,
        caster: PlayerId,
        targets: &[CreatureId],
        creatures: &mut CreatureWorld,
        players: &mut dyn SkillPlayers,
    ) {
        use herocraft_common::skills::Ranked;
        let points: Vec<Vec3> =
            targets.iter().filter_map(|&id| creatures.creatures().iter().find(|c| c.id == id).map(|c| c.position)).collect();
        match special.radius {
            Some(radius) => {
                let around = Around { radius: Ranked::One(radius), effects: special.effects.clone() };
                self.burst(&around, caster, special.rank, &special.skill, &points, creatures, players);
            }
            None => {
                let feet = players.feet(caster).unwrap_or(Vec3::ZERO);
                let p = Pending {
                    caster,
                    skill: special.skill.clone(),
                    rank: special.rank,
                    aim: Vec3::ZERO,
                    aimed: None,
                    left: 0.0,
                    crit: false,
                    power: 1.0,
                    size: 1.0,
                    kind: DamageKind::Physical,
                };
                let damage_factor = 1.0 + self.buff(caster, BuffStat::Damage);
                for entry in &special.effects {
                    for &id in targets {
                        self.apply_to_creature(entry, &p, id, feet, damage_factor, creatures);
                    }
                }
            }
        }
    }

    /// Recharge restante de `skill` pour le joueur `player`, en secondes
    /// Oublie les recharges du joueur `player` (banc d'essai des compétences)
    pub fn clear_cooldowns(&mut self, player: PlayerId) {
        self.cooldowns.retain(|(p, _), _| *p != player);
    }

    pub fn cooldown(&self, player: PlayerId, skill: &str) -> f32 {
        self.cooldowns.get(&(player, skill.to_string())).copied().unwrap_or(0.0)
    }

    /// Le joueur `caster` lance `skill` : refusé s'il ne l'a pas apprise, si elle n'est pas
    /// rechargée ou s'il n'a pas de quoi la payer ; sinon le coût est payé, la recharge armée, et
    /// la frappe attend l'impact du geste. Renvoie le rang de la compétence.
    pub fn cast(
        &mut self,
        catalog: &SkillCatalog,
        caster: PlayerId,
        stats: &mut CharacterStats,
        skill: &str,
        aim: Vec3,
        aimed: Option<Vec3>,
    ) -> Result<u8, CastError> {
        self.cast_as(catalog, caster, stats, skill, aim, aimed).map(|c| c.rank)
    }

    /// Comme `cast`, et dit ce qui est vraiment lancé : la Fusion lance le mélange des deux derniers
    /// sorts élémentaires du joueur, ou le dernier amplifié s'ils sont du même élément
    pub fn cast_as(
        &mut self,
        catalog: &SkillCatalog,
        caster: PlayerId,
        stats: &mut CharacterStats,
        requested: &str,
        aim: Vec3,
        aimed: Option<Vec3>,
    ) -> Result<Casting, CastError> {
        if !aim.is_finite() || aimed.is_some_and(|p| !p.is_finite()) {
            return Err(CastError::Unknown);
        }
        let asked = catalog.get(requested).ok_or(CastError::Unknown)?;
        let fused = match asked.fusion {
            Some(_) => {
                if catalog.rank(stats, requested) == 0 {
                    return Err(CastError::NotLearned);
                }
                Some(self.fusion_preview(catalog, caster, stats)?)
            }
            None if catalog.fusion_of_mix(requested).is_some() => return Err(CastError::FusionOnly),
            None => None,
        };
        let skill = fused.as_ref().map_or(requested, |f| f.skill());
        let amplified = matches!(fused, Some(Fused::Amplified { .. }));
        // La recharge est celle de la compétence demandée : la Fusion a la sienne
        if let Some(error) = catalog.cast_check(stats, skill, self.cooldown(caster, requested)) {
            return Err(error);
        }
        if stats.is_stunned() {
            return Err(CastError::Stunned);
        }
        let def = catalog.get(skill).ok_or(CastError::Unknown)?;
        let cast = def.cast.as_ref().ok_or(CastError::NotPlayable)?;
        // Changé en bête, on n'a que les deux attaques de la forme ; et elles seulement sous elle
        let form = self.form(caster);
        match (catalog.form_of_attack(skill), form) {
            (Some(of), Some(current)) if of.id == current => {}
            (Some(_), _) => return Err(CastError::NotInForm),
            (None, Some(_)) => return Err(CastError::InForm),
            (None, None) => {}
        }
        // Un grappin s'accroche au bloc visé : sans bloc, rien n'est payé
        if cast.movement.as_ref().and_then(|m| m.grapple.as_ref()).is_some_and(|g| g.to == GrappleTo::Block) && aimed.is_none() {
            return Err(CastError::NothingToGrab);
        }
        // L'arme en main : la bonne famille, un carreau prêt, une charge assez longue
        let held = self.arsenal.held(caster);
        if !cast.weapons.is_empty() && !held.kind.is_some_and(|k| cast.weapons.contains(&k)) {
            return Err(CastError::NoWeapon);
        }
        if cast.uses_round && self.arsenal.magazine(caster).is_none_or(|m| m.loaded == 0) {
            return Err(CastError::Reloading);
        }
        let charged = match &cast.charge {
            Some(charge) => charge.power_after(self.arsenal.charge_held(caster, Some(requested))).ok_or(CastError::NotCharged)?,
            None => 1.0,
        };
        let rank = catalog.rank(stats, skill);
        let amplify = catalog.fusion().and_then(|f| f.fusion.as_ref()).map(|f| f.amplify.clone()).unwrap_or_default();
        let (cost, power, size) = if amplified { (amplify.cost, amplify.power, amplify.area) } else { (1.0, 1.0, 1.0) };
        // Mode créatif : les compétences ne coûtent rien
        let free = if stats.creative { 0.0 } else { 1.0 };
        let (mana, stamina) = (cast.cost.mana.at(rank) * cost * free, cast.cost.stamina.at(rank) * cost * free);
        if stats.mana < mana {
            return Err(CastError::NoMana);
        }
        if stats.stamina < stamina {
            return Err(CastError::NoStamina);
        }
        if def.form.is_some() {
            let lasting = cast.self_effects.iter().chain(&cast.effects).filter_map(|e| match &e.effect {
                Effect::Buff { duration, .. } | Effect::Shield { duration, .. } | Effect::OverTime { duration, .. } => {
                    Some(duration.at(rank))
                }
                _ => None,
            });
            let seconds = catalog.impact_delay(cast) + lasting.fold(0.0, f32::max);
            self.forms.retain(|f| f.0 != caster);
            self.forms.push((caster, skill.to_string(), seconds));
        }
        stats.mana -= mana;
        stats.stamina -= stamina;
        if cast.charge.is_some() {
            self.arsenal.release_charge(caster, Some(requested));
        }
        if cast.uses_round {
            let _ = self.arsenal.use_round(caster);
        }
        let power = power * charged;
        self.cooldowns.insert((caster, requested.to_string()), stats.cooldown(cast.cooldown.at(rank)));
        // Une attaque lancée invisible le dévoile, et frappe en critique
        let attacks = cast.effects.iter().any(|e| matches!(e.effect, Effect::Damage { .. } | Effect::OverTime { damage: Some(_), .. }));
        let crit = attacks && stats.is_invisible();
        if attacks {
            stats.invisible_time = 0.0;
        }
        self.remember(catalog, caster, requested);
        self.pending.push(Pending {
            caster,
            skill: skill.to_string(),
            rank,
            aim: aim.normalize_or_zero(),
            aimed,
            left: catalog.impact_delay(cast),
            crit,
            power,
            size,
            kind: cast.damage_kind(),
        });
        Ok(Casting { skill: skill.to_string(), rank, amplified })
    }

    /// Ce que la Fusion du joueur `caster` lancerait maintenant : refusée sans deux sorts
    /// élémentaires, ou si leur mélange n'est pas appris
    pub fn fusion_preview(&self, catalog: &SkillCatalog, caster: PlayerId, stats: &CharacterStats) -> Result<Fused, CastError> {
        let recent = self.recent.get(&caster).map(Vec::as_slice).unwrap_or_default();
        let [first, last] = recent else { return Err(CastError::FusionEmpty) };
        let fused = catalog.fuse(first, last).ok_or(CastError::FusionEmpty)?;
        if catalog.rank(stats, fused.skill()) == 0 {
            return Err(CastError::FusionLocked);
        }
        Ok(fused)
    }

    /// Le joueur `caster` a lancé `skill` : un sort élémentaire entre dans ce que la Fusion mêlera,
    /// la Fusion consomme les deux. Appelé par `cast_as` ; le client en ligne l'appelle pour prévoir.
    pub fn remember(&mut self, catalog: &SkillCatalog, caster: PlayerId, skill: &str) {
        if catalog.get(skill).is_some_and(|d| d.fusion.is_some()) {
            self.recent.remove(&caster);
        } else if catalog.element_of(skill).is_some() {
            let recent = self.recent.entry(caster).or_default();
            recent.push(skill.to_string());
            if recent.len() > 2 {
                recent.remove(0);
            }
        }
    }

    /// Les sorts élémentaires que la Fusion du joueur `caster` mêlera (deux au plus, le dernier en fin)
    pub fn recent_spells(&self, caster: PlayerId) -> &[String] {
        self.recent.get(&caster).map(Vec::as_slice).unwrap_or_default()
    }

    /// Le joueur `player` subit `damage` points : la part qu'il garde, et celle qu'encaisse le
    /// lanceur qui l'a lié (Marque du Martyr), s'il en est un. Un lien compté en coups (Intervention
    /// Vertueuse) s'use, et se défait à son dernier.
    pub fn share_damage(&mut self, player: PlayerId, damage: f32) -> (f32, Option<(PlayerId, f32)>) {
        let Some(i) = self.links.iter().position(|l| l.ally == player) else { return (damage, None) };
        let link = &mut self.links[i];
        let (caster, share) = (link.caster, link.share);
        if let Some(hits) = &mut link.hits {
            *hits = hits.saturating_sub(1);
            if *hits == 0 {
                self.links.remove(i);
            }
        }
        (damage * (1.0 - share), Some((caster, damage * share)))
    }

    /// Le joueur `player` vient de tomber à zéro point de vie. S'il porte un renforcement à effet
    /// de mort (Abomination de l'Étherium), ses effets partent autour de lui, le renforcement et
    /// les saignements de sa compétence s'arrêtent, et il survit avec un peu de vie : renvoie alors
    /// la frappe à annoncer. `None` : il meurt.
    pub fn last_stand(&mut self, player: PlayerId, creatures: &mut CreatureWorld, players: &mut dyn SkillPlayers) -> Option<SkillImpact> {
        let buff = self.buffs.iter().find(|b| b.player == player && b.on_death.is_some())?.clone();
        let around = buff.on_death.as_ref()?;
        let feet = players.feet(player)?;
        self.buffs.retain(|b| !(b.player == player && b.skill == buff.skill));
        self.over_time.retain(|o| !(o.caster == player && o.target == SkillTarget::Player(player) && o.per_second < 0.0));
        // Relevé sur place : le client qui l'a vu tomber le remet debout
        let stats = players.stats_mut(player)?;
        stats.fallen = true;
        stats.resurrect(LAST_STAND_HEALTH);
        let (touched, _) = self.burst(around, player, buff.rank, &buff.skill, &[feet], creatures, players);
        Some(SkillImpact {
            caster: player,
            skill: buff.skill,
            rank: buff.rank,
            center: feet,
            creatures: touched,
            players: Vec::new(),
            summoned: Vec::new(),
            parried: false,
            contact: false,
        })
    }

    /// Joue les effets de `around` dans son rayon autour de chacun des `points`, une fois par cible :
    /// renvoie les créatures et les joueurs touchés
    pub(in crate::skill_runner) fn burst(
        &mut self,
        around: &Around,
        caster: PlayerId,
        rank: u8,
        skill: &str,
        points: &[Vec3],
        creatures: &mut CreatureWorld,
        players: &mut dyn SkillPlayers,
    ) -> (Vec<CreatureId>, Vec<PlayerId>) {
        let radius = around.radius.at(rank) * creatures.block_size();
        let near = |at: Vec3| points.iter().any(|p| p.distance(at) <= radius);
        let beasts: Vec<(CreatureId, bool)> =
            creatures.creatures().iter().filter(|c| c.is_alive() && near(c.position)).map(|c| (c.id, c.tamed)).collect();
        let people: Vec<PlayerId> = players.ids().into_iter().filter(|&id| players.feet(id).is_some_and(near)).collect();
        let feet = players.feet(caster).or(points.first().copied()).unwrap_or(Vec3::ZERO);
        let p = Pending {
            caster,
            skill: skill.to_string(),
            rank,
            aim: Vec3::ZERO,
            aimed: None,
            left: 0.0,
            crit: false,
            power: 1.0,
            size: 1.0,
            kind: DamageKind::Physical,
        };
        let damage_factor = 1.0 + self.buff(caster, BuffStat::Damage);
        let (mut touched, mut helped) = (Vec::new(), Vec::new());
        for entry in &around.effects {
            let to = entry.to.unwrap_or_default();
            for &(id, tamed) in &beasts {
                if matches!(to, Targets::All) || (to == Targets::Enemies && !tamed) || (to == Targets::Allies && tamed) {
                    self.apply_to_creature(entry, &p, id, feet, damage_factor, creatures);
                    touched.push(id);
                }
            }
            for &id in &people {
                if matches!(to, Targets::Allies | Targets::All) || (to == Targets::Caster && id == caster) {
                    self.apply_to_player(entry, caster, rank, 1.0, skill, id, players);
                    helped.push(id);
                }
            }
        }
        touched.sort_unstable();
        touched.dedup();
        helped.sort_unstable();
        helped.dedup();
        (touched, helped)
    }

    /// Une attaque du joueur `caster` a touché aux points `points` : ses renforcements qui portent
    /// des effets (Marteau Consacré) les jouent autour. Renvoie les joueurs dont les jauges changent.
    pub fn ride(
        &mut self,
        caster: PlayerId,
        points: &[Vec3],
        creatures: &mut CreatureWorld,
        players: &mut dyn SkillPlayers,
    ) -> Vec<PlayerId> {
        let riders: Vec<(Around, u8, String)> = self
            .buffs
            .iter()
            .filter(|b| b.player == caster)
            .filter_map(|b| b.rider.clone().map(|r| (r, b.rank, b.skill.clone())))
            .collect();
        let mut changed = Vec::new();
        if points.is_empty() {
            return changed;
        }
        for (around, rank, skill) in riders {
            changed.extend(self.burst(&around, caster, rank, &skill, points, creatures, players).1);
        }
        changed
    }

    /// Dégâts en plus du joueur `player` contre la créature `id`, selon la famille de son espèce
    /// (Arme de l'Aube contre les créatures de l'ombre)
    pub(in crate::skill_runner) fn against(&self, player: PlayerId, id: CreatureId, creatures: &CreatureWorld) -> f32 {
        let Some(species) = creatures.creatures().iter().find(|c| c.id == id).and_then(|c| creatures.registry().get(c.species)) else {
            return 0.0;
        };
        self.buffs
            .iter()
            .filter(|b| b.player == player && b.stat == BuffStat::Damage)
            .filter_map(|b| b.against.as_ref())
            .filter(|(tag, _)| species.tags.contains(tag))
            .map(|(_, value)| value)
            .sum()
    }

    /// Facteur des dégâts d'un coup d'arme du joueur `player` sur la créature `id` : ses renforcements
    /// de dégâts, famille de la créature comprise
    pub fn hit_factor(&self, player: PlayerId, id: CreatureId, creatures: &CreatureWorld) -> f32 {
        1.0 + self.buff(player, BuffStat::Damage) + self.against(player, id, creatures)
    }

    /// La forme (compétence du Druide) que le joueur `player` a prise en ce moment
    pub fn form(&self, player: PlayerId) -> Option<&str> {
        self.forms.iter().find(|f| f.0 == player).map(|f| f.1.as_str())
    }

    /// Renforcement de `stat` du joueur `player` (0 : aucun ; 0,3 : +30 %)
    pub fn buff(&self, player: PlayerId, stat: BuffStat) -> f32 {
        self.buffs.iter().filter(|b| b.player == player && b.stat == stat).map(|b| b.value * b.scale).sum()
    }

    /// Facteur des dégâts de type `kind` que subit le joueur `player` : ses renforcements de
    /// défense qui valent contre tous les coups, ou contre ce type
    pub fn damage_taken_factor(&self, player: PlayerId, kind: DamageKind) -> f32 {
        if self.immune(player, Status::Damage) {
            return 0.0;
        }
        let defense: f32 = self
            .buffs
            .iter()
            .filter(|b| b.player == player && b.stat == BuffStat::Defense && b.kind.is_none_or(|k| k == kind))
            .map(|b| b.value * b.scale)
            .sum();
        (1.0 - defense).clamp(0.1, 1.0)
    }

    /// Le joueur `player` est immunisé contre `status` en ce moment
    pub fn immune(&self, player: PlayerId, status: Status) -> bool {
        self.immunities.iter().any(|i| i.player == player && i.from.contains(&status))
    }

    /// Tout ce que le joueur `player` ignore en ce moment
    pub fn immunities(&self, player: PlayerId) -> Vec<Status> {
        let mut out: Vec<Status> = self.immunities.iter().filter(|i| i.player == player).flat_map(|i| i.from.iter().copied()).collect();
        out.sort_unstable_by_key(|s| *s as u8);
        out.dedup();
        out
    }

    /// Le joueur `player` garde en ce moment : la compétence de sa garde
    pub fn guarding(&self, player: PlayerId) -> Option<&str> {
        self.guards.iter().find(|g| g.player == player).map(|g| g.skill.as_str())
    }

    /// Le joueur `player`, qui regarde vers `facing` (s'il est connu), reçoit de la créature
    /// `attacker` un coup de `damage` points, de type `kind` (`physical`, `magical`). Sa garde, s'il
    /// en a levé une et que le coup arrive de face, en bloque sa part et lance sa riposte.
    pub fn parry(
        &mut self,
        player: PlayerId,
        facing: Option<Vec3>,
        attacker: CreatureId,
        damage: f32,
        kind: &str,
        creatures: &mut CreatureWorld,
        players: &mut dyn SkillPlayers,
    ) -> Parry {
        let untouched = Parry { damage, parried: false, impact: None };
        let Some(i) = self.guards.iter().position(|g| g.player == player && g.guard.blocks(kind)) else { return untouched };
        let Some(feet) = players.feet(player) else { return untouched };
        let from = creatures.position(attacker);
        let g = &self.guards[i];
        let facing = facing.filter(|f| *f != Vec3::ZERO).unwrap_or(g.aim);
        let arc = g.guard.arc.unwrap_or(360.0);
        if from.is_some_and(|from| !herocraft_common::in_front(facing, feet, from, arc)) {
            return untouched;
        }
        let g = &mut self.guards[i];
        let blocked = damage * g.guard.block.at(g.rank).clamp(0.0, 1.0);
        g.parried += 1;
        if let Some(hits) = &mut g.hits {
            *hits = hits.saturating_sub(1);
        }
        let g = g.clone();
        if g.hits == Some(0) {
            self.guards.remove(i);
        }
        // La riposte part autour de l'attaquant, ou du joueur (un coup circulaire, un éclat)
        let point = match &g.guard.counter {
            Some(c) if c.at == CounterAt::Caster => feet,
            _ => from.unwrap_or(feet),
        };
        let (mut touched, mut helped) = (Vec::new(), Vec::new());
        if let Some(counter) = &g.guard.counter {
            (touched, helped) = self.burst(&counter.around, player, g.rank, &g.skill, &[point], creatures, players);
        }
        if let Some(reflect) = &g.guard.reflect {
            let back = blocked * reflect.at(g.rank) * (1.0 + self.buff(player, BuffStat::Damage));
            if back > 0.0 && creatures.wound(attacker, feet, player, back).is_some() && !touched.contains(&attacker) {
                touched.push(attacker);
            }
        }
        let impact = g.guard.ripostes().then(|| SkillImpact {
            caster: player,
            skill: g.skill.clone(),
            rank: g.rank,
            center: point,
            creatures: touched,
            players: helped,
            summoned: Vec::new(),
            parried: true,
            contact: false,
        });
        Parry { damage: damage - blocked, parried: true, impact }
    }

    /// Entités invoquées par le joueur `player` encore présentes
    pub fn summoned_by(&self, player: PlayerId) -> impl Iterator<Item = CreatureId> + '_ {
        self.summoned.iter().filter(move |s| s.caster == player).map(|s| s.id)
    }

    /// Oublie le joueur `player` (il quitte la partie) ; ses invocations disparaissent avec lui
    pub fn forget_with(&mut self, player: PlayerId, creatures: &mut CreatureWorld) {
        for s in self.summoned.iter().filter(|s| s.caster == player) {
            creatures.dismiss(s.id);
        }
        self.forget(player);
    }

    /// Oublie le joueur `player` (il quitte la partie)
    pub(crate) fn forget(&mut self, player: PlayerId) {
        self.summoned.retain(|s| s.caster != player);
        self.pending.retain(|p| p.caster != player);
        self.over_time.retain(|o| o.caster != player && o.target != SkillTarget::Player(player));
        self.buffs.retain(|b| b.player != player);
        self.forms.retain(|f| f.0 != player);
        self.marks.retain(|m| m.0 != player);
        self.recent.remove(&player);
        self.links.retain(|l| l.caster != player && l.ally != player);
        self.zones.retain(|z| z.pending.caster != player);
        self.delayed.retain(|d| d.pending.caster != player);
        self.moves.retain(|m| m.0 != player);
        self.guards.retain(|g| g.player != player);
        self.immunities.retain(|i| i.player != player);
        self.cooldowns.retain(|(p, _), _| *p != player);
        self.arsenal.forget(player);
    }
}
