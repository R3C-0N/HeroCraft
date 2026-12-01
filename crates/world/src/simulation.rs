//! Logique partagée entre le mode solo et le serveur multijoueur : mémoire des discussions avec
//! les habitants et résolution d'un coup porté par une créature sur un joueur.

use std::collections::HashMap;

use glam::Vec3;
use herocraft_common::skills::Status;
use herocraft_common::{CreatureId, PlayerId, VillagerCard};

use crate::creatures::{CreatureWorld, PlayerHit};
use crate::skill_runner::{SkillImpact, SkillPlayers, SkillRunner};

/// Mémoire du tour de parole avec chaque habitant, partagée entre le mode solo et le serveur :
/// chaque appel oublie les habitants qui ont disparu de `creatures` et avance d'une réplique.
#[derive(Debug, Default)]
pub struct VillagerTalks {
    turns: HashMap<CreatureId, usize>,
}

impl VillagerTalks {
    /// Nouvelle mémoire de discussions vide
    pub fn new() -> Self {
        Self::default()
    }

    /// Oublie toutes les conversations en cours (à la déconnexion ou changement de monde)
    pub fn clear(&mut self) {
        self.turns.clear();
    }

    /// Retourne `(orateur, réplique)` pour l'habitant `creature_id` puis passe à la réplique suivante,
    /// en oubliant au passage les habitants qui n'existent plus dans `creatures`.
    pub fn say(&mut self, creature_id: CreatureId, card: &VillagerCard, creatures: &CreatureWorld) -> (String, String) {
        self.turns.retain(|&id, _| creatures.contains(id));
        let turn = self.turns.entry(creature_id).or_insert(0);
        let line = card.line(*turn, herocraft_common::professions().lines_of(card));
        *turn += 1;
        (card.speaker(), line)
    }
}

/// Issue complète d'un coup de créature sur un joueur : dégâts finaux après armure et défenses,
/// parade éventuelle et riposte associée, et poussée de recul à appliquer au joueur.
#[derive(Debug, Clone)]
pub struct HitOutcome {
    pub damage: f32,
    pub parried: bool,
    pub parry_impact: Option<SkillImpact>,
    pub push: Option<(Vec3, f32)>,
}

/// Résout un coup `hit` porté par une créature au joueur `id`, selon les règles communes au solo et
/// au serveur : parade et riposte, immunités et afflictions, recul, réduction par l'armure
/// (`protection`) et renforcements défensifs.
#[allow(clippy::too_many_arguments)]
pub fn resolve_creature_hit(
    id: PlayerId,
    facing: Option<Vec3>,
    protection: f32,
    can_afflict: bool,
    hit: &PlayerHit,
    creatures: &mut CreatureWorld,
    skills: &mut SkillRunner,
    players: &mut impl SkillPlayers,
) -> HitOutcome {
    let parry = skills.parry(id, facing, hit.creature_id, hit.damage, hit.kind.name(), creatures, players);
    let mut push = None;
    if !parry.parried && can_afflict {
        let feet = players.feet(id);
        let ignores = skills.immunities(id);
        if let Some(stats) = players.stats_mut(id) {
            creatures.afflict(hit, stats, &ignores);
            if !ignores.contains(&Status::Knockback) {
                push = feet.and_then(|f| creatures.knockback(hit, f));
            }
        }
    }
    let damage = if parry.damage > 0.0 {
        herocraft_common::through_armor(parry.damage, hit.kind, protection) * skills.damage_taken_factor(id, hit.kind)
    } else {
        0.0
    };
    HitOutcome { damage, parried: parry.parried, parry_impact: parry.impact, push }
}

/// Nom affiché de la créature d'espèce `species` ayant blessé un joueur
pub fn creature_attack_cause(creatures: &CreatureWorld, species: usize) -> &str {
    creatures.registry().get(species).map_or("Une créature", |s| s.name.as_str())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::Vec3;
    use herocraft_common::{CharacterStats, CreatureId, CreatureRegistry, DamageKind, PlayerClass, PlayerId, VillagerCard};

    use super::*;
    use crate::skill_runner::SoloPlayer;

    fn dummy_card(name: &str) -> VillagerCard {
        VillagerCard {
            name: name.to_string(),
            profession: String::new(),
            culture: "Humains".to_string(),
            origin: "Village".to_string(),
            appearance: Default::default(),
            trades: Vec::new(),
            greeting: "Salutations.".to_string(),
        }
    }

    #[test]
    fn villager_talks_advance_turns_and_prune_missing_creatures() {
        let registry = Arc::new(CreatureRegistry::load_default());
        let sheep = registry.find("mouton").or_else(|| registry.find("loup")).unwrap();
        let mut world = CreatureWorld::new(128.0, 7, registry);
        let a = world.spawn(sheep, Vec3::Y * 128.0);
        let b = world.spawn(sheep, Vec3::Y * 128.0);

        let mut talks = VillagerTalks::new();
        let card_a = dummy_card("Aldric");
        let card_b = dummy_card("Beren");

        let (speaker_a, line_a0) = talks.say(a, &card_a, &world);
        assert_eq!(speaker_a, "Aldric");
        assert!(!line_a0.is_empty());
        talks.say(b, &card_b, &world);
        assert_eq!(talks.turns.get(&a), Some(&1));
        assert_eq!(talks.turns.get(&b), Some(&1));

        // Disparaît : le prochain dialogue avec l'autre habitant oublie l'absent
        world.despawn(b);
        talks.say(a, &card_a, &world);
        assert_eq!(talks.turns.get(&a), Some(&2));
        assert!(!talks.turns.contains_key(&b));

        talks.clear();
        assert!(talks.turns.is_empty());
    }

    #[test]
    fn resolve_creature_hit_applies_armor_and_status_affliction() {
        let registry = Arc::new(CreatureRegistry::load_default());
        let gorgone = registry.find("gorgone").unwrap();
        let mut world = CreatureWorld::new(128.0, 11, registry);
        let attacker = world.spawn(gorgone, Vec3::new(0.0, 128.0, 0.0));
        let mut skills = SkillRunner::new();
        let mut stats = CharacterStats::new(PlayerClass::Adventurer);
        let feet = Vec3::new(0.0, 128.0, 2.0);
        let hit = PlayerHit { player: 0, creature_id: attacker, species: gorgone, damage: 20.0, kind: DamageKind::Physical };

        let unarmored = {
            let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
            resolve_creature_hit(PlayerId(1), Some(Vec3::NEG_Z), 0.0, true, &hit, &mut world, &mut skills, &mut player)
        };
        assert!(!unarmored.parried);
        assert!(stats.slow > 0.0 && stats.slow_time > 0.0);

        let mut stats_armored = CharacterStats::new(PlayerClass::Adventurer);
        let armored = {
            let mut player = SoloPlayer { id: PlayerId(2), feet, stats: &mut stats_armored };
            resolve_creature_hit(PlayerId(2), Some(Vec3::NEG_Z), 10.0, false, &hit, &mut world, &mut skills, &mut player)
        };
        assert!(armored.damage < unarmored.damage);
        assert_eq!(stats_armored.slow, 0.0);
        assert_ne!(creature_attack_cause(&world, gorgone), "Une créature");
        assert_eq!(creature_attack_cause(&world, usize::MAX), "Une créature");
    }

    #[test]
    fn resolve_creature_hit_skips_affliction_when_creature_missing_or_disabled() {
        let registry = Arc::new(CreatureRegistry::load_default());
        let loup = registry.find("loup").unwrap();
        let mut world = CreatureWorld::new(128.0, 13, registry);
        let mut skills = SkillRunner::new();
        let mut stats = CharacterStats::new(PlayerClass::Adventurer);
        let hit = PlayerHit { player: 0, creature_id: CreatureId(999), species: loup, damage: 0.0, kind: DamageKind::Physical };
        let mut player = SoloPlayer { id: PlayerId(1), feet: Vec3::Y * 128.0, stats: &mut stats };
        let outcome = resolve_creature_hit(PlayerId(1), None, 0.0, true, &hit, &mut world, &mut skills, &mut player);
        assert_eq!(outcome.damage, 0.0);
        assert!(!outcome.parried);
        assert!(outcome.push.is_none());
    }
}
