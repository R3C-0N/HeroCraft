//! Temps qu'il fait, en un mot : partagé par le protocole (temps imposé par `/weather`) et la
//! météo du crate `herocraft_world`.

use serde::{Deserialize, Serialize};

/// Temps qu'il fait, tel que choisi à la main (commande `/weather`) : il s'impose partout
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WeatherKind {
    /// Ciel dégagé
    Clear,
    /// Ciel couvert, sans pluie
    Cloudy,
    Rain,
    /// Pluie d'orage, éclairs et tonnerre
    Storm,
    Snow,
    /// Brouillard : la vue se ferme dans une brume laiteuse
    Fog,
    /// Tempête de sable : vent violent chargé de sable, ciel orangé
    Sandstorm,
    /// Blizzard : neige poussée par un vent violent, vue blanche
    Blizzard,
}

impl WeatherKind {
    pub const ALL: [WeatherKind; 8] = [
        WeatherKind::Clear,
        WeatherKind::Cloudy,
        WeatherKind::Rain,
        WeatherKind::Storm,
        WeatherKind::Snow,
        WeatherKind::Fog,
        WeatherKind::Sandstorm,
        WeatherKind::Blizzard,
    ];

    pub fn name(self) -> &'static str {
        match self {
            WeatherKind::Clear => "Beau temps",
            WeatherKind::Cloudy => "Couvert",
            WeatherKind::Rain => "Pluie",
            WeatherKind::Storm => "Orage",
            WeatherKind::Snow => "Neige",
            WeatherKind::Fog => "Brouillard",
            WeatherKind::Sandstorm => "Tempête de sable",
            WeatherKind::Blizzard => "Blizzard",
        }
    }

    /// Mot de la commande `/weather` (`clear`, `cloudy`, `rain`, `storm`, `snow`, `fog`,
    /// `sandstorm`, `blizzard`, ou en français)
    pub fn parse(name: &str) -> Option<WeatherKind> {
        match name.to_lowercase().as_str() {
            "clair" | "beau" | "soleil" | "clear" | "sun" => Some(WeatherKind::Clear),
            "couvert" | "nuages" | "cloudy" | "clouds" => Some(WeatherKind::Cloudy),
            "pluie" | "rain" => Some(WeatherKind::Rain),
            "orage" | "storm" | "thunder" => Some(WeatherKind::Storm),
            "neige" | "snow" => Some(WeatherKind::Snow),
            "brouillard" | "brume" | "fog" | "mist" => Some(WeatherKind::Fog),
            "sable" | "tempete" | "tempête" | "sandstorm" | "sand" => Some(WeatherKind::Sandstorm),
            "blizzard" => Some(WeatherKind::Blizzard),
            _ => None,
        }
    }

    /// Mot de la commande `/weather`
    pub fn command_word(self) -> &'static str {
        match self {
            WeatherKind::Clear => "clear",
            WeatherKind::Cloudy => "cloudy",
            WeatherKind::Rain => "rain",
            WeatherKind::Storm => "storm",
            WeatherKind::Snow => "snow",
            WeatherKind::Fog => "fog",
            WeatherKind::Sandstorm => "sandstorm",
            WeatherKind::Blizzard => "blizzard",
        }
    }
}
