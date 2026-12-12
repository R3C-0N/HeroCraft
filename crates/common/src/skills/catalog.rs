use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

use super::types::*;
use super::wheel::{SkillNode, SkillWheel, rank};
use super::{GESTURES_DIR, SKILLS_DIR, asset_dir};
use crate::CharacterStats;

// ------------------------------------------------------------------------------------------------
// Catalogue

/// Toutes les compétences, leurs classes et la durée des gestes
#[derive(Debug, Clone, Default)]
pub struct SkillCatalog {
    pub classes: Vec<SkillBranch>,
    pub(super) skills: Vec<SkillDef>,
    pub(super) index: HashMap<String, usize>,
    /// Nœud de la roue qui donne chaque compétence accordée (`grants`)
    pub(super) granted_by: HashMap<String, String>,
    /// Attaque de forme -> la forme (compétence) qui la donne
    form_attack_of: HashMap<String, String>,
    /// Mélange -> la Fusion qui le lance
    mix_of: HashMap<String, String>,
    /// Icônes des amplifications, par élément
    amplify_icons: HashMap<String, PathBuf>,
    gestures: HashMap<String, GestureTiming>,
    fingerprint: u64,
}

static SKILLS: OnceLock<SkillCatalog> = OnceLock::new();
/// Catalogue relu par `reload_skills` (banc d'essai des compétences), qui remplace le premier
static RELOADED: RwLock<Option<&'static SkillCatalog>> = RwLock::new(None);

/// Les compétences du jeu, lues dans `assets/skills/` au premier appel
pub fn skills() -> &'static SkillCatalog {
    if let Some(catalog) = *RELOADED.read().unwrap_or_else(|e| e.into_inner()) {
        return catalog;
    }
    SKILLS.get_or_init(SkillCatalog::load_default)
}

/// Relit `assets/skills/` et `assets/hero/animations/` : les appels suivants à [`skills`] voient
/// les fichiers modifiés. Réservé au banc d'essai des compétences : l'ancien catalogue n'est
/// jamais libéré (quelques centaines de Ko par rechargement).
pub fn reload_skills() -> usize {
    let catalog: &'static SkillCatalog = Box::leak(Box::new(SkillCatalog::load_default()));
    *RELOADED.write().unwrap_or_else(|e| e.into_inner()) = Some(catalog);
    catalog.skills.len()
}

/// Fichier JSON illisible
#[derive(Debug, thiserror::Error)]
enum FileError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

/// Ce qui cloche dans une fiche de compétence : nombres, références aux autres compétences, aux
/// gestes et aux espèces
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum SkillError {
    #[error("palier de 1 à 4, anneau et rang maximal à partir de 1")]
    Wheel,
    #[error("compétence inconnue {0}")]
    UnknownSkill(String),
    #[error("fusion : compétence inconnue {0}")]
    FusionUnknownSkill(String),
    #[error("fusion : deux éléments différents par mélange (un même élément deux fois s'amplifie)")]
    FusionSameElement,
    #[error("fusion : facteurs d'amplification positifs")]
    FusionAmplify,
    #[error("geste inconnu {0}")]
    UnknownGesture(String),
    #[error("speed positive, impact de 0 à 1")]
    SpeedOrImpact,
    #[error("nombre invalide dans cast")]
    CastNumber,
    #[error("projectile : vitesse positive, nombres valides")]
    ProjectileNumbers,
    #[error("projectile : zone line ou circle (portée et point visé)")]
    ProjectileArea,
    #[error("grapple : range et speed positives")]
    Grapple,
    #[error("hover : height en nombre, duration positive")]
    Hover,
    #[error("teleport : nombres, delay positif ou nul")]
    Teleport,
    #[error("teleport et grapple vers la cible : une zone qui touche des ennemis")]
    MovementArea,
    #[error("follow_up : delay positif ou nul")]
    FollowUp,
    #[error("charge : 0 ≤ min ≤ max ≤ 10, puissances positives")]
    Charge,
    #[error("uses_round : une compétence d'arbalète (weapons)")]
    UsesRound,
    #[error("forme inconnue {0} (absente de assets/creatures/)")]
    UnknownForm(String),
    #[error("form_attacks : deux attaques (clic gauche, clic droit), avec une forme")]
    FormAttacks,
    #[error("attaque de forme inconnue {0}")]
    UnknownFormAttack(String),
    #[error("invocation inconnue {0} (absente de assets/creatures/)")]
    UnknownSummon(String),
    #[error("invocation {0} : count à partir de 1, duration et limit en nombres")]
    SummonNumbers(String),
    #[error("guard : nombres finis, arc de 0 à 360 degrés, miss_cooldown positif")]
    GuardNumbers,
    #[error("guard : type de dégâts inconnu {0} (physical, magical)")]
    GuardKind(String),
    #[error("immune : au moins un état dans from, et une durée")]
    Immune,
    #[error("damage : pierce de 0 à 1")]
    Pierce,
    #[error("shred : amount et max de 0 à 1, duration en secondes")]
    Shred,
}

impl SkillCatalog {
    /// Les compétences de `assets/skills/` et les gestes de `assets/hero/animations/`. Un fichier
    /// invalide est signalé et ignoré.
    pub fn load_default() -> Self {
        let Some(dir) = asset_dir(SKILLS_DIR) else {
            log::warn!("Dossier {SKILLS_DIR}/ introuvable : aucune compétence.");
            return Self::default();
        };
        let gestures = asset_dir(GESTURES_DIR).unwrap_or_default();
        let (catalog, errors) = Self::load_dirs(&dir, &gestures);
        for error in &errors {
            log::warn!("{error}");
        }
        log::info!("{} compétence(s) chargée(s) depuis {}.", catalog.skills.len(), dir.display());
        catalog
    }

    /// Lit les classes et les compétences de `dir`, les gestes de `gestures`, et renvoie aussi les
    /// erreurs trouvées (fichier illisible, référence inconnue) : les fichiers fautifs sont ignorés
    pub(crate) fn load_dirs(dir: &Path, gestures: &Path) -> (Self, Vec<String>) {
        let mut errors = Vec::new();
        let mut hash = Fnv::default();
        let classes = match std::fs::read_to_string(dir.join("classes.json")) {
            Ok(text) => {
                hash.write(text.as_bytes());
                match serde_json::from_str::<ClassesFile>(&text) {
                    Ok(file) => file.classes,
                    Err(e) => {
                        errors.push(format!("classes.json : {e}"));
                        Vec::new()
                    }
                }
            }
            Err(e) => {
                errors.push(format!("classes.json : {e}"));
                Vec::new()
            }
        };

        let mut timing = HashMap::new();
        for path in json_files(gestures) {
            let name = stem(&path);
            match std::fs::read_to_string(&path).map_err(FileError::from).and_then(|t| Ok(serde_json::from_str::<GestureTiming>(&t)?)) {
                Ok(t) if t.duration > 0.0 && t.duration.is_finite() => {
                    timing.insert(name, t);
                }
                Ok(_) => errors.push(format!("geste {name} : durée invalide")),
                Err(e) => errors.push(format!("geste {name} : {e}")),
            }
        }

        let mut skills = Vec::new();
        for class in &classes {
            for path in json_files(&dir.join(&class.id)) {
                let id = stem(&path);
                let text = match std::fs::read_to_string(&path) {
                    Ok(t) => t,
                    Err(e) => {
                        errors.push(format!("{}/{id} : {e}", class.id));
                        continue;
                    }
                };
                match serde_json::from_str::<SkillFile>(&text) {
                    Ok(file) => {
                        hash.write(class.id.as_bytes());
                        hash.write(id.as_bytes());
                        hash.write(text.as_bytes());
                        let icon = file.icon.clone().unwrap_or_else(|| format!("{id}.png"));
                        let icon = Some(dir.join(&class.id).join(icon)).filter(|p| p.is_file());
                        skills.push(SkillDef {
                            id,
                            class: class.id.clone(),
                            name: file.name,
                            description: file.description,
                            icon,
                            wheel: file.wheel,
                            cast: file.cast,
                            visuals: file.visuals,
                            sounds: file.sounds,
                            special: file.special,
                            feel: file.feel,
                            flourish: file.flourish,
                            graft: file.graft,
                            form: file.form,
                            form_attacks: file.form_attacks,
                            fusion: file.fusion,
                        });
                    }
                    Err(e) => errors.push(format!("{}/{id}.json : {e}", class.id)),
                }
            }
        }

        // Ce qu'une compétence peut faire apparaître : les espèces de `assets/creatures/` (à côté
        // de `assets/skills/`)
        let creatures: HashSet<String> =
            dir.parent().map(|d| json_files(&d.join("creatures")).iter().map(|p| stem(p)).collect()).unwrap_or_default();

        let mut catalog = Self {
            classes,
            skills: Vec::new(),
            index: HashMap::new(),
            granted_by: HashMap::new(),
            form_attack_of: HashMap::new(),
            mix_of: HashMap::new(),
            amplify_icons: HashMap::new(),
            gestures: timing,
            fingerprint: 0,
        };
        // Les fichiers en double ou mal formés sont écartés, puis les références vérifiées
        let mut seen = HashSet::new();
        skills.retain(|s| {
            let fresh = seen.insert(s.id.clone());
            if !fresh {
                errors.push(format!("{} : compétence en double", s.id));
            }
            fresh
        });
        let ids: HashSet<String> = skills.iter().map(|s| s.id.clone()).collect();
        // Une pièce greffée sans modèle n'est pas dessinée
        for s in &mut skills {
            if let Some(graft) = s.graft.take() {
                if dir.join("models").join(format!("{graft}.gltf")).is_file() {
                    s.graft = Some(graft);
                } else {
                    errors.push(format!("{}/{} : pièce greffée inconnue {graft}", s.class, s.id));
                }
            }
        }
        skills.retain(|s| match catalog.check(s, &ids, &creatures) {
            Ok(()) => true,
            Err(e) => {
                errors.push(format!("{}/{} : {e}", s.class, s.id));
                false
            }
        });
        for s in &skills {
            for g in s.wheel.iter().flat_map(|w| &w.grants) {
                catalog.granted_by.insert(g.clone(), s.id.clone());
            }
            // Les attaques d'une forme s'apprennent avec elle
            for a in &s.form_attacks {
                catalog.granted_by.insert(a.clone(), s.id.clone());
                catalog.form_attack_of.insert(a.clone(), s.id.clone());
            }
            if let Some(fusion) = &s.fusion {
                for m in &fusion.mixes {
                    catalog.mix_of.insert(m.skill.clone(), s.id.clone());
                }
                for (element, icon) in &fusion.amplify.icons {
                    let path = dir.join(&s.class).join(icon);
                    if path.is_file() {
                        catalog.amplify_icons.insert(element.clone(), path);
                    } else {
                        errors.push(format!("{}/{} : icône d'amplification absente {icon}", s.class, s.id));
                    }
                }
            }
        }
        // Une compétence ni sur la roue ni accordée par un nœud ne s'apprendrait jamais
        for s in &skills {
            if s.wheel.is_none() && !catalog.granted_by.contains_key(&s.id) {
                errors.push(format!("{}/{} : ni sur la roue, ni donnée par un nœud", s.class, s.id));
            }
        }
        catalog.index = skills.iter().enumerate().map(|(i, s)| (s.id.clone(), i)).collect();
        catalog.skills = skills;
        catalog.fingerprint = hash.finish();
        (catalog, errors)
    }

    /// Ce qui cloche dans `skill` : nombres, références aux autres compétences et aux gestes
    fn check(&self, skill: &SkillDef, ids: &HashSet<String>, entities: &HashSet<String>) -> Result<(), SkillError> {
        if let Some(w) = &skill.wheel {
            if !(1..=4).contains(&w.tier) || w.max_rank == 0 || w.ring.unwrap_or(w.tier as f32) < 1.0 {
                return Err(SkillError::Wheel);
            }
            if let Some(missing) = w.requires.iter().chain(&w.grants).find(|r| !ids.contains(*r)) {
                return Err(SkillError::UnknownSkill(missing.clone()));
            }
        }
        if let Some(fusion) = &skill.fusion {
            if let Some(missing) = fusion.mixes.iter().flat_map(|m| m.elements.iter().chain([&m.skill])).find(|r| !ids.contains(*r)) {
                return Err(SkillError::FusionUnknownSkill(missing.clone()));
            }
            if fusion.mixes.iter().any(|m| m.elements[0] == m.elements[1]) {
                return Err(SkillError::FusionSameElement);
            }
            let a = &fusion.amplify;
            if ![a.power, a.area, a.cost].iter().all(|v| v.is_finite() && *v > 0.0) {
                return Err(SkillError::FusionAmplify);
            }
        }
        if let Some(cast) = &skill.cast {
            if !self.gestures.contains_key(&cast.animation) {
                return Err(SkillError::UnknownGesture(cast.animation.clone()));
            }
            if !(cast.speed > 0.0 && cast.speed.is_finite()) || cast.impact.is_some_and(|i| !(0.0..=1.0).contains(&i)) {
                return Err(SkillError::SpeedOrImpact);
            }
            let numbers: Vec<&Ranked> = match &cast.area {
                Area::Circle { radius, distance, .. } => vec![radius, distance],
                Area::Arc { range, angle } => vec![range, angle],
                Area::Line { length, width } => vec![length, width],
                Area::Caster => vec![],
            };
            if !numbers.iter().chain([&&cast.cooldown, &&cast.cost.mana, &&cast.cost.stamina]).all(|r| r.is_finite()) {
                return Err(SkillError::CastNumber);
            }
            if let Some(p) = &cast.projectile {
                let mut values = vec![&p.speed];
                if let Pierce::Count(n) = &p.pierce {
                    values.push(n);
                }
                if let Some(b) = &p.bounce {
                    values.extend([&b.count, &b.range]);
                }
                if !values.iter().all(|r| r.is_finite()) || p.speed.at(1) <= 0.0 {
                    return Err(SkillError::ProjectileNumbers);
                }
                if matches!(cast.area, Area::Arc { .. } | Area::Caster) {
                    return Err(SkillError::ProjectileArea);
                }
            }
            if let Some(m) = &cast.movement {
                if m.grapple.as_ref().is_some_and(|g| {
                    !(g.range.is_finite() && g.range.at(1) > 0.0 && g.speed.is_finite() && g.speed.at(1) > 0.0 && g.stop.is_finite())
                }) {
                    return Err(SkillError::Grapple);
                }
                if m.hover.as_ref().is_some_and(|h| !(h.height.is_finite() && h.duration.is_finite() && h.duration.at(1) > 0.0)) {
                    return Err(SkillError::Hover);
                }
                if m.teleport
                    .as_ref()
                    .is_some_and(|t| ![&t.behind, &t.above, &t.side, &t.delay].iter().all(|r| r.is_finite()) || t.delay.at(1) < 0.0)
                {
                    return Err(SkillError::Teleport);
                }
                if (m.teleport.is_some() || m.grapple.as_ref().is_some_and(|g| g.to == GrappleTo::Target))
                    && matches!(cast.area, Area::Caster)
                {
                    return Err(SkillError::MovementArea);
                }
            }
            if cast.follow_up.as_ref().is_some_and(|f| !f.delay.is_finite() || f.delay.at(1) < 0.0) {
                return Err(SkillError::FollowUp);
            }
            if let Some(c) = &cast.charge
                && !(c.min >= 0.0 && c.max >= c.min && c.max <= 10.0 && c.power.iter().all(|p| p.is_finite() && *p > 0.0))
            {
                return Err(SkillError::Charge);
            }
            if cast.uses_round && !cast.weapons.contains(&crate::weapons::WeaponKind::Crossbow) {
                return Err(SkillError::UsesRound);
            }
            if let Some(form) = skill.form.as_ref().filter(|f| !entities.contains(*f)) {
                return Err(SkillError::UnknownForm(form.clone()));
            }
            if !skill.form_attacks.is_empty() && (skill.form.is_none() || skill.form_attacks.len() != 2) {
                return Err(SkillError::FormAttacks);
            }
            if let Some(missing) = skill.form_attacks.iter().find(|a| !ids.contains(*a)) {
                return Err(SkillError::UnknownFormAttack(missing.clone()));
            }
            for summon in skill.summons() {
                if let Effect::Summon { species, count, duration, limit, .. } = summon {
                    if !entities.contains(species) {
                        return Err(SkillError::UnknownSummon(species.clone()));
                    }
                    if !(count.is_finite() && count.at(1) >= 1.0)
                        || duration.as_ref().is_some_and(|d| !d.is_finite())
                        || limit.as_ref().is_some_and(|l| !l.is_finite())
                    {
                        return Err(SkillError::SummonNumbers(species.clone()));
                    }
                }
            }
            // Percer et briser se comptent en parts de l'armure, de 0 à 1
            let share = |r: &Ranked| r.is_finite() && (0..=3).all(|rank| (0.0..=1.0).contains(&r.at(rank)));
            let mut entries: Vec<&EffectEntry> = cast
                .effects
                .iter()
                .chain(&cast.self_effects)
                .chain(&cast.on_hit)
                .chain(&cast.on_miss)
                .chain(cast.on_kill.iter().flat_map(|a| &a.effects))
                .collect();
            let mut i = 0;
            while i < entries.len() {
                if let Effect::Buff { rider, on_death, .. } = &entries[i].effect {
                    entries.extend(rider.iter().chain(on_death).flat_map(|a| &a.effects));
                }
                i += 1;
            }
            for entry in entries {
                match &entry.effect {
                    Effect::Guard(guard) => {
                        let numbers = [
                            Some(&guard.duration),
                            Some(&guard.block),
                            guard.hits.as_ref(),
                            guard.reflect.as_ref(),
                            guard.counter.as_ref().map(|c| &c.around.radius),
                        ];
                        if !numbers.iter().flatten().all(|r| r.is_finite())
                            || guard.arc.is_some_and(|a| !(a > 0.0 && a <= 360.0))
                            || guard.miss_cooldown.is_some_and(|m| !(m.is_finite() && m > 0.0))
                        {
                            return Err(SkillError::GuardNumbers);
                        }
                        if let Some(kind) = guard.kinds.iter().find(|k| !matches!(k.as_str(), "physical" | "magical")) {
                            return Err(SkillError::GuardKind(kind.clone()));
                        }
                    }
                    Effect::Immune { from, duration } if from.is_empty() || !duration.is_finite() => {
                        return Err(SkillError::Immune);
                    }
                    Effect::Damage { pierce, .. } if !share(pierce) => return Err(SkillError::Pierce),
                    Effect::Shred { amount, duration, max }
                        if !share(amount) || !duration.is_finite() || max.as_ref().is_some_and(|m| !share(m)) =>
                    {
                        return Err(SkillError::Shred);
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// Empreinte des fichiers lus : deux catalogues de même empreinte jugent de la même façon
    pub fn fingerprint(&self) -> u64 {
        self.fingerprint
    }

    pub fn len(&self) -> usize {
        self.skills.len()
    }

    pub fn is_empty(&self) -> bool {
        self.skills.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &SkillDef> {
        self.skills.iter()
    }

    pub fn get(&self, id: &str) -> Option<&SkillDef> {
        self.index.get(id).map(|&i| &self.skills[i])
    }

    pub fn class(&self, id: &str) -> Option<&SkillBranch> {
        self.classes.iter().find(|c| c.id == id)
    }

    /// Le nœud de la roue qui donne `id`, s'il en est un
    pub(crate) fn granted_by(&self, id: &str) -> Option<&str> {
        self.granted_by.get(id).map(String::as_str)
    }

    /// Rang de la compétence `id` chez ce personnage : celui de son nœud pour une compétence
    /// accordée (0 : pas apprise)
    pub fn rank(&self, stats: &CharacterStats, id: &str) -> u8 {
        rank(stats, self.granted_by(id).unwrap_or(id))
    }

    /// Les compétences que ce personnage peut lancer, dans l'ordre du catalogue
    pub fn castable<'a>(&'a self, stats: &'a CharacterStats) -> impl Iterator<Item = &'a SkillDef> + 'a {
        self.skills.iter().filter(move |s| s.is_castable() && self.rank(stats, &s.id) > 0)
    }

    /// La forme (compétence du Druide) dont `id` est l'une des deux attaques
    pub fn form_of_attack(&self, id: &str) -> Option<&SkillDef> {
        self.form_attack_of.get(id).and_then(|f| self.get(f))
    }

    /// La Fusion (compétence du Sorcier élémentaire qui mêle les sorts), s'il en est une
    pub fn fusion(&self) -> Option<&SkillDef> {
        self.skills.iter().find(|s| s.fusion.is_some())
    }

    /// La Fusion qui lance le mélange `id` (un mélange ne se lance pas directement)
    pub fn fusion_of_mix(&self, id: &str) -> Option<&SkillDef> {
        self.mix_of.get(id).and_then(|f| self.get(f))
    }

    /// L'élément (nœud de la roue) du sort `id`, s'il entre dans la Fusion
    pub fn element_of(&self, id: &str) -> Option<&str> {
        let node = self.granted_by(id)?;
        let rules = self.fusion()?.fusion.as_ref()?;
        rules.mixes.iter().any(|m| m.elements.iter().any(|e| e == node)).then_some(node)
    }

    /// Ce que la Fusion fait des sorts `first` puis `last` : leur mélange, ou `last` amplifié s'ils
    /// sont du même élément
    pub fn fuse(&self, first: &str, last: &str) -> Option<Fused> {
        let (a, b) = (self.element_of(first)?, self.element_of(last)?);
        if a == b {
            return Some(Fused::Amplified { spell: last.to_string(), element: a.to_string() });
        }
        let rules = self.fusion()?.fusion.as_ref()?;
        rules
            .mixes
            .iter()
            .find(|m| (m.elements[0] == a && m.elements[1] == b) || (m.elements[0] == b && m.elements[1] == a))
            .map(|m| Fused::Mix(m.skill.clone()))
    }

    /// Icône de l'amplification de l'élément `element`
    pub fn amplify_icon(&self, element: &str) -> Option<&Path> {
        self.amplify_icons.get(element).map(PathBuf::as_path)
    }

    /// Durée et impact du geste `name`
    pub fn gesture(&self, name: &str) -> Option<GestureTiming> {
        self.gestures.get(name).copied()
    }

    /// Le poids des coups de la compétence `def` à l'écran : le sien, sinon celui de son geste
    pub fn feel(&self, def: &SkillDef) -> Feel {
        let gesture = def.cast.as_ref().and_then(|c| self.gesture(&c.animation)).map(|g| g.feel).unwrap_or_default();
        def.feel.or(gesture)
    }

    /// Secondes entre le lancement de `cast` et sa frappe
    pub fn impact_delay(&self, cast: &Cast) -> f32 {
        let timing = self.gesture(&cast.animation).unwrap_or(GestureTiming { duration: 0.5, impact: 0.5, feel: Feel::default() });
        timing.duration / cast.speed * cast.impact.unwrap_or(timing.impact)
    }

    /// Apprend à ce personnage toutes les compétences de la roue, à leur rang le plus haut (mode
    /// créatif)
    pub fn learn_all(&self, stats: &mut CharacterStats) {
        for s in &self.skills {
            if let Some(w) = s.wheel.as_ref() {
                stats.skills.insert(s.id.clone(), w.max_rank);
            }
        }
    }

    /// La roue, telle que l'écran des compétences la dessine
    pub fn wheel(&self) -> SkillWheel {
        let nodes = self
            .skills
            .iter()
            .filter_map(|s| {
                let w = s.wheel.as_ref()?;
                Some(SkillNode {
                    id: s.id.clone(),
                    name: s.name.clone(),
                    description: s.description.clone(),
                    branch: s.class.clone(),
                    tier: w.tier,
                    ring: w.ring,
                    slot: w.slot,
                    requires: w.requires.clone(),
                    max_rank: w.max_rank,
                    planner: w.planner,
                    grants: w.grants.clone(),
                })
            })
            .collect();
        SkillWheel { branches: self.classes.clone(), nodes }
    }

    /// Pourquoi ce personnage ne peut pas lancer `id` maintenant (`None` : il peut)
    pub fn cast_check(&self, stats: &CharacterStats, id: &str, cooldown_left: f32) -> Option<CastError> {
        let Some(skill) = self.get(id) else { return Some(CastError::Unknown) };
        let Some(cast) = skill.cast.as_ref() else { return Some(CastError::NotPlayable) };
        let rank = self.rank(stats, id);
        if rank == 0 {
            return Some(CastError::NotLearned);
        }
        if cooldown_left > 0.0 {
            return Some(CastError::Cooldown);
        }
        if stats.hp <= 0.0 {
            return Some(CastError::Dead);
        }
        if !stats.creative && stats.mana < cast.cost.mana.at(rank) {
            return Some(CastError::NoMana);
        }
        if !stats.creative && stats.stamina < cast.cost.stamina.at(rank) {
            return Some(CastError::NoStamina);
        }
        None
    }

    /// Retire de ce personnage les compétences inconnues du catalogue (d'anciennes sauvegardes) et
    /// lui rend les points qu'il y avait mis. Renvoie les identifiants retirés.
    pub fn forget_unknown(&self, stats: &mut CharacterStats) -> Vec<String> {
        let wheel_ids: HashSet<&str> = self.skills.iter().filter(|s| s.wheel.is_some()).map(|s| s.id.as_str()).collect();
        let unknown: Vec<String> = stats.skills.keys().filter(|id| !wheel_ids.contains(id.as_str())).cloned().collect();
        for id in &unknown {
            if let Some(rank) = stats.skills.remove(id) {
                stats.skill_points += rank as u32;
            }
        }
        unknown
    }
}

/// Pourquoi une compétence ne se lance pas
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{}", self.message())]
pub enum CastError {
    Unknown,
    NotPlayable,
    NotLearned,
    Cooldown,
    NoMana,
    NoStamina,
    Dead,
    /// Changé en bête : seules les attaques de la forme se lancent
    InForm,
    /// Une attaque de forme, hors de sa forme
    NotInForm,
    Stunned,
    /// Un mélange ne se lance que par la Fusion
    FusionOnly,
    /// La Fusion attend deux sorts élémentaires
    FusionEmpty,
    /// Ce mélange n'est pas encore appris
    FusionLocked,
    /// Un grappin sans bloc visé à portée
    NothingToGrab,
    /// Pas la bonne arme en main (`Cast::weapons`)
    NoWeapon,
    /// L'arbalète recharge (`Cast::uses_round`)
    Reloading,
    /// Relâchée trop tôt (`Cast::charge`)
    NotCharged,
}

impl CastError {
    pub fn message(self) -> &'static str {
        match self {
            CastError::Unknown => "compétence inconnue",
            CastError::NotPlayable => "pas encore jouable",
            CastError::NotLearned => "pas apprise",
            CastError::Cooldown => "pas encore rechargée",
            CastError::NoMana => "pas assez de mana",
            CastError::NoStamina => "pas assez d'endurance",
            CastError::Dead => "mort",
            CastError::InForm => "impossible sous cette forme",
            CastError::NotInForm => "seulement sous sa forme",
            CastError::Stunned => "étourdi",
            CastError::FusionOnly => "se lance par la Fusion",
            CastError::FusionEmpty => "lance d'abord deux sorts élémentaires",
            CastError::FusionLocked => "mélange pas encore appris",
            CastError::NothingToGrab => "rien à agripper",
            CastError::NoWeapon => "pas la bonne arme en main",
            CastError::Reloading => "l'arbalète recharge",
            CastError::NotCharged => "relâchée trop tôt",
        }
    }
}

fn json_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    files
}

fn stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Hachage FNV-1a, stable d'une machine à l'autre (celui de la bibliothèque standard ne l'est pas)
#[derive(Debug)]
struct Fnv(u64);

impl Default for Fnv {
    fn default() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
}

impl Fnv {
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 = (self.0 ^ *b as u64).wrapping_mul(0x0100_0000_01b3);
        }
        // Sépare les morceaux : « ab » + « c » ne vaut pas « a » + « bc »
        self.0 = (self.0 ^ 0xff).wrapping_mul(0x0100_0000_01b3);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}
