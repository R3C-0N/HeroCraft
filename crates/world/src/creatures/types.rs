use glam::Vec3;
use rand::Rng;
use rand::rngs::StdRng;

use super::*;

/// Le vol d'une bête projetée par une compétence
#[derive(Debug, Clone, Copy)]
pub(in crate::creatures) struct Flight {
    /// Altitude la plus haute atteinte, en blocs
    pub(in crate::creatures) peak: f32,
    /// Rabattue : par qui, et combien de dégâts à l'atterrissage
    pub(in crate::creatures) slam: Option<(PlayerId, f32)>,
}

pub struct Creature {
    pub id: CreatureId,
    /// Rang de son espèce dans le registre
    pub species: usize,
    /// Troupeau : les bêtes apparues ensemble partagent ce numéro (celui de la première)
    pub herd: u64,
    /// Pieds (repère du centre de la planète)
    pub position: Vec3,
    /// Cap dans le plan tangent (0 = nord, π/2 = est)
    pub yaw: f32,
    /// Cap vers lequel elle se tourne
    pub(in crate::creatures) target_yaw: f32,
    /// Vitesse verticale, en blocs par seconde (positive vers le haut)
    pub(in crate::creatures) vertical_speed: f32,
    /// Recul d'un coup reçu, dans le plan tangent, en blocs par seconde
    pub(in crate::creatures) push: Vec3,
    pub(crate) walking: bool,
    /// Inactivité choisie à l'arrêt (rang dans `CreatureSpecies::pauses`)
    pub(crate) pause: Option<u8>,
    /// Temps restant avant de changer d'humeur (s'arrêter, repartir), en secondes
    pub(in crate::creatures) timer: f32,
    pub(crate) health: f32,
    /// Temps restant de la teinte rouge d'un coup, en secondes
    pub(in crate::creatures) hurt: f32,
    /// Temps restant de fuite après un coup, en secondes
    pub(crate) panic: f32,
    /// Allure de la fuite par rapport à la marche : plus vive pour la bête frappée que pour ses voisines
    pub(in crate::creatures) panic_speed: f32,
    /// Temps écoulé depuis sa mort (`None` : vivante), en secondes
    pub(in crate::creatures) dead_for: Option<f32>,
    /// Endormie : elle ne bouge plus jusqu'au retour de son heure, ou jusqu'à un coup
    pub(crate) sleeping: bool,
    /// Côté par lequel elle contourne les obstacles (1 : à droite, -1 : à gauche), gardé d'un
    /// obstacle à l'autre pour longer un mur sans hésiter
    pub(in crate::creatures) detour_side: f32,
    /// Temps passé à chercher un abri contre le mauvais temps, en secondes : au-delà de
    /// `SHELTER_SEARCH_SECONDS`, elle se couche où elle est
    pub(in crate::creatures) seeking_shelter: f32,
    /// Elle nage : ses pieds sont à la surface de l'eau
    pub(in crate::creatures) swimming: bool,
    /// Enfoncement du corps dans l'eau, en unités du monde
    pub(in crate::creatures) sink: f32,
    /// Elle poursuit une cible : la promenade est suspendue
    pub(crate) hunting: bool,
    /// Allure de la poursuite, par rapport à la marche
    pub(in crate::creatures) pace: f32,
    /// Temps restant de colère contre les joueurs, après un coup, en secondes
    pub(in crate::creatures) anger: f32,
    /// Temps restant avant de pouvoir frapper de nouveau, en secondes
    pub(in crate::creatures) attack_cooldown: f32,
    /// Temps restant de l'animation du coup qu'elle vient de porter, en secondes
    pub(in crate::creatures) striking: f32,
    /// Temps restant de répit après avoir tué une proie, en secondes
    pub(in crate::creatures) sated: f32,
    pub(in crate::creatures) charge: Charge,
    /// Menée par la simulation des villages (`villagers`) : ni rangée dans une zone, ni enregistrée
    pub(crate) managed: bool,
    /// Rentrée chez elle : ni simulée, ni montrée aux joueurs
    pub(crate) hidden: bool,
    /// Où elle se rend (direction depuis le centre de la planète), en marchant à l'allure `guide_pace`
    pub(crate) guide: Option<Vec3>,
    pub(crate) guide_pace: f32,
    /// Arrivée au bout de son dernier trajet
    pub(crate) arrived: bool,
    /// Point qu'elle regarde, arrêtée (interlocuteur, établi, comptoir)
    pub(crate) look: Option<Vec3>,
    /// Apprivoisée par un joueur
    pub tamed: bool,
    /// Petit : secondes depuis sa naissance (`None` : adulte)
    pub(in crate::creatures) age: Option<f32>,
    /// Temps qu'il faut à un petit de son espèce pour grandir, en secondes
    pub(in crate::creatures) growth_seconds: f32,
    /// Temps restant avant sa prochaine ponte, en secondes (apprivoisée et adulte seulement)
    pub(in crate::creatures) lay_in: f32,
    /// Temps restant amoureuse (elle cherche un partenaire)
    pub(in crate::creatures) love: f32,
    /// Temps restant avant de pouvoir de nouveau aimer, après un petit
    pub(in crate::creatures) breed_cooldown: f32,
    /// Temps restant des cœurs d'une bête tout juste apprivoisée
    pub(in crate::creatures) hearts: f32,
    /// Partenaire vers qui elle marche
    pub(in crate::creatures) mate: Option<Vec3>,
    /// Cible qu'elle poursuit, et d'où la poursuite est partie (bête tenue en laisse, `leash`)
    pub(in crate::creatures) quarry: Option<Target>,
    pub(in crate::creatures) chase_from: Option<Vec3>,
    /// Temps restant avant qu'une bête revenue de sa poursuite ne cherche de nouveau querelle
    pub(in crate::creatures) calm: f32,
    /// Ralentie par une compétence : vitesse retirée (0 à 1) et temps restant, en secondes
    pub(in crate::creatures) slow: f32,
    pub(in crate::creatures) slow_time: f32,
    /// Étourdie par une compétence : temps restant sans bouger ni frapper, en secondes
    pub(in crate::creatures) stun: f32,
    /// Projetée en l'air ou rabattue par une compétence : son vol, jusqu'à ce qu'elle retombe
    pub(in crate::creatures) flight: Option<Flight>,
    /// Elle vient de retomber d'un vol : hauteur de la chute en blocs, et le coup qui l'a rabattue
    pub(in crate::creatures) landed: Option<(f32, Option<(PlayerId, f32)>)>,
    /// Garde brisée (Brise-Garde) : temps restant sans se garder, en secondes
    pub(in crate::creatures) guard_broken: f32,
    /// Pressée par une compétence (Surcharge Mécanique) : cadence en plus (0,5 : +50 %) et temps restant
    pub(in crate::creatures) haste: f32,
    pub(in crate::creatures) haste_time: f32,
    /// Bouclier d'une compétence : points de dégâts qu'il absorbe encore, et temps restant
    pub(in crate::creatures) shield: f32,
    pub(in crate::creatures) shield_time: f32,
    /// Aveuglée : temps restant à ne voir qu'à `BLIND_SIGHT` blocs, en secondes
    pub(in crate::creatures) blind: f32,
    /// Armure brisée par des compétences : part retirée et temps restant, en secondes, par bris
    pub(in crate::creatures) shreds: Vec<(f32, f32)>,
    /// Provoquée : clé du joueur qu'elle poursuit, et temps restant, en secondes
    pub(in crate::creatures) taunted: Option<(PlayerId, f32)>,
    /// Invoquée par ce joueur (compétence) : alliée, jamais gardée endormie avec sa zone
    pub summoner: Option<PlayerId>,
    /// Apparition d'une entité invoquée : temps restant et durée totale, en secondes ; elle ne
    /// bouge ni ne frappe avant d'être en place
    pub(in crate::creatures) appearing: f32,
    pub(in crate::creatures) appear_total: f32,
    /// Piège déclenché : secondes avant qu'il disparaisse
    pub(in crate::creatures) vanish: Option<f32>,
    /// Saignement : points de vie perdus par seconde, secondes restantes, temps avant la prochaine perte
    pub(in crate::creatures) bleed: f32,
    pub(in crate::creatures) bleed_left: f32,
    pub(in crate::creatures) bleed_next: f32,
    /// Allure copiée (`CreatureState::copy`)
    pub copy: Option<u32>,
}

/// Un joueur a tué un habitant ou un voyageur : de quoi l'annoncer
#[derive(Debug, Clone, PartialEq)]
pub struct Murder {
    /// Clé du joueur (celle de `hit_by`)
    pub player: PlayerId,
    /// Nom et métier de la victime
    pub victim: String,
    pub profession: String,
    /// Ville ou village où c'est arrivé (`None` : sur les routes)
    pub town: Option<String>,
}

impl Murder {
    /// Phrase du chat : « Mat a tué Aude (Fermière) à Brumeval : les gardes sont à ses trousses ! »
    pub fn announce(&self, player: &str) -> String {
        let victim = if self.profession.is_empty() { self.victim.clone() } else { format!("{} ({})", self.victim, self.profession) };
        let place = self.town.as_ref().map_or_else(|| "sur les routes".to_string(), |t| format!("à {t}"));
        format!("{player} a tué {victim} {place} : les gardes sont à ses trousses !")
    }
}

/// Un joueur a frappé (sans le tuer) un habitant ou un voyageur : de quoi l'avertir, lui seul, que
/// les gardes vont s'en prendre à lui
#[derive(Debug, Clone, PartialEq)]
pub struct Assault {
    /// Clé du joueur (celle de `hit_by`)
    pub player: PlayerId,
    pub victim: String,
    pub profession: String,
    pub town: Option<String>,
}

impl Assault {
    /// Phrase du chat, pour l'auteur du coup : « Tu as frappé Aude (Fermière) à Brumeval : les
    /// gardes s'en prennent à toi pendant 20 secondes ! »
    pub fn warning(&self) -> String {
        let victim = if self.profession.is_empty() { self.victim.clone() } else { format!("{} ({})", self.victim, self.profession) };
        match &self.town {
            Some(town) => format!("Tu as frappé {victim} à {town} : les gardes s'en prennent à toi pendant {:.0} secondes !", ANGER_TIME),
            None => format!("Tu as frappé {victim} sur les routes : gare à sa riposte !"),
        }
    }
}

/// Ce que fait un repas donné à une bête
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feeding {
    /// Elle n'en veut pas (pas sa nourriture, déjà amoureuse ou trop tôt après un petit) : l'objet
    /// n'est pas dépensé
    Refused,
    /// Sauvage : elle a mangé sans s'apprivoiser cette fois
    Taming,
    /// Elle vient d'être apprivoisée
    Tamed,
    /// Apprivoisée et adulte : elle cherche un partenaire
    InLove,
    /// Petit : il grandit plus vite
    Grew,
}

/// Ce qu'on dit au joueur après un repas donné à `name` (nom de l'espèce), s'il y a lieu
pub fn feeding_message(feeding: Feeding, name: &str) -> Option<String> {
    match feeding {
        Feeding::Tamed => Some(format!("Apprivoisé : {name}")),
        Feeding::InLove => Some(format!("{name} cherche un partenaire")),
        _ => None,
    }
}

/// Étape d'une charge
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::creatures) enum Charge {
    Idle,
    /// Arrêtée, elle vise (temps restant)
    Aiming(f32),
    /// Elle fonce droit devant (temps restant)
    Running(f32),
    /// Elle souffle (temps restant)
    Resting(f32),
}

/// Coup porté à un joueur par une créature : à retirer de sa vie
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerHit {
    /// Rang du joueur dans la liste passée à `CreatureWorld::tick`
    pub player: usize,
    pub creature_id: CreatureId,
    /// Rang de l'espèce de la créature dans le registre
    pub species: usize,
    pub damage: f32,
    /// Type du coup (`CreatureAttack::kind`)
    pub kind: DamageKind,
}

/// Ce qu'une bête chasse
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::creatures) enum Target {
    /// Rang du joueur
    Player(usize),
    /// Identifiant de la proie
    Creature(CreatureId),
}

impl Creature {
    /// Pressée par une compétence en ce moment (Surcharge Mécanique)
    pub fn is_hasted(&self) -> bool {
        self.haste > 0.0
    }

    /// Protégée par le bouclier d'une compétence en ce moment
    pub fn has_shield(&self) -> bool {
        self.shield > 0.0
    }

    pub fn state(&self) -> CreatureState {
        CreatureState {
            creature_id: self.id,
            // Elle nage le corps à moitié sous l'eau
            position: self.position - self.position.normalize_or_zero() * self.sink,
            yaw: self.yaw,
            hurt: (self.hurt / CREATURE_HURT_TIME).clamp(0.0, 1.0),
            death: self.dead_for.map_or(0.0, |t| (t / CREATURE_DEATH_TIME).clamp(1e-3, 1.0)),
            action: self.action(),
            scale: self.scale(),
            mood: self.mood(),
            summoner: self.summoner,
            copy: self.copy,
        }
    }

    /// Taille par rapport à un adulte : un petit grandit de `NEWBORN_SCALE` à 1
    pub fn scale(&self) -> f32 {
        self.age.map_or(1.0, |age| NEWBORN_SCALE + (1.0 - NEWBORN_SCALE) * (age / self.growth_seconds).clamp(0.0, 1.0))
    }

    /// Humeur d'élevage (bits `MOOD_*`)
    pub fn mood(&self) -> u8 {
        let mut mood = 0;
        if self.is_alive() && (self.love > 0.0 || self.hearts > 0.0) {
            mood |= MOOD_HEARTS;
        }
        if self.tamed {
            mood |= MOOD_TAMED;
        }
        if self.love > 0.0 || self.breed_cooldown > 0.0 {
            mood |= MOOD_SATED;
        }
        mood
    }

    /// Petit qui n'a pas encore grandi
    pub fn is_young(&self) -> bool {
        self.age.is_some()
    }

    /// Ce qu'elle fait, pour choisir son animation
    pub fn action(&self) -> CreatureAction {
        if self.dead_for.is_some() {
            CreatureAction::Repos
        } else if self.appearing > 0.0 {
            let done = 1.0 - self.appearing / self.appear_total.max(1e-3);
            CreatureAction::Apparition((done.clamp(0.0, 1.0) * 255.0) as u8)
        } else if self.striking > 0.0 {
            CreatureAction::Attaque
        } else if self.panic > 0.0 || (self.hunting && self.walking && self.pace > 1.0) {
            // Fuite, poursuite ou charge
            CreatureAction::Course
        } else if self.walking {
            CreatureAction::Marche
        } else if self.hunting {
            // À l'arrêt pendant la chasse (elle vise, souffle ou se tourne vers sa cible)
            CreatureAction::Repos
        } else {
            self.pause.map_or(CreatureAction::Repos, CreatureAction::Pause)
        }
    }

    /// S'arrête et choisit au poids une inactivité de sa fiche (brouter, dormir…), qu'elle tient
    /// le temps que la fiche lui donne
    pub(in crate::creatures) fn start_pause(&mut self, species: &CreatureSpecies, rng: &mut StdRng) {
        self.walking = false;
        let pauses: Vec<_> = species.pauses().map(|(_, rule)| rule).collect();
        let total: f32 = pauses.iter().map(|p| p.poids).sum();
        let (pause, rule) = if total > 0.0 {
            let mut roll = rng.gen_range(0.0..total);
            let index = pauses.iter().position(|p| {
                roll -= p.poids;
                roll < 0.0
            });
            let index = index.unwrap_or(pauses.len() - 1);
            (Some(index as u8), pauses[index])
        } else {
            (None, DEFAULT_PAUSE)
        };
        self.pause = pause;
        let [min, max] = rule.duree;
        self.timer = if max > min { rng.gen_range(min..max) } else { min };
    }

    pub fn is_alive(&self) -> bool {
        self.dead_for.is_none()
    }

    /// Elle poursuit une cible
    pub(crate) fn is_hunting(&self) -> bool {
        self.hunting
    }

    /// Lâche sa cible et reprend sa promenade un peu plus tard
    pub(in crate::creatures) fn stop_hunting(&mut self, rng: &mut StdRng) {
        if self.hunting {
            self.hunting = false;
            self.walking = false;
            self.timer = rng.gen_range(1.0..3.0);
        }
        self.pace = 1.0;
        self.charge = Charge::Idle;
    }

    pub fn is_sleeping(&self) -> bool {
        self.sleeping
    }

    /// Rentrée chez elle : à ne pas montrer
    pub fn is_hidden(&self) -> bool {
        self.hidden
    }
}

/// Ce que voit encore une bête aveuglée, en blocs
pub const BLIND_SIGHT: f32 = 1.5;

/// Un joueur tel que les créatures le perçoivent
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerPresence {
    /// Pieds (repère du centre de la planète)
    pub feet: Vec3,
    /// Accroupi : il approche sans bruit, les bêtes craintives le remarquent de moins loin
    pub crouching: bool,
    /// Ce qu'il tient en main : sa nourriture attire une bête qui s'élève
    pub holding: Option<ItemId>,
    /// Invisible (compétence) : les bêtes ne le voient ni ne le sentent
    pub hidden: bool,
}

impl PlayerPresence {
    pub fn standing(feet: Vec3) -> Self {
        Self { feet, crouching: false, holding: None, hidden: false }
    }
}
