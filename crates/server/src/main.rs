use std::io::BufRead;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Context;
use herocraft_common::{DEFAULT_PORT, GameMode, GameRules};
use herocraft_server::{Server, ServerConfig, TICK_RATE};
use log::{info, warn};

const USAGE: &str = "Usage : herocraft_server [--bind ADRESSE:PORT] [--port PORT] [--seed GRAINE] [--name NOM] [--no-lan] [--mode creatif|survie|aventure] [--cheats|--no-cheats]";

/// Allocateur mimalloc : les fils de génération et de maillage allouent beaucoup de petits `Vec`
/// en parallèle, cas où l'allocateur du système (surtout celui de Windows) est le plus lent
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> anyhow::Result<()> {
    // Niveau `info` par défaut, `RUST_LOG` le remplace s'il est défini
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let mut bind = format!("0.0.0.0:{DEFAULT_PORT}");
    let mut seed = 2026_u64;
    let mut name = "Serveur HeroCraft".to_string();
    let mut lan = true;
    let mut mode = GameMode::Adventure;
    let mut cheats = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| exit_with_usage(&format!("valeur manquante après {arg}")));
        match arg.as_str() {
            "--bind" => bind = value(),
            "--port" => {
                let port: u16 = value().parse().unwrap_or_else(|_| exit_with_usage("port invalide"));
                bind = format!("0.0.0.0:{port}");
            }
            "--seed" => seed = value().parse().unwrap_or_else(|_| exit_with_usage("graine invalide")),
            "--name" => name = value(),
            "--no-lan" => lan = false,
            "--mode" => {
                mode = match value().to_lowercase().as_str() {
                    "creatif" | "créatif" | "creative" => GameMode::Creative,
                    "survie" | "survival" => GameMode::Survival,
                    "aventure" | "adventure" => GameMode::Adventure,
                    _ => exit_with_usage("mode inconnu (creatif, survie ou aventure)"),
                }
            }
            "--cheats" => cheats = Some(true),
            "--no-cheats" => cheats = Some(false),
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            other => exit_with_usage(&format!("argument inconnu : {other}")),
        }
    }

    info!("==========================================");
    info!("   HeroCraft - Serveur Dédié Voxel RPG    ");
    info!("==========================================");

    let mut config = ServerConfig::new(&bind, seed);
    config.rules = GameRules { mode, cheats: cheats.unwrap_or_else(|| mode.cheats_by_default()) };
    info!("Mode {}, triches {}.", mode.label(), if config.rules.cheats { "actives" } else { "coupées" });
    let mut server = Server::bind(config).with_context(|| format!("impossible d'écouter sur {bind}"))?;
    if lan {
        match server.enable_lan(name.as_str()) {
            Ok(()) => info!("Partie « {name} » annoncée sur le réseau local."),
            Err(e) => warn!("Annonce sur le réseau local impossible : {e}"),
        }
    }
    info!("Planète de graine #{seed}, sauvegarde dans {}/.", herocraft_world::save_dir_name("serveur_monde", seed));
    info!(
        "En écoute sur {} à {TICK_RATE} TPS. Tapez « stop » pour arrêter le serveur proprement, « help » pour les autres commandes.",
        server.local_addr().map(|a| a.to_string()).unwrap_or(bind)
    );

    // Console : « stop » arrête la boucle, qui enregistre le monde avant de rendre la main
    let running = Arc::new(AtomicBool::new(true));
    let console_running = running.clone();
    let (console_tx, console_rx) = std::sync::mpsc::channel();
    server.set_console(console_rx);
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            match line.trim() {
                "stop" | "quit" | "exit" => {
                    console_running.store(false, Ordering::Relaxed);
                    break;
                }
                "" => {}
                // Les autres commandes (help, list, seed, say) passent par la boucle du serveur
                other => {
                    if console_tx.send(other.to_string()).is_err() {
                        break;
                    }
                }
            }
        }
    });

    server.run(&running);
    info!("Serveur arrêté, monde enregistré.");
    Ok(())
}

fn exit_with_usage(message: &str) -> ! {
    eprintln!("{message}\n{USAGE}");
    std::process::exit(2);
}
