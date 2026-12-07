//! Catalogue des réglages connus : nom affiché, onglet, section et type.
//!
//! Pour ajouter ou traduire un réglage, ajouter une ligne dans `KNOWN`.
//! Les réglages non listés mais supportés par la caméra sont détectés quand
//! même et affichés dans l'onglet « Avancé », section « Autres réglages ».

use serde::{Deserialize, Serialize};

/// Interface DirectShow qui porte le réglage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
pub enum Source {
    /// IAMVideoProcAmp : traitement de l'image.
    VideoProcAmp,
    /// IAMCameraControl : optique / capteur.
    CameraControl,
}

impl Source {
    pub fn key(self) -> &'static str {
        match self {
            Source::VideoProcAmp => "procamp",
            Source::CameraControl => "camctrl",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tab {
    Image,
    Couleur,
    Avance,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Image, Tab::Couleur, Tab::Avance];
    pub fn title(self) -> &'static str {
        match self {
            Tab::Image => "Image",
            Tab::Couleur => "Couleur",
            Tab::Avance => "Avancé",
        }
    }
}

/// Façon d'afficher le réglage.
#[derive(Debug, Clone, Copy)]
pub enum Kind {
    Slider,
    Toggle,
    Choice(&'static [(i32, &'static str)]),
}

pub struct Known {
    pub source: Source,
    pub id: i32,
    pub label: &'static str,
    pub tab: Tab,
    pub section: &'static str,
    pub kind: Kind,
}

pub const EXTRA_SECTION: &str = "Autres réglages";

const POWERLINE: &[(i32, &str)] = &[(0, "Off"), (1, "50 Hz"), (2, "60 Hz"), (3, "Auto")];

use Kind::*;
use Source::*;
use Tab::*;

/// L'ordre de cette liste est l'ordre d'affichage.
pub const KNOWN: &[Known] = &[
    // Image
    k(VideoProcAmp, 0, "Luminosité", Image, "Lumière", Slider),
    k(VideoProcAmp, 1, "Contraste", Image, "Lumière", Slider),
    k(CameraControl, 4, "Exposition", Image, "Lumière", Slider),
    k(VideoProcAmp, 5, "Gamma", Image, "Lumière", Slider),
    k(VideoProcAmp, 8, "Rétroéclairage", Image, "Lumière", Slider),
    k(VideoProcAmp, 4, "Netteté", Image, "Détail", Slider),
    k(VideoProcAmp, 9, "Gain", Image, "Détail", Slider),
    // Couleur
    k(
        VideoProcAmp,
        7,
        "Balance des blancs",
        Couleur,
        "Couleur",
        Slider,
    ),
    k(VideoProcAmp, 3, "Saturation", Couleur, "Couleur", Slider),
    k(VideoProcAmp, 2, "Teinte", Couleur, "Couleur", Slider),
    k(
        VideoProcAmp,
        6,
        "Couleur activée",
        Couleur,
        "Couleur",
        Toggle,
    ),
    k(
        VideoProcAmp,
        13,
        "Anti-scintillement",
        Couleur,
        "Éclairage",
        Choice(POWERLINE),
    ),
    // Avancé
    k(CameraControl, 6, "Mise au point", Avance, "Optique", Slider),
    k(CameraControl, 3, "Zoom", Avance, "Optique", Slider),
    k(CameraControl, 5, "Iris", Avance, "Optique", Slider),
    k(CameraControl, 18, "Focale", Avance, "Optique", Slider),
    k(CameraControl, 0, "Panoramique", Avance, "Cadrage", Slider),
    k(CameraControl, 1, "Inclinaison", Avance, "Cadrage", Slider),
    k(CameraControl, 2, "Rotation", Avance, "Cadrage", Slider),
    k(
        VideoProcAmp,
        10,
        "Zoom numérique",
        Avance,
        "Cadrage",
        Slider,
    ),
    k(
        VideoProcAmp,
        11,
        "Limite zoom numérique",
        Avance,
        "Cadrage",
        Slider,
    ),
    k(
        CameraControl,
        19,
        "Priorité exposition auto",
        Avance,
        "Capteur",
        Toggle,
    ),
    k(
        CameraControl,
        7,
        "Mode de balayage",
        Avance,
        "Capteur",
        Toggle,
    ),
    k(
        CameraControl,
        8,
        "Obturateur de confidentialité",
        Avance,
        "Capteur",
        Toggle,
    ),
];

const fn k(
    source: Source,
    id: i32,
    label: &'static str,
    tab: Tab,
    section: &'static str,
    kind: Kind,
) -> Known {
    Known {
        source,
        id,
        label,
        tab,
        section,
        kind,
    }
}

/// Identifiants à ne jamais sonder : commandes « relatives » (mouvements
/// ponctuels) ou valeurs composées sans sens pour un curseur.
pub fn is_excluded(source: Source, id: i32) -> bool {
    match source {
        Source::VideoProcAmp => id == 12,
        Source::CameraControl => (9..=17).contains(&id),
    }
}

/// Plage d'identifiants sondés pour découvrir aussi les réglages inconnus.
pub const PROBE_MAX_ID: i32 = 40;

/// Position d'un réglage connu dans `KNOWN` (sert au tri).
pub fn lookup(source: Source, id: i32) -> Option<(usize, &'static Known)> {
    KNOWN
        .iter()
        .enumerate()
        .find(|(_, k)| k.source == source && k.id == id)
}
