//! Farben und Schriften der Oberfläche.

use std::borrow::Cow;

use gpui::{App, BoxShadow, FontWeight, Hsla, Styled, hsla, px, relative, rgb};

/// Farben der Oberfläche für ein Design.
pub struct Palette {
    /// Fenstergrund, auf dem auch die Fensterliste liegt.
    pub bg: Hsla,
    /// Die schwebende Fläche des Editors.
    pub panel: Hsla,
    /// Deckkraft von Grund und Editorfläche über Acryl, dieselbe wie bei Arke.
    pub bg_alpha: f32,
    pub panel_alpha: f32,
    /// Vertiefte Felder innerhalb der Fläche: Vorschau, Werte.
    pub field: Hsla,
    /// Umschalter, Marken und anderes, das sich vom Grund abhebt.
    pub control: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    pub border: Hsla,
    pub border_strong: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    /// Überschriften in Großbuchstaben und Nebensächliches.
    pub faint: Hsla,
    pub accent: Hsla,
    pub accent_soft: Hsla,
    pub success: Hsla,
    pub error: Hsla,
    pub shadow: Hsla,
    /// Grund des Dialogs und der Tooltips, immer deckend.
    pub layer: Hsla,
}

/// Rahmen, Felder und Hover sind durchscheinende Textfarbe, damit sie auf Acryl nicht wie
/// aufgeklebt wirken.
pub fn palette(dark: bool) -> Palette {
    let c = |hex: u32| Hsla::from(rgb(hex));
    if dark {
        let text = c(0xE9EBEF);
        Palette {
            bg: c(0x0E1013),
            panel: c(0x1E1E1F),
            bg_alpha: 0.60,
            panel_alpha: 0.68,
            field: hsla(0.0, 0.0, 0.0, 0.22),
            control: text.opacity(0.09),
            hover: text.opacity(0.06),
            pressed: text.opacity(0.10),
            border: text.opacity(0.10),
            border_strong: text.opacity(0.24),
            text,
            muted: c(0xA6ACB8),
            faint: c(0x8C94A2),
            accent: c(0x5B93FF),
            accent_soft: c(0x5B93FF).opacity(0.18),
            success: c(0x4AD080),
            error: c(0xFF7B7B),
            shadow: hsla(0.0, 0.0, 0.0, 0.30),
            layer: c(0x242426),
        }
    } else {
        let text = c(0x15181E);
        Palette {
            bg: c(0xECEEF2),
            panel: c(0xFFFFFF),
            bg_alpha: 0.48,
            panel_alpha: 0.83,
            field: text.opacity(0.03),
            control: text.opacity(0.07),
            hover: text.opacity(0.05),
            pressed: text.opacity(0.09),
            border: text.opacity(0.10),
            border_strong: text.opacity(0.24),
            text,
            muted: c(0x4A515D),
            faint: c(0x5F6673),
            accent: c(0x2F6FEB),
            accent_soft: c(0x2F6FEB).opacity(0.12),
            success: c(0x1F9D55),
            error: c(0xC42B30),
            shadow: hsla(0.0, 0.0, 0.0, 0.12),
            layer: c(0xFAFAFA),
        }
    }
}

pub fn shadow(y: f32, blur: f32, color: Hsla) -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.0), px(y), color).blur_radius(px(blur))]
}

/// Größe und Stärke einer Schrift.
#[derive(Clone, Copy)]
pub struct Type(pub f32, pub f32);

pub const BODY: Type = Type(14.0, 400.0);
pub const SMALL: Type = Type(12.0, 400.0);
pub const SMALL_STRONG: Type = Type(12.0, 600.0);
pub const LABEL: Type = Type(14.0, 400.0);
pub const LABEL_STRONG: Type = Type(14.0, 600.0);
/// Kleine Überschrift, wird in Großbuchstaben gesetzt.
pub const CAPTION: Type = Type(12.0, 600.0);
pub const TITLE: Type = Type(20.0, 600.0);
pub const NUMBER: Type = Type(24.0, 500.0);

pub trait TypeExt: Styled {
    fn ty(self, Type(size, weight): Type) -> Self {
        self.text_size(px(size)).font_weight(FontWeight(weight)).line_height(relative(1.3))
    }
}

impl<T: Styled> TypeExt for T {}

pub const FONT: &str = "Inter";

pub fn load_fonts(cx: &App) {
    let fonts: [&'static [u8]; 3] = [
        include_bytes!("../assets/fonts/Inter-Regular.ttf"),
        include_bytes!("../assets/fonts/Inter-Medium.ttf"),
        include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    ];
    // Schlägt das fehl, nimmt GPUI die Systemschrift.
    let _ = cx.text_system().add_fonts(fonts.map(Cow::Borrowed).to_vec());
}
