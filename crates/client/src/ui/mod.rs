use std::collections::HashMap;

use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{Key, KeyCode, NamedKey};

use crate::audio::AudioSettings;
use crate::hero_creator::{CreatorEvent, HeroCreator};
use crate::input::{ACTION_GROUPS, Action, Controls, is_reserved_key};
use crate::inventory::{BAG_SLOTS, EQUIPMENT, FIRST_EQUIPMENT, HOTBAR_SLOTS, Inventory, ItemStack};
use crate::item_icons::ItemIcons;
use crate::player_stats::PlayerStats;
use crate::skills_screen::{SkillScreen, SkillScreenRequests};
use crate::ui_skin::{ButtonKind, SkinButton};
use herocraft_common::SkillWheel;
use herocraft_common::hero::Legend;
use herocraft_common::{Hunger, ItemId, Recipe, StationAt, blocks, crafting, items};
use herocraft_ui::rpg_style;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VoidPhaseTarget {
    Stone,
    StoneEnd,
    Path,
    FountainExt,
    Lean,
    Dive,
    Fountain,
    AfterFountain,
    Arena,
    Statue(usize),
    Select(usize),
    Reveal(usize),
    Rift,
    RiftPrompt,
}

impl VoidPhaseTarget {
    pub fn parse(s: &str) -> Option<Self> {
        let low = s.to_ascii_lowercase();
        if let Some(i) = low.strip_prefix("statue_").and_then(|v| v.parse::<usize>().ok()).filter(|&i| i < 15) {
            return Some(Self::Statue(i));
        }
        if let Some(i) = low.strip_prefix("select_").and_then(|v| v.parse::<usize>().ok()).filter(|&i| i < 15) {
            return Some(Self::Select(i));
        }
        if let Some(i) = low.strip_prefix("reveal_").and_then(|v| v.parse::<usize>().ok()).filter(|&i| i < 15) {
            return Some(Self::Reveal(i));
        }
        match low.as_str() {
            "stone" => Some(Self::Stone),
            "stone_end" => Some(Self::StoneEnd),
            "path" => Some(Self::Path),
            "fountain_ext" => Some(Self::FountainExt),
            "lean" => Some(Self::Lean),
            "dive" => Some(Self::Dive),
            "fountain" => Some(Self::Fountain),
            "after_fountain" => Some(Self::AfterFountain),
            "arena" => Some(Self::Arena),
            "rift" => Some(Self::Rift),
            "rift_prompt" => Some(Self::RiftPrompt),
            _ => None,
        }
    }

    pub fn as_arg(self) -> String {
        match self {
            Self::Stone => "stone".into(),
            Self::StoneEnd => "stone_end".into(),
            Self::Path => "path".into(),
            Self::FountainExt => "fountain_ext".into(),
            Self::Lean => "lean".into(),
            Self::Dive => "dive".into(),
            Self::Fountain => "fountain".into(),
            Self::AfterFountain => "after_fountain".into(),
            Self::Arena => "arena".into(),
            Self::Statue(i) => format!("statue_{i}"),
            Self::Select(i) => format!("select_{i}"),
            Self::Reveal(i) => format!("reveal_{i}"),
            Self::Rift => "rift".into(),
            Self::RiftPrompt => "rift_prompt".into(),
        }
    }
}

/// Actions déclenchées par l'interface utilisateur
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UiAction {
    GenerateNewPlanet,
    ToggleGroundCamera,
    ToggleAutoRotate,
    ResetCamera,
    /// Applique le filtre de visualisation choisi (`show_tectonics`, `show_ocean_currents`)
    ToggleTectonics,
    // Actions du sous-menu Options > Affichage
    ToggleVsync,
    SetLodDistance,
    SetLodPrecision,
    ToggleFullscreen,
    SetFpsLimit,
    ResumeGame,
    QuitGame,
    // Actions du menu principal et de la sélection de partie
    /// Lancer ou créer la partie solo `SingleplayerUi::selected_seed`
    PlaySoloWorld,
    /// Supprimer la partie solo `SingleplayerUi::delete_seed`
    DeleteSoloWorld,
    /// Créer et lancer un serveur hébergé avec une partie choisie ou nouvelle
    CreateServer,
    /// Quitter la partie en cours et revenir au menu principal
    ReturnToMainMenu,
    /// Revoir la cinématique de la Genèse depuis le menu principal
    ReplayGenesis,
    // Actions de la page Multijoueur
    /// Ouvrir la partie solo au réseau local
    OpenToLan,
    /// Rejoindre la partie de `MultiplayerUi::join_target`
    JoinServer,
    /// Quitter la partie en ligne (ou la fermer si elle est ouverte ici) et revenir au solo
    LeaveServer,
    /// Options > Son : un volume vient d'être réglé, un son d'essai le fait entendre
    PreviewSound,
    /// Écran de mort : revenir à la vie au point d'apparition
    Respawn,
    /// Le créateur vient de sceller la légende du héros (`UiState::take_sealed_legend`) : elle est
    /// à enregistrer
    LegendSealed,
    /// `/vision` en solo : entrer dans la vision du temple le plus proche (`true`) ou en revenir
    Vision(bool),
    /// `/void_creator [jalon]` : ouvrir le créateur du Néant
    VoidCreator(Option<VoidPhaseTarget>),
}

/// État de la partie en ligne, affiché dans la page Multijoueur
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NetStatus {
    Solo,
    /// Connexion en cours à cette adresse
    Connecting(String),
    /// Partie solo ouverte au réseau local sur ce port
    Hosting {
        port: u16,
    },
    /// Connecté à cette adresse
    Online(String),
}

/// Partie trouvée sur le réseau local
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LanEntry {
    pub name: String,
    pub addr: String,
    pub players: u32,
}

/// Sélection ou création de partie solo
#[derive(Default)]
pub(crate) struct SingleplayerUi {
    pub worlds: Vec<crate::saves::SoloWorldInfo>,
    pub new_name: String,
    pub new_seed: String,
    /// Mode et triches de la nouvelle partie
    pub new_rules: herocraft_common::GameRules,
    pub selected_seed: u64,
    pub selected_name: Option<String>,
    /// Règles d'une partie à créer, `None` pour une partie existante (ses règles sont gardées)
    pub selected_rules: Option<herocraft_common::GameRules>,
    pub confirm_delete: Option<u64>,
    pub delete_seed: Option<u64>,
    pub notice: Option<String>,
    /// Vrai quand le panneau de détail affiche « Éveiller un monde » (création)
    pub creating_new: bool,
    /// Graine sélectionnée dans l'inspecteur de droite (`None` -> première partie)
    pub focused_seed: Option<u64>,
}

impl SingleplayerUi {
    pub(crate) fn refresh(&mut self) {
        self.worlds = crate::saves::list_solo_worlds();
        self.confirm_delete = None;
    }
}

/// Page Multijoueur : nom du joueur, parties du réseau local, serveurs enregistrés, création de
/// serveur et adresse saisie
pub(crate) struct MultiplayerUi {
    pub pseudo: String,
    /// Adresse saisie à la main
    pub address: String,
    /// Adresse à rejoindre quand `UiAction::JoinServer` est émise
    pub join_target: String,
    pub status: NetStatus,
    pub lan_servers: Vec<LanEntry>,
    /// Serveurs favoris enregistrés dans `serveurs.json`
    pub saved_servers: Vec<crate::saves::SavedServer>,
    pub new_server_name: String,
    pub new_server_addr: String,
    /// Création d'un serveur hébergé depuis le menu principal
    pub host_name: String,
    pub host_seed: String,
    pub host_port: String,
    /// Mode et triches du serveur créé (une partie existante garde les siens)
    pub host_rules: herocraft_common::GameRules,
    /// La recherche sur le réseau local fonctionne (port d'écoute disponible)
    pub lan_search_ok: bool,
    /// Dernier message (erreur de connexion, déconnexion…)
    pub notice: Option<String>,
}

impl Default for MultiplayerUi {
    fn default() -> Self {
        Self {
            pseudo: "Héros".into(),
            address: String::new(),
            join_target: String::new(),
            status: NetStatus::Solo,
            lan_servers: Vec::new(),
            saved_servers: Vec::new(),
            new_server_name: String::new(),
            new_server_addr: String::new(),
            host_name: String::new(),
            host_seed: String::new(),
            host_port: String::new(),
            host_rules: herocraft_common::GameRules::default(),
            lan_search_ok: true,
            notice: None,
        }
    }
}

// Réglages graphiques, partagés avec les passes de rendu (crate herocraft_render)
pub(crate) use herocraft_render::settings::*;

/// Durée d'affichage du dernier à-coup sous le compteur FPS, en secondes
const HITCH_DISPLAY_SECS: f32 = 5.0;

/// Page affichée dans le menu principal ou le menu de pause (Échap)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum MenuPage {
    /// Accueil : reprendre (ou modes de jeu sur le menu principal)
    Main,
    /// Choix ou création d'une partie solo
    Singleplayer,
    /// Sous-menu des réglages, rangés par onglets
    Options,
    /// Touches modifiables et réglages de la souris
    Controls,
    /// Ouvrir/créer un serveur, choisir un serveur LAN, favori ou par adresse
    Multiplayer,
}

/// Onglets du sous-menu Options
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum OptionsTab {
    Display,
    Lighting,
    Clouds,
    Hdr,
    Shadows,
    Atmosphere,
    Audio,
}

impl OptionsTab {
    pub(crate) const ALL: [OptionsTab; 7] = [
        OptionsTab::Display,
        OptionsTab::Lighting,
        OptionsTab::Clouds,
        OptionsTab::Hdr,
        OptionsTab::Shadows,
        OptionsTab::Atmosphere,
        OptionsTab::Audio,
    ];

    #[cfg(test)]
    pub(crate) fn icon(self) -> &'static str {
        match self {
            OptionsTab::Display => "🖥",
            OptionsTab::Lighting => "🌙",
            OptionsTab::Clouds => "☁",
            OptionsTab::Hdr => "✨",
            OptionsTab::Shadows => "🌓",
            OptionsTab::Atmosphere => "🌅",
            OptionsTab::Audio => "🔊",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            OptionsTab::Display => "Affichage",
            OptionsTab::Lighting => "Éclairage",
            OptionsTab::Clouds => "Nuages",
            OptionsTab::Hdr => "Rendu HDR",
            OptionsTab::Shadows => "Ombres",
            OptionsTab::Atmosphere => "Atmosphère",
            OptionsTab::Audio => "Son",
        }
    }

    pub(crate) fn subtitle(self) -> &'static str {
        match self {
            OptionsTab::Display => "Fenêtre, synchronisation et distance de détail",
            OptionsTab::Lighting => "Intensité du Soleil, de la Lune et du ciel",
            OptionsTab::Clouds => "Forme et teinte des nuages voxel",
            OptionsTab::Hdr => "Exposition, courbe de tons et halo lumineux",
            OptionsTab::Shadows => "Ombres portées du relief et des nuages",
            OptionsTab::Atmosphere => "Diffusion de l'air, brume et rayons crépusculaires",
            OptionsTab::Audio => "Volume général, bruitages et ambiance",
        }
    }
}

// Palette bois, crème et or de l'ancien Terasology, partagée par le HUD et le menu (herocraft_ui)
use herocraft_ui::theme::{GOLD, GOLD_BRIGHT, TEXT_DIM, TEXT_SOFT};
const DANGER: egui::Color32 = egui::Color32::from_rgb(255, 128, 104);

/// Marge minimale entre un panneau et le bord de l'écran (points logiques)
const SCREEN_MARGIN: f32 = 16.0;
/// Largeur d'une jauge du HUD (vie, mana, endurance)
const GAUGE_WIDTH: f32 = 150.0;
/// Durée du voile rouge après une blessure, en secondes
const HURT_FLASH_SECS: f32 = 0.9;
/// Sous cette fraction de la vie, le bord de l'écran rougit et bat comme un cœur
const LOW_HP_FRACTION: f32 = 0.3;
/// Jauge de satiété d'un ventre rassasié, couleur de croûte de pain
const SATIETY_COLOR: egui::Color32 = egui::Color32::from_rgb(200, 135, 50);

/// Échanges ouverts avec un habitant ou un voyageur
pub(crate) struct TradeScreen {
    /// Créature qui l'incarne (les échanges se ferment s'il s'éloigne)
    pub creature_id: herocraft_common::CreatureId,
    pub card: std::sync::Arc<herocraft_common::VillagerCard>,
    /// Résultat du dernier échange
    notice: Option<String>,
}

pub(crate) struct UiState {
    pub ctx: egui::Context,
    pub raw_input: egui::RawInput,
    /// Touches de modification tenues (egui ne les garde plus dans `RawInput`)
    modifiers: egui::Modifiers,
    pub scale_factor: f32,
    pub pointer_pos: egui::Pos2,
    pub current_seed: u64,
    pub auto_rotate: bool,
    pub show_tectonics: bool,
    pub show_ocean_currents: bool,
    pub current_fps: u32,
    /// Dernier à-coup (durée de l'image en ms) et quand il a eu lieu : le compteur FPS, moyenné,
    /// ne le montre pas
    hitch: Option<(f32, std::time::Instant)>,
    pub is_settings_open: bool,
    /// Vrai tant que le joueur est sur l'écran titre / menu principal (avant d'entrer dans une partie)
    pub in_main_menu: bool,
    /// Le bouton « Solo » de l'accueil est survolé (la scène y répond)
    pub menu_solo_hovered: bool,
    /// Heure egui où le titre de l'accueil a commencé à s'allumer
    pub(crate) title_lit_at: Option<f64>,
    pub menu_page: MenuPage,
    pub options_tab: OptionsTab,
    pub video_settings: VideoSettings,
    pub lighting_settings: LightingSettings,
    pub cloud_settings: CloudSettings,
    pub post_settings: PostSettings,
    pub shadow_settings: ShadowSettings,
    pub atmosphere_settings: AtmosphereSettings,
    /// Puce graphique intégrée (Intel UHD, Iris…) : réglages par défaut allégés
    pub integrated_gpu: bool,
    pub audio_settings: AudioSettings,
    pub controls: Controls,
    /// Action en attente d'une nouvelle touche dans la page Commandes
    pub rebinding: Option<Action>,
    /// Message affiché après un échange de touches entre deux actions
    pub rebind_notice: Option<String>,
    /// Curseur capturé par le jeu : egui ne reçoit plus la souris
    pub pointer_captured: bool,
    pub screen_width: f32,
    pub screen_height: f32,
    /// Noms des autres joueurs (en ligne), avec leur position à l'écran en pixels physiques
    pub name_tags: Vec<(egui::Pos2, String)>,
    pub singleplayer: SingleplayerUi,
    pub multiplayer: MultiplayerUi,
    /// Mode de jeu et triches de la partie en cours (`set_rules`)
    pub rules: herocraft_common::GameRules,
    /// Recherche dans le catalogue du mode créatif
    pub catalog_search: String,
    /// Blocs et objets du joueur : barre d'objets en bas de l'écran, sac dans l'écran d'inventaire
    pub inventory: Inventory,
    /// Recettes de l'écran d'inventaire
    pub crafting: CraftingPanel,
    /// Établi ouvert d'un clic droit : l'écran d'inventaire montre aussi ses recettes. `None` :
    /// inventaire ouvert à la main.
    pub station: Option<StationAt>,
    /// Icônes des blocs et des objets
    pub icons: ItemIcons,
    /// Écran d'inventaire ouvert (la souris est libérée pour déplacer les piles)
    pub inventory_open: bool,
    /// Échanges ouverts avec un habitant ou un voyageur
    pub trade: Option<TradeScreen>,
    /// Jauges, classe et niveau du joueur
    pub player: PlayerStats,
    /// Écran de la roue des compétences ouvert (la souris est libérée pour choisir)
    pub skills_open: bool,
    /// Roue des compétences, la même que celle du serveur
    pub skill_wheel: SkillWheel,
    pub skill_screen: SkillScreen,
    /// Compétences que le joueur vient de lancer (touches de la barre, `/cast`), que le jeu lance
    pub skill_casts: Vec<String>,
    /// Objets jetés au sol (touche Jeter, ou pile lâchée hors de l'écran d'inventaire), à faire
    /// tomber devant le joueur
    pub thrown: Vec<ItemStack>,
    /// Case de l'écran d'inventaire sous le curseur, que la touche Jeter vide
    pub hovered_slot: Option<usize>,
    /// Consigne du tutoriel de la vision, affichée en haut de l'écran
    pub vision_hint: Option<String>,
    /// Compétences qui se chargent dont la touche vient d'être enfoncée (elles partent au relâchement)
    pub skill_charges: Vec<String>,
    /// La compétence dont la touche est tenue enfoncée, qui se charge
    pub skill_charging: Option<String>,
    /// L'arme en main : chargeur, arc bandé, compétence chargée, munition spéciale (mis à jour à
    /// chaque image)
    pub weapon_hud: WeaponHud,
    /// Changé en bête (forme du Druide) : ses deux attaques, au clic gauche et au clic droit. Plus
    /// de barre d'objets, d'inventaire ni de barre de compétences le temps de la forme.
    pub beast_attacks: Option<[String; 2]>,
    /// Barre de compétences (touches A, E, &, é, ") et leurs icônes
    pub skill_bar: crate::skill_bar::SkillBar,
    pub skill_icons: crate::skill_bar::SkillIcons,
    /// Recharge restante et totale de chaque case, mise à jour par le jeu à chaque image
    pub skill_cooldowns: [(f32, f32); crate::skill_bar::SKILL_SLOTS],
    /// Ce que montre la case de la Fusion : l'icône du mélange qu'elle lancerait, et si elle est verrouillée
    pub fusion_face: Option<(String, bool)>,
    /// Dernier refus d'une compétence (pas assez de mana, pas rechargée…), montré au-dessus de la barre
    pub skill_notice: Option<(String, std::time::Instant)>,
    /// Cinématique en cours : elle tient tout l'écran, HUD et chat compris
    pub cinematic: Option<crate::cinematic::Overlay>,
    /// Panneau du banc d'essai des compétences (`skill_bench`) : ses lignes, en haut à gauche
    pub bench_panel: Option<Vec<String>>,
    /// Demandes faites sur l'écran des compétences depuis la dernière image, que le jeu applique
    pub skill_requests: SkillScreenRequests,
    /// Écran de carte ouvert (touche M)
    pub map_open: bool,
    /// Carte du monde et boussole
    pub world_map: crate::world_map::WorldMap,
    /// Légende du héros dans ce monde ; `None` tant qu'il n'est pas baptisé
    pub legend: Option<Legend>,
    /// Créateur de légende ouvert (à la première arrivée au sol d'un héros sans légende)
    pub creator: Option<HeroCreator>,
    /// Légende que le créateur vient de sceller, en attente du jeu
    sealed_legend: Option<Legend>,
    /// Chat et commandes (touche Entrée)
    pub chat: crate::chat::Chat,
    /// Héros qui tourne entre les cases d'équipement de l'écran d'inventaire
    hero_portrait: crate::hero_creator::Preview,
}

impl UiState {
    pub(crate) fn new(initial_seed: u64) -> Self {
        herocraft_common::prof_scope!("ui::UiState::new");
        let ctx = egui::Context::default();
        Self::apply_custom_theme(&ctx);

        Self {
            ctx,
            raw_input: egui::RawInput::default(),
            modifiers: egui::Modifiers::default(),
            scale_factor: 1.0_f32,
            pointer_pos: egui::Pos2::ZERO,
            current_seed: initial_seed,
            auto_rotate: false,
            show_tectonics: false,
            show_ocean_currents: false,
            current_fps: 60,
            hitch: None,
            is_settings_open: false,
            in_main_menu: false,
            menu_solo_hovered: false,
            title_lit_at: None,
            menu_page: MenuPage::Main,
            options_tab: OptionsTab::Display,
            video_settings: VideoSettings::default(),
            lighting_settings: LightingSettings::default(),
            cloud_settings: CloudSettings::default(),
            post_settings: PostSettings::default(),
            shadow_settings: ShadowSettings::default(),
            atmosphere_settings: AtmosphereSettings::default(),
            integrated_gpu: false,
            audio_settings: AudioSettings::default(),
            controls: Controls::default(),
            rebinding: None,
            rebind_notice: None,
            pointer_captured: false,
            screen_width: 1280.0_f32,
            screen_height: 720.0_f32,
            name_tags: Vec::new(),
            singleplayer: SingleplayerUi::default(),
            multiplayer: MultiplayerUi::default(),
            rules: herocraft_common::GameRules::default(),
            catalog_search: String::new(),
            inventory: Inventory::default(),
            crafting: CraftingPanel::default(),
            station: None,
            icons: ItemIcons::default(),
            inventory_open: false,
            trade: None,
            player: PlayerStats::default(),
            skills_open: false,
            skill_wheel: SkillWheel::standard(),
            skill_casts: Vec::new(),
            thrown: Vec::new(),
            hovered_slot: None,
            vision_hint: None,
            skill_charges: Vec::new(),
            skill_charging: None,
            weapon_hud: WeaponHud::default(),
            beast_attacks: None,
            skill_bar: crate::skill_bar::SkillBar::default(),
            skill_icons: crate::skill_bar::SkillIcons::default(),
            skill_cooldowns: [(0.0, 0.0); crate::skill_bar::SKILL_SLOTS],
            fusion_face: None,
            cinematic: None,
            bench_panel: None,
            skill_notice: None,
            skill_screen: SkillScreen::default(),
            skill_requests: SkillScreenRequests::default(),
            map_open: false,
            world_map: crate::world_map::WorldMap::new(),
            legend: None,
            creator: None,
            sealed_legend: None,
            chat: crate::chat::Chat::default(),
            hero_portrait: crate::hero_creator::Preview::default(),
        }
    }

    /// Le créateur de légende tient l'écran
    pub(crate) fn creator_open(&self) -> bool {
        self.creator.is_some()
    }

    /// Ouvre le créateur, si le héros n'a pas encore de légende
    pub(crate) fn open_creator(&mut self) {
        if self.legend.is_none() && self.creator.is_none() {
            self.set_inventory_open(false);
            self.creator = Some(HeroCreator::new());
        }
    }

    /// Légende du héros dans le monde en cours : le créateur se referme quand elle est là
    pub(crate) fn set_legend(&mut self, legend: Option<Legend>) {
        if legend.is_some() {
            self.creator = None;
        }
        self.player.stats.class = legend.as_ref().map_or(herocraft_common::PlayerClass::Adventurer, |l| l.class);
        self.legend = legend;
    }

    /// La légende que le créateur vient de sceller (une seule fois)
    pub(crate) fn take_sealed_legend(&mut self) -> Option<Legend> {
        self.sealed_legend.take()
    }

    /// Applique le thème de l'ancien Terasology : textures de bois et de fer, polices Grenze et
    /// Uncial Antiqua, texte crème. Les widgets egui sans texture (curseurs, listes déroulantes,
    /// champs) reprennent les mêmes teintes de bois.
    pub(crate) fn apply_custom_theme(ctx: &egui::Context) {
        use crate::ui_skin::{TEXT, WOOD, WOOD_DARK, WOOD_DEEP, WOOD_LIGHT, WOOD_MID};
        crate::ui_skin::install(ctx);

        let mut visuals = egui::Visuals::dark();
        let edge = egui::Color32::from_rgb(23, 13, 8);

        visuals.window_corner_radius = egui::CornerRadius::ZERO;
        visuals.menu_corner_radius = egui::CornerRadius::ZERO;
        visuals.window_fill = egui::Color32::from_rgba_premultiplied(32, 18, 10, 245);
        visuals.window_stroke = egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(92, 65, 45));
        visuals.panel_fill = egui::Color32::from_rgba_premultiplied(32, 18, 10, 220);
        visuals.window_shadow = egui::epaint::Shadow { offset: [3, 4], blur: 0, spread: 0, color: egui::Color32::from_black_alpha(110) };
        visuals.popup_shadow = visuals.window_shadow;
        // Champs de saisie : creux de bois sombre
        visuals.extreme_bg_color = egui::Color32::from_rgb(23, 16, 12);
        visuals.faint_bg_color = WOOD_DEEP;
        visuals.text_cursor.stroke = egui::Stroke::new(2.0_f32, GOLD_BRIGHT);

        // Texte et filets (séparateurs)
        visuals.widgets.noninteractive.bg_fill = WOOD_DEEP;
        visuals.widgets.noninteractive.weak_bg_fill = WOOD_DEEP;
        visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, TEXT_DIM.gamma_multiply(0.45_f32));
        visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, TEXT);
        visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::ZERO;

        // Widgets au repos : bois, liseré sombre ; le rail des curseurs est un creux sombre
        visuals.widgets.inactive.bg_fill = WOOD_DARK;
        visuals.widgets.inactive.weak_bg_fill = WOOD;
        visuals.widgets.inactive.corner_radius = egui::CornerRadius::ZERO;
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, edge);
        visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, TEXT);

        // Survol : bois clair, liseré doré
        visuals.widgets.hovered.bg_fill = WOOD_LIGHT;
        visuals.widgets.hovered.weak_bg_fill = WOOD_LIGHT;
        visuals.widgets.hovered.corner_radius = egui::CornerRadius::ZERO;
        visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.5_f32, GOLD);
        visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.5_f32, TEXT);

        // Clic : bois enfoncé, texte doré
        visuals.widgets.active.bg_fill = WOOD_LIGHT;
        visuals.widgets.active.weak_bg_fill = WOOD_MID;
        visuals.widgets.active.corner_radius = egui::CornerRadius::ZERO;
        visuals.widgets.active.bg_stroke = egui::Stroke::new(2.0_f32, GOLD_BRIGHT);
        visuals.widgets.active.fg_stroke = egui::Stroke::new(2.0_f32, GOLD_BRIGHT);

        visuals.widgets.open.bg_fill = WOOD_MID;
        visuals.widgets.open.weak_bg_fill = WOOD_MID;
        visuals.widgets.open.corner_radius = egui::CornerRadius::ZERO;
        visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0_f32, GOLD);
        visuals.widgets.open.fg_stroke = egui::Stroke::new(1.0_f32, TEXT);

        // Choix sélectionnés et partie remplie des curseurs : or
        visuals.selection.bg_fill = egui::Color32::from_rgb(150, 104, 28);
        visuals.selection.stroke = egui::Stroke::new(1.0_f32, GOLD_BRIGHT);
        visuals.slider_trailing_fill = true;
        visuals.handle_shape = egui::style::HandleShape::Rect { aspect_ratio: 0.6_f32 };

        let mut style = (*ctx.global_style()).clone();
        style.visuals = visuals;
        style.spacing.item_spacing = egui::vec2(8.0_f32, 8.0_f32);
        style.spacing.button_padding = egui::vec2(12.0_f32, 6.0_f32);
        // Barres de défilement fines qui s'élargissent au survol
        style.spacing.scroll = egui::style::ScrollStyle::thin();

        ctx.set_global_style(style);
    }

    pub(crate) fn set_scale_factor(&mut self, factor: f32) {
        self.scale_factor = factor.max(0.1_f32);
    }

    /// Points egui par pixel : l'échelle de l'OS, agrandie sur les menus pour qu'ils
    /// gardent leurs proportions de 1280×720 quand la fenêtre grandit (plein écran).
    pub(crate) fn ui_ppp(&self) -> f32 {
        let sf = self.scale_factor.max(0.1_f32);
        if !(self.in_main_menu || self.is_settings_open) {
            return sf;
        }
        let zoom = (self.screen_width / (1280.0_f32 * sf)).min(self.screen_height / (720.0_f32 * sf));
        sf * zoom.clamp(1.0_f32, 4.0_f32)
    }

    pub(crate) fn set_screen_size(&mut self, width: f32, height: f32) {
        self.screen_width = width;
        self.screen_height = height;
    }

    pub(crate) fn set_seed(&mut self, seed: u64) {
        self.current_seed = seed;
    }

    pub(crate) fn set_auto_rotate(&mut self, auto_rotate: bool) {
        self.auto_rotate = auto_rotate;
    }

    /// Règle les valeurs par défaut sur la carte graphique trouvée au lancement : sur une puce
    /// intégrée, ombres et rayons allégés et MSAA coupé
    pub(crate) fn adapt_to_gpu(&mut self, integrated_gpu: bool) {
        self.integrated_gpu = integrated_gpu;
        self.shadow_settings.fine = !integrated_gpu;
        self.atmosphere_settings.god_rays_fine = !integrated_gpu;
        self.video_settings.msaa = !integrated_gpu;
    }

    /// Effets actuellement réglés, dans les termes des préréglages de qualité. Ombres et rayons
    /// coupés : leur finesse n'a pas d'effet, elle est lue comme celle du préréglage.
    fn quality_effects(&self, quality: GraphicsQuality) -> QualityEffects {
        let preset = quality.effects(self.integrated_gpu);
        let shadows = self.shadow_settings.enabled;
        let god_rays = self.atmosphere_settings.god_rays;
        QualityEffects {
            shadows,
            cloud_shadows: self.shadow_settings.cloud_shadows,
            god_rays,
            bloom: self.post_settings.bloom_enabled,
            lod_distance: self.video_settings.lod_distance,
            lod_precision: self.video_settings.lod_precision,
            fine_shadows: if shadows { self.shadow_settings.fine } else { preset.fine_shadows },
            fine_god_rays: if god_rays { self.atmosphere_settings.god_rays_fine } else { preset.fine_god_rays },
        }
    }

    /// Préréglage de qualité qui correspond aux réglages actuels (`None` : réglages personnalisés)
    pub(crate) fn graphics_quality(&self) -> Option<GraphicsQuality> {
        GraphicsQuality::ALL.into_iter().find(|&q| q.effects(self.integrated_gpu) == self.quality_effects(q))
    }

    /// Applique un préréglage de qualité. Renvoie vrai si la distance ou la précision du relief a
    /// changé (le LOD est alors à recalculer).
    pub(crate) fn apply_graphics_quality(&mut self, quality: GraphicsQuality) -> bool {
        let e = quality.effects(self.integrated_gpu);
        self.shadow_settings.enabled = e.shadows;
        self.shadow_settings.cloud_shadows = e.cloud_shadows;
        self.shadow_settings.fine = e.fine_shadows;
        self.atmosphere_settings.god_rays = e.god_rays;
        self.atmosphere_settings.god_rays_fine = e.fine_god_rays;
        self.post_settings.bloom_enabled = e.bloom;
        let lod_changed = self.video_settings.lod_distance != e.lod_distance || self.video_settings.lod_precision != e.lod_precision;
        self.video_settings.lod_distance = e.lod_distance;
        self.video_settings.lod_precision = e.lod_precision;
        lod_changed
    }

    /// Une image a duré `ms` millisecondes : affichée quelques secondes sous le compteur FPS
    pub(crate) fn set_hitch(&mut self, ms: f32) {
        self.hitch = Some((ms, std::time::Instant::now()));
    }

    pub(crate) fn set_fps(&mut self, fps: u32) {
        self.current_fps = fps;
    }

    /// Règles de la partie où l'on entre : le chat ne propose les triches qu'avec elles
    pub(crate) fn set_rules(&mut self, rules: herocraft_common::GameRules) {
        self.rules = rules;
        self.chat.cheats = rules.cheats;
        self.apply_creative();
    }

    /// Mode créatif sur le héros : jauges infinies, aucun dégât, compétences toutes apprises au
    /// rang le plus haut et recharges d'une seconde
    pub(crate) fn apply_creative(&mut self) {
        self.player.stats.set_creative(self.rules.mode == herocraft_common::GameMode::Creative);
    }

    pub(crate) fn set_settings_open(&mut self, is_open: bool) {
        self.is_settings_open = is_open;
        self.rebinding = None;
        if is_open {
            self.menu_page = MenuPage::Main;
            self.set_inventory_open(false);
            self.skills_open = false;
            self.trade = None;
            self.map_open = false;
        }
    }

    /// Un écran de jeu (inventaire, compétences, créateur de légende) est ouvert par-dessus la partie
    pub(crate) fn screen_open(&self) -> bool {
        self.inventory_open || self.skills_open || self.trade.is_some() || self.map_open || self.creator_open()
    }

    /// Ouvre les échanges avec l'habitant qu'incarne la créature `creature_id`
    pub(crate) fn open_trade(&mut self, creature_id: herocraft_common::CreatureId, card: std::sync::Arc<herocraft_common::VillagerCard>) {
        self.set_inventory_open(false);
        self.skills_open = false;
        self.map_open = false;
        self.trade = Some(TradeScreen { creature_id, card, notice: None });
    }

    /// Ouvre ou referme l'écran de la roue des compétences (l'inventaire se referme)
    pub(crate) fn set_skills_open(&mut self, open: bool) {
        if open {
            self.set_inventory_open(false);
            self.map_open = false;
        }
        self.skills_open = open;
    }

    /// Ouvre ou referme l'écran de carte, centré sur le joueur (les autres écrans se referment)
    pub(crate) fn set_map_open(&mut self, open: bool) {
        if open {
            self.set_inventory_open(false);
            self.skills_open = false;
            self.world_map.recenter();
        }
        self.map_open = open;
    }

    /// Ouvre ou referme l'écran d'inventaire. Refermé, la pile tenue à la souris retourne dans
    /// l'inventaire.
    pub(crate) fn set_inventory_open(&mut self, open: bool) {
        if !open {
            self.inventory.return_held();
        } else {
            self.skills_open = false;
            self.map_open = false;
        }
        self.inventory_open = open;
        self.station = None;
    }

    /// Ouvre l'écran d'inventaire devant un établi : ses recettes s'ajoutent à celles faites à la main
    pub(crate) fn open_station(&mut self, at: StationAt) {
        self.set_inventory_open(true);
        self.station = Some(at);
    }

    /// Une image de l'interface pour les tests : les textures produites par egui sont jetées, sans
    /// quoi egui (0.37 et plus) fait avorter le test au moment de libérer le `TexturesDelta`
    #[cfg(test)]
    pub(crate) fn test_frame(&mut self, is_ground: bool) -> (egui::FullOutput, Option<UiAction>) {
        let (mut output, action) = self.update_ui(is_ground);
        output.textures_delta.clear();
        (output, action)
    }

    #[cfg(test)]
    pub(crate) fn toggle_settings(&mut self) -> bool {
        self.set_settings_open(!self.is_settings_open);
        self.is_settings_open
    }

    /// Ouvre le menu de pause directement sur une page
    #[cfg(test)]
    pub(crate) fn open_menu_at(&mut self, page: MenuPage) {
        self.set_settings_open(true);
        self.menu_page = page;
    }

    /// Touche Échap : ouvre le menu, remonte d'un sous-menu vers l'accueil, ou referme le menu
    /// depuis l'accueil. Renvoie l'état d'ouverture du menu.
    pub(crate) fn handle_escape(&mut self) -> bool {
        if self.in_main_menu {
            if self.rebinding.is_some() {
                self.rebinding = None;
            } else if self.menu_page != MenuPage::Main {
                self.menu_page = MenuPage::Main;
            }
            return true;
        }
        if self.trade.is_some() {
            self.trade = None;
        } else if self.inventory_open {
            self.set_inventory_open(false);
        } else if self.skills_open {
            self.set_skills_open(false);
        } else if self.map_open {
            self.set_map_open(false);
        } else if !self.is_settings_open {
            self.set_settings_open(true);
        } else if self.rebinding.is_some() {
            self.rebinding = None;
        } else if self.menu_page != MenuPage::Main {
            self.menu_page = MenuPage::Main;
        } else {
            self.set_settings_open(false);
        }
        self.is_settings_open
    }

    /// Attribue la touche pressée à l'action en attente de la page Commandes et enregistre
    pub(crate) fn finish_rebind(&mut self, key: KeyCode) {
        let Some(action) = self.rebinding else { return };
        if is_reserved_key(key) {
            return;
        }
        self.rebinding = None;
        let swapped = self.controls.rebind(action, key);
        self.rebind_notice = swapped.map(|other| {
            format!(
                "{} était utilisée par « {} », qui passe sur {}.",
                self.controls.key_label(key),
                other.label(),
                self.controls.action_key_label(other)
            )
        });
        self.controls.save();
    }

    /// Capture ou libère le pointeur. À la capture, egui oublie le survol en cours.
    pub(crate) fn set_pointer_captured(&mut self, captured: bool) {
        if captured && !self.pointer_captured {
            self.raw_input.events.push(egui::Event::PointerGone);
        }
        self.pointer_captured = captured;
    }

    pub(crate) fn active_filter(&self) -> herocraft_world::VisualizationFilter {
        if self.show_tectonics {
            herocraft_world::VisualizationFilter::Tectonics
        } else if self.show_ocean_currents {
            herocraft_world::VisualizationFilter::OceanCurrents
        } else {
            herocraft_world::VisualizationFilter::Standard
        }
    }

    /// Transmet les événements de fenêtre Winit à egui
    pub(crate) fn handle_event(&mut self, event: &WindowEvent) {
        herocraft_common::prof_scope!("ui::handle_event");
        let ppp = self.ui_ppp();

        // Souris capturée par le jeu : le curseur est caché et ne doit rien survoler ni cliquer
        if self.pointer_captured {
            return;
        }

        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let pos = egui::pos2((position.x as f32) / ppp, (position.y as f32) / ppp);
                self.pointer_pos = pos;
                self.raw_input.events.push(egui::Event::PointerMoved(pos));
            }

            WindowEvent::MouseInput { state, button, .. } => {
                let egui_btn = match button {
                    MouseButton::Left => Some(egui::PointerButton::Primary),
                    MouseButton::Right => Some(egui::PointerButton::Secondary),
                    MouseButton::Middle => Some(egui::PointerButton::Middle),
                    _ => None,
                };

                if let Some(btn) = egui_btn {
                    let pressed = *state == ElementState::Pressed;
                    self.raw_input.events.push(egui::Event::PointerButton {
                        pos: self.pointer_pos,
                        button: btn,
                        pressed,
                        modifiers: egui::Modifiers::default(),
                    });
                }
            }

            // Clavier : saisie dans les champs de texte (nom du joueur, adresse du serveur)
            WindowEvent::ModifiersChanged(modifiers) => {
                let state = modifiers.state();
                self.modifiers = egui::Modifiers {
                    alt: state.alt_key(),
                    ctrl: state.control_key(),
                    shift: state.shift_key(),
                    mac_cmd: false,
                    command: state.control_key(),
                };
                self.raw_input.events.push(egui::Event::ModifiersChanged(self.modifiers));
            }

            WindowEvent::KeyboardInput { event, .. } => {
                let pressed = event.state == ElementState::Pressed;
                let modifiers = self.modifiers;
                if let Some(key) = egui_key(&event.logical_key) {
                    self.raw_input.events.push(egui::Event::Key { key, physical_key: None, pressed, repeat: event.repeat, modifiers });
                }
                if pressed
                    && !modifiers.ctrl
                    && let Some(text) = event.text.as_ref().filter(|t| t.chars().all(|c| !c.is_control()))
                {
                    self.raw_input.events.push(egui::Event::Text(text.to_string()));
                }
            }

            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (*x * 20.0_f32, *y * 20.0_f32),
                    MouseScrollDelta::PixelDelta(pos) => (pos.x as f32, pos.y as f32),
                };

                self.raw_input.events.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(dx, dy),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: self.modifiers,
                });
            }

            _ => {}
        }
    }

    pub(crate) fn update_void_ui(&mut self, mut draw_overlay: impl FnMut(&egui::Context)) -> (egui::FullOutput, Option<UiAction>) {
        herocraft_common::prof_scope!("ui::update_void_ui");
        let mut raw_input = std::mem::take(&mut self.raw_input);
        let ppp = self.ui_ppp();
        raw_input.screen_rect =
            Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(self.screen_width / ppp, self.screen_height / ppp)));
        self.ctx.set_pixels_per_point(ppp);

        let mut action: Option<UiAction> = None;
        let egui_ctx = self.ctx.clone();
        let full_output = egui_ctx.run_pass(raw_input, |ctx| {
            if !self.is_settings_open {
                draw_overlay(ctx);
                self.chat.draw(ctx);
            }
            self.draw_status_hud(ctx);
            let fade = ctx.animate_bool_with_time(egui::Id::unique("pause_backdrop"), self.is_settings_open, 0.15_f32);
            if fade > 0.0_f32 {
                ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("backdrop"))).rect_filled(
                    ctx.content_rect(),
                    0.0_f32,
                    egui::Color32::from_black_alpha((170.0_f32 * fade) as u8),
                );
            }
            if self.is_settings_open {
                self.draw_pause_menu(ctx, &mut action);
            }
        });
        (full_output, action)
    }

    /// Construit l'interface graphique immédiate pour la frame courante
    pub(crate) fn update_ui(&mut self, is_ground: bool) -> (egui::FullOutput, Option<UiAction>) {
        herocraft_common::prof_scope!("ui::update_ui");
        let mut raw_input = std::mem::take(&mut self.raw_input);
        let ppp = self.ui_ppp();
        let logical_width = self.screen_width / ppp;
        let logical_height = self.screen_height / ppp;

        raw_input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(logical_width, logical_height)));
        self.ctx.set_pixels_per_point(ppp);

        let mut action: Option<UiAction> = None;

        // Le contexte egui est un Arc : le cloner libère `self` pour les méthodes de dessin
        let egui_ctx = self.ctx.clone();
        let full_output = egui_ctx.run_pass(raw_input, |ctx| {
            // Cinématique : ni réticule, ni HUD, ni chat, ni menu
            if let Some(overlay) = &self.cinematic {
                crate::cinematic::draw(ctx, overlay);
                return;
            }
            // Menu principal : léger dégradé à droite derrière les boutons flottants sur l'accueil,
            // ou voile doux derrière les codex des sous-pages
            if !self.in_main_menu {
                self.title_lit_at = None;
            }
            if !self.in_main_menu || self.menu_page != MenuPage::Main {
                self.menu_solo_hovered = false;
            }
            // `--scene-seule` : la scène du menu sans titre ni boutons (captures comparées à l'image
            // de référence, `tools/similarite/`)
            if self.in_main_menu && scene_only() {
                return;
            }
            if self.in_main_menu {
                let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("main_menu_backdrop")));
                let rect = ctx.content_rect();
                if self.menu_page == MenuPage::Main {
                    let mut mesh = egui::Mesh::default();
                    let fade_start = rect.left() + rect.width() * 0.42;
                    let right_shade = egui::Color32::from_rgba_unmultiplied(5, 8, 15, 76);
                    let transparent = egui::Color32::TRANSPARENT;
                    let base = mesh.vertices.len() as u32;
                    mesh.colored_vertex(egui::pos2(fade_start, rect.top()), transparent);
                    mesh.colored_vertex(egui::pos2(rect.right(), rect.top()), right_shade);
                    mesh.colored_vertex(egui::pos2(rect.right(), rect.bottom()), right_shade);
                    mesh.colored_vertex(egui::pos2(fade_start, rect.bottom()), transparent);
                    mesh.add_triangle(base, base + 1, base + 2);
                    mesh.add_triangle(base, base + 2, base + 3);

                    // Léger dégradé doux en coin bas-gauche pour la lisibilité du numéro de version
                    let v_top = (rect.bottom() - 78.0_f32).max(rect.top());
                    let v_right = (rect.left() + 280.0_f32).min(rect.right());
                    let v_shade = egui::Color32::from_rgba_unmultiplied(4, 6, 12, 92);
                    let base2 = mesh.vertices.len() as u32;
                    mesh.colored_vertex(egui::pos2(rect.left(), rect.bottom()), v_shade);
                    mesh.colored_vertex(egui::pos2(rect.left(), v_top), transparent);
                    mesh.colored_vertex(egui::pos2(v_right, rect.bottom()), transparent);
                    mesh.add_triangle(base2, base2 + 1, base2 + 2);

                    painter.add(egui::Shape::mesh(mesh));
                } else {
                    painter.rect_filled(rect, 0.0_f32, egui::Color32::from_black_alpha(92));
                }
                self.draw_pause_menu(ctx, &mut action);
                return;
            }
            // 1. Réticule de visée en mode FPS (quand le menu est fermé)
            if is_ground && !self.is_settings_open && !self.screen_open() && !self.player.is_dead() {
                let center = ctx.content_rect().center();
                let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("crosshair")));
                let stroke = egui::Stroke::new(1.5_f32, egui::Color32::from_white_alpha(180));
                painter.line_segment([center - egui::vec2(6.0_f32, 0.0_f32), center + egui::vec2(6.0_f32, 0.0_f32)], stroke);
                painter.line_segment([center - egui::vec2(0.0_f32, 6.0_f32), center + egui::vec2(0.0_f32, 6.0_f32)], stroke);
                painter.circle_filled(center, 1.2_f32, egui::Color32::from_rgb(255, 215, 0));
            }

            // Banc d'essai des compétences : la compétence jouée, les touches, les rechargements
            if let Some(lines) = self.bench_panel.as_ref().filter(|_| !self.is_settings_open) {
                egui::Area::new(egui::Id::unique("skill_bench_panel")).fixed_pos(egui::pos2(12.0_f32, 12.0_f32)).show(ctx, |ui| {
                    egui::Frame::new().fill(egui::Color32::from_black_alpha(170)).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                        for (i, line) in lines.iter().enumerate() {
                            let size = if i == 0 { 17.0_f32 } else { 13.0_f32 };
                            let color = if line.starts_with('!') { egui::Color32::from_rgb(255, 140, 110) } else { egui::Color32::WHITE };
                            ui.label(egui::RichText::new(line.trim_start_matches('!')).size(size).color(color));
                        }
                    });
                });
            }

            // Noms des autres joueurs au-dessus de leur tête
            if !self.is_settings_open && !self.name_tags.is_empty() {
                let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("name_tags")));
                for (pos, name) in &self.name_tags {
                    let pos = egui::pos2(pos.x / ppp, pos.y / ppp);
                    let galley = painter.layout_no_wrap(name.clone(), egui::FontId::proportional(14.0_f32), egui::Color32::WHITE);
                    let rect = egui::Rect::from_center_size(pos, galley.size()).expand(3.0_f32);
                    painter.rect_filled(rect, 3.0_f32, egui::Color32::from_black_alpha(140));
                    painter.galley(rect.min + egui::vec2(3.0_f32, 3.0_f32), galley, egui::Color32::WHITE);
                }
            }

            // Au sol : classe en bas à gauche, jauges en bas à droite, voile rouge après une
            // blessure, barre d'objets au centre et écran d'inventaire par-dessus le jeu
            // Créateur de légende : il tient tout l'écran, menu de pause excepté
            if self.creator.is_some() && !self.is_settings_open {
                let event = self.creator.as_mut().and_then(|creator| creator.show(ctx));
                match event {
                    Some(CreatorEvent::Sealed(legend)) => {
                        self.sealed_legend = Some(*legend);
                        action = Some(UiAction::LegendSealed);
                    }
                    Some(CreatorEvent::Enter) => self.creator = None,
                    None => {}
                }
            } else if is_ground && !self.is_settings_open {
                self.draw_vitals_hud(ctx);
                self.draw_vision_hint(ctx);
                if self.player.is_dead() {
                    self.draw_death_screen(ctx, &mut action);
                } else if self.trade.is_some() {
                    self.draw_trade_screen(ctx);
                } else if self.inventory_open {
                    self.draw_inventory_screen(ctx);
                } else if self.skills_open {
                    let close_hint = self.controls.action_key_label(Action::OpenSkills);
                    let solo = self.multiplayer.status == NetStatus::Solo;
                    let keys = [Action::Skill1, Action::Skill2, Action::Skill3, Action::Skill4, Action::Skill5]
                        .map(|a| self.controls.action_key_label(a));
                    let bar = crate::skills_screen::BarView { bar: &self.skill_bar, icons: &self.skill_icons, keys };
                    let requests = self.skill_screen.draw(ctx, &self.skill_wheel, &self.player.stats, &close_hint, solo, &bar);
                    if requests.learn.is_some() {
                        self.skill_requests.learn = requests.learn;
                    }
                    if let Some((slot, id)) = requests.place {
                        self.skill_bar.place(slot, &id);
                    }
                    self.skill_requests.experience += requests.experience;
                } else if self.map_open {
                    let close_hint = self.controls.action_key_label(Action::OpenMap);
                    self.world_map.draw_screen(ctx, &close_hint);
                } else {
                    if self.beast_attacks.is_none() {
                        self.draw_hotbar(ctx);
                        self.draw_skill_bar(ctx);
                        self.draw_weapon_hud(ctx);
                    }
                    self.world_map.draw_compass(ctx, SCREEN_MARGIN);
                }
            }

            // Chat : dernières lignes, ou saisie ouverte par Entrée
            if !self.is_settings_open && self.creator.is_none() {
                self.chat.draw(ctx);
            }

            // 3. Compteur FPS en haut à droite
            self.draw_status_hud(ctx);

            // 4. Menu de pause (Échap) : voile en fondu puis panneau centré
            let fade = ctx.animate_bool_with_time(egui::Id::unique("pause_backdrop"), self.is_settings_open, 0.15_f32);
            if fade > 0.0_f32 {
                ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("backdrop"))).rect_filled(
                    ctx.content_rect(),
                    0.0_f32,
                    egui::Color32::from_black_alpha((170.0_f32 * fade) as u8),
                );
            }
            if self.is_settings_open {
                self.draw_pause_menu(ctx, &mut action);
            }
        });

        (full_output, action)
    }
}

/// Touches d'édition transmises à egui (le texte tapé passe à part, en `Event::Text`)
pub(in crate::ui) fn egui_key(key: &Key) -> Option<egui::Key> {
    Some(match key {
        Key::Named(NamedKey::Backspace) => egui::Key::Backspace,
        Key::Named(NamedKey::Delete) => egui::Key::Delete,
        Key::Named(NamedKey::Enter) => egui::Key::Enter,
        Key::Named(NamedKey::Tab) => egui::Key::Tab,
        Key::Named(NamedKey::ArrowLeft) => egui::Key::ArrowLeft,
        Key::Named(NamedKey::ArrowRight) => egui::Key::ArrowRight,
        Key::Named(NamedKey::ArrowUp) => egui::Key::ArrowUp,
        Key::Named(NamedKey::ArrowDown) => egui::Key::ArrowDown,
        Key::Named(NamedKey::Home) => egui::Key::Home,
        Key::Named(NamedKey::End) => egui::Key::End,
        Key::Character(c) if c.eq_ignore_ascii_case("a") => egui::Key::A,
        _ => return None,
    })
}

/// Côté d'une case de la barre d'objets et de l'écran d'inventaire (points logiques)
pub(in crate::ui) const HOTBAR_SLOT_SIZE: f32 = 40.0;
pub(in crate::ui) const INVENTORY_SLOT_SIZE: f32 = 44.0;
/// Largeur du cadre du héros, entre les deux colonnes de cases d'équipement
pub(in crate::ui) const PORTRAIT_WIDTH: f32 = 112.0;

mod crafting_panel;
mod hud;
mod inventory_ui;
mod menus;
#[cfg(test)]
mod tests;
mod widgets;

pub(crate) use crafting_panel::CraftingPanel;
pub(crate) use hud::WeaponHud;
pub(in crate::ui) use widgets::*;

/// Menu principal lancé avec `--scene-seule` : la scène seule, sans interface
fn scene_only() -> bool {
    static SCENE_ONLY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *SCENE_ONLY.get_or_init(|| std::env::args().any(|a| a == "--scene-seule"))
}
