use super::effects::*;
use super::*;
use herocraft_common::{CreatureRegistry, PlayerClass};
use std::sync::Arc;

/// Événements datés (l'instant en secondes, puis l'événement)
type Timed<T> = Vec<(f32, T)>;

fn world() -> (CreatureWorld, Vec3) {
    let registry = Arc::new(CreatureRegistry::load_default());
    let base_radius = 10_000.0;
    let mut world = CreatureWorld::new(base_radius, 1, registry.clone());
    let feet = Vec3::new(0.0, base_radius as f32, 0.0);
    let species = registry.find("cow").or_else(|| registry.find("vache")).unwrap_or(0);
    let block = world.block_size();
    world.spawn(species, feet + Vec3::new(0.0, 0.0, -2.0 * block));
    world.spawn(species, feet + Vec3::new(0.0, 0.0, 20.0 * block));
    (world, feet)
}

#[test]
fn test_judgment_hits_what_is_in_its_circle_at_impact() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    stats.skills.insert("judgment".into(), 1);
    let mana = stats.mana;
    let mut runner = SkillRunner::new();
    assert_eq!(runner.cast(&catalog, PlayerId(7), &mut stats, "judgment", Vec3::NEG_Z, None), Ok(1));
    assert!(stats.mana < mana, "le mana est payé");
    assert_eq!(runner.cast(&catalog, PlayerId(7), &mut stats, "judgment", Vec3::NEG_Z, None), Err(CastError::Cooldown));

    let near = creatures.creatures()[0].id;
    let health = |w: &CreatureWorld, id| w.creatures().iter().find(|c| c.id == id).map(|c| c.health).unwrap();
    let before = health(&creatures, near);
    // Rien avant l'impact du geste (0,315 s)
    let mut player = SoloPlayer { id: PlayerId(7), feet, stats: &mut stats };
    let tick = runner.tick(0.2, &catalog, &mut creatures, &mut player);
    assert!(tick.impacts.is_empty());
    let tick = runner.tick(0.2, &catalog, &mut creatures, &mut player);
    assert_eq!(tick.impacts.len(), 1);
    assert_eq!(tick.impacts[0].creatures, vec![near], "seule la bête proche est dans le cercle");
    assert!(health(&creatures, near) < before);

    // La recharge passe
    for _ in 0..80 {
        runner.tick(0.1, &catalog, &mut creatures, &mut player);
    }
    assert_eq!(runner.cooldown(PlayerId(7), "judgment"), 0.0);
}

#[test]
fn test_self_effects_shield_and_heal_the_caster() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    stats.skills.insert("faithArmor".into(), 2);
    let mut runner = SkillRunner::new();
    runner.cast(&catalog, PlayerId(1), &mut stats, "faithArmor", Vec3::NEG_Z, None).unwrap();
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    let tick = runner.tick(1.0, &catalog, &mut creatures, &mut player);
    assert_eq!(tick.changed, vec![PlayerId(1)]);
    assert_eq!(stats.shield, 30.0);
    let hp = stats.hp;
    stats.take_hit(10.0, Some(DamageKind::Physical));
    assert_eq!((stats.hp, stats.shield), (hp, 20.0), "le bouclier encaisse");
}

#[test]
fn test_summons_appear_at_the_aimed_point_and_leave_over_the_limit() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let mut stats = CharacterStats::new(PlayerClass::Engineer);
    stats.skills.insert("shrapnelMine".into(), 1);
    stats.stamina = 1000.0;
    let mut runner = SkillRunner::new();
    let mut mines = Vec::new();
    for _ in 0..4 {
        runner.cast(&catalog, PlayerId(3), &mut stats, "shrapnelMine", Vec3::NEG_Z, None).unwrap();
        let mut player = SoloPlayer { id: PlayerId(3), feet, stats: &mut stats };
        let mut summoned = Vec::new();
        for _ in 0..20 {
            summoned.extend(runner.tick(0.5, &catalog, &mut creatures, &mut player).impacts.into_iter().flat_map(|i| i.summoned));
        }
        assert_eq!(summoned.len(), 1, "une mine par lancement");
        mines.extend(summoned);
    }
    // Trois mines au plus au rang 1 : la plus ancienne a disparu
    let present: Vec<herocraft_common::CreatureId> = runner.summoned_by(PlayerId(3)).collect();
    assert_eq!(present, mines[1..].to_vec());
    assert!(creatures.creatures().iter().all(|c| c.id != mines[0]));
    let mine = creatures.creatures().iter().find(|c| c.id == mines[3]).unwrap();
    assert!(mine.tamed && mine.summoner == Some(PlayerId(3)), "alliée du lanceur");
    assert!(mine.position.distance(feet) > creatures.block_size(), "posée devant, au point visé");

    // En quittant la partie, l'ingénieur emporte ses mines
    runner.forget_with(PlayerId(3), &mut creatures);
    assert!(creatures.creatures().iter().all(|c| c.summoner.is_none()));
}

#[test]
fn test_every_summon_skill_is_playable() {
    let catalog = SkillCatalog::load_default();
    for id in [
        "skeletonServant",
        "deathKnight",
        "fleshGolem",
        "lichLord",
        "boneBehemoth",
        "boneWall",
        "ballisticTurret",
        "etheriumBastion",
        "magmaWall",
    ] {
        let def = catalog.get(id).unwrap();
        assert_eq!(def.summons().count(), 1, "{id}");
        assert!(def.is_castable(), "{id}");
    }
}

#[test]
fn test_void_legion_turns_corpses_into_shades_and_the_decoy_copies_its_thief() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let near = creatures.creatures()[0].id;
    let cow = creatures.creatures()[0].species;
    creatures.wound(near, feet, PlayerId(5), 10_000.0);
    let mut stats = CharacterStats::new(PlayerClass::Necromancer);
    stats.skills.insert("voidLegion".into(), 1);
    stats.skills.insert("shadowDecoy".into(), 1);
    stats.mana = 1000.0;
    stats.stamina = 1000.0;
    let mut runner = SkillRunner::new();
    runner.cast(&catalog, PlayerId(5), &mut stats, "voidLegion", Vec3::NEG_Z, None).unwrap();
    let mut player = SoloPlayer { id: PlayerId(5), feet, stats: &mut stats };
    let summoned: Vec<herocraft_common::CreatureId> =
        (0..10).flat_map(|_| runner.tick(0.2, &catalog, &mut creatures, &mut player).impacts).flat_map(|i| i.summoned).collect();
    assert_eq!(summoned.len(), 1, "une ombre par cadavre");
    assert!(creatures.creatures().iter().all(|c| c.id != near), "le cadavre est devenu l'ombre");
    let shade = creatures.creatures().iter().find(|c| c.id == summoned[0]).unwrap();
    assert_eq!(shade.copy, Some(cow as u32));
    assert_eq!(stats.shield, 0.0, "pas de bouclier avant l'implosion");
    // Au bout de leur durée (8 s au rang 1), les ombres implosent en bouclier
    let mut player = SoloPlayer { id: PlayerId(5), feet, stats: &mut stats };
    for _ in 0..40 {
        runner.tick(0.2, &catalog, &mut creatures, &mut player);
    }
    assert!(creatures.creatures().iter().all(|c| c.id != summoned[0]), "l'ombre a implosé");
    assert!(stats.shield > 0.0, "le nécromancien reçoit son bouclier à l'implosion");

    runner.cast(&catalog, PlayerId(5), &mut stats, "shadowDecoy", Vec3::NEG_Z, None).unwrap();
    let mut player = SoloPlayer { id: PlayerId(5), feet, stats: &mut stats };
    let decoy: Vec<herocraft_common::CreatureId> =
        (0..10).flat_map(|_| runner.tick(0.2, &catalog, &mut creatures, &mut player).impacts).flat_map(|i| i.summoned).collect();
    let decoy = creatures.creatures().iter().find(|c| c.id == decoy[0]).unwrap();
    assert_eq!((decoy.copy, decoy.summoner), (Some(herocraft_common::COPY_SUMMONER), Some(PlayerId(5))));
}

#[test]
fn a_druid_form_allows_only_its_two_attacks_and_regeneration_heals() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let mut stats = CharacterStats::new(PlayerClass::Druid);
    for skill in ["ancientStag", "packClaws"] {
        stats.skills.insert(skill.into(), 1);
    }
    stats.mana = 1000.0;
    stats.stamina = 1000.0;
    let mut runner = SkillRunner::new();
    assert_eq!(runner.cast(&catalog, PlayerId(5), &mut stats, "stagAntlers", Vec3::NEG_Z, None), Err(CastError::NotInForm));
    runner.cast(&catalog, PlayerId(5), &mut stats, "ancientStag", Vec3::NEG_Z, None).unwrap();
    assert_eq!(runner.form(PlayerId(5)), Some("ancientStag"));
    assert_eq!(runner.cast(&catalog, PlayerId(5), &mut stats, "packClaws", Vec3::NEG_Z, None), Err(CastError::InForm));
    runner.cast(&catalog, PlayerId(5), &mut stats, "stagAntlers", Vec3::NEG_Z, None).unwrap();
    // Le cerf régénère : la vie remonte
    stats.hp = 10.0;
    let mut player = SoloPlayer { id: PlayerId(5), feet, stats: &mut stats };
    for _ in 0..20 {
        runner.tick(0.25, &catalog, &mut creatures, &mut player);
    }
    assert!(stats.hp > 12.0, "{}", stats.hp);
    // La forme passée, plus d'attaques de cerf
    let mut player = SoloPlayer { id: PlayerId(5), feet, stats: &mut stats };
    for _ in 0..100 {
        runner.tick(0.25, &catalog, &mut creatures, &mut player);
    }
    assert_eq!(runner.form(PlayerId(5)), None);
}

/// Deux joueurs côte à côte
struct Pair<'a> {
    feet: Vec3,
    a: (PlayerId, &'a mut CharacterStats),
    b: (PlayerId, &'a mut CharacterStats),
}

impl SkillPlayers for Pair<'_> {
    fn ids(&self) -> Vec<PlayerId> {
        vec![self.a.0, self.b.0]
    }
    fn feet(&self, id: PlayerId) -> Option<Vec3> {
        (id == self.a.0 || id == self.b.0).then_some(self.feet)
    }
    fn stats_mut(&mut self, id: PlayerId) -> Option<&mut CharacterStats> {
        if id == self.a.0 {
            Some(&mut *self.a.1)
        } else if id == self.b.0 {
            Some(&mut *self.b.1)
        } else {
            None
        }
    }
}

/// Avance jusqu'à la frappe du lancement en attente
fn until_impact(runner: &mut SkillRunner, catalog: &SkillCatalog, creatures: &mut CreatureWorld, players: &mut dyn SkillPlayers) {
    for _ in 0..100 {
        let struck = !runner.tick(0.02, catalog, creatures, players).impacts.is_empty();
        fly(creatures, players, 0.02);
        if struck {
            // Un vrai projectile : il vole jusqu'à son arrêt
            for _ in 0..200 {
                if runner.flights.is_empty() {
                    break;
                }
                runner.tick(0.02, catalog, creatures, players);
                fly(creatures, players, 0.02);
            }
            return;
        }
    }
    panic!("pas de frappe");
}

/// Les projectiles avancent (sans relief), les joueurs `players` pour cibles
fn fly(creatures: &mut CreatureWorld, players: &mut dyn SkillPlayers, dt: f32) {
    let feet: Vec<Vec3> = players.ids().into_iter().filter_map(|id| players.feet(id)).collect();
    creatures.advance_projectiles(dt, &feet);
}

fn health(w: &CreatureWorld, id: CreatureId) -> f32 {
    w.creatures().iter().find(|c| c.id == id).map(|c| c.health).unwrap()
}

/// Un monde de vaches en file devant le lanceur (direction visée : -Z), à ces distances en blocs
fn cows_in_line(distances: &[f32]) -> (CreatureWorld, Vec3, Vec<CreatureId>) {
    let registry = Arc::new(CreatureRegistry::load_default());
    let base_radius = 10_000.0;
    let mut world = CreatureWorld::new(base_radius, 1, registry.clone());
    let feet = Vec3::new(0.0, base_radius as f32, 0.0);
    let cow = registry.find("vache").unwrap();
    let block = world.block_size();
    let ids = distances.iter().map(|d| world.spawn(cow, feet + Vec3::new(0.0, 0.0, -d * block))).collect();
    (world, feet, ids)
}

fn hurt(w: &CreatureWorld, id: CreatureId) -> bool {
    w.creatures().iter().find(|c| c.id == id).is_some_and(|c| c.health < w.registry().get(c.species).unwrap().health)
}

#[test]
fn an_air_blade_flies_and_stops_on_the_first_enemy() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet, cows) = cows_in_line(&[4.0, 7.0]);
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    let mut runner = SkillRunner::new();
    cast_at(&mut runner, &catalog, &mut creatures, &mut stats, feet, "airBlade", None);
    assert!(hurt(&creatures, cows[0]), "la première vache est touchée");
    assert!(!hurt(&creatures, cows[1]), "la lame s'arrête sur elle");
}

#[test]
fn a_piercing_arrow_goes_through_every_enemy_but_not_through_a_wall() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet, cows) = cows_in_line(&[4.0, 7.0, 10.0]);
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    let mut runner = SkillRunner::new();
    cast_at(&mut runner, &catalog, &mut creatures, &mut stats, feet, "piercingArrow", None);
    assert!(cows.iter().all(|&id| hurt(&creatures, id)), "les trois vaches alignées sont touchées");

    // Une barricade (sauvage : du camp d'en face) devant une quatrième vache
    let block = creatures.block_size();
    let cow = creatures.registry().find("vache").unwrap();
    let behind = creatures.spawn(cow, feet + Vec3::new(3.0 * block, 0.0, -9.0 * block));
    let wall = creatures.spawn(creatures.registry().find("portableBarricade").unwrap(), feet + Vec3::new(3.0 * block, 0.0, -5.0 * block));
    creatures.creature_mut(wall).unwrap().yaw = 0.0;
    let mut runner = SkillRunner::new();
    let aim = Vec3::new(3.0, 0.0, -9.0).normalize();
    stats.skills.insert("piercingArrow".into(), 1);
    stats.stamina = 100.0;
    runner.cast(&catalog, PlayerId(1), &mut stats, "piercingArrow", aim, None).unwrap();
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 2.0);
    assert!(!hurt(&creatures, behind), "le mur arrête la flèche perforante");
    // La Frappe d'Étherium traverse tout
    stats.skills.insert("etheriumStrike".into(), 1);
    stats.stamina = 100.0;
    runner.cast(&catalog, PlayerId(1), &mut stats, "etheriumStrike", aim, None).unwrap();
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 3.0);
    assert!(hurt(&creatures, behind), "la Frappe d'Étherium passe le mur");
}

#[test]
fn a_shock_volley_bounces_from_enemy_to_enemy() {
    let catalog = SkillCatalog::load_default();
    // Une vache dans l'axe, trois autres à moins de trois blocs les unes des autres, une loin
    let (mut creatures, feet, _) = cows_in_line(&[]);
    let block = creatures.block_size();
    let cow = creatures.registry().find("vache").unwrap();
    let spots = [(0.0, -6.0), (2.0, -7.0), (4.0, -6.5), (6.0, -7.5), (20.0, -7.0)];
    let cows: Vec<herocraft_common::CreatureId> =
        spots.iter().map(|(x, z)| creatures.spawn(cow, feet + Vec3::new(x * block, 0.0, z * block))).collect();
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    let mut runner = SkillRunner::new();
    cast_at(&mut runner, &catalog, &mut creatures, &mut stats, feet, "shockVolley", None);
    // Au rang 1 : la première touche, puis deux rebonds
    let touched: Vec<bool> = cows.iter().map(|&id| hurt(&creatures, id)).collect();
    assert_eq!(touched, vec![true, true, true, false, false], "trois vaches touchées de proche en proche");
}

#[test]
fn walls_and_wards_against_shots() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet, _) = cows_in_line(&[]);
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    let mut runner = SkillRunner::new();
    // Mur vivant : une garde de face, dans la direction visée
    cast_at(&mut runner, &catalog, &mut creatures, &mut stats, feet, "livingWall", None);
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 0.2);
    let guard = creatures.guards().iter().find(|g| g.key == PlayerId(1)).copied().expect("une garde");
    let (facing, cos) = guard.front.expect("de face");
    assert!(facing.dot(Vec3::NEG_Z) > 0.99 && (cos - 0.5).abs() < 1e-3, "{facing} {cos}");
    // Manteau de Zéphyr : les petits projectiles sont déviés
    cast_at(&mut runner, &catalog, &mut creatures, &mut stats, feet, "zephyrMantle", None);
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 0.2);
    let guard = creatures.guards().iter().find(|g| g.key == PlayerId(1)).copied().unwrap();
    assert_eq!(guard.deflect, Some(herocraft_common::ProjectileSize::Small));
    // Les deux cessent avec leur durée
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 9.0);
    assert!(creatures.guards().is_empty());
    // Rempart Sacré : un mur de lumière qui arrête les tirs, devant le Chapelain
    cast_at(&mut runner, &catalog, &mut creatures, &mut stats, feet, "sacredRampart", None);
    let rampart = creatures.registry().find("sacredRampart").unwrap();
    let wall = creatures.creatures().iter().find(|c| c.species == rampart).expect("le mur est là");
    let ahead = (wall.position - feet).dot(Vec3::NEG_Z) / creatures.block_size();
    assert!((ahead - 3.0).abs() < 0.2, "à trois blocs devant : {ahead}");
}

#[test]
fn purification_heals_and_removes_slow_stun_and_damage_over_time() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    stats.skills.insert("purification".into(), 1);
    stats.hp = 50.0;
    let mut runner = SkillRunner::new();
    runner.cast(&catalog, PlayerId(1), &mut stats, "purification", Vec3::NEG_Z, None).unwrap();
    // Ralenti, étourdi et empoisonné après le lancement, avant la frappe
    stats.apply_slow(0.5, 20.0);
    stats.apply_stun(20.0);
    runner.over_time.push(OverTime {
        caster: PlayerId(9),
        target: SkillTarget::Player(PlayerId(1)),
        per_second: -4.0,
        left: 20.0,
        next: OVER_TIME_STEP,
        moving: 1.0,
        last: None,
        kind: DamageKind::Physical,
    });
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    until_impact(&mut runner, &catalog, &mut creatures, &mut player);
    assert!(stats.hp > 50.0, "la Purification soigne");
    assert!(!stats.is_stunned() && stats.status_speed() == 1.0, "ralenti et étourdissement retirés");
    assert!(runner.over_time.is_empty(), "le poison est retiré");
}

#[test]
fn virtuous_intervention_takes_the_next_hit_whole_then_unlinks() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let mut paladin = CharacterStats::new(PlayerClass::WarPriest);
    paladin.skills.insert("virtuousIntervention".into(), 1);
    paladin.stamina = 100.0;
    let mut ally = CharacterStats::new(PlayerClass::WarPriest);
    let mut runner = SkillRunner::new();
    runner.cast(&catalog, PlayerId(1), &mut paladin, "virtuousIntervention", Vec3::NEG_Z, None).unwrap();
    let mut pair = Pair { feet, a: (PlayerId(1), &mut paladin), b: (PlayerId(2), &mut ally) };
    until_impact(&mut runner, &catalog, &mut creatures, &mut pair);
    assert_eq!(runner.share_damage(PlayerId(2), 20.0), (0.0, Some((PlayerId(1), 20.0))), "le paladin encaisse le coup en entier");
    assert_eq!(runner.share_damage(PlayerId(2), 20.0), (20.0, None), "le lien se défait après un coup");
}

#[test]
fn glimmering_guard_turns_absorbed_damage_into_mana() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    stats.skills.insert("glimmeringGuard".into(), 1);
    stats.stamina = 100.0;
    let mut runner = SkillRunner::new();
    runner.cast(&catalog, PlayerId(1), &mut stats, "glimmeringGuard", Vec3::NEG_Z, None).unwrap();
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    until_impact(&mut runner, &catalog, &mut creatures, &mut player);
    stats.mana = 10.0;
    let hp = stats.hp;
    stats.take_hit(20.0, Some(DamageKind::Magical));
    assert_eq!((stats.hp, stats.mana), (hp, 20.0), "la moitié des dégâts absorbés revient en mana");
    // Un coup physique passe à travers
    stats.take_hit(5.0, Some(DamageKind::Physical));
    assert_eq!(stats.hp, hp - 5.0, "le bouclier n'absorbe que la magie");
    // Le bouclier fini, plus de mana rendu
    stats.regenerate(10.0, false);
    assert_eq!(stats.shield_mana, 0.0);
}

#[test]
fn dawn_weapon_hits_shadow_creatures_harder() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let cow = creatures.creatures()[0].id;
    let rampant = creatures.registry().find("rampant").unwrap();
    let block = creatures.block_size();
    creatures.spawn(rampant, feet + Vec3::new(2.0 * block, 0.0, 0.0));
    let shadow = creatures.creatures().iter().find(|c| c.species == rampant).unwrap().id;
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    stats.skills.insert("dawnWeapon".into(), 1);
    let mut runner = SkillRunner::new();
    assert_eq!(runner.hit_factor(PlayerId(1), shadow, &creatures), 1.0);
    runner.cast(&catalog, PlayerId(1), &mut stats, "dawnWeapon", Vec3::NEG_Z, None).unwrap();
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    until_impact(&mut runner, &catalog, &mut creatures, &mut player);
    assert!((runner.hit_factor(PlayerId(1), cow, &creatures) - 1.4).abs() < 1e-5, "bonus de dégâts ordinaire");
    assert!((runner.hit_factor(PlayerId(1), shadow, &creatures) - 1.8).abs() < 1e-5, "doublé contre une créature de l'ombre");
}

#[test]
fn frenzied_mutilation_heals_per_enemy_hit_and_wounds_on_a_miss() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let cow = creatures.creatures()[0].id;
    creatures.creature_mut(cow).unwrap().health = 1000.0;
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    stats.skills.insert("frenziedMutilation".into(), 1);
    stats.stamina = 100.0;
    stats.hp = 50.0;
    let mut runner = SkillRunner::new();
    runner.cast(&catalog, PlayerId(1), &mut stats, "frenziedMutilation", Vec3::NEG_Z, None).unwrap();
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    until_impact(&mut runner, &catalog, &mut creatures, &mut player);
    assert_eq!(stats.hp, 55.0, "un ennemi touché : un soin");
    // Loin de tout, la rafale manque et blesse
    let far = feet + Vec3::new(0.0, 0.0, 8.0 * creatures.block_size());
    runner.cooldowns.clear();
    runner.cast(&catalog, PlayerId(1), &mut stats, "frenziedMutilation", Vec3::NEG_Z, None).unwrap();
    let mut player = SoloPlayer { id: PlayerId(1), feet: far, stats: &mut stats };
    until_impact(&mut runner, &catalog, &mut creatures, &mut player);
    assert_eq!(stats.hp, 47.0, "aucun ennemi touché : 8 points perdus");
}

#[test]
fn dying_frenzy_grows_with_the_missing_health() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    stats.skills.insert("dyingFrenzy".into(), 1);
    stats.stamina = 100.0;
    let mut runner = SkillRunner::new();
    runner.cast(&catalog, PlayerId(1), &mut stats, "dyingFrenzy", Vec3::NEG_Z, None).unwrap();
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    until_impact(&mut runner, &catalog, &mut creatures, &mut player);
    assert!(runner.buff(PlayerId(1), BuffStat::Damage) < 0.05, "presque rien à pleine vie");
    stats.hp = stats.max_hp * 0.25;
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    runner.tick(0.01, &catalog, &mut creatures, &mut player);
    assert!((runner.buff(PlayerId(1), BuffStat::Damage) - 0.6).abs() < 0.01, "les trois quarts du bonus aux trois quarts de vie perdus");
    assert!((runner.buff(PlayerId(1), BuffStat::AttackSpeed) - 0.3).abs() < 0.01, "sa vitesse d'attaque suit aussi");
    assert_eq!(runner.buff(PlayerId(1), BuffStat::Speed), 0.0, "plus de vitesse de déplacement");
}

#[test]
fn etherium_abomination_explodes_instead_of_dying() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let cow = creatures.creatures()[0].id;
    creatures.creature_mut(cow).unwrap().health = 1000.0;
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    stats.skills.insert("etheriumAbomination".into(), 1);
    stats.stamina = 100.0;
    let mut runner = SkillRunner::new();
    runner.cast(&catalog, PlayerId(1), &mut stats, "etheriumAbomination", Vec3::NEG_Z, None).unwrap();
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    until_impact(&mut runner, &catalog, &mut creatures, &mut player);
    let before = health(&creatures, cow);
    // Il se vide de son sang jusqu'à zéro : la nova part, il survit
    stats.hp = 1.0;
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    let mut novas = 0;
    let mut died = false;
    for _ in 0..40 {
        let tick = runner.tick(0.1, &catalog, &mut creatures, &mut player);
        novas += tick.impacts.len();
        died |= !tick.died.is_empty();
    }
    assert_eq!((novas, died), (1, false), "une nova, et pas de mort");
    assert!(health(&creatures, cow) <= before - 6.0 * SKILL_BASE_DAMAGE, "la nova frappe autour");
    assert!(stats.hp > 0.0 && runner.buff(PlayerId(1), BuffStat::Damage) == 0.0, "il survit, l'Abomination consumée");
    // Sans elle, le même saignement tue
    let mut plain = CharacterStats::new(PlayerClass::WarPriest);
    plain.hp = 1.0;
    runner.over_time.push(OverTime {
        caster: PlayerId(2),
        target: SkillTarget::Player(PlayerId(2)),
        per_second: -4.0,
        left: 5.0,
        next: OVER_TIME_STEP,
        moving: 1.0,
        last: None,
        kind: DamageKind::Physical,
    });
    let mut player = SoloPlayer { id: PlayerId(2), feet, stats: &mut plain };
    let died: Vec<herocraft_common::PlayerId> =
        (0..10).flat_map(|_| runner.tick(0.1, &catalog, &mut creatures, &mut player).died).collect();
    assert_eq!(died, vec![PlayerId(2)]);
}

#[test]
fn condemnation_turns_a_kill_into_a_heal_and_hallowed_hammer_heals_on_each_attack() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let cow = creatures.creatures()[0].id;
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    stats.skills.insert("condemnation".into(), 1);
    stats.skills.insert("hallowedHammer".into(), 1);
    stats.stamina = 100.0;
    let mut runner = SkillRunner::new();
    // Le coup ne tue pas : pas de soin
    creatures.creature_mut(cow).unwrap().health = 1000.0;
    stats.hp = 20.0;
    runner.cast(&catalog, PlayerId(1), &mut stats, "condemnation", Vec3::NEG_Z, None).unwrap();
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    until_impact(&mut runner, &catalog, &mut creatures, &mut player);
    assert!(stats.hp < 25.0, "la cible survit : pas d'explosion de soin");
    // Marteau Consacré : chaque attaque soigne autour de la cible
    runner.cast(&catalog, PlayerId(1), &mut stats, "hallowedHammer", Vec3::NEG_Z, None).unwrap();
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    until_impact(&mut runner, &catalog, &mut creatures, &mut player);
    stats.hp = 20.0;
    let at = creatures.creatures()[0].position;
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    assert_eq!(runner.ride(PlayerId(1), &[at], &mut creatures, &mut player), vec![PlayerId(1)]);
    assert_eq!(stats.hp, 26.0, "un coup d'arme soigne les alliés proches de la cible");
    // Le coup tue : le cadavre éclate en soin
    creatures.creature_mut(cow).unwrap().health = 1.0;
    runner.cooldowns.clear();
    runner.buffs.clear();
    stats.hp = 20.0;
    runner.cast(&catalog, PlayerId(1), &mut stats, "condemnation", Vec3::NEG_Z, None).unwrap();
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    until_impact(&mut runner, &catalog, &mut creatures, &mut player);
    assert!(stats.hp >= 50.0, "30 points rendus autour du cadavre");
}

/// Lance `skill` (rang 1) au point `aimed` et avance jusqu'à sa frappe
fn cast_at(
    runner: &mut SkillRunner,
    catalog: &SkillCatalog,
    creatures: &mut CreatureWorld,
    stats: &mut CharacterStats,
    feet: Vec3,
    skill: &str,
    aimed: Option<Vec3>,
) {
    stats.skills.insert(skill.into(), 1);
    stats.mana = 100.0;
    stats.stamina = 100.0;
    runner.cast(catalog, PlayerId(1), stats, skill, Vec3::NEG_Z, aimed).unwrap();
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats };
    until_impact(runner, catalog, creatures, &mut player);
}

/// Avance de `seconds`, le joueur 1 aux pieds `feet`
fn pass(
    runner: &mut SkillRunner,
    catalog: &SkillCatalog,
    creatures: &mut CreatureWorld,
    stats: &mut CharacterStats,
    feet: Vec3,
    seconds: f32,
) {
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats };
    for _ in 0..(seconds / 0.1).round() as usize {
        runner.tick(0.1, catalog, creatures, &mut player);
        fly(creatures, &mut player, 0.1);
    }
}

#[test]
fn a_miasma_cloud_stays_and_catches_those_who_enter_later() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let block = creatures.block_size();
    let cow = creatures.creatures()[0].id;
    creatures.creature_mut(cow).unwrap().health = 1000.0;
    let spot = feet + Vec3::new(8.0 * block, 0.0, 0.0);
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    let mut runner = SkillRunner::new();
    // Le nuage est posé loin de la bête : elle n'a rien
    cast_at(&mut runner, &catalog, &mut creatures, &mut stats, feet, "miasmaCloud", Some(spot));
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 1.0);
    assert_eq!(health(&creatures, cow), 1000.0);
    // Elle y entre : le nuage la ronge
    creatures.creature_mut(cow).unwrap().position = spot;
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 1.0);
    let inside = health(&creatures, cow);
    assert!(inside < 1000.0, "entrée après la frappe, elle est touchée");
    // Elle en sort : plus rien, alors que le nuage dure encore
    creatures.creature_mut(cow).unwrap().position = feet + Vec3::new(0.0, 0.0, -30.0 * block);
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 1.0);
    let left = health(&creatures, cow);
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 2.0);
    assert_eq!(health(&creatures, cow), left, "sortie du nuage, elle ne souffre plus");
    assert_eq!(runner.zones().count(), 1);
    // Le nuage se dissipe au bout de ses 8 secondes
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 4.0);
    assert_eq!(runner.zones().count(), 0);
}

#[test]
fn a_sanctuary_burns_enemies_and_heals_allies_inside() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let cow = creatures.creatures()[0].id;
    creatures.creature_mut(cow).unwrap().health = 1000.0;
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    let mut runner = SkillRunner::new();
    cast_at(&mut runner, &catalog, &mut creatures, &mut stats, feet, "sanctuary", Some(feet));
    stats.hp = 10.0;
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 2.0);
    assert!(stats.hp >= 13.0, "soigné dans le sanctuaire : {}", stats.hp);
    assert!(health(&creatures, cow) < 1000.0);
    // Sorti du sanctuaire, le soin cesse
    let away = feet + Vec3::new(30.0 * creatures.block_size(), 0.0, 0.0);
    pass(&mut runner, &catalog, &mut creatures, &mut stats, away, 1.0);
    let hp = stats.hp;
    pass(&mut runner, &catalog, &mut creatures, &mut stats, away, 2.0);
    assert_eq!(stats.hp, hp);
}

#[test]
fn a_soothing_mist_hides_its_caster_only_while_inside() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    let mut runner = SkillRunner::new();
    // Le mélange se lance par la Fusion : ici la frappe est posée telle quelle
    runner.pending.push(Pending {
        caster: PlayerId(1),
        skill: "soothingMist".into(),
        rank: 1,
        aim: Vec3::NEG_Z,
        aimed: None,
        left: 0.0,
        crit: false,
        power: 1.0,
        size: 1.0,
        kind: DamageKind::Physical,
    });
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 0.1);
    assert!(stats.is_invisible());
    // Le brouillard le recache tant qu'il y reste
    for _ in 0..30 {
        stats.tick_status(0.1);
        pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 0.1);
    }
    assert!(stats.is_invisible(), "caché tant qu'il est dans le brouillard");
    // Il en sort : le brouillard reste où il a été posé
    let away = feet + Vec3::new(30.0 * creatures.block_size(), 0.0, 0.0);
    for _ in 0..15 {
        stats.tick_status(0.1);
        pass(&mut runner, &catalog, &mut creatures, &mut stats, away, 0.1);
    }
    assert!(!stats.is_invisible(), "dévoilé hors du brouillard");
}

#[test]
fn a_vigor_aura_follows_its_caster_and_speeds_stamina_recovery() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    let mut runner = SkillRunner::new();
    cast_at(&mut runner, &catalog, &mut creatures, &mut stats, feet, "vigorAura", None);
    // L'aura suit le paladin, même loin d'où il l'a lancée
    let away = feet + Vec3::new(30.0 * creatures.block_size(), 0.0, 0.0);
    pass(&mut runner, &catalog, &mut creatures, &mut stats, away, 3.0);
    stats.stamina = 0.0;
    pass(&mut runner, &catalog, &mut creatures, &mut stats, away, 2.0);
    assert!((stats.stamina - 6.0).abs() < 0.5, "+30 % de la récupération au repos : {}", stats.stamina);
    // L'aura finie, plus rien
    pass(&mut runner, &catalog, &mut creatures, &mut stats, away, 12.0);
    stats.stamina = 0.0;
    pass(&mut runner, &catalog, &mut creatures, &mut stats, away, 1.0);
    assert_eq!(stats.stamina, 0.0);
}

#[test]
fn a_soul_storm_heals_the_casters_summons_inside() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let block = creatures.block_size();
    let skeleton = creatures.registry().find("skeletonServant").unwrap();
    let mine = creatures.summon(skeleton, feet + Vec3::new(block, 0.0, 0.0), 0.0, PlayerId(1));
    let theirs = creatures.summon(skeleton, feet + Vec3::new(-block, 0.0, 0.0), 0.0, PlayerId(2));
    creatures.creature_mut(mine).unwrap().health = 5.0;
    creatures.creature_mut(theirs).unwrap().health = 5.0;
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    let mut runner = SkillRunner::new();
    cast_at(&mut runner, &catalog, &mut creatures, &mut stats, feet, "soulStorm", None);
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 1.0);
    assert!(health(&creatures, mine) > 5.0, "l'invocation du lanceur est soignée");
    assert_eq!(health(&creatures, theirs), 5.0, "pas celle d'un autre");
}

#[test]
fn a_magma_wall_leaves_a_lava_pool_that_burns_who_crosses_it() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let block = creatures.block_size();
    let cow = creatures.creatures()[0].id;
    creatures.creature_mut(cow).unwrap().health = 1000.0;
    let spot = feet + Vec3::new(5.0 * block, 0.0, 0.0);
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    let mut runner = SkillRunner::new();
    // Le mélange se lance par la Fusion : ici la frappe est posée telle quelle
    runner.pending.push(Pending {
        caster: PlayerId(1),
        skill: "magmaWall".into(),
        rank: 1,
        aim: Vec3::NEG_Z,
        aimed: Some(spot),
        left: 0.0,
        crit: false,
        power: 1.0,
        size: 1.0,
        kind: DamageKind::Physical,
    });
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 0.5);
    assert_eq!(runner.summoned_by(PlayerId(1)).count(), 1, "le mur est là");
    creatures.creature_mut(cow).unwrap().position = spot + Vec3::new(block, 0.0, 0.0);
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 1.0);
    assert!(health(&creatures, cow) < 1000.0, "la lave brûle qui la traverse");
}

#[test]
fn a_telluric_rampart_marches_forward_then_stops() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let block = creatures.block_size();
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    let mut runner = SkillRunner::new();
    // Donné par le nœud de la Terre : ici la frappe est posée telle quelle
    runner.pending.push(Pending {
        caster: PlayerId(1),
        skill: "telluricRampart".into(),
        rank: 1,
        aim: Vec3::NEG_Z,
        aimed: None,
        left: 0.0,
        crit: false,
        power: 1.0,
        size: 1.0,
        kind: DamageKind::Physical,
    });
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 0.1);
    let wall = runner.summoned_by(PlayerId(1)).next().expect("le mur");
    let at = |c: &CreatureWorld| c.creatures().iter().find(|x| x.id == wall).unwrap().position;
    let start = at(&creatures);
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 3.0);
    let moved = (at(&creatures) - start).dot(Vec3::NEG_Z) / block;
    assert!((moved - 6.0).abs() < 0.3, "le mur avance de six blocs vers la visée : {moved}");
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 1.0);
    assert!(((at(&creatures) - start).dot(Vec3::NEG_Z) / block - moved).abs() < 0.01, "puis il s'arrête");
}

#[test]
fn mechanical_overload_heals_shields_and_hastes_only_the_casters_turrets() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let block = creatures.block_size();
    let turret = creatures.registry().find("ballisticTurret").unwrap();
    let mine = creatures.summon(turret, feet + Vec3::new(3.0 * block, 0.0, 0.0), 0.0, PlayerId(1));
    let theirs = creatures.summon(turret, feet + Vec3::new(-3.0 * block, 0.0, 0.0), 0.0, PlayerId(2));
    creatures.creature_mut(mine).unwrap().health = 10.0;
    creatures.creature_mut(theirs).unwrap().health = 10.0;
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    stats.hp = 50.0;
    let mut runner = SkillRunner::new();
    cast_at(&mut runner, &catalog, &mut creatures, &mut stats, feet, "mechanicalOverload", None);
    assert_eq!(health(&creatures, mine), 40.0, "la tourelle du lanceur est réparée");
    assert_eq!(health(&creatures, theirs), 10.0, "pas celle d'un autre");
    assert_eq!(stats.hp, 50.0, "plus de soin aux joueurs");
    let c = creatures.creatures().iter().find(|c| c.id == mine).unwrap();
    assert!(c.is_hasted() && c.has_shield(), "pressée et protégée");
}

#[test]
fn traps_dropped_by_an_eradication_trap_vanish_if_nothing_triggers_them() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    let mut runner = SkillRunner::new();
    let mine = creatures.registry().find("shrapnelMine").unwrap();
    let id = creatures.summon(mine, feet + Vec3::new(0.0, 0.0, 40.0 * creatures.block_size()), 0.0, PlayerId(1));
    creatures.spawned.push((PlayerId(1), id, 2.0));
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 1.0);
    assert_eq!(runner.summoned_by(PlayerId(1)).collect::<Vec<_>>(), vec![id]);
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 1.5);
    assert_eq!(runner.summoned_by(PlayerId(1)).count(), 0);
}

#[test]
fn the_first_attack_out_of_invisibility_is_critical_and_reveals() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let cow = creatures.creatures()[0].id;
    creatures.creature_mut(cow).unwrap().health = 1000.0;
    let mut stats = CharacterStats::new(PlayerClass::Rogue);
    stats.skills.insert("shadowVeil".into(), 1);
    stats.skills.insert("ambush".into(), 1);
    let mut runner = SkillRunner::new();
    runner.cast(&catalog, PlayerId(4), &mut stats, "shadowVeil", Vec3::NEG_Z, None).unwrap();
    until_impact(&mut runner, &catalog, &mut creatures, &mut SoloPlayer { id: PlayerId(4), feet, stats: &mut stats });
    assert!(stats.is_invisible(), "le voile ne rend pas invisible");

    runner.cast(&catalog, PlayerId(4), &mut stats, "ambush", Vec3::NEG_Z, None).unwrap();
    assert!(!stats.is_invisible(), "l'attaque ne dévoile pas");
    until_impact(&mut runner, &catalog, &mut creatures, &mut SoloPlayer { id: PlayerId(4), feet, stats: &mut stats });
    let expected = 2.4 * SKILL_BASE_DAMAGE * CRITICAL_FACTOR;
    assert!((1000.0 - health(&creatures, cow) - expected).abs() < 0.01, "pas de critique : {} dégâts", 1000.0 - health(&creatures, cow));
}

#[test]
fn marks_and_critical_buffs_raise_the_critical_chance() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let cow = creatures.creatures()[0].id;
    creatures.creature_mut(cow).unwrap().health = 1000.0;
    let mut stats = CharacterStats::new(PlayerClass::Archer);
    stats.skills.insert("deadlyHunt".into(), 1);
    stats.skills.insert("hawkEye".into(), 1);
    let mut runner = SkillRunner::new();
    // Chasse mortelle : le point faible est toujours trouvé
    runner.cast(&catalog, PlayerId(2), &mut stats, "deadlyHunt", Vec3::NEG_Z, None).unwrap();
    until_impact(&mut runner, &catalog, &mut creatures, &mut SoloPlayer { id: PlayerId(2), feet, stats: &mut stats });
    let expected = 1.8 * SKILL_BASE_DAMAGE * CRITICAL_FACTOR;
    assert!((1000.0 - health(&creatures, cow) - expected).abs() < 0.01, "pas de critique : {} dégâts", 1000.0 - health(&creatures, cow));

    runner.tick(1.0, &catalog, &mut creatures, &mut SoloPlayer { id: PlayerId(2), feet, stats: &mut stats });
    assert_eq!(runner.critical_chance(PlayerId(2), cow), 0.0, "la marque de la chasse ne dure pas");
    runner.cast(&catalog, PlayerId(2), &mut stats, "hawkEye", Vec3::NEG_Z, None).unwrap();
    until_impact(&mut runner, &catalog, &mut creatures, &mut SoloPlayer { id: PlayerId(2), feet, stats: &mut stats });
    assert!(
        (runner.critical_chance(PlayerId(2), cow) - 0.3).abs() < 1e-6,
        "l'œil de faucon : {}",
        runner.critical_chance(PlayerId(2), cow)
    );

    // Sur mille tirages à 30 %, à peu près trois cents critiques
    let crits = (0..1000).filter(|_| runner.roll() < 0.3).count();
    assert!((240..360).contains(&crits), "{crits} critiques");
}

#[test]
fn a_tracer_round_marks_and_a_radiant_strike_blinds() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let cow = creatures.creatures()[0].id;
    creatures.creature_mut(cow).unwrap().health = 1000.0;
    let mut stats = CharacterStats::new(PlayerClass::Ranger);
    stats.skills.insert("tracerRound".into(), 1);
    stats.skills.insert("radiantStrike".into(), 1);
    let mut runner = SkillRunner::new();
    runner.cast(&catalog, PlayerId(3), &mut stats, "tracerRound", Vec3::NEG_Z, None).unwrap();
    until_impact(&mut runner, &catalog, &mut creatures, &mut SoloPlayer { id: PlayerId(3), feet, stats: &mut stats });
    assert!(runner.critical_chance(PlayerId(3), cow) > 0.0, "la balle traçante ne marque pas");
    assert_eq!(runner.critical_chance(PlayerId(4), cow), 0.0, "la marque ne sert que son tireur");

    runner.cast(&catalog, PlayerId(3), &mut stats, "radiantStrike", Vec3::NEG_Z, None).unwrap();
    until_impact(&mut runner, &catalog, &mut creatures, &mut SoloPlayer { id: PlayerId(3), feet, stats: &mut stats });
    assert!(creatures.is_blind(cow), "la frappe radieuse n'aveugle pas");
}

#[test]
fn supreme_intervention_raises_the_fallen_ally_with_half_his_life() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let mut chaplain = CharacterStats::new(PlayerClass::Chaplain);
    chaplain.skills.insert("supremeIntervention".into(), 1);
    chaplain.mana = 1000.0;
    let mut ally = CharacterStats::new(PlayerClass::Soldier);
    // Tombé : le serveur l'a déjà ranimé, il attend sur son écran de mort
    ally.fallen = true;
    let mut runner = SkillRunner::new();
    runner.cast(&catalog, PlayerId(1), &mut chaplain, "supremeIntervention", Vec3::NEG_Z, None).unwrap();
    until_impact(&mut runner, &catalog, &mut creatures, &mut Pair { feet, a: (PlayerId(1), &mut chaplain), b: (PlayerId(2), &mut ally) });
    assert!(!ally.fallen && ally.revived == 1, "l'allié n'est pas relevé");
    assert!((ally.hp - 0.5 * ally.max_hp).abs() < 0.01, "relevé avec {} / {}", ally.hp, ally.max_hp);
    assert_eq!(chaplain.revived, 0, "le chapelain debout n'est pas « relevé »");
}

#[test]
fn a_stunned_player_cannot_cast() {
    let catalog = SkillCatalog::load_default();
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    stats.skills.insert("judgment".into(), 1);
    stats.apply_stun(1.0);
    let mut runner = SkillRunner::new();
    assert_eq!(runner.cast(&catalog, PlayerId(7), &mut stats, "judgment", Vec3::NEG_Z, None), Err(CastError::Stunned));
    stats.tick_status(1.5);
    assert_eq!(runner.cast(&catalog, PlayerId(7), &mut stats, "judgment", Vec3::NEG_Z, None), Ok(1));
}
#[test]
fn fusion_mixes_the_last_two_spells_or_amplifies_the_same_element() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let cow = creatures.creatures()[0].id;
    let at = creatures.creatures()[0].position;
    creatures.creature_mut(cow).unwrap().health = 1000.0;
    let mut stats = CharacterStats::new(PlayerClass::Sorcerer);
    for skill in ["fire", "water", "fusion"] {
        stats.skills.insert(skill.into(), 1);
    }
    stats.mana = 10_000.0;
    let mut runner = SkillRunner::new();
    let run = |runner: &mut SkillRunner, stats: &mut CharacterStats, creatures: &mut CreatureWorld| {
        until_impact(runner, &catalog, creatures, &mut SoloPlayer { id: PlayerId(6), feet, stats });
        runner.tick(6.0, &catalog, creatures, &mut SoloPlayer { id: PlayerId(6), feet, stats });
    };
    assert_eq!(runner.cast(&catalog, PlayerId(6), &mut stats, "fusion", Vec3::NEG_Z, Some(at)), Err(CastError::FusionEmpty));
    assert_eq!(runner.cast(&catalog, PlayerId(6), &mut stats, "scaldingTyphoon", Vec3::NEG_Z, Some(at)), Err(CastError::FusionOnly));

    // Feu puis eau : le Typhon Bouillant, s'il est appris
    runner.cast(&catalog, PlayerId(6), &mut stats, "igneousOrb", Vec3::NEG_Z, Some(at)).unwrap();
    run(&mut runner, &mut stats, &mut creatures);
    runner.cast(&catalog, PlayerId(6), &mut stats, "foamingWhip", Vec3::NEG_Z, None).unwrap();
    run(&mut runner, &mut stats, &mut creatures);
    assert_eq!(runner.cast(&catalog, PlayerId(6), &mut stats, "fusion", Vec3::NEG_Z, Some(at)), Err(CastError::FusionLocked));
    stats.skills.insert("scaldingTyphoon".into(), 1);
    let casting = runner.cast_as(&catalog, PlayerId(6), &mut stats, "fusion", Vec3::NEG_Z, Some(at)).unwrap();
    assert_eq!((casting.skill.as_str(), casting.amplified), ("scaldingTyphoon", false));
    run(&mut runner, &mut stats, &mut creatures);
    assert!(runner.recent_spells(PlayerId(6)).is_empty(), "la Fusion consomme ses deux sorts");

    // Deux orbes : la seconde relancée amplifiée
    runner.cast(&catalog, PlayerId(6), &mut stats, "igneousOrb", Vec3::NEG_Z, Some(at)).unwrap();
    run(&mut runner, &mut stats, &mut creatures);
    runner.cast(&catalog, PlayerId(6), &mut stats, "igneousOrb", Vec3::NEG_Z, Some(at)).unwrap();
    run(&mut runner, &mut stats, &mut creatures);
    let before = health(&creatures, cow);
    let mana = stats.mana;
    let casting = runner.cast_as(&catalog, PlayerId(6), &mut stats, "fusion", Vec3::NEG_Z, Some(at)).unwrap();
    assert_eq!((casting.skill.as_str(), casting.amplified), ("igneousOrb", true));
    assert!((mana - stats.mana - 12.0 * 1.5).abs() < 0.01, "coût amplifié : {}", mana - stats.mana);
    until_impact(&mut runner, &catalog, &mut creatures, &mut SoloPlayer { id: PlayerId(6), feet, stats: &mut stats });
    let expected = 1.3 * SKILL_BASE_DAMAGE * 1.75;
    assert!((before - health(&creatures, cow) - expected).abs() < 0.01, "dégâts amplifiés : {}", before - health(&creatures, cow));
    assert!(runner.cooldown(PlayerId(6), "fusion") > 0.0, "la Fusion a sa propre recharge");
}

#[test]
fn martyrs_mark_shares_the_allys_damage_with_the_chaplain() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let mut chaplain = CharacterStats::new(PlayerClass::Chaplain);
    chaplain.skills.insert("martyrsMark".into(), 1);
    let mut ally = CharacterStats::new(PlayerClass::Soldier);
    let mut runner = SkillRunner::new();
    runner.cast(&catalog, PlayerId(1), &mut chaplain, "martyrsMark", Vec3::NEG_Z, None).unwrap();
    until_impact(&mut runner, &catalog, &mut creatures, &mut Pair { feet, a: (PlayerId(1), &mut chaplain), b: (PlayerId(2), &mut ally) });
    let (kept, shared) = runner.share_damage(PlayerId(2), 10.0);
    assert!((kept - 6.0).abs() < 1e-4 && shared == Some((PlayerId(1), 4.0)), "{kept} {shared:?}");
    assert_eq!(runner.share_damage(PlayerId(1), 10.0), (10.0, None), "le chapelain ne se lie pas à lui-même");
}

#[test]
fn a_detonating_mark_seeks_the_marked_beast_and_hawk_eye_reaches_further() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let cow = creatures.creatures()[0].id;
    creatures.creature_mut(cow).unwrap().health = 1000.0;
    let block = creatures.block_size();
    let mut stats = CharacterStats::new(PlayerClass::Ranger);
    stats.skills.insert("tracerRound".into(), 1);
    stats.skills.insert("detonatingMark".into(), 1);
    stats.mana = 1000.0;
    let mut runner = SkillRunner::new();
    runner.cast(&catalog, PlayerId(3), &mut stats, "tracerRound", Vec3::NEG_Z, None).unwrap();
    until_impact(&mut runner, &catalog, &mut creatures, &mut SoloPlayer { id: PlayerId(3), feet, stats: &mut stats });
    let before = health(&creatures, cow);
    // Visé loin de la vache, à dix blocs sur le côté : le tir la retrouve
    runner.cast(&catalog, PlayerId(3), &mut stats, "detonatingMark", Vec3::X, Some(feet + Vec3::X * 10.0 * block)).unwrap();
    until_impact(&mut runner, &catalog, &mut creatures, &mut SoloPlayer { id: PlayerId(3), feet, stats: &mut stats });
    assert!(health(&creatures, cow) < before, "le tir n'a pas cherché la bête marquée");

    let mut archer = CharacterStats::new(PlayerClass::Archer);
    archer.skills.insert("hawkEye".into(), 1);
    runner.cast(&catalog, PlayerId(4), &mut archer, "hawkEye", Vec3::NEG_Z, None).unwrap();
    until_impact(&mut runner, &catalog, &mut creatures, &mut SoloPlayer { id: PlayerId(4), feet, stats: &mut archer });
    assert!((runner.buff(PlayerId(4), BuffStat::Range) - 0.3).abs() < 1e-6, "l'œil de faucon n'allonge pas la portée");
}

#[test]
fn deadly_hunt_bleeds_harder_while_the_beast_moves() {
    let catalog = SkillCatalog::load_default();
    let bled = |moves: bool| {
        let (mut creatures, feet) = world();
        let cow = creatures.creatures()[0].id;
        creatures.creature_mut(cow).unwrap().health = 1000.0;
        let block = creatures.block_size();
        let mut stats = CharacterStats::new(PlayerClass::Archer);
        stats.skills.insert("deadlyHunt".into(), 1);
        let mut runner = SkillRunner::new();
        runner.cast(&catalog, PlayerId(2), &mut stats, "deadlyHunt", Vec3::NEG_Z, None).unwrap();
        until_impact(&mut runner, &catalog, &mut creatures, &mut SoloPlayer { id: PlayerId(2), feet, stats: &mut stats });
        let after_hit = health(&creatures, cow);
        for _ in 0..20 {
            if moves {
                creatures.creature_mut(cow).unwrap().position += Vec3::X * 0.5 * block;
            }
            runner.tick(0.25, &catalog, &mut creatures, &mut SoloPlayer { id: PlayerId(2), feet, stats: &mut stats });
        }
        after_hit - health(&creatures, cow)
    };
    let (still, moving) = (bled(false), bled(true));
    assert!(still > 0.0 && moving > 2.0 * still, "immobile {still}, en mouvement {moving}");
}

/// Lance `skill` (rang 1) et avance de `seconds` par pas de 0,02 s : les frappes et les
/// déplacements rendus, avec l'instant où ils arrivent
fn run_moving(
    runner: &mut SkillRunner,
    catalog: &SkillCatalog,
    creatures: &mut CreatureWorld,
    stats: &mut CharacterStats,
    feet: Vec3,
    skill: &str,
    seconds: f32,
) -> (Timed<SkillImpact>, Timed<SkillMove>) {
    stats.skills.insert(skill.into(), 1);
    stats.mana = 100.0;
    stats.stamina = 100.0;
    runner.cast(catalog, PlayerId(1), stats, skill, Vec3::NEG_Z, None).unwrap();
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats };
    let (mut impacts, mut moves) = (Vec::new(), Vec::new());
    for i in 1..=(seconds / 0.02).round() as usize {
        fly(creatures, &mut player, 0.02);
        let tick = runner.tick(0.02, catalog, creatures, &mut player);
        let t = i as f32 * 0.02;
        impacts.extend(tick.impacts.into_iter().map(|x| (t, x)));
        moves.extend(tick.moves.into_iter().map(|m| (t, m.1)));
    }
    (impacts, moves)
}

#[test]
fn phantom_shot_teleports_behind_the_target_and_faces_it() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let block = creatures.block_size();
    let cow = creatures.creatures()[0].position;
    let mut stats = CharacterStats::new(PlayerClass::Rogue);
    let mut runner = SkillRunner::new();
    let (impacts, moves) = run_moving(&mut runner, &catalog, &mut creatures, &mut stats, feet, "phantomShot", 1.0);
    // Le tir part, puis touche la vache
    let impacts: Vec<_> = impacts.into_iter().filter(|i| i.1.contact).collect();
    assert_eq!(impacts.len(), 1);
    let [(t, SkillMove::Teleport { feet: arrival, look })] = moves.as_slice() else { panic!("une téléportation : {moves:?}") };
    assert!((*t - impacts[0].0).abs() < 1e-3, "à l'impact");
    // 1,5 bloc au-delà de la vache, vue depuis le lanceur (droit devant, vers -Z)
    assert!(arrival.distance(cow + Vec3::NEG_Z * 1.5 * block) < 0.05 * block, "arrivée {arrival}, vache {cow}");
    assert!(look.z > 0.8, "regard vers la vache : {look}");

    // Rien de touché : pas de téléportation
    let (mut creatures, feet) = world();
    let mut runner = SkillRunner::new();
    stats.skills.insert("phantomShot".into(), 1);
    stats.stamina = 100.0;
    runner.cast(&catalog, PlayerId(1), &mut stats, "phantomShot", Vec3::X, None).unwrap();
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    let moved = (0..50).any(|_| !runner.tick(0.02, &catalog, &mut creatures, &mut player).moves.is_empty());
    assert!(!moved);
}

#[test]
fn a_grapple_bolt_needs_an_aimed_block_and_costs_nothing_without_one() {
    let catalog = SkillCatalog::load_default();
    let mut stats = CharacterStats::new(PlayerClass::Rogue);
    stats.skills.insert("grappleBolt".into(), 1);
    let stamina = stats.stamina;
    let mut runner = SkillRunner::new();
    assert_eq!(runner.cast(&catalog, PlayerId(1), &mut stats, "grappleBolt", Vec3::NEG_Z, None), Err(CastError::NothingToGrab));
    assert_eq!(stats.stamina, stamina, "rien n'est payé");
    assert_eq!(runner.cooldown(PlayerId(1), "grappleBolt"), 0.0);
    assert!(runner.cast(&catalog, PlayerId(1), &mut stats, "grappleBolt", Vec3::NEG_Z, Some(Vec3::new(0.0, 10_000.0, -50.0))).is_ok());
}

#[test]
fn celestial_execution_launches_teleports_above_then_slams() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let block = creatures.block_size();
    let id = creatures.creatures()[0].id;
    let cow = creatures.creatures()[0].position;
    let mut stats = CharacterStats::new(PlayerClass::WindBlade);
    let mut runner = SkillRunner::new();
    let (impacts, moves) = run_moving(&mut runner, &catalog, &mut creatures, &mut stats, feet, "celestialExecution", 1.5);
    assert!(creatures.is_airborne(id), "la vache est projetée");
    // Deux frappes : la projection, puis la seconde, 0,6 s plus tard, sur la même vache
    assert_eq!(impacts.len(), 2, "{impacts:?}");
    assert!((impacts[1].0 - impacts[0].0 - 0.6).abs() < 0.03);
    assert_eq!(impacts[1].1.creatures, vec![id]);
    // Téléporté 0,5 s après la frappe, un bloc au-dessus d'elle, le regard vers le bas
    let [(t, SkillMove::Teleport { feet: arrival, look })] = moves.as_slice() else { panic!("une téléportation : {moves:?}") };
    assert!((*t - impacts[0].0 - 0.5).abs() < 0.03);
    assert!(arrival.distance(cow + cow.normalize() * block) < 0.05 * block);
    assert!(look.dot(cow.normalize()) < -0.5, "regard vers la vache, en dessous : {look}");
}

#[test]
fn lightning_assault_pulls_the_hunter_to_the_target_then_strikes() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let id = creatures.creatures()[0].id;
    let cow = creatures.creatures()[0].position;
    let before = health(&creatures, id);
    let mut stats = CharacterStats::new(PlayerClass::MonsterHunter);
    let mut runner = SkillRunner::new();
    let (impacts, moves) = run_moving(&mut runner, &catalog, &mut creatures, &mut stats, feet, "lightningAssault", 1.5);
    let [(_, SkillMove::Pull { to, speed, stop })] = moves.as_slice() else { panic!("une traction : {moves:?}") };
    assert_eq!((*to, *speed, *stop), (cow, 30.0, 1.2));
    // La frappe plongeante, 0,35 s après la traction : elle blesse et étourdit
    assert_eq!(impacts.len(), 2, "{impacts:?}");
    assert!((impacts[1].0 - impacts[0].0 - 0.35).abs() < 0.03);
    assert_eq!(impacts[1].1.creatures, vec![id]);
    assert!(health(&creatures, id) < before);
}

#[test]
fn a_teleport_spot_follows_the_line_from_caster_to_target() {
    use herocraft_common::skills::{Ranked, Teleport};
    let up = Vec3::Y;
    let target = up * 100.0;
    let feet = target + Vec3::X * 5.0;
    let side = Teleport {
        behind: Ranked::One(-1.0),
        above: Ranked::One(0.0),
        side: Ranked::One(2.0),
        face: Facing::Away,
        delay: Ranked::One(0.0),
    };
    let (arrival, look) = teleport_spot(&side, 1, feet, target, Vec3::NEG_X, 1.0);
    // Entre la cible et le lanceur (un bloc vers lui), deux blocs sur la droite de la cible
    let right = Vec3::NEG_X.cross(up);
    assert!(arrival.distance(target + Vec3::X + right * 2.0) < 1e-4, "{arrival}");
    assert!(look.dot(arrival - target) > 0.0, "dos à la cible");
}

/// Lance `skill` au rang 1, regard vers `aim`, et avance jusqu'à sa frappe
fn cast_and_strike(
    runner: &mut SkillRunner,
    catalog: &SkillCatalog,
    creatures: &mut CreatureWorld,
    feet: Vec3,
    stats: &mut CharacterStats,
    skill: &str,
    aim: Vec3,
) {
    stats.skills.insert(skill.into(), 1);
    stats.stamina = 1000.0;
    stats.mana = 1000.0;
    runner.cast(catalog, PlayerId(1), stats, skill, aim, None).unwrap();
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats };
    for _ in 0..40 {
        if !runner.tick(0.05, catalog, creatures, &mut player).impacts.is_empty() {
            return;
        }
    }
    panic!("{skill} n'a pas frappé");
}

#[test]
fn a_riposte_parries_the_first_blow_from_the_front_and_strikes_back() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let near = creatures.creatures()[0].id;
    let toward = (creatures.position(near).unwrap() - feet).normalize();
    let mut stats = CharacterStats::new(PlayerClass::Champion);
    let mut runner = SkillRunner::new();
    cast_and_strike(&mut runner, &catalog, &mut creatures, feet, &mut stats, "perfectRiposte", toward);
    assert_eq!(runner.guarding(PlayerId(1)), Some("perfectRiposte"));
    let health = |w: &CreatureWorld| w.creatures().iter().find(|c| c.id == near).map(|c| c.health).unwrap();
    let before = health(&creatures);

    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    let parry = runner.parry(PlayerId(1), Some(toward), near, 10.0, "physical", &mut creatures, &mut player);
    assert!(parry.parried && parry.damage == 0.0, "le coup de face est paré en entier");
    let impact = parry.impact.expect("la riposte part");
    assert!(impact.parried && impact.creatures.contains(&near), "la riposte touche l'attaquant");
    assert!(health(&creatures) < before);
    // Un seul coup paré : le suivant passe
    let again = runner.parry(PlayerId(1), Some(toward), near, 10.0, "physical", &mut creatures, &mut player);
    assert!(!again.parried && again.damage == 10.0);
    assert_eq!(runner.guarding(PlayerId(1)), None);
}

#[test]
fn a_frontal_guard_does_not_stop_a_blow_from_behind_nor_magic() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let near = creatures.creatures()[0].id;
    let toward = (creatures.position(near).unwrap() - feet).normalize();
    let mut stats = CharacterStats::new(PlayerClass::Champion);
    let mut runner = SkillRunner::new();
    cast_and_strike(&mut runner, &catalog, &mut creatures, feet, &mut stats, "ironGuard", toward);
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    let back = runner.parry(PlayerId(1), Some(-toward), near, 10.0, "physical", &mut creatures, &mut player);
    assert!(!back.parried && back.damage == 10.0, "le dos n'est pas gardé");
    let magic = runner.parry(PlayerId(1), Some(toward), near, 10.0, "magical", &mut creatures, &mut player);
    assert!(!magic.parried, "la Garde de fer ne bloque que le physique");
    let front = runner.parry(PlayerId(1), Some(toward), near, 10.0, "physical", &mut creatures, &mut player);
    assert!(front.parried && front.damage == 0.0 && front.impact.is_none(), "bloqué, sans riposte");
    assert_eq!(runner.guarding(PlayerId(1)), Some("ironGuard"), "elle pare jusqu'à la fin de sa fenêtre");
}

#[test]
fn a_parry_that_parries_nothing_doubles_its_cooldown() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let mut stats = CharacterStats::new(PlayerClass::Champion);
    let mut runner = SkillRunner::new();
    cast_and_strike(&mut runner, &catalog, &mut creatures, feet, &mut stats, "perfectRiposte", Vec3::NEG_Z);
    let left = runner.cooldown(PlayerId(1), "perfectRiposte");
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    let mut missed = Vec::new();
    for _ in 0..20 {
        missed.extend(runner.tick(0.1, &catalog, &mut creatures, &mut player).missed);
    }
    assert_eq!(missed, vec![(PlayerId(1), "perfectRiposte".to_string(), 10.0)]);
    let now = runner.cooldown(PlayerId(1), "perfectRiposte");
    assert!((now - (left - 2.0 + 10.0)).abs() < 0.01, "dix secondes de plus : {left} puis {now}");

    // La Garde de fer, qui ne riposte pas, garde sa recharge
    cast_and_strike(&mut runner, &catalog, &mut creatures, feet, &mut stats, "ironGuard", Vec3::NEG_Z);
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    let missed: Vec<_> = (0..50).flat_map(|_| runner.tick(0.1, &catalog, &mut creatures, &mut player).missed).collect();
    assert!(missed.is_empty());
}

#[test]
fn immunities_lift_and_ignore_stun_knockback_and_damage() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let mut stats = CharacterStats::new(PlayerClass::Champion);
    let mut runner = SkillRunner::new();
    cast_and_strike(&mut runner, &catalog, &mut creatures, feet, &mut stats, "phalanx", Vec3::NEG_Z);
    assert!(runner.immune(PlayerId(1), Status::Stun) && runner.immune(PlayerId(1), Status::Knockback));
    assert!(!runner.immune(PlayerId(1), Status::Damage));

    cast_and_strike(&mut runner, &catalog, &mut creatures, feet, &mut stats, "divineAegis", Vec3::NEG_Z);
    assert_eq!(runner.damage_taken_factor(PlayerId(1), DamageKind::Physical), 0.0, "l'Égide rend insensible aux dégâts");
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    for _ in 0..30 {
        runner.tick(0.1, &catalog, &mut creatures, &mut player);
    }
    assert!(runner.damage_taken_factor(PlayerId(1), DamageKind::Physical) > 0.0, "puis l'immunité passe");

    // Inarrêtable : l'étourdissement en cours tombe
    stats.apply_stun(5.0);
    stats.skills.insert("voidWarmaster".into(), 1);
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    runner.apply_to_player(
        &EffectEntry {
            effect: Effect::Immune { from: vec![Status::Stun], duration: herocraft_common::skills::Ranked::One(3.0) },
            to: None,
        },
        PlayerId(1),
        1,
        1.0,
        "voidWarmaster",
        PlayerId(1),
        &mut player,
    );
    assert!(!stats.is_stunned());
    let immune = runner.immunities(PlayerId(1));
    assert!(immune.contains(&Status::Stun) && immune.contains(&Status::Knockback));
}

#[test]
fn guard_breaker_breaks_the_guard_of_a_village_guard() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let block = creatures.block_size();
    let species = creatures.registry().find("garde").expect("garde");
    let at = feet + Vec3::new(2.0 * block, 0.0, 0.0);
    creatures.spawn(species, at);
    let guard = creatures.creatures().iter().find(|c| c.species == species).map(|c| c.id).unwrap();
    assert!(creatures.guarding(guard));
    // De face, la garde retire sa part ; de dos, rien
    let facing = herocraft_common::yaw_direction(at, creatures.creatures().iter().find(|c| c.id == guard).unwrap().yaw);
    assert!((creatures.guard_against(guard, at + facing * block) - 0.6).abs() < 1e-4);
    assert_eq!(creatures.guard_against(guard, at - facing * block), 0.0);

    let mut stats = CharacterStats::new(PlayerClass::Soldier);
    let mut runner = SkillRunner::new();
    cast_and_strike(&mut runner, &catalog, &mut creatures, feet, &mut stats, "guardBreaker", Vec3::X);
    assert!(!creatures.guarding(guard), "Brise-Garde la brise");
    assert_eq!(creatures.guard_against(guard, at + facing * block), 0.0);
}

/// Une bête de l'espèce `species` aux pieds du joueur, très solide pour compter les dégâts
fn armored(creatures: &mut CreatureWorld, feet: Vec3, species: &str) -> CreatureId {
    let index = creatures.registry().find(species).unwrap();
    let block = creatures.block_size();
    creatures.spawn(index, feet + Vec3::new(0.0, 0.0, -2.0 * block));
    let id = creatures.creatures().iter().rev().find(|c| c.species == index).unwrap().id;
    creatures.creature_mut(id).unwrap().health = 10_000.0;
    id
}

/// Dégâts que prend la bête `id` d'un coup de 10 points de type `kind` qui perce `pierce`
fn blow(creatures: &mut CreatureWorld, id: CreatureId, feet: Vec3, kind: DamageKind, pierce: f32) -> f32 {
    let before = health(creatures, id);
    creatures.wound_with(id, feet, PlayerId(1), 10.0, kind, pierce);
    let after = health(creatures, id);
    creatures.creature_mut(id).unwrap().health = 10_000.0;
    before - after
}

#[test]
fn armor_reduces_physical_blows_and_resistance_magical_ones() {
    let (mut creatures, feet) = world();
    let cow = creatures.creatures()[0].id;
    assert_eq!(blow(&mut creatures, cow, feet, DamageKind::Physical, 0.0), 10.0, "une vache n'a pas d'armure");
    // Chevalier de la mort : armure 80, résistance 20
    let knight = armored(&mut creatures, feet, "deathKnight");
    assert!((blow(&mut creatures, knight, feet, DamageKind::Physical, 0.0) - 1000.0 / 180.0).abs() < 1e-3);
    assert!((blow(&mut creatures, knight, feet, DamageKind::Magical, 0.0) - 1000.0 / 120.0).abs() < 1e-3);
    // Percer la moitié de l'armure : 40 au lieu de 80
    assert!((blow(&mut creatures, knight, feet, DamageKind::Physical, 0.5) - 1000.0 / 140.0).abs() < 1e-3);
    assert!((blow(&mut creatures, knight, feet, DamageKind::Physical, 1.0) - 10.0).abs() < 1e-3, "tout percer, c'est comme sans armure");
    assert!(
        (blow(&mut creatures, knight, feet, DamageKind::Magical, 1.0) - 1000.0 / 120.0).abs() < 1e-3,
        "percer ne touche pas la résistance"
    );
}

#[test]
fn shreds_add_up_to_their_cap_then_wear_off() {
    let (mut creatures, feet) = world();
    let knight = armored(&mut creatures, feet, "deathKnight");
    assert!(creatures.shred(knight, 0.3, 2.0, 0.5));
    assert!((creatures.armor(knight) - 56.0).abs() < 1e-3);
    creatures.shred(knight, 0.3, 2.0, 0.5);
    assert!((creatures.armor(knight) - 40.0).abs() < 1e-3, "plafonné à la moitié");
    assert!(!creatures.shred(knight, 0.3, 2.0, 0.5), "rien de plus au plafond");
    let cow = creatures.creatures()[0].id;
    assert!(!creatures.shred(cow, 1.0, 2.0, 1.0), "rien à briser sur une vache");
    // Le temps du bris passe avec celui des créatures
    let generator = crate::PlanetWorldGenerator::new(crate::PlanetDescriptor { seed: 4242, ..Default::default() });
    let edits = crate::TerrainEdits::new(None);
    for _ in 0..10 {
        creatures.tick(0.1, &generator, &edits, &[feet]);
    }
    assert!((creatures.armor(knight) - 40.0).abs() < 1e-3, "le bris dure encore");
    for _ in 0..12 {
        creatures.tick(0.1, &generator, &edits, &[feet]);
    }
    assert!((creatures.armor(knight) - 80.0).abs() < 1e-3, "l'armure revient");
}

#[test]
fn a_ballista_shot_breaks_the_armor_before_its_own_blow() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let knight = armored(&mut creatures, feet, "deathKnight");
    let cow = creatures.creatures()[0].id;
    creatures.creature_mut(cow).unwrap().health = 10_000.0;
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    let mut runner = SkillRunner::new();
    // Un arc bandé à fond
    hold(&mut runner, "shortBow", PlayerClass::WarPriest);
    runner.arsenal_mut().begin_charge(PlayerId(1), Some("ballistaShot"));
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 2.0);
    cast_at(&mut runner, &catalog, &mut creatures, &mut stats, feet, "ballistaShot", None);
    assert_eq!(creatures.armor(knight), 0.0, "toute l'armure brisée");
    let (on_knight, on_cow) = (10_000.0 - health(&creatures, knight), 10_000.0 - health(&creatures, cow));
    assert!(on_cow > 0.0 && (on_knight - on_cow).abs() < 1e-3, "le chevalier prend le coup comme une bête sans armure");
}

#[test]
fn a_monster_skewer_pierces_half_the_armor() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let knight = armored(&mut creatures, feet, "deathKnight");
    let cow = creatures.creatures()[0].id;
    creatures.creature_mut(cow).unwrap().health = 10_000.0;
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    let mut runner = SkillRunner::new();
    cast_at(&mut runner, &catalog, &mut creatures, &mut stats, feet, "monsterSkewer", None);
    let (on_knight, on_cow) = (10_000.0 - health(&creatures, knight), 10_000.0 - health(&creatures, cow));
    // Rang 1 : 40 % de l'armure ignorée, il en reste 48
    assert!((on_knight / on_cow - 100.0 / 148.0).abs() < 1e-3);
    assert_eq!(creatures.armor(knight), 80.0, "percer ne brise rien");
}

#[test]
fn mana_skills_are_magical_and_stamina_skills_physical_unless_told_otherwise() {
    let catalog = SkillCatalog::load_default();
    let kind = |id: &str| catalog.get(id).and_then(|d| d.cast.as_ref()).map(|c| c.damage_kind()).unwrap();
    assert_eq!(kind("judgment"), DamageKind::Magical, "le Jugement coûte de la mana");
    assert_eq!(kind("righteousStrike"), DamageKind::Physical);
    assert_eq!(kind("twinShot"), DamageKind::Magical, "des balles magiques, malgré l'endurance");
    assert_eq!(kind("etheriumStrike"), DamageKind::Physical);
}

#[test]
fn a_rallying_cry_only_guards_against_physical_blows() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    let mut runner = SkillRunner::new();
    cast_at(&mut runner, &catalog, &mut creatures, &mut stats, feet, "soldierRallyingCry", None);
    assert!((runner.damage_taken_factor(PlayerId(1), DamageKind::Physical) - 0.75).abs() < 1e-5);
    assert_eq!(runner.damage_taken_factor(PlayerId(1), DamageKind::Magical), 1.0);
}

#[test]
fn faith_armor_lets_magic_through() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    let mut runner = SkillRunner::new();
    cast_at(&mut runner, &catalog, &mut creatures, &mut stats, feet, "faithArmor", None);
    let hp = stats.hp;
    stats.take_hit(10.0, Some(DamageKind::Physical));
    assert_eq!(stats.hp, hp, "le bouclier absorbe le coup physique");
    stats.take_hit(10.0, Some(DamageKind::Magical));
    assert_eq!(stats.hp, hp - 10.0, "le coup magique passe");
}

#[test]
fn a_miasma_cloud_eats_the_armor_of_those_inside_up_to_its_cap() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let knight = armored(&mut creatures, feet, "deathKnight");
    let at = creatures.creatures().iter().find(|c| c.id == knight).unwrap().position;
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    let mut runner = SkillRunner::new();
    cast_at(&mut runner, &catalog, &mut creatures, &mut stats, feet, "miasmaCloud", Some(at));
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 1.0);
    let early = creatures.armor(knight);
    assert!(early < 80.0, "rongée dès les premiers passages");
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 5.0);
    assert!((creatures.armor(knight) - 32.0).abs() < 1e-3, "60 % au plus");
}

#[test]
fn the_void_monolith_breaks_the_armor_of_each_target_it_strikes() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let knight = armored(&mut creatures, feet, "deathKnight");
    let mut stats = CharacterStats::new(PlayerClass::WarPriest);
    let mut runner = SkillRunner::new();
    cast_at(&mut runner, &catalog, &mut creatures, &mut stats, feet, "voidMonolith", None);
    let at = creatures.creatures().iter().find(|c| c.id == knight).unwrap().position;
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    runner.ride(PlayerId(1), &[at], &mut creatures, &mut player);
    assert_eq!(creatures.armor(knight), 0.0, "un coup d'épée sous le Monolithe désintègre l'armure");
}

fn hold(runner: &mut SkillRunner, id: &str, class: PlayerClass) {
    runner.hold(PlayerId(1), Some(herocraft_common::items().find(id).unwrap()), class);
}

#[test]
fn a_shooting_skill_needs_its_weapon_and_a_bolt() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let mut stats = CharacterStats::new(PlayerClass::Ranger);
    stats.skills.insert("recoilShot".into(), 1);
    stats.stamina = 100.0;
    let mut runner = SkillRunner::new();
    assert_eq!(runner.cast(&catalog, PlayerId(1), &mut stats, "recoilShot", Vec3::NEG_Z, None), Err(CastError::NoWeapon), "mains nues");
    hold(&mut runner, "shortBow", PlayerClass::Ranger);
    assert_eq!(
        runner.cast(&catalog, PlayerId(1), &mut stats, "recoilShot", Vec3::NEG_Z, None),
        Err(CastError::NoWeapon),
        "un arc n'est pas une arbalète"
    );
    hold(&mut runner, "handCrossbow", PlayerClass::Ranger);
    let stamina = stats.stamina;
    assert_eq!(
        runner.cast(&catalog, PlayerId(1), &mut stats, "recoilShot", Vec3::NEG_Z, None),
        Err(CastError::Reloading),
        "elle se charge à la prise en main"
    );
    assert_eq!(stats.stamina, stamina, "un refus ne coûte rien");
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 1.0);
    assert_eq!(runner.cast(&catalog, PlayerId(1), &mut stats, "recoilShot", Vec3::NEG_Z, None), Ok(1));
    assert_eq!(runner.arsenal().magazine(PlayerId(1)).unwrap().loaded, 1, "le Rôdeur garde son second carreau");
}

#[test]
fn evasive_moves_reload_the_crossbow() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let mut stats = CharacterStats::new(PlayerClass::MonsterHunter);
    let mut runner = SkillRunner::new();
    hold(&mut runner, "handCrossbow", PlayerClass::MonsterHunter);
    assert_eq!(runner.arsenal().magazine(PlayerId(1)).unwrap().loaded, 0);
    cast_at(&mut runner, &catalog, &mut creatures, &mut stats, feet, "tacticalDodge", None);
    assert_eq!(runner.arsenal().magazine(PlayerId(1)).unwrap().loaded, 1, "rechargée d'un coup");
    assert!(catalog.get("tacticalDodge").unwrap().cast.as_ref().unwrap().movement.as_ref().unwrap().side.is_some(), "un bond de côté");
}

#[test]
fn a_ballista_shot_hits_harder_when_fully_drawn() {
    let catalog = SkillCatalog::load_default();
    let dealt = |held: f32| {
        let (mut creatures, feet) = world();
        let cow = creatures.creatures()[0].id;
        creatures.creature_mut(cow).unwrap().health = 1000.0;
        let mut stats = CharacterStats::new(PlayerClass::Archer);
        stats.skills.insert("ballistaShot".into(), 1);
        stats.stamina = 100.0;
        let mut runner = SkillRunner::new();
        hold(&mut runner, "shortBow", PlayerClass::Archer);
        runner.arsenal_mut().begin_charge(PlayerId(1), Some("ballistaShot"));
        pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, held);
        runner.cast(&catalog, PlayerId(1), &mut stats, "ballistaShot", Vec3::NEG_Z, None)?;
        let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
        until_impact(&mut runner, &catalog, &mut creatures, &mut player);
        Ok(1000.0 - health(&creatures, cow))
    };
    assert_eq!(dealt(0.2), Err(CastError::NotCharged), "relâchée trop tôt");
    let (half, full) = (dealt(0.5).unwrap(), dealt(2.0).unwrap());
    assert!(half > 0.0 && (full / half - 2.0).abs() < 0.05, "à moitié {half}, pleine {full}");
}

#[test]
fn poison_bolts_ride_the_next_three_shots() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let cow = creatures.creatures()[0].id;
    creatures.creature_mut(cow).unwrap().health = 1000.0;
    let mut stats = CharacterStats::new(PlayerClass::Rogue);
    let mut runner = SkillRunner::new();
    hold(&mut runner, "shortBow", PlayerClass::Rogue);
    cast_at(&mut runner, &catalog, &mut creatures, &mut stats, feet, "poisonBolt", None);
    assert_eq!(runner.arsenal().special(PlayerId(1)), Some(("poisonBolt", 3)));
    runner.arsenal_mut().begin_charge(PlayerId(1), None);
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 1.0);
    let fired = runner.arsenal_mut().fire(PlayerId(1)).unwrap();
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    let hit = runner.shoot(PlayerId(1), feet, Vec3::NEG_Z, 5.0, fired, &mut creatures, &mut player);
    assert_eq!((hit.target, hit.special.as_deref()), (Some(cow), Some("poisonBolt")));
    let after_shot = health(&creatures, cow);
    assert_eq!(after_shot, 995.0, "le tir lui-même : arc et flèche");
    pass(&mut runner, &catalog, &mut creatures, &mut stats, feet, 3.0);
    assert!(health(&creatures, cow) < after_shot, "le poison continue");
    assert_eq!(runner.arsenal().special(PlayerId(1)), Some(("poisonBolt", 2)));
}

#[test]
fn frag_rounds_explode_around_the_target() {
    let catalog = SkillCatalog::load_default();
    let (mut creatures, feet) = world();
    let block = creatures.block_size();
    let cow = creatures.creatures()[0].id;
    let species = creatures.creatures()[0].species;
    let beside = creatures.spawn(species, feet + Vec3::new(1.5 * block, 0.0, -2.0 * block));
    for id in [cow, beside] {
        creatures.creature_mut(id).unwrap().health = 1000.0;
    }
    let mut stats = CharacterStats::new(PlayerClass::Ranger);
    let mut runner = SkillRunner::new();
    hold(&mut runner, "handCrossbow", PlayerClass::Ranger);
    cast_at(&mut runner, &catalog, &mut creatures, &mut stats, feet, "fragRounds", None);
    runner.arsenal_mut().reload_now(PlayerId(1));
    let fired = runner.arsenal_mut().fire(PlayerId(1)).unwrap();
    let mut player = SoloPlayer { id: PlayerId(1), feet, stats: &mut stats };
    runner.shoot(PlayerId(1), feet, Vec3::NEG_Z, 5.0, fired, &mut creatures, &mut player);
    assert!(health(&creatures, beside) < 1000.0, "l'explosion touche la voisine");
}
