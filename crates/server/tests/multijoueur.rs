//! Clients sur un vrai serveur TCP local : accueil, blocs diffusés, actions refusées, positions,
//! créatures montrées aux joueurs proches et frappées.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use glam::Vec3;
use herocraft_common::net::Connection;
use herocraft_common::{
    BlockId, BlockInteractionAction, ClientPacket, GameMode, GameRules, PROTOCOL_VERSION, PlanetFace, PlayerId, ServerPacket,
};
use herocraft_server::{Server, ServerConfig};
use herocraft_world::{BlockGeometry, BlockPos, WORLD_HEIGHT};

type Client = Connection<ClientPacket, ServerPacket>;

const WAIT: Duration = Duration::from_secs(10);

fn connect(addr: &str, name: &str) -> (Client, PlayerId, u32) {
    let client = Client::connect(addr, WAIT).unwrap();
    client.send(&ClientPacket::Connect {
        player_name: name.into(),
        protocol_version: PROTOCOL_VERSION,
        skills: herocraft_common::skills().fingerprint(),
    });
    match client.recv_timeout(WAIT).unwrap() {
        ServerPacket::ConnectAck { player_id, world_seed, edited_chunks, .. } => {
            assert_eq!(world_seed, 4242);
            (client, player_id, edited_chunks)
        }
        other => panic!("ConnectAck attendu, reçu {other:?}"),
    }
}

/// Premier paquet qui satisfait `pick`, les autres (stats, chat…) étant ignorés
fn wait_for<T>(client: &Client, mut pick: impl FnMut(ServerPacket) -> Option<T>) -> T {
    let deadline = Instant::now() + WAIT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let packet = client.recv_timeout(left).expect("paquet attendu non reçu");
        if let Some(found) = pick(packet) {
            return found;
        }
    }
}

fn test_server() -> Server {
    server_with(GameRules { mode: GameMode::Adventure, cheats: true })
}

fn server_with(rules: GameRules) -> Server {
    let mut config = ServerConfig::new("127.0.0.1:0", 4242);
    config.save_dir = None;
    config.rules = rules;
    Server::bind(config).unwrap()
}

/// Bloc de surface d'une colonne de terre ferme, et les pieds d'un joueur posé dessus
fn land(server: &Server) -> (BlockPos, Vec3) {
    let face = PlanetFace::PosZ;
    let (x, z, top) = (0..herocraft_world::FACE_BLOCKS)
        .step_by(37)
        .flat_map(|x| (0..herocraft_world::FACE_BLOCKS).step_by(37).map(move |z| (x, z)))
        .find_map(|(x, z)| {
            let top = (0..WORLD_HEIGHT).rev().find(|&y| !server.block(BlockPos::new(face, x, y, z)).is_air())?;
            (server.block(BlockPos::new(face, x, top, z)) != BlockId::WATER).then_some((x, z, top))
        })
        .expect("une colonne de terre ferme");
    let surface = BlockPos::new(face, x, top, z);
    let geometry = BlockGeometry::new(
        herocraft_world::PlanetWorldGenerator::new(herocraft_world::PlanetDescriptor { seed: 4242, ..Default::default() }).base_radius(),
    );
    let feet = geometry.corner(face, x as f64 + 0.5, (top + 1) as f64, z as f64 + 0.5).as_vec3();
    (surface, feet)
}

#[test]
fn deux_joueurs_partagent_les_blocs_et_les_positions() {
    let server = test_server();
    let addr = server.local_addr().unwrap().to_string();
    let (surface, feet) = land(&server);
    let (face, x, z) = (surface.face, surface.x, surface.z);

    let running = Arc::new(AtomicBool::new(true));
    let server_running = running.clone();
    let server_thread = std::thread::spawn(move || {
        let mut server = server;
        server.run(&server_running);
    });

    let (alice, alice_id, chunks) = connect(&addr, "Alice");
    assert_eq!(chunks, 0);
    let (bob, bob_id, _) = connect(&addr, "Bob");
    assert_ne!(alice_id, bob_id);
    // Bob apprend qu'Alice est là, Alice apprend l'arrivée de Bob
    wait_for(&bob, |p| {
        matches!(p, ServerPacket::PlayerJoined { player_id, ref name } if player_id == alice_id && name == "Alice").then_some(())
    });
    wait_for(&alice, |p| matches!(p, ServerPacket::PlayerJoined { player_id, .. } if player_id == bob_id).then_some(()));

    // Un deuxième « Alice » est refusé
    let dup = Client::connect(&addr, WAIT).unwrap();
    dup.send(&ClientPacket::Connect {
        player_name: "alice".into(),
        protocol_version: PROTOCOL_VERSION,
        skills: herocraft_common::skills().fingerprint(),
    });
    assert!(matches!(dup.recv_timeout(WAIT).unwrap(), ServerPacket::Disconnect(_)));

    // Sans position connue, Alice ne peut rien casser : le serveur lui renvoie le vrai bloc
    alice.send(&ClientPacket::InteractBlock { block: surface.into(), action: BlockInteractionAction::Break });
    let restored = wait_for(&alice, |p| match p {
        ServerPacket::VoxelUpdate { block, block_id } if block == surface.into() => Some(block_id),
        _ => None,
    });
    assert_ne!(restored, 0);

    // Posée sur la colonne, Alice casse le bloc sous ses pieds : les deux joueurs le voient
    alice.send(&ClientPacket::PlayerMove { position: feet, yaw: 0.3, pitch: -0.2, sprinting: false, crouching: false, holding: None });
    alice.send(&ClientPacket::InteractBlock { block: surface.into(), action: BlockInteractionAction::Break });
    for client in [&alice, &bob] {
        let id = wait_for(client, |p| match p {
            ServerPacket::VoxelUpdate { block, block_id } if block == surface.into() => Some(block_id),
            _ => None,
        });
        assert_eq!(id, 0);
    }

    // Bob reçoit la position d'Alice
    let state = wait_for(&bob, |p| match p {
        ServerPacket::PlayerStates(states) => states.into_iter().find(|s| s.player_id == alice_id),
        _ => None,
    });
    assert!(state.position.distance(feet) < 1e-3);

    // Un bloc hors de portée (en plein ciel, loin de Bob) est refusé
    let far = BlockPos::new(face, (x + 200) % herocraft_world::FACE_BLOCKS, WORLD_HEIGHT - 1, z);
    bob.send(&ClientPacket::PlayerMove { position: feet, yaw: 0.0, pitch: 0.0, sprinting: false, crouching: false, holding: None });
    bob.send(&ClientPacket::InteractBlock { block: far.into(), action: BlockInteractionAction::Place(1) });
    let id = wait_for(&bob, |p| match p {
        ServerPacket::VoxelUpdate { block, block_id } if block == far.into() => Some(block_id),
        _ => None,
    });
    assert_eq!(id, 0, "le bloc lointain ne doit pas être posé");

    // Un nouveau venu reçoit le chunk modifié
    let (_carol, _, chunks) = connect(&addr, "Carol");
    assert_eq!(chunks, 1);

    // Une chute blesse Alice, qui reçoit aussitôt ses jauges ; une chute mortelle la ranime
    alice.send(&ClientPacket::Fall { blocks: herocraft_common::SAFE_FALL_BLOCKS + 3.0 });
    let stats = wait_for(&alice, |p| match p {
        ServerPacket::StatsUpdate(stats) if stats.hp < stats.max_hp - 10.0 => Some(stats),
        _ => None,
    });
    assert!(stats.hp > 0.0);
    alice.send(&ClientPacket::Fall { blocks: 1000.0 });
    wait_for(&bob, |p| matches!(p, ServerPacket::ChatMessage { ref message, .. } if message == "Alice s'est écrasé au sol").then_some(()));

    // Alice part : Bob est prévenu
    alice.send(&ClientPacket::Disconnect);
    wait_for(&bob, |p| matches!(p, ServerPacket::PlayerLeft { player_id } if player_id == alice_id).then_some(()));

    running.store(false, Ordering::Relaxed);
    server_thread.join().unwrap();
    // Le serveur prévient les joueurs restants de son arrêt
    wait_for(&bob, |p| matches!(p, ServerPacket::Disconnect(_)).then_some(()));
}

/// Fait tourner le serveur à la main jusqu'à ce qu'un paquet reçu par `client` satisfasse `pick`
fn pump<T>(server: &mut Server, client: &Client, mut pick: impl FnMut(ServerPacket) -> Option<T>) -> T {
    let deadline = Instant::now() + WAIT;
    loop {
        server.tick(1.0 / 60.0);
        while let Some(packet) = client.try_recv().expect("connexion fermée") {
            if let Some(found) = pick(packet) {
                return found;
            }
        }
        assert!(Instant::now() < deadline, "paquet attendu non reçu");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn les_creatures_proches_sont_montrees_au_joueur() {
    let mut server = test_server();
    let addr = server.local_addr().unwrap().to_string();
    let (_, feet) = land(&server);

    let alice = Client::connect(&addr, WAIT).unwrap();
    alice.send(&ClientPacket::Connect {
        player_name: "Alice".into(),
        protocol_version: PROTOCOL_VERSION,
        skills: herocraft_common::skills().fingerprint(),
    });
    pump(&mut server, &alice, |p| matches!(p, ServerPacket::ConnectAck { .. }).then_some(()));
    alice.send(&ClientPacket::PlayerMove { position: feet, yaw: 0.0, pitch: 0.0, sprinting: false, crouching: false, holding: None });
    let deadline = Instant::now() + WAIT;
    while server.players().all(|p| p.position.is_none()) {
        assert!(Instant::now() < deadline, "position d'Alice non reçue");
        server.tick(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(2));
    }

    // Une vache à ses pieds : il lui est annoncé, puis sa position suit
    let sheep = server.spawn_creature("vache", feet).expect("espèce vache");
    let (species, state) = pump(&mut server, &alice, |p| match p {
        ServerPacket::CreatureSpawned { species, state } if state.creature_id == sheep => Some((species, state)),
        _ => None,
    });
    assert_eq!(species, "vache");
    // À ses pieds, ou poussée d'un pas par le corps d'Alice
    let block = BlockGeometry::new(
        herocraft_world::PlanetWorldGenerator::new(herocraft_world::PlanetDescriptor { seed: 4242, ..Default::default() }).base_radius(),
    )
    .block_height as f32;
    assert!(state.position.distance(feet) < block);
    pump(&mut server, &alice, |p| match p {
        ServerPacket::CreatureStates(states) => states.into_iter().find(|s| s.creature_id == sheep),
        _ => None,
    });

    // Alice la frappe : la vache rougit et recule
    alice.send(&ClientPacket::HitCreature { creature_id: sheep });
    let hurt = pump(&mut server, &alice, |p| match p {
        ServerPacket::CreatureStates(states) => states.into_iter().find(|s| s.creature_id == sheep && s.hurt > 0.0),
        _ => None,
    });
    assert_eq!(hurt.death, 0.0);
    pump(&mut server, &alice, |p| match p {
        ServerPacket::CreatureStates(states) => states.into_iter().find(|s| s.creature_id == sheep && s.position.distance(feet) > 0.1),
        _ => None,
    });

    // Alice part à l'autre bout de la planète : la vache, seule, disparaît de son affichage
    alice.send(&ClientPacket::PlayerMove { position: -feet, yaw: 0.0, pitch: 0.0, sprinting: false, crouching: false, holding: None });
    pump(&mut server, &alice, |p| match p {
        ServerPacket::CreaturesDespawned(ids) => ids.contains(&sheep).then_some(()),
        _ => None,
    });
    assert!(server.creatures().creatures().iter().all(|c| c.id != sheep));
}

#[test]
fn une_bete_morte_reste_a_terre_et_se_depece() {
    let mut server = test_server();
    let addr = server.local_addr().unwrap().to_string();
    let (_, feet) = land(&server);
    let alice = Client::connect(&addr, WAIT).unwrap();
    alice.send(&ClientPacket::Connect {
        player_name: "Alice".into(),
        protocol_version: PROTOCOL_VERSION,
        skills: herocraft_common::skills().fingerprint(),
    });
    pump(&mut server, &alice, |p| matches!(p, ServerPacket::ConnectAck { .. }).then_some(()));
    alice.send(&ClientPacket::PlayerMove { position: feet, yaw: 0.0, pitch: 0.0, sprinting: false, crouching: false, holding: None });
    let deadline = Instant::now() + WAIT;
    while server.players().all(|p| p.position.is_none()) {
        assert!(Instant::now() < deadline, "position d'Alice non reçue");
        server.tick(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(2));
    }
    let cow = server.spawn_creature("vache", feet).expect("espèce vache");
    server.tick(1.0 / 60.0);

    // Vivante, elle ne se dépèce pas
    alice.send(&ClientPacket::SkinCreature { creature_id: cow });
    for _ in 0..10 {
        server.tick(1.0 / 60.0);
    }
    assert!(server.creatures().creatures().iter().any(|c| c.id == cow));

    // Tuée, elle reste à terre ; dépecée, son butin arrive à Alice et elle disparaît
    let mut blows = 0;
    while server.creatures().creatures().iter().any(|c| c.id == cow && c.is_alive()) {
        alice.send(&ClientPacket::HitCreature { creature_id: cow });
        for _ in 0..5 {
            server.tick(1.0 / 60.0);
        }
        blows += 1;
        assert!(blows < 50, "la vache ne meurt pas");
    }
    for _ in 0..120 {
        server.tick(1.0 / 60.0);
    }
    assert!(server.creatures().creatures().iter().any(|c| c.id == cow), "la bête morte reste à terre");
    alice.send(&ClientPacket::SkinCreature { creature_id: cow });
    let items = pump(&mut server, &alice, |p| match p {
        ServerPacket::CreatureLoot { items, .. } => Some(items),
        _ => None,
    });
    let meat = herocraft_common::items().find("viandeVache").unwrap();
    assert!(items.iter().any(|&(item, count)| item == meat.0 && count >= 1), "{items:?}");
    assert!(server.creatures().creatures().iter().all(|c| c.id != cow));
}

#[test]
fn l_experience_donne_des_points_que_la_roue_juge() {
    let mut server = test_server();
    let addr = server.local_addr().unwrap().to_string();
    let client = Client::connect(&addr, WAIT).unwrap();
    client.send(&ClientPacket::Connect {
        player_name: "Alice".into(),
        protocol_version: PROTOCOL_VERSION,
        skills: herocraft_common::skills().fingerprint(),
    });
    pump(&mut server, &client, |p| matches!(p, ServerPacket::ConnectAck { .. }).then_some(()));

    // Sans point, la roue refuse : les statistiques reviennent inchangées
    client.send(&ClientPacket::LearnSkill { id: "heavyStrike".into() });
    let stats = pump(&mut server, &client, |p| match p {
        ServerPacket::StatsUpdate(stats) => Some(stats),
        _ => None,
    });
    assert!(stats.skills.is_empty(), "appris sans point : {:?}", stats.skills);

    // /xp : de quoi atteindre le niveau 3 (100 + 200), soit deux points
    client.send(&ClientPacket::GainExperience(300));
    pump(&mut server, &client, |p| matches!(p, ServerPacket::StatsUpdate(stats) if stats.skill_points == 2).then_some(()));

    client.send(&ClientPacket::LearnSkill { id: "heavyStrike".into() });
    let stats = pump(&mut server, &client, |p| match p {
        ServerPacket::StatsUpdate(stats) if stats.skill_points < 2 => Some(stats),
        _ => None,
    });
    assert_eq!(stats.skills.get("heavyStrike"), Some(&1));
    // Tornade écrasante est une fusion du niveau 2 : refusée, le point reste
    client.send(&ClientPacket::LearnSkill { id: "crushingTornado".into() });
    server.tick(1.0 / 60.0);
    let stats = pump(&mut server, &client, |p| match p {
        ServerPacket::StatsUpdate(stats) => Some(stats),
        _ => None,
    });
    assert_eq!(stats.skill_points, 1);
    assert!(!stats.skills.contains_key("crushingTornado"));
}

#[test]
fn une_competence_se_lance_frappe_et_se_recharge() {
    let mut server = test_server();
    let addr = server.local_addr().unwrap().to_string();
    let client = Client::connect(&addr, WAIT).unwrap();
    client.send(&ClientPacket::Connect {
        player_name: "Alice".into(),
        protocol_version: PROTOCOL_VERSION,
        skills: herocraft_common::skills().fingerprint(),
    });
    let me = pump(&mut server, &client, |p| match p {
        ServerPacket::ConnectAck { player_id, .. } => Some(player_id),
        _ => None,
    });
    let feet = Vec3::new(0.0, 1000.0, 0.0);
    client.send(&ClientPacket::PlayerMove { position: feet, yaw: 0.0, pitch: 0.0, sprinting: false, crouching: false, holding: None });

    // Pas apprise : refusée
    client.send(&ClientPacket::CastSkill { skill: "judgment".into(), aim: Vec3::NEG_Z, aimed: None });
    let reason = pump(&mut server, &client, |p| match p {
        ServerPacket::SkillRefused { reason, .. } => Some(reason),
        _ => None,
    });
    assert!(reason.contains("pas apprise"), "{reason}");

    client.send(&ClientPacket::GainExperience(100));
    client.send(&ClientPacket::LearnSkill { id: "judgment".into() });
    pump(&mut server, &client, |p| matches!(p, ServerPacket::StatsUpdate(stats) if stats.skills.contains_key("judgment")).then_some(()));
    client.send(&ClientPacket::CastSkill { skill: "judgment".into(), aim: Vec3::NEG_Z, aimed: None });
    let (caster, rank) = pump(&mut server, &client, |p| match p {
        ServerPacket::SkillCast { player_id, rank, .. } => Some((player_id, rank)),
        _ => None,
    });
    assert_eq!((caster, rank), (me, 1));
    // La frappe arrive à l'impact du geste
    let center = pump(&mut server, &client, |p| match p {
        ServerPacket::SkillHit { center, .. } => Some(center),
        _ => None,
    });
    assert!(center.distance(feet) < 1e-3, "Jugement frappe aux pieds du lanceur");
    // Relancée aussitôt : pas encore rechargée
    client.send(&ClientPacket::CastSkill { skill: "judgment".into(), aim: Vec3::NEG_Z, aimed: None });
    let reason = pump(&mut server, &client, |p| match p {
        ServerPacket::SkillRefused { reason, .. } => Some(reason),
        _ => None,
    });
    assert!(reason.contains("rechargée"), "{reason}");
}

#[test]
fn la_legende_donne_sa_voie_et_une_legende_truquee_est_refusee() {
    use herocraft_common::PlayerClass;
    use herocraft_common::hero::{Legend, atlas};

    let server = test_server();
    let addr = server.local_addr().unwrap().to_string();
    let running = Arc::new(AtomicBool::new(true));
    let server_running = running.clone();
    let server_thread = std::thread::spawn(move || {
        let mut server = server;
        server.run(&server_running);
    });

    let (client, _, _) = connect(&addr, "Bran");
    let (ami, _, _) = connect(&addr, "Ami");
    let mut appearance = atlas().defaut("gnome");
    appearance.nom = "Brandin".into();
    // Un gnome de deux mètres n'existe pas : le serveur ne change rien
    let mut truquee = Legend { appearance: appearance.clone(), class: PlayerClass::Archer };
    truquee.appearance.taille = 2.0;
    client.send(&ClientPacket::Legend(Box::new(truquee)));
    let legend = Legend { appearance, class: PlayerClass::Druid };
    client.send(&ClientPacket::Legend(Box::new(legend)));
    let class = wait_for(&client, |p| match p {
        ServerPacket::StatsUpdate(stats) if stats.class != PlayerClass::Adventurer => Some(stats.class),
        _ => None,
    });
    assert_eq!(class, PlayerClass::Druid);
    // Les autres joueurs reçoivent son allure pour dessiner son héros, ceux qui arrivent après aussi
    let seen = |c: &Client| {
        wait_for(c, |p| match p {
            ServerPacket::PlayerAppearance { appearance, .. } => Some(appearance.nom),
            _ => None,
        })
    };
    assert_eq!(seen(&ami), "Brandin");
    let (tard, _, _) = connect(&addr, "Tard");
    assert_eq!(seen(&tard), "Brandin");

    running.store(false, Ordering::SeqCst);
    server_thread.join().unwrap();
}

#[test]
fn le_chat_et_les_commandes_passent_par_le_serveur() {
    let mut server = test_server();
    let addr = server.local_addr().unwrap().to_string();
    let (_, feet) = land(&server);

    let join = |server: &mut Server, name: &str| {
        let client = Client::connect(&addr, WAIT).unwrap();
        client.send(&ClientPacket::Connect {
            player_name: name.into(),
            protocol_version: PROTOCOL_VERSION,
            skills: herocraft_common::skills().fingerprint(),
        });
        pump(server, &client, |p| matches!(p, ServerPacket::ConnectAck { .. }).then_some(()));
        client
    };
    let alice = join(&mut server, "Alice");
    let bob = join(&mut server, "Bob");
    alice.send(&ClientPacket::PlayerMove { position: feet, yaw: 0.0, pitch: 0.0, sprinting: false, crouching: false, holding: None });

    // Un message d'Alice arrive à Bob, et à Alice elle-même
    alice.send(&ClientPacket::ChatMessage("  salut Bob  ".into()));
    let chat = |p: ServerPacket| match p {
        ServerPacket::ChatMessage { sender, message } if !sender.is_empty() => Some((sender, message)),
        _ => None,
    };
    assert_eq!(pump(&mut server, &bob, chat), ("Alice".to_string(), "salut Bob".to_string()));
    assert_eq!(pump(&mut server, &alice, chat), ("Alice".to_string(), "salut Bob".to_string()));

    // /summon : trois loups à ses pieds, la réponse ne va qu'à elle
    let before = server.creatures().creatures().len();
    alice.send(&ClientPacket::Summon { species: "loup".into(), count: 3, feet });
    let reply = |p: ServerPacket| match p {
        ServerPacket::ChatMessage { sender, message } if sender.is_empty() && !message.contains("rejoint") => Some(message),
        _ => None,
    };
    assert!(pump(&mut server, &alice, reply).starts_with("Summoned 3"));
    assert_eq!(server.creatures().creatures().len(), before + 3);
    // Trop loin d'elle : refusé
    alice.send(&ClientPacket::Summon { species: "loup".into(), count: 1, feet: feet * 2.0 });
    assert!(pump(&mut server, &alice, reply).contains("Too far"));

    // /xp : de l'expérience, et le niveau qui va avec
    alice.send(&ClientPacket::GainExperience(100_000));
    pump(&mut server, &alice, |p| matches!(p, ServerPacket::StatsUpdate(stats) if stats.level > 1).then_some(()));

    // Console du serveur
    assert_eq!(server.console_command("list"), vec!["2 player(s) online: Alice, Bob".to_string()]);
    assert_eq!(server.console_command("seed"), vec!["Seed: 4242".to_string()]);
    server.console_command("say Bonjour");
    assert_eq!(pump(&mut server, &bob, chat), ("Server".to_string(), "Bonjour".to_string()));
}

#[test]
fn le_serveur_accepte_le_labour_et_le_semis() {
    let server = test_server();
    let addr = server.local_addr().unwrap().to_string();
    let face = PlanetFace::PosZ;
    // Une colonne d'herbe
    let (x, z, top) = (0..herocraft_world::FACE_BLOCKS)
        .step_by(37)
        .flat_map(|x| (0..herocraft_world::FACE_BLOCKS).step_by(37).map(move |z| (x, z)))
        .find_map(|(x, z)| {
            let top = (0..WORLD_HEIGHT).rev().find(|&y| !server.block(BlockPos::new(face, x, y, z)).is_air())?;
            (server.block(BlockPos::new(face, x, top, z)) == BlockId::GRASS).then_some((x, z, top))
        })
        .expect("une colonne d'herbe");
    let surface = BlockPos::new(face, x, top, z);
    let above = BlockPos { y: top + 1, ..surface };
    let geometry = BlockGeometry::new(
        herocraft_world::PlanetWorldGenerator::new(herocraft_world::PlanetDescriptor { seed: 4242, ..Default::default() }).base_radius(),
    );
    let feet = geometry.corner(face, x as f64 + 1.5, (top + 1) as f64, z as f64 + 0.5).as_vec3();

    let running = Arc::new(AtomicBool::new(true));
    let server_running = running.clone();
    let server_thread = std::thread::spawn(move || {
        let mut server = server;
        server.run(&server_running);
    });
    let (alice, _, _) = connect(&addr, "Alice");
    alice.send(&ClientPacket::PlayerMove { position: feet, yaw: 0.0, pitch: -0.5, sprinting: false, crouching: false, holding: None });
    let update = |pos: BlockPos| {
        wait_for(&alice, |p| match p {
            ServerPacket::VoxelUpdate { block, block_id } if block == pos.into() => Some(block_id),
            _ => None,
        })
    };

    // L'herbe ne devient pas de la pierre sans être cassée, mais se laboure
    alice.send(&ClientPacket::InteractBlock { block: surface.into(), action: BlockInteractionAction::Place(BlockId::STONE.0) });
    assert_eq!(update(surface), BlockId::GRASS.0);
    let cultures = herocraft_common::cultures();
    let farmland = cultures.farmland(false).unwrap();
    alice.send(&ClientPacket::InteractBlock { block: surface.into(), action: BlockInteractionAction::Place(farmland.0) });
    assert!(cultures.is_farmland(BlockId(update(surface))));

    // Une herbe folle au-dessus est cassée, puis le blé est semé
    alice.send(&ClientPacket::InteractBlock { block: above.into(), action: BlockInteractionAction::Break });
    let _ = update(above);
    let wheat = cultures.crop_of_seed(herocraft_common::items().find("grainesBle").unwrap()).unwrap().stages[0];
    alice.send(&ClientPacket::InteractBlock { block: above.into(), action: BlockInteractionAction::Place(wheat.0) });
    assert_eq!(update(above), wheat.0);

    running.store(false, Ordering::Relaxed);
    server_thread.join().unwrap();
}

#[test]
fn un_tir_fantome_teleporte_son_lanceur_dans_le_dos_de_la_cible() {
    let mut server = test_server();
    let addr = server.local_addr().unwrap().to_string();
    let (_, feet) = land(&server);
    let client = Client::connect(&addr, WAIT).unwrap();
    client.send(&ClientPacket::Connect {
        player_name: "Ombre".into(),
        protocol_version: PROTOCOL_VERSION,
        skills: herocraft_common::skills().fingerprint(),
    });
    pump(&mut server, &client, |p| matches!(p, ServerPacket::ConnectAck { .. }).then_some(()));
    client.send(&ClientPacket::PlayerMove { position: feet, yaw: 0.0, pitch: 0.0, sprinting: false, crouching: false, holding: None });
    client.send(&ClientPacket::GainExperience(100_000));
    for skill in ["quickShot", "shardShot", "shadowVeil", "ambush", "phantomShot"] {
        client.send(&ClientPacket::LearnSkill { id: skill.into() });
    }
    pump(&mut server, &client, |p| matches!(p, ServerPacket::StatsUpdate(stats) if stats.skills.contains_key("phantomShot")).then_some(()));
    // Une vache trois blocs devant, sur le même sol
    let block = server.creatures().block_size();
    let up = feet.normalize();
    let ahead = Vec3::X - up * Vec3::X.dot(up);
    let ahead = ahead.normalize();
    let cow = server.spawn_creature("vache", (feet + ahead * 3.0 * block).normalize() * feet.length()).expect("une vache");
    server.tick(1.0 / 60.0);

    client.send(&ClientPacket::CastSkill { skill: "phantomShot".into(), aim: ahead, aimed: None });
    let (arrival, look) = pump(&mut server, &client, |p| match p {
        ServerPacket::SkillMove(herocraft_common::skills::SkillMove::Teleport { feet, look }) => Some((feet, look)),
        ServerPacket::SkillRefused { reason, .. } => panic!("refusé : {reason}"),
        _ => None,
    });
    let at = server.creatures().creatures().iter().find(|c| c.id == cow).unwrap().position;
    // Dans son dos, vu du lanceur : plus loin que la vache, à un bloc et demi d'elle
    assert!(arrival.distance(feet) > at.distance(feet), "arrivée {arrival}, vache {at}");
    assert!((arrival.distance(at) / block - 1.5).abs() < 0.3, "à {} blocs de la vache", arrival.distance(at) / block);
    assert!(look.dot(at - arrival) > 0.0, "tourné vers elle");
}

#[test]
fn une_parade_bloque_le_coup_d_une_bete_et_riposte() {
    let mut server = test_server();
    let addr = server.local_addr().unwrap().to_string();
    let (_, feet) = land(&server);
    let client = Client::connect(&addr, WAIT).unwrap();
    client.send(&ClientPacket::Connect {
        player_name: "Alice".into(),
        protocol_version: PROTOCOL_VERSION,
        skills: herocraft_common::skills().fingerprint(),
    });
    let me = pump(&mut server, &client, |p| match p {
        ServerPacket::ConnectAck { player_id, .. } => Some(player_id),
        _ => None,
    });
    client.send(&ClientPacket::PlayerMove { position: feet, yaw: 0.0, pitch: 0.0, sprinting: false, crouching: false, holding: None });
    // Deux points : Brise-Garde, que la Parade Absolue demande, puis elle
    client.send(&ClientPacket::GainExperience(300));
    client.send(&ClientPacket::LearnSkill { id: "guardBreaker".into() });
    client.send(&ClientPacket::LearnSkill { id: "absoluteParry".into() });
    pump(&mut server, &client, |p| {
        matches!(p, ServerPacket::StatsUpdate(stats) if stats.skills.contains_key("absoluteParry")).then_some(())
    });

    // Un rampant contre elle : son premier coup porte
    let block = BlockGeometry::new(
        herocraft_world::PlanetWorldGenerator::new(herocraft_world::PlanetDescriptor { seed: 4242, ..Default::default() }).base_radius(),
    )
    .block_height as f32;
    let up = feet.normalize();
    let side = up.any_orthonormal_vector();
    let brute = server.spawn_creature("rampant", feet + side * 2.0 * block).expect("espèce rampant");
    pump(&mut server, &client, |p| matches!(p, ServerPacket::PlayerHurt { .. }).then_some(()));

    // Alice lève sa garde avant le coup suivant (le rampant frappe toutes les 1,4 s)
    while client.try_recv().expect("connexion fermée").is_some() {}
    client.send(&ClientPacket::CastSkill { skill: "absoluteParry".into(), aim: side, aimed: None });
    let (creatures, hurt) = {
        let mut hurt = false;
        let found = pump(&mut server, &client, |p| match p {
            ServerPacket::PlayerHurt { .. } => {
                hurt = true;
                None
            }
            ServerPacket::SkillHit { player_id, skill, creatures, parried: true, .. } if player_id == me && skill == "absoluteParry" => {
                Some(creatures)
            }
            _ => None,
        });
        (found, hurt)
    };
    assert!(!hurt, "le coup paré ne blesse pas");
    assert!(creatures.contains(&brute), "la riposte renvoie le coup au rampant");
}

#[test]
fn l_arbalete_tire_un_carreau_puis_recharge() {
    let mut server = test_server();
    let addr = server.local_addr().unwrap().to_string();
    let (_, feet) = land(&server);
    let alice = Client::connect(&addr, WAIT).unwrap();
    alice.send(&ClientPacket::Connect {
        player_name: "Alice".into(),
        protocol_version: PROTOCOL_VERSION,
        skills: herocraft_common::skills().fingerprint(),
    });
    let me = pump(&mut server, &alice, |p| match p {
        ServerPacket::ConnectAck { player_id, .. } => Some(player_id),
        _ => None,
    });
    let crossbow = herocraft_common::items().find("ironCrossbow").unwrap();
    let bolt = herocraft_common::items().find("ironBolt").unwrap();
    let arrow = herocraft_common::items().find("ironArrow").unwrap();
    alice.send(&ClientPacket::PlayerMove {
        position: feet,
        yaw: 0.0,
        pitch: 0.0,
        sprinting: false,
        crouching: false,
        holding: Some(crossbow.0),
    });
    let deadline = Instant::now() + WAIT;
    while server.players().all(|p| p.position.is_none()) {
        assert!(Instant::now() < deadline, "position d'Alice non reçue");
        server.tick(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(2));
    }
    let block = BlockGeometry::new(
        herocraft_world::PlanetWorldGenerator::new(herocraft_world::PlanetDescriptor { seed: 4242, ..Default::default() }).base_radius(),
    )
    .block_height as f32;
    let north = herocraft_common::tangent_frame(feet.normalize()).1;
    let shots = |server: &mut Server, alice: &Client, ticks: usize| {
        let mut seen = Vec::new();
        for _ in 0..ticks {
            server.tick(1.0 / 60.0);
            std::thread::sleep(Duration::from_millis(1));
            while let Some(packet) = alice.try_recv().expect("connexion fermée") {
                if let ServerPacket::PlayerShot { player_id, target, .. } = packet {
                    seen.push((player_id, target));
                }
            }
        }
        seen
    };

    // Prise en main, elle se charge d'abord : le tir est ignoré
    alice.send(&ClientPacket::Shoot { aim: north, ammo: bolt.0 });
    assert!(shots(&mut server, &alice, 10).is_empty(), "l'arbalète n'est pas encore chargée");
    shots(&mut server, &alice, 60);
    // Une flèche ne va pas dans une arbalète
    alice.send(&ClientPacket::Shoot { aim: north, ammo: arrow.0 });
    assert!(shots(&mut server, &alice, 10).is_empty(), "une flèche dans une arbalète");
    // Chargée : le carreau part et touche la vache
    let cow = server.spawn_creature("vache", feet + north * 6.0 * block).expect("espèce vache");
    alice.send(&ClientPacket::Shoot { aim: north, ammo: bolt.0 });
    assert_eq!(shots(&mut server, &alice, 10), vec![(me, Some(cow))]);
    // Aussitôt après : elle recharge, le tir est ignoré
    alice.send(&ClientPacket::Shoot { aim: north, ammo: bolt.0 });
    assert!(shots(&mut server, &alice, 10).is_empty(), "tir trop rapide accepté");
}

#[test]
fn un_joueur_vit_seul_la_vision_du_temple_puis_revient() {
    let mut server = test_server();
    let addr = server.local_addr().unwrap().to_string();
    let generator = herocraft_world::PlanetWorldGenerator::new(herocraft_world::PlanetDescriptor { seed: 4242, ..Default::default() });
    let geometry = BlockGeometry::new(generator.base_radius());
    let mid = herocraft_world::FACE_BLOCKS / 2;
    let site = generator.nearest_temple(PlanetFace::PosX, mid, mid, herocraft_world::FACE_BLOCKS).expect("un temple");
    // Alice attend à côté du temple, au présent
    let (x, z) = (site.center().0 + 3, site.center().1 + 3);
    let top = (0..WORLD_HEIGHT).rev().find(|&y| server.block(BlockPos::new(site.face, x, y, z)).is_solid()).unwrap();
    let feet = geometry.corner(site.face, x as f64 + 0.5, (top + 1) as f64, z as f64 + 0.5).as_vec3();

    let mut join = |name: &str| {
        let client = Client::connect(&addr, WAIT).unwrap();
        client.send(&ClientPacket::Connect {
            player_name: name.into(),
            protocol_version: PROTOCOL_VERSION,
            skills: herocraft_common::skills().fingerprint(),
        });
        let id = pump(&mut server, &client, |p| match p {
            ServerPacket::ConnectAck { player_id, .. } => Some(player_id),
            _ => None,
        });
        client.send(&ClientPacket::PlayerMove { position: feet, yaw: 0.0, pitch: 0.0, sprinting: false, crouching: false, holding: None });
        (client, id)
    };
    let (alice, alice_id) = join("Alice");
    let (bob, _) = join("Bob");
    let deadline = Instant::now() + WAIT;
    while server.players().any(|p| p.position.is_none()) {
        assert!(Instant::now() < deadline, "positions non reçues");
        server.tick(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(2));
    }

    // Alice entre dans la vision : elle est posée devant la grande porte de la ville-souvenir,
    // et Bob ne la voit plus
    alice.send(&ClientPacket::Vision { enter: true });
    let (holder, inside) = pump(&mut server, &alice, |p| match p {
        ServerPacket::Vision { holder, feet } => Some((holder, feet)),
        _ => None,
    });
    let holder = herocraft_world::Culture::ALL[holder.expect("une vision") as usize];
    // Un simple soldat, sans compétence ; l'éclat ramassé, les premières s'ouvrent
    let soldier = pump(&mut server, &alice, |p| match p {
        ServerPacket::StatsUpdate(stats) => Some(stats),
        _ => None,
    });
    assert!(soldier.skills.is_empty());
    alice.send(&ClientPacket::VisionAwaken);
    let hero = pump(&mut server, &alice, |p| match p {
        ServerPacket::StatsUpdate(stats) => Some(stats),
        _ => None,
    });
    assert_eq!(hero.skills.len(), herocraft_common::vision::first_skills(hero.class).len());
    assert!(herocraft_common::skills().castable(&hero).next().is_some());
    let past = generator.with_epoch(herocraft_world::Epoch::Past(holder));
    let city = past.memory_city(&site, holder).expect("la ville-souvenir").clone();
    let at = geometry.block_at_point(inside.as_dvec3()).unwrap();
    assert_eq!((at.face, at.x, at.z), (site.face, city.muster.0, city.muster.1));
    // L'éclat du tutoriel luit sur le terrain de l'armée, à une douzaine de blocs, posé au sol
    let entry = generator.vision_entry(at.face, at.x, at.z, 2048, herocraft_world::Culture::Humains).expect("l'entrée de la vision");
    let shard = entry.shard;
    assert!(city.field.contains(shard.x, shard.z), "{shard:?}");
    let away = (((shard.x - at.x).pow(2) + (shard.z - at.z).pow(2)) as f64).sqrt();
    assert!((10.0..=16.0).contains(&away), "{away}");
    assert!(past.block_at(shard.face, shard.x, shard.y - 1, shard.z).is_solid());
    pump(&mut server, &bob, |p| matches!(p, ServerPacket::PlayerLeft { player_id } if player_id == alice_id).then_some(()));

    // Elle casse le sol du passé sous ses pieds : elle seule le voit, le présent n'a pas bougé
    let below = BlockPos::new(at.face, at.x, at.y - 1, at.z);
    let present = server.block(below);
    alice.send(&ClientPacket::PlayerMove { position: inside, yaw: 0.0, pitch: 0.0, sprinting: false, crouching: false, holding: None });
    alice.send(&ClientPacket::InteractBlock { block: below.into(), action: BlockInteractionAction::Break });
    let id = pump(&mut server, &alice, |p| match p {
        ServerPacket::VoxelUpdate { block, block_id } if block == below.into() => Some(block_id),
        _ => None,
    });
    assert_eq!(id, 0);
    assert_eq!(server.block(below), present);

    // Elle revient là où elle était, et Bob la revoit
    alice.send(&ClientPacket::Vision { enter: false });
    let present_stats = pump(&mut server, &alice, |p| match p {
        ServerPacket::StatsUpdate(stats) => Some(stats),
        _ => None,
    });
    assert!(present_stats.skills.is_empty(), "les compétences de la vision s'effacent");
    let back = pump(&mut server, &alice, |p| match p {
        ServerPacket::Vision { holder: None, feet } => Some(feet),
        _ => None,
    });
    assert!(back.distance(feet) < 1e-3);
    pump(&mut server, &bob, |p| matches!(p, ServerPacket::PlayerJoined { player_id, .. } if player_id == alice_id).then_some(()));
}

#[test]
fn sans_triches_le_serveur_refuse_les_commandes_de_triche() {
    let mut server = server_with(GameRules::new(GameMode::Survival));
    let addr = server.local_addr().unwrap().to_string();
    let client = Client::connect(&addr, WAIT).unwrap();
    client.send(&ClientPacket::Connect {
        player_name: "Alice".into(),
        protocol_version: PROTOCOL_VERSION,
        skills: herocraft_common::skills().fingerprint(),
    });
    let rules = pump(&mut server, &client, |p| match p {
        ServerPacket::ConnectAck { rules, .. } => Some(rules),
        _ => None,
    });
    assert_eq!(rules, GameRules { mode: GameMode::Survival, cheats: false });
    let refused = |p: ServerPacket| match p {
        ServerPacket::ChatMessage { sender, message } if sender.is_empty() && message.contains("Cheats are disabled") => Some(()),
        _ => None,
    };
    client.send(&ClientPacket::GainExperience(100_000));
    pump(&mut server, &client, refused);
    client.send(&ClientPacket::Vision { enter: true });
    pump(&mut server, &client, refused);
    client.send(&ClientPacket::VisionAwaken);
    pump(&mut server, &client, |p| match p {
        ServerPacket::ChatMessage { message, .. } if message.contains("No visions") => Some(()),
        _ => None,
    });
}
