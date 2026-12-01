use super::*;

/// Habitants dehors en même temps dans un établissement, gardes non compris : les autres
/// travaillent chez eux ou à l'atelier, sans corps, et sortent quand une place se libère
pub(in crate::villagers) fn outdoor_cap(homes: usize) -> usize {
    (12 + homes / 8).min(40)
}

/// Près d'un joueur, un habitant a toujours un corps de jour (le plafond ne compte pas pour lui) :
/// il ne rentre pas pour une tâche à l'intérieur, et celui qui est chez lui sort à son passage
pub(in crate::villagers) const NEAR_PLAYER_BLOCKS: f32 = 32.0;

/// Durée d'une tâche à l'intérieur (atelier, cuisine, ménage), en secondes
pub(in crate::villagers) const INDOOR_TASK: std::ops::Range<f32> = 90.0..300.0;

/// Coiffures qui se lisent comme celles d'une femme
pub(in crate::villagers) const FEMININE_HAIR: [&str; 7] = ["chignon", "longue", "lisse", "afro", "tresse", "nattes", "couettes"];
/// Coiffures d'homme (aucune ne se lit comme celle d'une femme)
pub(in crate::villagers) const MASCULINE_HAIR: [&str; 13] =
    ["rasee", "courte", "brosse", "degrade", "frange", "bol", "raie", "arriere", "herisse", "tonsure", "mi", "queue", "mulet"];

/// L'apparence se lit comme celle d'une femme : sans barbe (les naines ont la leur) et coiffée en
/// femme
pub(crate) fn looks_feminine(look: &herocraft_common::hero::Appearance) -> bool {
    let beardless = look.barbe == "aucune" || look.espece == "nain";
    beardless && FEMININE_HAIR.contains(&look.coiffure.as_str())
}

/// Noms tirés par culture : un début et une fin, au féminin ou au masculin
pub(in crate::villagers) fn random_name(culture: Culture, feminine: bool, rng: &mut StdRng) -> String {
    let (starts, ends): (&[&str], &[&str]) = match (culture, feminine) {
        (Culture::Humains, false) => (
            &["Jeh", "Thib", "Perr", "Gaut", "Bertr", "Ren", "Arn", "Guill", "Hug", "Colin", "Rob", "Gerv", "Bald", "Eud", "Lamb"],
            &["an", "aut", "in", "ier", "ot", "and", "aud", "on", "ert", "ard", "ric"],
        ),
        (Culture::Humains, true) => (
            &["Aud", "Isab", "Marg", "Clém", "Blanch", "Mahi", "Ysol", "Agn", "Ermen", "Berth", "Ali", "Ros", "Jeann", "Perrin", "Gaut"],
            &["e", "ette", "ine", "elle", "ence", "otte", "aude", "ise", "ie", "eline"],
        ),
        (Culture::Nains, false) => (
            &["Thor", "Bram", "Dur", "Grim", "Kar", "Bor", "Dag", "Orm", "Gund", "Sto"],
            &["grim", "in", "dak", "rik", "dun", "gar", "bek", "rak", "nar"],
        ),
        (Culture::Nains, true) => (
            &["Hal", "Brun", "Dis", "Hel", "Sig", "Ast", "Gunn", "Thyr", "Ingr", "Bryn"],
            &["na", "hild", "ra", "li", "dis", "run", "veig", "ja", "dra"],
        ),
        (Culture::ElfesDesBois, false) => {
            (&["Ael", "Thal", "Fen", "Oro", "Lin", "Eir", "Syl", "Ilv"], &["dil", "las", "or", "ion", "ir", "andir", "oth", "ael"])
        }
        (Culture::ElfesDesBois, true) => {
            (&["Syl", "Fae", "Nim", "Ari", "Ilv", "Lin", "Eir", "Ael"], &["wen", "rien", "iel", "wyn", "ith", "anna", "eth", "ia"])
        }
        (Culture::HautsElfes, false) => {
            (&["Cael", "Vael", "Ser", "Tir", "Elo", "Ilo"], &["andor", "thas", "dris", "eon", "marin", "nael", "ion"])
        }
        (Culture::HautsElfes, true) => {
            (&["Ithi", "Ara", "Lumi", "Sae", "Elo", "Ser"], &["riel", "lise", "esse", "wyn", "anne", "iel", "ena"])
        }
        (Culture::DemiOrques, false) => (
            &["Gor", "Thrak", "Ug", "Mog", "Kru", "Zag", "Brug", "Dorg", "Grom"],
            &["ash", "uk", "nak", "rag", "gul", "dush", "mok", "gar"],
        ),
        (Culture::DemiOrques, true) => {
            (&["Sha", "Gra", "Ur", "Mag", "Ruu", "Zhe", "Bag", "Kha"], &["ka", "rha", "gha", "dra", "mosh", "ra", "na", "gah"])
        }
        (Culture::Revenants, false) => {
            (&["Mor", "Vesp", "Ond", "Sil", "Cend", "Nocht", "Brum", "Lith"], &["ain", "rel", "ost", "ur", "ias", "orn", "ide", "al"])
        }
        (Culture::Revenants, true) => {
            (&["Morw", "Vesp", "Ond", "Sil", "Cend", "Ylv", "Brum", "Lith"], &["ine", "era", "a", "ue", "ia", "ève", "ée", "ys"])
        }
        (Culture::Sylphes, false) => {
            (&["Zeph", "Aer", "Ven", "Bris", "Cirr", "Al", "Fyr", "Sour"], &["ir", "el", "ion", "an", "us", "ast", "en", "is"])
        }
        (Culture::Sylphes, true) => {
            (&["Zeph", "Aer", "Ven", "Bris", "Cirr", "Al", "Fyr", "Sour"], &["ire", "elle", "ia", "ane", "ée", "a", "ine", "is"])
        }
        (Culture::Gnomes, false) => (
            &["Fizz", "Bim", "Tock", "Nim", "Pip", "Gim", "Wob", "Zook", "Dabb"],
            &["wick", "ble", "bert", "o", "kin", "pot", "nob", "ster"],
        ),
        (Culture::Gnomes, true) => (
            &["Fizz", "Bim", "Tilly", "Nim", "Pip", "Lil", "Wob", "Zook", "Dabb"],
            &["ette", "belle", "a", "ina", "kin", "wyn", "ie", "ra"],
        ),
        (Culture::Aasimars, false) => {
            (&["Aur", "Sol", "Cel", "Ser", "Lum", "Ori", "Hel", "Zar"], &["iel", "on", "as", "ael", "ian", "ius", "or", "eth"])
        }
        (Culture::Aasimars, true) => {
            (&["Aur", "Sol", "Cel", "Ser", "Lum", "Ori", "Hel", "Zar"], &["iela", "ine", "ise", "aëlle", "iane", "a", "ora", "eth"])
        }
        (Culture::HommesBetes, false) => {
            (&["Rakh", "Fen", "Tar", "Grif", "Kaz", "Bor", "Shir", "Vulk"], &["an", "rok", "ash", "ur", "kar", "ruk", "ix", "ok"])
        }
        (Culture::HommesBetes, true) => {
            (&["Rakh", "Fen", "Tar", "Nyr", "Kaz", "Ssa", "Shir", "Vel"], &["ia", "ra", "sha", "ya", "ka", "ri", "ix", "ane"])
        }
    };
    format!("{}{}", starts[rng.gen_range(0..starts.len())], ends[rng.gen_range(0..ends.len())])
}

/// Apparence d'une personne de cette culture et de ce métier : tirée au hasard, accordée à son
/// sexe (barbe et coiffure), puis vêtue selon le métier
pub(in crate::villagers) fn appearance_for(
    culture: Culture,
    profession: &Profession,
    feminine: bool,
    rng: &mut StdRng,
) -> herocraft_common::hero::Appearance {
    let mut look = {
        let mut draw = || rng.r#gen::<f64>();
        atlas().aleatoire(&mut draw, Some(culture.espece_id()))
    };
    if feminine {
        // Les naines gardent la barbe de leur peuple
        if look.espece != "nain" {
            look.barbe = "aucune".to_string();
        }
        if !FEMININE_HAIR.contains(&look.coiffure.as_str()) {
            look.coiffure = FEMININE_HAIR[rng.gen_range(0..FEMININE_HAIR.len())].to_string();
        }
    } else if !MASCULINE_HAIR.contains(&look.coiffure.as_str()) {
        look.coiffure = MASCULINE_HAIR[rng.gen_range(0..MASCULINE_HAIR.len())].to_string();
    }
    if !profession.outfits.is_empty() {
        look.tenue = profession.outfits[rng.gen_range(0..profession.outfits.len())].clone();
    } else if ["nu", "harnais", "bandes", "plastron", "cuirasse", "ecailles", "mailles", "robeMage"].contains(&look.tenue.as_str()) {
        // Un habitant sans métier s'habille simplement
        look.tenue = ["tunique", "chemise", "gilet", "robe"][rng.gen_range(0..4)].to_string();
    }
    if !profession.colours.is_empty() {
        look.couleur_tenue = profession.colours[rng.gen_range(0..profession.colours.len())].clone();
    }
    look
}

/// « de Brumeval », « d'Ithilien »
pub(in crate::villagers) fn of_town(name: &str) -> String {
    if name.starts_with(['A', 'E', 'I', 'O', 'U', 'Y', 'É']) { format!("d'{name}") } else { format!("de {name}") }
}

/// Nom d'une ville ou d'un village, tiré de sa place et de sa culture
pub(crate) fn town_name(s: &Settlement) -> String {
    let h = mix(hash2(0x0A3E ^ ((face_index(s.face) as u64) << 40), s.center.0, s.center.1));
    let (starts, ends): (&[&str], &[&str]) = match s.culture.unwrap_or(Culture::Humains) {
        Culture::Humains => (
            &[
                "Brume", "Clair", "Haut", "Roche", "Beau", "Vert", "Fonte", "Mont", "Pierre", "Saule", "Bois", "Val", "Gué", "Champ",
                "Chêne", "Loup",
            ],
            &["val", "fort", "mont", "bourg", "lieu", "ville", "fontaine", "pré", "combe", "brune", "rive", "croix"],
        ),
        Culture::Nains => (
            &["Khaz", "Dur", "Bar", "Grim", "Thor", "Kar", "Ered", "Bram", "Gund", "Orm"],
            &["ak", "dum", "heim", "grund", "bar", "zar", "dor", "hold", "karak"],
        ),
        Culture::ElfesDesBois => (
            &["Syl", "Lor", "Fael", "Eryn", "Thal", "Nim", "Aer", "Linde"],
            &["wen", "lindë", "dor", "lóme", "anor", "thil", "nost", "lad"],
        ),
        Culture::HautsElfes => (
            &["Ith", "Caer", "Vael", "Sil", "Aer", "Lum", "Tir", "Ela"],
            &["ilien", "andor", "esse", "marë", "athil", "ion", "orië", "vanyar"],
        ),
        Culture::DemiOrques => {
            (&["Gor", "Krag", "Thrak", "Mog", "Uruk", "Zag", "Brug", "Dush"], &["gash", "mar", "thor", "nak", "ruk", "gor", "bal", "kul"])
        }
        Culture::Revenants => (
            &["Brume", "Noir", "Cendre", "Sel", "Morte", "Grève", "Pâle", "Ombre"],
            &["rive", "lac", "anse", "grève", "étang", "marais", "eau", "port"],
        ),
        Culture::Sylphes => (
            &["Zéph", "Aéri", "Ventu", "Cirr", "Alti", "Nuée", "Bris", "Hau"],
            &["mont", "pic", "aire", "cime", "flèche", "haut", "voile", "crête"],
        ),
        Culture::Gnomes => (
            &["Bric", "Fouil", "Taupe", "Cuivre", "Rouage", "Butte", "Terrier", "Clou"],
            &["bourg", "trou", "fosse", "ville", "nid", "motte", "creux", "boule"],
        ),
        Culture::Aasimars => {
            (&["Aur", "Sol", "Cél", "Lumi", "Héli", "Ori", "Séra", "Zén"], &["ia", "ion", "ade", "elle", "ys", "or", "iel", "ane"])
        }
        Culture::HommesBetes => (
            &["Croc", "Griffe", "Fauve", "Crin", "Corne", "Pelage", "Rugi", "Traque"],
            &["roc", "val", "sente", "terre", "lande", "gîte", "tanière", "piste"],
        ),
    };
    let start = starts[(h % starts.len() as u64) as usize];
    let end = ends[(h / 97 % ends.len() as u64) as usize];
    format!("{start}{end}")
}

/// Quelques échanges du métier (de trois à cinq), tirés pour cette personne
pub(in crate::villagers) fn trades_for(profession: &Profession, rng: &mut StdRng) -> Vec<herocraft_common::Trade> {
    let mut trades = profession.trades.clone();
    for i in (1..trades.len()).rev() {
        trades.swap(i, rng.gen_range(0..=i));
    }
    trades.truncate(rng.gen_range(3..=5));
    trades
}

pub(in crate::villagers) fn card_for(culture: Culture, profession: &Profession, origin: String, rng: &mut StdRng) -> Arc<VillagerCard> {
    let feminine = rng.gen_bool(0.5);
    card_of_sex(culture, profession, origin, feminine, rng)
}

/// Un habitant tiré comme dans les villages, d'une culture et d'un métier pris au hasard de
/// `seed`, femme ou homme (pour les aperçus)
pub fn sample_villager(seed: u64, feminine: bool) -> Option<Arc<VillagerCard>> {
    let mut rng = StdRng::seed_from_u64(seed);
    let registry = herocraft_common::professions();
    let residents: Vec<&Profession> = registry.iter().filter(|p| !p.traveller && !p.name.is_empty()).collect();
    let profession = *residents.get(rng.gen_range(0..residents.len().max(1)))?;
    let culture = Culture::ALL[rng.gen_range(0..Culture::ALL.len())];
    Some(card_of_sex(culture, profession, "Habitant".to_string(), feminine, &mut rng))
}

pub(in crate::villagers) fn card_of_sex(
    culture: Culture,
    profession: &Profession,
    origin: String,
    feminine: bool,
    rng: &mut StdRng,
) -> Arc<VillagerCard> {
    let mut appearance = appearance_for(culture, profession, feminine, rng);
    // Le nom suit ce que l'apparence montre
    let name = random_name(culture, looks_feminine(&appearance), rng);
    appearance.nom = name.clone();
    let greeting = if profession.lines.is_empty() {
        "Bonjour.".to_string()
    } else {
        profession.lines[rng.gen_range(0..profession.lines.len())].clone()
    };
    let profession_name = profession.name_for(looks_feminine(&appearance)).to_string();
    let origin = match origin.strip_prefix("Habitant ") {
        Some(rest) if looks_feminine(&appearance) => format!("Habitante {rest}"),
        _ => origin,
    };
    Arc::new(VillagerCard {
        name,
        profession: profession_name,
        culture: culture.name().to_string(),
        origin,
        appearance,
        trades: trades_for(profession, rng),
        greeting,
    })
}
