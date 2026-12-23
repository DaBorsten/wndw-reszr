//! Zielposition und -größe in Pixeln oder Prozent des Arbeitsbereichs, ohne Oberfläche.

use std::ops::RangeInclusive;

use crate::win::Rect;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Unit {
    Px,
    Percent,
}

/// Ein Eingabewert, entweder in Pixeln oder in Prozent des Monitor-Arbeitsbereichs.
#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub value: f64,
    pub unit: Unit,
}

impl Field {
    pub fn px(value: f64) -> Self {
        Self { value, unit: Unit::Px }
    }

    pub fn percent(value: f64) -> Self {
        Self { value, unit: Unit::Percent }
    }

    /// `origin` ist der Anfang des Arbeitsbereichs auf dieser Achse (für Größen 0),
    /// `extent` dessen Länge.
    pub fn to_px(self, origin: i32, extent: i32) -> i32 {
        match self.unit {
            Unit::Px => self.value.round() as i32,
            Unit::Percent => origin + (extent as f64 * self.value / 100.0).round() as i32,
        }
    }

    pub fn set_px(&mut self, px: i32, origin: i32, extent: i32) {
        self.value = self.value_of(px, origin, extent);
    }

    /// Der Wert in der Einheit des Felds, der `px` Pixeln entspricht.
    pub fn value_of(self, px: i32, origin: i32, extent: i32) -> f64 {
        match self.unit {
            Unit::Px => px as f64,
            Unit::Percent => (px - origin) as f64 / extent.max(1) as f64 * 100.0,
        }
    }

    pub fn set_unit(&mut self, unit: Unit, origin: i32, extent: i32) {
        let px = self.to_px(origin, extent);
        self.unit = unit;
        self.set_px(px, origin, extent);
    }

    /// Wie das Feld den Wert zeigt: Pixel ganzzahlig, Prozent mit bis zu zwei Nachkommastellen.
    pub fn text(self) -> String {
        match self.unit {
            Unit::Px => format!("{}", self.value.round() as i64),
            Unit::Percent => {
                let s = format!("{:.2}", self.value);
                s.trim_end_matches('0').trim_end_matches('.').to_owned()
            }
        }
    }

    /// Liest eine Eingabe wie „800“, „12,5 %“ oder „640px“. Die Einheit bleibt die des Felds.
    pub fn parse(text: &str) -> Option<f64> {
        let cleaned: String = text
            .trim()
            .trim_end_matches(['%', ' '])
            .trim_end_matches("px")
            .trim()
            .replace(',', ".");
        cleaned.parse::<f64>().ok().filter(|v| v.is_finite())
    }
}

/// Punkt des Fensters, auf den sich X und Y beziehen.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Anchor {
    TopLeft,
    Center,
}

impl Anchor {
    /// Abstand des Bezugspunkts von der linken bzw. oberen Fensterkante.
    pub fn offset(self, size: i32) -> i32 {
        match self {
            Anchor::TopLeft => 0,
            Anchor::Center => size / 2,
        }
    }

    /// Größte Fenstergröße, bei der das Fenster im Arbeitsbereich bleibt, wenn der
    /// Bezugspunkt auf `pos` stehen bleibt.
    pub fn max_size(self, pos: i32, origin: i32, extent: i32) -> i32 {
        let end = origin + extent;
        let max = match self {
            Anchor::TopLeft => end - pos,
            // Bei ungerader Größe liegt der überzählige Pixel rechts bzw. unten.
            Anchor::Center => (2 * (pos - origin) + 1).min(2 * (end - pos)),
        };
        max.min(extent).max(1)
    }
}

/// Was passiert, wenn das Fenster beim Vergrößern den Rand des Arbeitsbereichs erreicht.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum EdgeMode {
    /// Breite und Höhe wachsen nicht weiter, die Position bleibt.
    Stop,
    /// Die Position rückt nach, bis das Fenster den Arbeitsbereich ausfüllt.
    Push,
}

/// Die vier Felder in der Reihenfolge X, Y, Breite, Höhe.
pub const X: usize = 0;
pub const Y: usize = 1;
pub const W: usize = 2;
pub const H: usize = 3;

pub struct Geometry {
    pub fields: [Field; 4],
    pub anchor: Anchor,
    pub edge_mode: EdgeMode,
}

impl Default for Geometry {
    fn default() -> Self {
        Self {
            fields: [Field::px(0.0), Field::px(0.0), Field::px(800.0), Field::px(600.0)],
            anchor: Anchor::Center,
            edge_mode: EdgeMode::Stop,
        }
    }
}

/// Anfang und Länge des Arbeitsbereichs auf der Achse eines Felds; Größen zählen ab 0.
pub fn axis(field: usize, area: Rect) -> (i32, i32) {
    match field {
        X => (area.x, area.w),
        Y => (area.y, area.h),
        W => (0, area.w),
        _ => (0, area.h),
    }
}

impl Geometry {
    pub fn target_rect(&self, area: Rect) -> Rect {
        let [x, y, w, h] = self.fields;
        let w = w.to_px(0, area.w).max(1);
        let h = h.to_px(0, area.h).max(1);
        Rect {
            x: x.to_px(area.x, area.w) - self.anchor.offset(w),
            y: y.to_px(area.y, area.h) - self.anchor.offset(h),
            w,
            h,
        }
    }

    /// Übernimmt eine Fensterlage in alle Felder (Einheiten bleiben).
    pub fn load(&mut self, rect: Rect, area: Rect) {
        self.fields[W].set_px(rect.w, 0, area.w);
        self.fields[H].set_px(rect.h, 0, area.h);
        self.set_position(rect, area);
    }

    /// Schreibt die Position von `rect` in die X/Y-Felder, bezogen auf den Bezugspunkt.
    pub fn set_position(&mut self, rect: Rect, area: Rect) {
        self.fields[X].set_px(rect.x + self.anchor.offset(rect.w), area.x, area.w);
        self.fields[Y].set_px(rect.y + self.anchor.offset(rect.h), area.y, area.h);
    }

    /// Verkleinert und verschiebt das Ziel so, dass es vollständig im Arbeitsbereich liegt.
    pub fn clamp_to_area(&mut self, area: Rect) {
        let target = self.target_rect(area);
        let w = target.w.min(area.w);
        let h = target.h.min(area.h);
        let x = target.x.clamp(area.x, area.x + area.w - w);
        let y = target.y.clamp(area.y, area.y + area.h - h);
        self.set_target(Rect { x, y, w, h }, area);
    }

    /// Macht `rect` zum Ziel. Felder, die schon passen, bleiben unangetastet: Das
    /// Zurückschreiben würde Prozentwerte durch die Pixelrundung verändern.
    pub fn set_target(&mut self, rect: Rect, area: Rect) {
        let target = self.target_rect(area);
        if rect.w != target.w {
            self.fields[W].set_px(rect.w, 0, area.w);
        }
        if rect.h != target.h {
            self.fields[H].set_px(rect.h, 0, area.h);
        }
        if rect.x != target.x || rect.w != target.w {
            self.fields[X].set_px(rect.x + self.anchor.offset(rect.w), area.x, area.w);
        }
        if rect.y != target.y || rect.h != target.h {
            self.fields[Y].set_px(rect.y + self.anchor.offset(rect.h), area.y, area.h);
        }
    }

    /// Wechselt den Bezugspunkt und rechnet X/Y um, sodass das Ziel gleich bleibt.
    pub fn set_anchor(&mut self, anchor: Anchor, area: Rect) {
        let target = self.target_rect(area);
        self.anchor = anchor;
        self.set_position(target, area);
    }

    /// Setzt alle Felder auf Prozentwerte des Arbeitsbereichs.
    pub fn preset(&mut self, area: Rect, [x, y, w, h]: [f64; 4]) {
        self.fields[W] = Field::percent(w);
        self.fields[H] = Field::percent(h);
        self.fields[X].unit = Unit::Percent;
        self.fields[Y].unit = Unit::Percent;
        let target = Rect {
            x: Field::percent(x).to_px(area.x, area.w),
            y: Field::percent(y).to_px(area.y, area.h),
            ..self.target_rect(area)
        };
        self.set_position(target, area);
    }

    /// Zentriert das Ziel im Arbeitsbereich, die Größe bleibt.
    pub fn center(&mut self, area: Rect) {
        let target = self.target_rect(area);
        let centered = Rect {
            x: area.x + (area.w - target.w) / 2,
            y: area.y + (area.h - target.h) / 2,
            ..target
        };
        self.set_position(centered, area);
    }

    /// Zulässige Werte je Feld in Pixeln, sodass das Fenster im Arbeitsbereich bleibt.
    /// X und Y enden dort, wo das Fenster bei unveränderter Größe den Rand erreicht.
    pub fn limits(&self, area: Rect) -> [RangeInclusive<i32>; 4] {
        let target = self.target_rect(area);
        let (w, h) = (target.w.min(area.w), target.h.min(area.h));
        let x_min = area.x + self.anchor.offset(w);
        let y_min = area.y + self.anchor.offset(h);
        let (w_max, h_max) = match self.edge_mode {
            EdgeMode::Stop => (
                self.anchor.max_size(self.fields[X].to_px(area.x, area.w), area.x, area.w),
                self.anchor.max_size(self.fields[Y].to_px(area.y, area.h), area.y, area.h),
            ),
            EdgeMode::Push => (area.w.max(1), area.h.max(1)),
        };
        [
            x_min..=x_min + area.w - w,
            y_min..=y_min + area.h - h,
            1..=w_max,
            1..=h_max,
        ]
    }

    /// Grenzen eines Felds in seiner eigenen Einheit.
    pub fn bounds(&self, field: usize, area: Rect) -> (f64, f64) {
        let range = self.limits(area)[field].clone();
        let (origin, extent) = axis(field, area);
        let f = self.fields[field];
        (f.value_of(*range.start(), origin, extent), f.value_of(*range.end(), origin, extent))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect { x: 0, y: 0, w: 1920, h: 1040 };

    #[test]
    fn the_left_half_preset_fills_the_left_half() {
        let mut g = Geometry::default();
        g.preset(AREA, [0.0, 0.0, 50.0, 100.0]);
        assert_eq!(g.target_rect(AREA), Rect { x: 0, y: 0, w: 960, h: 1040 });
    }

    #[test]
    fn switching_the_anchor_keeps_the_target() {
        let mut g = Geometry::default();
        let before = g.target_rect(AREA);
        g.set_anchor(Anchor::TopLeft, AREA);
        assert_eq!(g.target_rect(AREA), before);
    }

    #[test]
    fn clamping_pulls_an_oversized_window_inside() {
        let mut g = Geometry {
            anchor: Anchor::TopLeft,
            fields: [Field::px(1500.0), Field::px(-20.0), Field::px(800.0), Field::px(2000.0)],
            ..Default::default()
        };
        g.clamp_to_area(AREA);
        assert_eq!(g.target_rect(AREA), Rect { x: 1120, y: 0, w: 800, h: 1040 });
    }

    #[test]
    fn input_parses_with_comma_and_unit() {
        assert_eq!(Field::parse("12,5 %"), Some(12.5));
        assert_eq!(Field::parse(" 640px "), Some(640.0));
        assert_eq!(Field::parse("abc"), None);
        assert_eq!(Field::percent(33.333).text(), "33.33");
        assert_eq!(Field::percent(50.0).text(), "50");
    }
}
