//! Les parcours : des trajets écrits à la main, rejoués à durée d'image fixe (1/60 s), pour revoir
//! le même passage à chaque version du jeu. Un parcours est un fichier texte de
//! `assets/parcours/<nom>.txt`, une étape par ligne (`#` : commentaire) :
//!
//! ```text
//! graine 42                      # planète, pour un lancement par `--parcours` (sinon : celle en cours)
//! commande /tp 89.6 0            # une commande du chat, telle quelle
//! commande /time set noon
//! attendre 3                     # secondes (le relief se charge)
//! regard 0 -10                   # cap et inclinaison du regard, en degrés
//! maintenir avancer 4            # touches tenues, en secondes
//! maintenir avancer+sprint 2 tourner 90 0   # en tournant de 90° pendant ce temps
//! tourner 180 0 2                # tourner de 180° en 2 s, à vitesse constante
//! geste 120 -5 0.35              # coup de souris humain : 120° en 0,35 s (voir `geste`)
//! maintenir avancer 2 geste -90 0   # en marchant, un geste pendant ce temps
//! sauter                         # un appui (aussi : appuyer <touche> [secondes])
//! appuyer clic_gauche 0.5
//! molette 3                      # crans (Alt tenu : zoom)
//! capture nom [ui]
//! rafale 30 2 nom [ui]           # 30 images, une toutes les 2
//! ```
//!
//! Les touches sont les actions de la page Commandes (`avancer`, `reculer`, `gauche`, `droite`,
//! `sauter`, `accroupir`, `sprint`, `zoom`, `vue`, `inventaire`, `competences`, `carte`, `chat`,
//! `jeter`, `competence1` à `competence5`), `clic_gauche`, `clic_droit`, ou une touche physique
//! de winit (`KeyW`, `F5`…).

use std::path::PathBuf;

use winit::keyboard::KeyCode;

use super::{FrameRec, InputEvent, geste};
use crate::input::{Action, Controls};

/// Durée d'une image d'un parcours
pub(crate) const PARCOURS_DT: f32 = 1.0 / 60.0;

/// Ce qu'on peut tenir ou appuyer
#[derive(Debug, Clone, Copy, PartialEq)]
enum Press {
    Key(KeyCode),
    Mouse(u8),
}

fn press_of(name: &str, controls: &Controls) -> Result<Press, String> {
    let action = match name.to_lowercase().as_str() {
        "avancer" => Some(Action::MoveForward),
        "reculer" => Some(Action::MoveBackward),
        "gauche" => Some(Action::MoveLeft),
        "droite" => Some(Action::MoveRight),
        "sauter" | "saut" => Some(Action::Jump),
        "accroupir" | "descendre" => Some(Action::Descend),
        "sprint" | "sprinter" => Some(Action::Sprint),
        "zoom" => Some(Action::ZoomModifier),
        "vue" => Some(Action::ToggleView),
        "inventaire" => Some(Action::OpenInventory),
        "competences" | "roue" => Some(Action::OpenSkills),
        "carte" => Some(Action::OpenMap),
        "chat" => Some(Action::OpenChat),
        "jeter" => Some(Action::DropItem),
        "competence1" => Some(Action::Skill1),
        "competence2" => Some(Action::Skill2),
        "competence3" => Some(Action::Skill3),
        "competence4" => Some(Action::Skill4),
        "competence5" => Some(Action::Skill5),
        "clic_gauche" => return Ok(Press::Mouse(0)),
        "clic_droit" => return Ok(Press::Mouse(1)),
        _ => None,
    };
    if let Some(action) = action {
        return Ok(Press::Key(controls.key(action)));
    }
    // Une touche physique : son nom winit (`KeyW`, `F5`, `Digit1`…)
    serde_json::from_value::<KeyCode>(serde_json::Value::String(name.to_string()))
        .map(Press::Key)
        .map_err(|_| format!("touche inconnue « {name} »"))
}

fn down(p: Press) -> InputEvent {
    match p {
        Press::Key(code) => InputEvent::Key { code, pressed: true, repeat: false },
        Press::Mouse(button) => InputEvent::Mouse { button, pressed: true },
    }
}

fn up(p: Press) -> InputEvent {
    match p {
        Press::Key(code) => InputEvent::Key { code, pressed: false, repeat: false },
        Press::Mouse(button) => InputEvent::Mouse { button, pressed: false },
    }
}

fn frames_for(secs: f32) -> usize {
    ((secs.max(0.0) / PARCOURS_DT).round() as usize).max(1)
}

fn number(word: Option<&str>, what: &str) -> Result<f32, String> {
    let word = word.ok_or_else(|| format!("{what} manquant"))?;
    word.replace(',', ".").parse::<f32>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("{what} invalide « {word} »"))
}

/// Un parcours lu : ses images
pub(crate) struct Parcours {
    pub name: String,
    /// Graine de la planète (`graine <n>`), pour un lancement par `--parcours`
    pub seed: Option<u64>,
    pub frames: Vec<FrameRec>,
}

/// Le fichier d'un parcours : un chemin, ou `assets/parcours/<nom>.txt`
pub(crate) fn parcours_path(name: &str) -> Option<PathBuf> {
    let direct = PathBuf::from(name);
    if direct.is_file() {
        return Some(direct);
    }
    herocraft_common::paths::asset_path(&format!("assets/parcours/{name}.txt"))
}

/// Les parcours livrés avec le jeu
pub(crate) fn list() -> Vec<String> {
    let Some(dir) = herocraft_common::paths::asset_dir("assets/parcours") else { return Vec::new() };
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.path().file_stem().map(|s| s.to_string_lossy().into_owned()))
        .collect();
    names.sort();
    names
}

/// Lit un parcours. Les erreurs donnent leur numéro de ligne.
pub(crate) fn parse(name: &str, text: &str, controls: &Controls) -> Result<Parcours, String> {
    let mut frames: Vec<FrameRec> = vec![FrameRec { dt: PARCOURS_DT, events: Vec::new(), pose: None }];
    let mut seed = None;
    // Les entrées d'une étape vont dans l'image qui commence l'étape
    let push = |frames: &mut Vec<FrameRec>, e: InputEvent| frames.last_mut().expect("au moins une image").events.push(e);
    // Les comptes de souris d'une image, en paquets comme ceux d'une souris à 1000 Hz
    let push_motion = |frames: &mut Vec<FrameRec>, (dx, dy): (i32, i32)| {
        for (dx, dy) in geste::packets(dx, dy) {
            push(frames, InputEvent::Motion { dx: dx as f32, dy: dy as f32 });
        }
    };
    let advance = |frames: &mut Vec<FrameRec>, n: usize| {
        for _ in 0..n {
            frames.push(FrameRec { dt: PARCOURS_DT, events: Vec::new(), pose: None });
        }
    };
    for (i, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let at = |e: String| format!("{name}.txt, ligne {} : {e}", i + 1);
        let mut words = line.split_whitespace();
        let verb = words.next().unwrap_or("").to_lowercase();
        let rest: Vec<&str> = words.collect();
        match verb.as_str() {
            "commande" | "cmd" => {
                let command = line[verb.len()..].trim();
                if command.is_empty() {
                    return Err(at("commande vide".into()));
                }
                push(&mut frames, InputEvent::Chat { line: command.to_string() });
                advance(&mut frames, 1);
            }
            "attendre" => advance(&mut frames, frames_for(number(rest.first().copied(), "durée").map_err(at)?)),
            "regard" => {
                let yaw = number(rest.first().copied(), "cap").map_err(at)?;
                let pitch = number(rest.get(1).copied(), "inclinaison").map_err(at)?;
                push(&mut frames, InputEvent::SetLook { yaw: yaw.to_radians(), pitch: pitch.to_radians() });
                advance(&mut frames, 1);
            }
            "tourner" => {
                let yaw = number(rest.first().copied(), "angle").map_err(at)?;
                let pitch = number(rest.get(1).copied(), "inclinaison").map_err(at)?;
                let n = frames_for(number(rest.get(2).copied(), "durée").map_err(at)?);
                for _ in 0..n {
                    push(&mut frames, InputEvent::Look { yaw: yaw.to_radians() / n as f32, pitch: pitch.to_radians() / n as f32 });
                    advance(&mut frames, 1);
                }
            }
            "geste" => {
                let yaw = number(rest.first().copied(), "angle").map_err(at)?;
                let pitch = number(rest.get(1).copied(), "inclinaison").map_err(at)?;
                let n = frames_for(number(rest.get(2).copied(), "durée").map_err(at)?);
                for d in geste::motion(yaw, pitch, n, controls, (name, i)) {
                    push_motion(&mut frames, d);
                    advance(&mut frames, 1);
                }
            }
            "maintenir" | "appuyer" => {
                let keys: Vec<Press> = rest
                    .first()
                    .ok_or_else(|| at("touche manquante".into()))?
                    .split('+')
                    .map(|k| press_of(k, controls).map_err(at))
                    .collect::<Result<_, _>>()?;
                let default_secs = if verb == "appuyer" { 2.0 * PARCOURS_DT } else { 1.0 };
                let secs = match rest.get(1) {
                    Some(_) => number(rest.get(1).copied(), "durée").map_err(at)?,
                    None => default_secs,
                };
                // `… tourner|geste <cap> <inclinaison>` : en tournant pendant ce temps
                let turn = match rest.get(2).map(|w| w.to_lowercase()) {
                    Some(w) if w == "tourner" || w == "geste" => Some((
                        w == "geste",
                        number(rest.get(3).copied(), "angle").map_err(at)?,
                        number(rest.get(4).copied(), "inclinaison").map_err(at)?,
                    )),
                    Some(w) => return Err(at(format!("« {w} » inattendu (tourner ou geste ?)"))),
                    None => None,
                };
                for &k in &keys {
                    push(&mut frames, down(k));
                }
                let n = frames_for(secs);
                let gesture = match turn {
                    Some((true, yaw, pitch)) => Some(geste::motion(yaw, pitch, n, controls, (name, i))),
                    _ => None,
                };
                for f in 0..n {
                    match (turn, &gesture) {
                        (_, Some(g)) => push_motion(&mut frames, g[f]),
                        (Some((false, yaw, pitch)), None) => {
                            push(&mut frames, InputEvent::Look { yaw: yaw.to_radians() / n as f32, pitch: pitch.to_radians() / n as f32 })
                        }
                        _ => {}
                    }
                    advance(&mut frames, 1);
                }
                for &k in keys.iter().rev() {
                    push(&mut frames, up(k));
                }
                advance(&mut frames, 1);
            }
            "sauter" => {
                let jump = press_of("sauter", controls).map_err(at)?;
                push(&mut frames, down(jump));
                advance(&mut frames, 2);
                push(&mut frames, up(jump));
                advance(&mut frames, 1);
            }
            "molette" => {
                push(&mut frames, InputEvent::Wheel { y: number(rest.first().copied(), "crans").map_err(at)?, pixels: false });
                advance(&mut frames, 1);
            }
            "capture" => {
                let ui = rest.iter().any(|w| w.eq_ignore_ascii_case("ui"));
                let name =
                    rest.iter().find(|w| !w.eq_ignore_ascii_case("ui")).map_or_else(|| format!("{:04}", frames.len()), |s| s.to_string());
                push(&mut frames, InputEvent::Capture { name, ui });
                advance(&mut frames, 1);
            }
            "rafale" => {
                let images = number(rest.first().copied(), "nombre d'images").map_err(at)? as u32;
                let every = rest.get(1).and_then(|w| w.parse::<u32>().ok()).unwrap_or(1);
                let ui = rest.iter().any(|w| w.eq_ignore_ascii_case("ui"));
                let name = rest
                    .get(2)
                    .filter(|w| !w.eq_ignore_ascii_case("ui"))
                    .map_or_else(|| format!("rafale-{:04}", frames.len()), |s| s.to_string());
                push(&mut frames, InputEvent::Burst { images, every, name, ui });
                advance(&mut frames, 1);
            }
            "graine" => seed = Some(rest.first().and_then(|w| w.parse::<u64>().ok()).ok_or_else(|| at("graine invalide".into()))?),
            "fin" => break,
            other => return Err(at(format!("étape inconnue « {other} »"))),
        }
    }
    Ok(Parcours { name: name.to_string(), seed, frames })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn events(p: &Parcours) -> Vec<(usize, InputEvent)> {
        p.frames.iter().enumerate().flat_map(|(i, f)| f.events.iter().map(move |e| (i, e.clone()))).collect()
    }

    #[test]
    fn a_parcours_becomes_timed_inputs() {
        let text = "# essai\ncommande /time set noon\nattendre 0.5\nmaintenir avancer+sprint 1 tourner 90 0\nsauter\ncapture fin ui\n";
        let p = parse("essai", text, &Controls::default()).unwrap();
        let ev = events(&p);
        assert_eq!(ev[0], (0, InputEvent::Chat { line: "/time set noon".into() }));
        // 1 image pour la commande, 30 d'attente : les touches à l'image 31
        assert_eq!(ev[1], (31, InputEvent::Key { code: KeyCode::KeyW, pressed: true, repeat: false }));
        assert_eq!(ev[2], (31, InputEvent::Key { code: KeyCode::ControlLeft, pressed: true, repeat: false }));
        let turned: f32 = ev.iter().filter_map(|(_, e)| if let InputEvent::Look { yaw, .. } = e { Some(*yaw) } else { None }).sum();
        assert!((turned - 90f32.to_radians()).abs() < 1e-4);
        // Relâchées après 60 images, dans l'ordre inverse
        let released: Vec<usize> =
            ev.iter().filter(|(_, e)| matches!(e, InputEvent::Key { pressed: false, .. })).map(|(i, _)| *i).collect();
        assert_eq!(released[0], 91);
        assert!(ev.iter().any(|(_, e)| *e == InputEvent::Capture { name: "fin".into(), ui: true }));
    }

    #[test]
    fn errors_name_their_line() {
        let err = parse("essai", "attendre 1\nvoler 3\n", &Controls::default()).err().unwrap();
        assert!(err.contains("ligne 2") && err.contains("voler"), "{err}");
        let err = parse("essai", "maintenir trampoline 2\n", &Controls::default()).err().unwrap();
        assert!(err.contains("trampoline"), "{err}");
        assert!(parse("essai", "appuyer KeyG\nappuyer clic_gauche 0.5\n", &Controls::default()).is_ok());
    }

    #[test]
    fn the_shipped_parcours_all_read() {
        for name in list() {
            let path = parcours_path(&name).unwrap();
            let text = std::fs::read_to_string(&path).unwrap();
            if let Err(e) = parse(&name, &text, &Controls::default()) {
                panic!("{e}");
            }
        }
    }
}
