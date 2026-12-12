use super::*;

impl SkillRunner {
    /// Chance de coup critique du joueur `caster` sur la créature `id` : son renforcement, plus ses marques
    pub(crate) fn critical_chance(&self, caster: PlayerId, id: CreatureId) -> f32 {
        self.buff(caster, BuffStat::Critical) + self.marks.iter().filter(|m| m.0 == caster && m.1 == id).map(|m| m.2).sum::<f32>()
    }

    /// Un tirage entre 0 et 1 (splitmix64)
    pub(in crate::skill_runner) fn roll(&mut self) -> f32 {
        self.luck = self.luck.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.luck;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 40) as f32 / (1u64 << 24) as f32
    }

    pub(in crate::skill_runner) fn apply_to_creature(
        &mut self,
        entry: &EffectEntry,
        p: &Pending,
        id: CreatureId,
        feet: Vec3,
        damage_factor: f32,
        creatures: &mut CreatureWorld,
    ) {
        let rank = p.rank;
        let damage_factor = damage_factor + self.against(p.caster, id, creatures) * p.power;
        match &entry.effect {
            Effect::Damage { power, kind, pierce } => {
                let chance = if p.crit { 1.0 } else { self.critical_chance(p.caster, id) };
                let critical = chance > 0.0 && self.roll() < chance;
                let factor = if critical { CRITICAL_FACTOR } else { 1.0 };
                creatures.wound_with(
                    id,
                    feet,
                    p.caster,
                    power.at(rank) * SKILL_BASE_DAMAGE * damage_factor * factor,
                    kind.unwrap_or(p.kind),
                    pierce.at(rank),
                );
            }
            Effect::Shred { amount, duration, max } => {
                creatures.shred(id, amount.at(rank), duration.at(rank), max.as_ref().map_or(1.0, |m| m.at(rank)));
            }
            Effect::Blind { duration } => creatures.blind(id, duration.at(rank)),
            Effect::Taunt { duration } => creatures.taunt(id, p.caster, duration.at(rank)),
            Effect::Mark { chance, duration } => {
                self.marks.retain(|m| !(m.0 == p.caster && m.1 == id));
                self.marks.push((p.caster, id, chance.at(rank), duration.at(rank)));
            }
            Effect::Heal { amount } => creatures.heal(id, amount.at(rank) * p.power),
            // Une invocation alliée se protège et se presse (Surcharge Mécanique)
            Effect::Shield { amount, duration, .. } => creatures.shield(id, amount.at(rank) * p.power, duration.at(rank)),
            Effect::Buff { stat: BuffStat::AttackSpeed, value, duration, .. } => creatures.haste(id, value.at(rank), duration.at(rank)),
            Effect::Slow { strength, duration } => creatures.slow(id, strength.at(rank), duration.at(rank)),
            Effect::Stun { duration } => creatures.stun(id, duration.at(rank)),
            Effect::Knockback { strength } => creatures.shove(id, feet, strength.at(rank) * p.power),
            Effect::Pull { strength } => creatures.shove(id, feet, -strength.at(rank) * p.power),
            Effect::Launch { height } => creatures.launch(id, height.at(rank)),
            Effect::Slam { power } => creatures.slam(id, p.caster, power.at(rank) * SKILL_BASE_DAMAGE * damage_factor),
            Effect::OverTime { damage, heal, duration, moving } => {
                // Un soin sur la durée d'une bête alliée : rendu d'un coup, par passage d'une zone ou
                // pour toute sa durée
                if let Some(heal) = heal {
                    creatures.heal(id, heal.at(rank) * duration.at(rank) * p.power);
                }
                if let Some(damage) = damage {
                    self.over_time.push(OverTime {
                        caster: p.caster,
                        target: SkillTarget::Creature(id),
                        per_second: -damage.at(rank) * damage_factor,
                        left: duration.at(rank),
                        next: OVER_TIME_STEP,
                        moving: moving.as_ref().map_or(1.0, |m| m.at(rank)),
                        last: Some(feet).and_then(|_| creatures.creatures().iter().find(|c| c.id == id).map(|c| c.position)),
                        kind: p.kind,
                    });
                }
            }
            Effect::BreakGuard { duration } => creatures.break_guard(id, duration.at(rank)),
            // Sans effet sur une bête : les autres renforcements, invisibilité, résurrection, lien
            Effect::Guard(_)
            | Effect::Immune { .. }
            | Effect::Buff { .. }
            | Effect::Summon { .. }
            | Effect::Invisible { .. }
            | Effect::Revive { .. }
            | Effect::Link { .. }
            | Effect::Cleanse {}
            | Effect::Restore { .. }
            | Effect::Sacrifice { .. }
            | Effect::Reload {}
            | Effect::LoadAmmo { .. }
            | Effect::ShotGuard { .. }
            | Effect::Deflect { .. } => {}
        }
    }

    /// Effet `entry` de la compétence `skill` du lanceur `caster` sur le joueur `id`, ses soins et
    /// boucliers multipliés par `power`
    pub(in crate::skill_runner) fn apply_to_player(
        &mut self,
        entry: &EffectEntry,
        caster: PlayerId,
        rank: u8,
        power: f32,
        skill: &str,
        id: PlayerId,
        players: &mut dyn SkillPlayers,
    ) {
        match &entry.effect {
            Effect::Heal { amount } => {
                if let Some(stats) = players.stats_mut(id) {
                    stats.hp = (stats.hp + amount.at(rank) * power).min(stats.max_hp);
                }
            }
            Effect::Link { share, duration, hits } => {
                // On ne se lie pas à soi-même
                if id != caster {
                    self.links.retain(|l| l.ally != id);
                    let hits = hits.as_ref().map(|h| h.at(rank).round().max(1.0) as u32);
                    self.links.push(Link { caster, ally: id, share: share.at(rank).clamp(0.0, 1.0), left: duration.at(rank), hits });
                }
            }
            Effect::Shield { amount, duration, absorb_to, absorbs } => {
                if let Some(stats) = players.stats_mut(id) {
                    stats.shield = stats.shield.max(amount.at(rank) * power);
                    stats.shield_kind = *absorbs;
                    stats.shield_time = stats.shield_time.max(duration.at(rank));
                    stats.shield_mana = absorb_to.as_ref().map_or(0.0, |a| a.mana.at(rank).max(0.0));
                }
            }
            Effect::Buff { stat, value, duration, against, per_missing_health, on_death, rider, kind } => {
                self.buffs.retain(|b| !(b.player == id && b.stat == *stat));
                let against = against.as_ref().map(|a| (a.tag.clone(), a.value.at(rank)));
                let scale = match players.stats_mut(id) {
                    Some(stats) if *per_missing_health => missing_health(stats),
                    _ => 1.0,
                };
                self.buffs.push(Buff {
                    player: id,
                    stat: *stat,
                    value: value.at(rank),
                    left: duration.at(rank),
                    against,
                    scaled: *per_missing_health,
                    scale,
                    on_death: on_death.clone(),
                    rider: rider.clone(),
                    skill: skill.to_string(),
                    rank,
                    kind: *kind,
                });
            }
            Effect::Sacrifice { health } => {
                // Jamais mortel : la frappe blesse, elle ne tue pas son lanceur
                if let Some(stats) = players.stats_mut(id) {
                    stats.hp = (stats.hp - health.at(rank)).max(1.0f32.min(stats.hp));
                }
            }
            Effect::Cleanse {} => {
                if let Some(stats) = players.stats_mut(id) {
                    stats.cleanse();
                }
                self.over_time.retain(|o| !(o.target == SkillTarget::Player(id) && o.per_second < 0.0));
            }
            Effect::Restore { mana, stamina } => {
                if let Some(stats) = players.stats_mut(id) {
                    stats.mana = (stats.mana + mana.at(rank) * power).min(stats.max_mana);
                    stats.stamina = (stats.stamina + stamina.at(rank) * power).min(stats.max_stamina);
                }
            }
            Effect::OverTime { heal, damage, duration, .. } => {
                let per_second = heal.as_ref().map_or(0.0, |h| h.at(rank) * power) - damage.as_ref().map_or(0.0, |d| d.at(rank));
                if per_second != 0.0 {
                    self.over_time.push(OverTime {
                        caster,
                        target: SkillTarget::Player(id),
                        per_second,
                        left: duration.at(rank),
                        next: OVER_TIME_STEP,
                        moving: 1.0,
                        last: None,
                        kind: DamageKind::Physical,
                    });
                }
            }
            Effect::Invisible { duration } => {
                if let Some(stats) = players.stats_mut(id) {
                    stats.invisible_time = stats.invisible_time.max(duration.at(rank));
                }
            }
            Effect::Revive { health } => {
                if let Some(stats) = players.stats_mut(id) {
                    stats.resurrect(health.at(rank));
                }
            }
            Effect::ShotGuard { arc, duration } => {
                let feet = players.feet(id).unwrap_or(Vec3::Y);
                let up = feet.normalize_or_zero();
                let aim = self.aims.get(&id).copied().unwrap_or(Vec3::ZERO);
                let flat = aim - up * aim.dot(up);
                let facing = if flat.length_squared() > 1e-8 { flat.normalize() } else { herocraft_common::tangent_frame(up).1 };
                let cos = (arc.at(rank).clamp(0.0, 360.0) * 0.5).to_radians().cos();
                self.wards.push(ShotWard { player: id, front: Some((facing, cos)), deflect: None, left: duration.at(rank) });
            }
            Effect::Deflect { size, duration } => {
                self.wards.push(ShotWard { player: id, front: None, deflect: Some(*size), left: duration.at(rank) });
            }
            Effect::Guard(guard) => {
                self.guards.retain(|g| g.player != id);
                let hits = guard.hits.as_ref().map(|h| h.at(rank).round().max(1.0) as u32);
                let creative = players.stats_mut(id).is_some_and(|s| s.creative);
                self.guards.push(Guarding {
                    player: id,
                    skill: skill.to_string(),
                    rank,
                    guard: guard.clone(),
                    left: guard.duration.at(rank),
                    hits,
                    parried: 0,
                    aim: Vec3::ZERO,
                    creative,
                });
            }
            Effect::Immune { from, duration } => {
                self.immunities.push(Immunity { player: id, from: from.clone(), left: duration.at(rank) });
                // Ce qu'il ignore désormais tombe tout de suite
                if let Some(stats) = players.stats_mut(id) {
                    if from.contains(&Status::Stun) {
                        stats.stun_time = 0.0;
                    }
                    if from.contains(&Status::Slow) {
                        stats.slow = 0.0;
                        stats.slow_time = 0.0;
                    }
                }
            }
            Effect::Reload {} => self.arsenal.reload_now(id),
            Effect::LoadAmmo { shots, duration, radius, effects } => {
                let shots = shots.at(rank).round().max(1.0) as u32;
                self.arsenal.load(
                    id,
                    Special {
                        skill: skill.to_string(),
                        rank,
                        shots,
                        left: duration.at(rank),
                        radius: radius.as_ref().map(|r| r.at(rank)),
                        effects: effects.clone(),
                    },
                );
            }
            // Pas de combat entre joueurs : ni dégâts, ni ralenti, ni étourdissement d'un allié (ce
            // sont les bêtes qui ralentissent et étourdissent les joueurs, `CreatureWorld::afflict`)
            Effect::BreakGuard { .. }
            | Effect::Damage { .. }
            | Effect::Shred { .. }
            | Effect::Slow { .. }
            | Effect::Stun { .. }
            | Effect::Knockback { .. }
            | Effect::Pull { .. }
            | Effect::Launch { .. }
            | Effect::Slam { .. }
            | Effect::Summon { .. }
            | Effect::Taunt { .. }
            | Effect::Blind { .. }
            | Effect::Mark { .. } => {}
        }
    }
}

/// Où arrive une téléportation près d'une cible aux pieds `target`, pour un lanceur aux pieds
/// `feet` qui visait `aim` : les pieds d'arrivée et la direction du regard
pub(crate) fn teleport_spot(
    teleport: &herocraft_common::skills::Teleport,
    rank: u8,
    feet: Vec3,
    target: Vec3,
    aim: Vec3,
    block: f32,
) -> (Vec3, Vec3) {
    let up = target.normalize_or(Vec3::Y);
    let flat = |v: Vec3| v - up * v.dot(up);
    let forward = flat(target - feet).try_normalize().or_else(|| flat(aim).try_normalize()).unwrap_or_else(|| up.any_orthonormal_vector());
    let right = forward.cross(up);
    let offset = forward * teleport.behind.at(rank) + up * teleport.above.at(rank) + right * teleport.side.at(rank);
    let arrival = target + offset * block;
    let look = match teleport.face {
        Facing::Target => (target + up * LOOK_AT_HEIGHT * block - (arrival + up * EYE_HEIGHT * block)).try_normalize().unwrap_or(forward),
        Facing::Aim => aim.try_normalize().unwrap_or(forward),
        Facing::Away => flat(arrival - target).try_normalize().unwrap_or(forward),
    };
    (arrival, look)
}

/// Part de sa vie qui manque au joueur (0 : pleine vie, 1 : au bord de la mort)
pub(in crate::skill_runner) fn missing_health(stats: &CharacterStats) -> f32 {
    (1.0 - stats.hp / stats.max_hp.max(1.0)).clamp(0.0, 1.0)
}
