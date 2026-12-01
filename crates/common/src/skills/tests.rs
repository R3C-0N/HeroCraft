use std::collections::HashSet;

use glam::Vec3;

use super::catalog::*;
use super::*;
use crate::{CharacterStats, PlayerClass};

fn catalog() -> SkillCatalog {
    let (catalog, errors) = SkillCatalog::load_dirs(&asset_dir(SKILLS_DIR).unwrap(), &asset_dir(GESTURES_DIR).unwrap());
    assert!(errors.is_empty(), "{errors:#?}");
    catalog
}

#[test]
fn test_skill_files_are_valid() {
    let catalog = catalog();
    let wheel = catalog.wheel();
    // Les 180 compétences des 15 classes, douze chacune
    assert_eq!(wheel.branches.len(), 15);
    assert_eq!(wheel.nodes.len(), 180);
    for branch in &wheel.branches {
        let nodes: Vec<_> = wheel.nodes.iter().filter(|n| n.branch == branch.id).collect();
        assert_eq!(nodes.len(), 12, "{}", branch.name);
        assert_eq!(nodes.iter().filter(|n| n.is_ultimate()).count(), 1, "{} : un ultime", branch.name);
        assert!(["magic", "ranged", "melee"].contains(&branch.family.as_str()), "{}", branch.family);
        assert_eq!(branch.mix.iter().map(|&p| p as u32).sum::<u32>(), 100, "{}", branch.name);
    }
    // Une compétence ne demande que des compétences plus proches du centre
    for node in &wheel.nodes {
        for r in &node.requires {
            assert!(wheel.node(r).unwrap().ring() < node.ring(), "{} demande {}", node.id, r);
        }
    }
    assert_eq!(wheel.rings(), 4.0);
    let colors: HashSet<_> = wheel.branches.iter().map(|b| b.color).collect();
    assert_eq!(colors.len(), wheel.branches.len());
    // Les quatre éléments du Sorcier donnent chacun deux compétences
    assert_eq!(catalog.granted_by("igneousOrb"), Some("fire"));
    // ... et chacune des huit formes du Druide ses deux attaques
    assert_eq!(catalog.granted_by.len(), 8 + 16);
    assert_eq!(catalog.form_of_attack("wolfBite").map(|f| f.id.as_str()), Some("forestWolf"));
    // Identifiants en anglais : ni accent, ni nom de fichier hors de la convention
    for skill in catalog.iter() {
        assert!(
            skill.id.chars().all(|c| c.is_ascii_alphanumeric()) && skill.id.chars().next().unwrap().is_ascii_lowercase(),
            "{}",
            skill.id
        );
    }
    assert_ne!(catalog.fingerprint(), 0);
    // Toutes se jouent, sauf les nœuds qui donnent d'autres sorts (éléments)
    for skill in catalog.iter() {
        let container = skill.wheel.as_ref().is_some_and(|w| !w.grants.is_empty());
        assert!(container || skill.is_castable(), "{}/{} n'a pas de règles", skill.class, skill.id);
    }
}

#[test]
fn test_fusion_mixes_two_elements_and_amplifies_one() {
    let catalog = catalog();
    assert_eq!(catalog.element_of("igneousOrb"), Some("fire"));
    assert_eq!(catalog.element_of("judgment"), None);
    assert_eq!(catalog.fuse("foamingWhip", "igneousOrb"), Some(Fused::Mix("scaldingTyphoon".into())));
    assert_eq!(catalog.fuse("seismicShard", "galeBlades"), Some(Fused::Mix("shrapnelStorm".into())));
    assert_eq!(catalog.fuse("igneousOrb", "volcanicRune"), Some(Fused::Amplified { spell: "volcanicRune".into(), element: "fire".into() }));
    // Les six paires d'éléments ont leur mélange, chaque élément son icône d'amplification
    let elements = ["fire", "water", "earth", "air"];
    let spell = |e: &str| catalog.iter().find(|s| catalog.granted_by(&s.id) == Some(e)).unwrap().id.clone();
    for a in elements {
        assert!(catalog.amplify_icon(a).is_some(), "{a}");
        for b in elements.iter().filter(|b| **b != a) {
            assert!(matches!(catalog.fuse(&spell(a), &spell(b)), Some(Fused::Mix(_))), "{a} + {b}");
        }
    }
    assert!(catalog.fusion_of_mix("magmaWall").is_some());
    assert!(catalog.fusion().unwrap().is_castable());
}

#[test]
fn test_visuals_and_gestures_exist() {
    let catalog = catalog();
    let effects = asset_dir("assets/effects").unwrap();
    let amplify = catalog.fusion().and_then(|f| f.fusion.as_ref()).map(|f| f.amplify.visuals.clone()).unwrap_or_default();
    for visual in &amplify {
        assert!(effects.join(format!("{}.json", visual.effect)).is_file(), "amplification : effet inconnu {}", visual.effect);
    }
    for skill in catalog.iter() {
        for visual in &skill.visuals {
            assert!(effects.join(format!("{}.json", visual.effect)).is_file(), "{} : effet inconnu {}", skill.id, visual.effect);
        }
    }
    assert_eq!(catalog.gesture("groundSlam").map(|g| g.duration), Some(0.9));
}

#[test]
fn test_points_come_from_levels_and_buy_ranks() {
    let wheel = catalog().wheel();
    let mut hero = CharacterStats::new(PlayerClass::Soldier);
    assert_eq!(wheel.learn(&mut hero, "heavyStrike"), Err(LearnError::NoPoint));

    // Niveau 4 : trois points
    hero.add_experience(600);
    assert_eq!(hero.skill_points, 3);
    assert_eq!(wheel.learn(&mut hero, "circularSweep"), Err(LearnError::MissingPrerequisite));
    assert_eq!(wheel.learn(&mut hero, "heavyStrike"), Ok(1));
    assert_eq!(wheel.learn(&mut hero, "circularSweep"), Ok(1));
    assert_eq!(wheel.learn(&mut hero, "heavyStrike"), Ok(2));
    assert_eq!(hero.skill_points, 0);
    assert_eq!(wheel.learn(&mut hero, "heavyStrike"), Err(LearnError::NoPoint));
    assert_eq!(wheel.learn(&mut hero, "unknown"), Err(LearnError::Unknown));

    hero.skill_points = 10;
    assert_eq!(wheel.learn(&mut hero, "heavyStrike"), Ok(3));
    assert_eq!(wheel.learn(&mut hero, "heavyStrike"), Err(LearnError::MaxRank));
    // Une fusion demande les deux formes du niveau 2 qu'elle unit
    assert_eq!(wheel.learn(&mut hero, "crushingTornado"), Err(LearnError::MissingPrerequisite));
    assert_eq!(wheel.learn(&mut hero, "frontalRush"), Ok(1));
    assert_eq!(wheel.learn(&mut hero, "divingStrike"), Ok(1));
    assert_eq!(wheel.learn(&mut hero, "crushingTornado"), Ok(1));
    // Les compétences des autres classes s'apprennent aussi (#171)
    assert_eq!(wheel.learn(&mut hero, "righteousStrike"), Ok(1));
    // Un sort accordé n'est pas un nœud : il prend le rang de son élément
    assert_eq!(wheel.learn(&mut hero, "igneousOrb"), Err(LearnError::Unknown));
    let catalog = catalog();
    assert_eq!(catalog.rank(&hero, "igneousOrb"), 0);
    wheel.learn(&mut hero, "fire").unwrap();
    assert_eq!((catalog.rank(&hero, "igneousOrb"), catalog.rank(&hero, "volcanicRune")), (1, 1));
}

#[test]
fn test_old_saves_lose_unknown_skills_and_get_their_points_back() {
    let catalog = catalog();
    let mut hero = CharacterStats::new(PlayerClass::Soldier);
    hero.skills.insert("frappeLourde".into(), 2);
    hero.skills.insert("heavyStrike".into(), 1);
    assert_eq!(catalog.forget_unknown(&mut hero), vec!["frappeLourde".to_string()]);
    assert_eq!(hero.skill_points, 2);
    assert_eq!(hero.skills.len(), 1);
}

#[test]
fn test_cast_rules() {
    let catalog = catalog();
    let mut hero = CharacterStats::new(PlayerClass::WarPriest);
    assert_eq!(catalog.cast_check(&hero, "judgment", 0.0), Some(CastError::NotLearned));
    hero.skills.insert("judgment".into(), 1);
    assert_eq!(catalog.cast_check(&hero, "judgment", 0.0), None);
    assert_eq!(catalog.cast_check(&hero, "judgment", 1.0), Some(CastError::Cooldown));
    hero.mana = 0.0;
    assert_eq!(catalog.cast_check(&hero, "judgment", 0.0), Some(CastError::NoMana));
    let cast = catalog.get("judgment").unwrap().cast.as_ref().unwrap();
    // Le maillet frappe le sol à 35 % d'un geste de 0,9 s
    assert!((catalog.impact_delay(cast) - 0.315).abs() < 1e-4);
}

#[test]
fn test_ranked_values() {
    assert_eq!(Ranked::One(2.0).at(3), 2.0);
    let r = Ranked::PerRank(vec![3.0, 3.5, 4.0]);
    assert_eq!((r.at(0), r.at(1), r.at(2), r.at(3), r.at(5)), (3.0, 3.0, 3.5, 4.0, 4.0));
}

#[test]
fn test_areas() {
    let block = 1.0;
    let feet = Vec3::new(0.0, 100.0, 0.0);
    let aim = Vec3::new(0.0, -0.3, -1.0);
    let arc = Area::Arc { range: Ranked::One(3.0), angle: Ranked::One(90.0) }.place(1, feet, aim, None, block);
    assert!(arc.contains(feet + Vec3::new(0.0, 0.0, -2.0), block), "devant");
    assert!(!arc.contains(feet + Vec3::new(0.0, 0.0, 2.0), block), "derrière");
    assert!(!arc.contains(feet + Vec3::new(0.0, 0.0, -4.0), block), "trop loin");
    assert!(!arc.contains(feet + Vec3::new(0.0, 5.0, -1.0), block), "trop haut");

    let line = Area::Line { length: Ranked::One(6.0), width: Ranked::One(2.0) }.place(1, feet, aim, None, block);
    assert!(line.contains(feet + Vec3::new(0.5, 0.0, -5.0), block));
    assert!(!line.contains(feet + Vec3::new(2.0, 0.0, -5.0), block));

    let circle = Area::Circle { radius: Ranked::PerRank(vec![3.0, 4.0]), center: Center::Caster, distance: Ranked::One(0.0) };
    assert!(!circle.place(1, feet, aim, None, block).contains(feet + Vec3::new(3.5, 0.0, 0.0), block));
    assert!(circle.place(2, feet, aim, None, block).contains(feet + Vec3::new(3.5, 0.0, 0.0), block));

    // Un point visé trop loin est ramené à la portée
    let aimed = Area::Circle { radius: Ranked::One(2.0), center: Center::Aimed, distance: Ranked::One(5.0) }.place(
        1,
        feet,
        aim,
        Some(feet + Vec3::new(0.0, 0.0, -20.0)),
        block,
    );
    assert!(matches!(aimed, PlacedArea::Circle { center, .. } if (center - (feet + Vec3::new(0.0, 0.0, -5.0))).length() < 1e-3));
}
