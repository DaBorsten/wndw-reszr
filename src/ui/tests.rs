//! Die Oberfläche ohne echtes Fenster bedienen. „Live anwenden“ bleibt aus, damit kein
//! fremdes Fenster bewegt wird.

use gpui::{
    Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext,
    point, px, size,
};

use crate::app::Resizer;
use crate::geometry::{Anchor, EdgeMode, Unit, W, X};
use crate::settings::Settings;
use crate::win::Rect;

fn open(cx: &mut TestAppContext) -> (Entity<Resizer>, &mut VisualTestContext) {
    cx.update(|cx| {
        crate::input::bind_keys(cx);
        super::bind_keys(cx);
    });
    let (app, cx) = cx.add_window_view(|window, cx| Resizer::new(Settings::load(), window, cx));
    // Fokuswechsel meldet GPUI nur im aktiven Fenster.
    cx.update(|window, _| window.activate_window());
    cx.simulate_resize(size(px(1040.0), px(860.0)));
    app.update(cx, |app, cx| {
        app.live = false;
        cx.notify();
    });
    cx.run_until_parked();
    (app, cx)
}

/// Wählt das erste änderbare Fenster. `false` ohne passendes Fenster.
fn select(app: &Entity<Resizer>, cx: &mut VisualTestContext) -> bool {
    let found = app.update(cx, |app, cx| {
        let hwnd = app.windows.iter().find(|w| !w.elevated).map(|w| w.hwnd);
        if let Some(hwnd) = hwnd {
            app.select(hwnd, cx);
            // Feste Ausgangslage: Das echte Fenster kann winzig sein oder über den Rand ragen.
            if let Some(area) = app.area() {
                let (w, h) = (area.w / 2, area.h / 2);
                app.geo.load(Rect { x: area.x + w / 2, y: area.y + h / 2, w, h }, area);
                app.sync_edits(cx);
            }
        }
        hwnd.is_some()
    });
    cx.run_until_parked();
    found
}

fn center(selector: &'static str, cx: &mut VisualTestContext) -> Point<Pixels> {
    cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} fehlt")).center()
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let at = center(selector, cx);
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
}

fn set_unit(app: &Entity<Resizer>, field: usize, unit: Unit, cx: &mut VisualTestContext) {
    app.update(cx, |app, cx| app.set_unit(field, unit, cx));
    cx.run_until_parked();
}

fn value(app: &Entity<Resizer>, field: usize, cx: &mut VisualTestContext) -> f64 {
    app.read_with(cx, |app, _| app.geo.fields[field].value)
}

fn text(app: &Entity<Resizer>, field: usize, cx: &mut VisualTestContext) -> String {
    app.read_with(cx, |app, cx| app.inputs[field].read(cx).text().to_string())
}

#[gpui::test]
fn the_settings_button_opens_the_dialog(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    assert!(cx.debug_bounds("settings").is_none());
    click("settings-button", cx);
    assert!(cx.debug_bounds("settings").is_some());

    // Die Tabulatortaste bleibt im Dialog.
    for _ in 0..12 {
        cx.simulate_keystrokes("tab");
        assert!(cx.update(|window, cx| app.read(cx).dialog_focus.contains_focused(window, cx)));
    }
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!app.read_with(cx, |app, _| app.settings_open), "Esc schließt den Dialog");
}

#[gpui::test]
fn dragging_a_label_changes_its_value_and_escape_puts_it_back(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    if !select(&app, cx) {
        return;
    }
    // In Pixeln, damit der Weg in Punkten der Änderung entspricht.
    set_unit(&app, W, Unit::Px, cx);
    let before = value(&app, W, cx);
    let start = center("scrub-2", cx);
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    // Nach links, damit der Wert in jedem Fall Platz zum Ändern hat.
    for step in 1..=10 {
        let at = start - point(px(step as f32 * 3.0), px(0.0));
        cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
    }
    let dragged = value(&app, W, cx);
    assert!(dragged < before, "Die Breite folgt dem Ziehen: {before} → {dragged}");
    assert_eq!(text(&app, W, cx), format!("{dragged}"), "das Feld zeigt den neuen Wert");

    cx.simulate_keystrokes("escape");
    assert_eq!(value(&app, W, cx), before, "Esc stellt den Anfangswert wieder her");
    assert!(app.read_with(cx, |app, _| app.scrub.is_none()));
}

#[gpui::test]
fn a_typed_value_applies_when_the_field_loses_focus(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    if !select(&app, cx) {
        return;
    }
    set_unit(&app, X, Unit::Percent, cx);
    click("input-0", cx);
    assert!(app.read_with(cx, |app, cx| app.inputs[X].read(cx).focused));
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("50");
    assert_eq!(text(&app, X, cx), "50");
    // Ein Klick auf eine leere Stelle nimmt dem Feld den Fokus.
    cx.simulate_click(point(px(500.0), px(855.0)), Modifiers::none());
    cx.run_until_parked();
    assert!(!app.read_with(cx, |app, cx| app.inputs[X].read(cx).focused));
    // Ein bildschirmfüllendes Fenster lässt keine andere Lage zu; dann gilt deren Grenze.
    let expected = app.read_with(cx, |app, _| {
        let (min, max) = app.geo.bounds(X, app.area().unwrap());
        50.0_f64.max(min).min(max)
    });
    assert_eq!(value(&app, X, cx), expected);
}

#[gpui::test]
fn the_arrow_keys_step_a_focused_value(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    if !select(&app, cx) {
        return;
    }
    // Schmaler geht immer, breiter nicht unbedingt.
    set_unit(&app, W, Unit::Px, cx);
    let before = value(&app, W, cx);
    click("input-2", cx);
    cx.simulate_keystrokes("down");
    assert_eq!(value(&app, W, cx), before - 1.0);
    assert_eq!(text(&app, W, cx), format!("{}", before as i64 - 1));
    assert!(app.read_with(cx, |app, cx| app.inputs[W].read(cx).focused), "das Feld behält den Fokus");
}

#[gpui::test]
fn the_filter_hides_windows_that_do_not_match(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    if app.read_with(cx, |app, _| app.windows.iter().all(|w| w.elevated)) {
        return;
    }
    assert!(cx.debug_bounds("window-row").is_some());
    let search = app.read_with(cx, |app, cx| app.search.read(cx).focus.clone());
    cx.update(|window, cx| window.focus(&search, cx));
    cx.simulate_input("\u{1F50D} kein Fenster heißt so");
    cx.run_until_parked();
    assert!(cx.debug_bounds("window-row").is_none());
}

#[gpui::test]
fn ctrl_edits_the_search_word_by_word(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    let search = app.read_with(cx, |app, _| app.search.clone());
    let focus = search.read_with(cx, |search, _| search.focus.clone());
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("eins zwei  für vier");
    for (keys, expected) in [
        ("ctrl-backspace", "eins zwei  für "),
        ("ctrl-left ctrl-left ctrl-delete", "eins für "),
        ("home ctrl-right ctrl-delete", "eins "),
        ("ctrl-shift-left delete", ""),
        ("ctrl-left ctrl-right ctrl-delete ctrl-backspace", ""),
    ] {
        cx.simulate_keystrokes(keys);
        assert_eq!(search.read_with(cx, |search, _| search.text().to_string()), expected, "{keys}");
    }
    cx.simulate_input("a b");
    cx.simulate_keystrokes("home ctrl-shift-right delete");
    assert_eq!(search.read_with(cx, |search, _| search.text().to_string()), "b");
}

#[gpui::test]
fn the_apply_button_only_shows_without_live_mode(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    if !select(&app, cx) {
        return;
    }
    assert!(cx.debug_bounds("apply").is_some());
    app.update(cx, |app, cx| {
        app.live = true;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("apply").is_none());
}

#[gpui::test]
fn escape_also_restores_a_position_shifted_by_dragging(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    if !select(&app, cx) {
        return;
    }
    app.update(cx, |app, cx| {
        let area = app.area().unwrap();
        app.geo.anchor = Anchor::TopLeft;
        app.geo.edge_mode = EdgeMode::Push;
        let before = Rect { x: area.x + area.w - 400, y: area.y, w: 400, h: 300 };
        app.geo.load(before, area);
        app.start_scrub(W, point(px(0.0), px(0.0)), cx);
        app.drag_scrub(point(px(200.0), px(0.0)), false, 1.0, cx);
        assert_ne!(app.geo.target_rect(area).x, before.x, "das Fenster weicht aus");
        app.cancel_scrub(cx);
        assert_eq!(app.geo.target_rect(area), before);
    });
}

#[gpui::test]
fn a_focused_field_without_typing_follows_the_window(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    if !select(&app, cx) {
        return;
    }
    let area = app.read_with(cx, |app, _| app.area().unwrap());
    let moved = Rect { x: area.x + 300, y: area.y, w: 400, h: 300 };
    app.update(cx, |app, cx| {
        app.geo.anchor = Anchor::TopLeft;
        app.geo.load(Rect { x: area.x + 100, ..moved }, area);
        app.sync_edits(cx);
    });
    click("input-0", cx);
    // Wie `follow`, wenn sich das Fenster von selbst bewegt.
    app.update(cx, |app, cx| {
        app.geo.set_target(moved, area);
        app.sync_edits(cx);
    });
    cx.simulate_click(point(px(500.0), px(855.0)), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(app.read_with(cx, |app, _| app.geo.target_rect(area)), moved);
}

#[gpui::test]
fn dragging_ends_when_the_release_got_lost(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    if !select(&app, cx) {
        return;
    }
    let start = center("scrub-2", cx);
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    assert!(app.read_with(cx, |app, _| app.scrub.is_some()));
    let before = value(&app, W, cx);
    cx.simulate_mouse_move(start - point(px(30.0), px(0.0)), None, Modifiers::none());
    assert!(app.read_with(cx, |app, _| app.scrub.is_none()));
    assert_eq!(value(&app, W, cx), before);
}
