//! Die Oberfläche: Fensterliste links auf dem Acryl, der Editor als schwebende Fläche rechts,
//! Einstellungen als Dialog.

use gpui::{
    AnimationExt, AnyElement, AnyView, App, Context, CursorStyle, Div, ElementId, Empty, Font, FontFallbacks,
    Hsla, KeyBinding, KeyDownEvent, MouseButton, MouseMoveEvent, Render, Role, ScrollHandle,
    SharedString, SpringAnimation, SpringConfig, Stateful, TextRun, Toggled, Window, WindowControlArea, actions, div,
    font, img, prelude::*, px, relative,
};
use windows::Win32::Foundation::HWND;

use crate::app::{Resizer, SIDEBAR_DEFAULT_WIDTH, SIDEBAR_MIN_WIDTH, Status};
use crate::geometry::{Anchor, EdgeMode, Geometry, H, Unit, W, X, Y};
use crate::i18n::{Lang, Texts};
use crate::settings::ThemePreference;
use crate::theme::{self, FONT, Palette, Type, TypeExt, shadow};
use crate::win::{self, Rect as WinRect, WindowInfo};
use crate::{acrylic, input};

/// Abstand der Editorfläche zum Fensterrand; die Lücke links davon ist der Ziehgriff.
const GUTTER: f32 = 12.0;
/// Höhe der Titelleiste.
pub const TITLEBAR: f32 = 40.0;
/// Rand innerhalb der Editorfläche.
const PADDING: f32 = 24.0;

/// Kurz und ohne Überschwingen.
const SNAPPY: SpringConfig = SpringConfig::new(1600.0, 80.0, 1.0);

actions!(ui, [FocusNext, FocusPrevious]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", FocusNext, None),
        KeyBinding::new("shift-tab", FocusPrevious, None),
    ]);
}

/// Zieht den Griff zwischen Fensterliste und Editor.
struct Grip;

impl Render for Resizer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = theme::palette(self.dark(window));
        let t = self.settings.language.texts();
        // Die Seitenleiste lässt dem Editor immer seine Mindestbreite.
        let width = f32::from(window.viewport_size().width);
        let sidebar_width = self.sidebar_width.clamp(SIDEBAR_MIN_WIDTH, Self::sidebar_max(width));
        let editor_width = width - sidebar_width - 2.0 * GUTTER;
        let ground = c.bg.opacity(if self.acrylic { c.bg_alpha } else { 1.0 });

        div()
            .id("root")
            .track_focus(&self.focus)
            .size_full()
            .font_family(FONT)
            .text_color(c.text)
            .ty(theme::LABEL)
            .cursor(if self.scrub.is_some() { CursorStyle::ResizeColumn } else { CursorStyle::Arrow })
            .on_action(cx.listener(|this, _: &FocusNext, window, cx| {
                this.move_focus(Window::focus_next, window, cx)
            }))
            .on_action(cx.listener(|this, _: &FocusPrevious, window, cx| {
                this.move_focus(Window::focus_prev, window, cx)
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    if this.scrub.is_some() {
                        this.cancel_scrub(cx);
                    } else if this.settings_open {
                        this.close_settings(window, cx);
                    }
                }
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if this.scrub.is_some() {
                    // Das Loslassen kann verloren gehen, etwa bei Alt+Tab.
                    if event.pressed_button != Some(MouseButton::Left) {
                        return this.end_scrub(cx);
                    }
                    let scale = window.scale_factor();
                    this.drag_scrub(event.position, event.modifiers.shift, scale, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_scrub(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_scrub(cx)))
            .on_drag_move::<Grip>(cx.listener(|this, event: &gpui::DragMoveEvent<Grip>, window, cx| {
                let max = Self::sidebar_max(f32::from(window.viewport_size().width));
                let x = f32::from(event.event.position.x) - GUTTER / 2.0;
                this.sidebar_width = x.clamp(SIDEBAR_MIN_WIDTH, max);
                cx.notify();
            }))
            .child(acrylic::layer(ground))
            .child(
                div()
                    .absolute()
                    .size_full()
                    .pt(px(TITLEBAR))
                    .flex()
                    .child(self.sidebar(&c, t, sidebar_width, window, cx))
                    .child(
                        div()
                            .id("sidebar-grip")
                            .flex_none()
                            .w(px(GUTTER))
                            .h_full()
                            .cursor(CursorStyle::ResizeColumn)
                            .on_drag(Grip, |_, _, _, cx| cx.new(|_| Empty))
                            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                                if event.click_count() == 2 {
                                    this.sidebar_width = SIDEBAR_DEFAULT_WIDTH;
                                    cx.notify();
                                }
                            })),
                    )
                    .child(self.editor(&c, t, editor_width, window, cx)),
            )
            .when(self.settings_open, |el| el.child(self.settings_dialog(&c, t, window, cx)))
            // Zuletzt, damit das Fenster auch mit offenem Dialog beweglich bleibt.
            .child(titlebar(&c, t, window))
    }
}

// ---------------------------------------------------------------------------------------------
// Bausteine

struct Tooltip {
    text: SharedString,
    dark: bool,
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = theme::palette(self.dark);
        div()
            .max_w(px(320.0))
            .px(px(12.0))
            .py(px(8.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(c.border)
            .bg(c.layer)
            .shadow(shadow(4.0, 8.0, c.shadow))
            .font_family(FONT)
            .text_color(c.text)
            .ty(theme::SMALL)
            .child(self.text.clone())
    }
}

fn tooltip(
    text: impl Into<SharedString>,
    dark: bool,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tooltip { text: text.clone(), dark }).into()
}

/// Fläche, die auf Klick, Eingabe- und Leertaste reagiert, mit Rahmen bei Tastaturfokus.
fn clickable(id: impl Into<ElementId>, role: Role, label: impl Into<SharedString>, c: &Palette) -> Stateful<Div> {
    let accent = c.accent;
    div()
        .id(id)
        .role(role)
        .aria_label(label)
        .focusable()
        .tab_stop(true)
        .flex()
        .flex_none()
        .items_center()
        .cursor_pointer()
        .focus_visible(move |s| s.border_2().border_color(accent))
}

/// Knopf ohne Fläche, die erst unter dem Zeiger erscheint.
fn ghost(id: impl Into<ElementId>, label: impl Into<SharedString>, c: &Palette) -> Stateful<Div> {
    let (hover, pressed) = (c.hover, c.pressed);
    clickable(id, Role::Button, label, c)
        .justify_center()
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(pressed))
}

/// Kleine Überschrift in Großbuchstaben.
fn caption(label: &str, color: Hsla) -> Div {
    div().ty(theme::CAPTION).text_color(color).child(label.to_uppercase())
}

/// Symbol aus der Symbolschrift von Windows 11, auf Windows 10 aus deren Vorgänger.
fn icon(glyph: &'static str, size: f32, color: Hsla) -> Div {
    div()
        .flex_none()
        .font(Font {
            fallbacks: Some(FontFallbacks::from_fonts(vec!["Segoe MDL2 Assets".to_owned()])),
            ..font("Segoe Fluent Icons")
        })
        .text_size(px(size))
        .line_height(relative(1.0))
        .text_color(color)
        .child(glyph)
}

const ICON_SEARCH: &str = "\u{E721}";
const ICON_CLOSE: &str = "\u{E711}";
const ICON_LOCK: &str = "\u{E72E}";
const ICON_LEFT: &str = "\u{E973}";
const ICON_RIGHT: &str = "\u{E974}";
const ICON_SETTINGS: &str = "\u{E713}";
const ICON_MINIMIZE: &str = "\u{E921}";
const ICON_MAXIMIZE: &str = "\u{E922}";
const ICON_RESTORE: &str = "\u{E923}";
const ICON_CLOSE_WINDOW: &str = "\u{E8BB}";

/// Ein Punkt mit einem schwachen Ring derselben Farbe.
fn dot(color: Hsla) -> Div {
    div()
        .flex_none()
        .size(px(14.0))
        .rounded_full()
        .bg(color.opacity(0.18))
        .flex()
        .items_center()
        .justify_center()
        .child(div().size(px(8.0)).rounded_full().bg(color))
}

/// Breite von `text` in einer Zeile.
fn text_width(text: &str, Type(size, weight): Type, window: &Window) -> f32 {
    let run = TextRun {
        len: text.len(),
        font: Font { weight: gpui::FontWeight(weight), ..font(FONT) },
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    // Eine Zeile verträgt keinen Umbruch.
    let text = text.replace(['\r', '\n'], " ");
    window.text_system().shape_line(text.into(), px(size), &[run], None).width.into()
}

/// Zeigt am rechten Rand, wo eine Scrollfläche steht. Nur, wenn es etwas zu scrollen gibt.
fn scroll_thumb(scroll: &ScrollHandle, c: &Palette) -> Option<Div> {
    let view = f32::from(scroll.bounds().size.height);
    let hidden = f32::from(scroll.max_offset().y);
    if hidden < 1.0 {
        return None;
    }
    let height = (view * view / (view + hidden)).max(24.0);
    let progress = (-f32::from(scroll.offset().y) / hidden).clamp(0.0, 1.0);
    Some(
        div()
            .absolute()
            .right(px(2.0))
            .top(px(progress * (view - height)))
            .w(px(4.0))
            .h(px(height))
            .rounded_full()
            .bg(c.border_strong),
    )
}

/// Umschalter mit genau einer aktiven Option und gleich breiten Segmenten.
#[allow(clippy::too_many_arguments)]
fn segmented(
    id: &'static str,
    label: &'static str,
    labels: &[&'static str],
    selected: usize,
    c: &Palette,
    window: &Window,
    cx: &mut Context<Resizer>,
    pick: fn(&mut Resizer, usize, &mut Window, &mut Context<Resizer>),
) -> Stateful<Div> {
    let widest = labels.iter().map(|l| text_width(l, theme::LABEL, window)).fold(0.0, f32::max);
    let segment = widest.ceil() + 32.0;
    let indicator = div()
        .absolute()
        .top(px(3.0))
        .bottom(px(3.0))
        .w(px(segment))
        .rounded(px(5.0))
        .bg(c.panel)
        .with_spring(
            (id, labels.len()),
            SpringAnimation::new(SNAPPY).to(px(3.0 + selected as f32 * segment)),
            |el, x| el.left(x),
        );
    div()
        .id(id)
        .role(Role::RadioGroup)
        .aria_label(label)
        .relative()
        .flex()
        .flex_none()
        .h(px(34.0))
        .p(px(3.0))
        .rounded(px(8.0))
        .bg(c.control)
        .child(indicator)
        .children(labels.iter().enumerate().map(|(i, &text)| {
            let on = i == selected;
            let hover = c.text;
            clickable((id, i), Role::RadioButton, text, c)
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .justify_center()
                .w(px(segment))
                .h_full()
                .rounded(px(5.0))
                .text_color(if on { c.text } else { c.muted })
                .hover(move |s| s.text_color(hover))
                .on_click(cx.listener(move |this, _, window, cx| pick(this, i, window, cx)))
                .child(text)
        }))
}

impl Resizer {
    /// Nächstes Element mit der Tabulatortaste; ein offener Dialog hält den Fokus bei sich.
    fn move_focus(&mut self, step: fn(&mut Window, &mut App), window: &mut Window, cx: &mut Context<Self>) {
        step(window, cx);
        if self.settings_open {
            let first = window.focused(cx);
            while !self.dialog_focus.contains_focused(window, cx) {
                step(window, cx);
                if window.focused(cx) == first {
                    break;
                }
            }
        }
    }

    fn end_scrub(&mut self, cx: &mut Context<Self>) {
        if self.scrub.take().is_some() {
            cx.notify();
        }
    }

    // -----------------------------------------------------------------------------------------
    // Fensterliste

    fn sidebar(&self, c: &Palette, t: &'static Texts, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let filter = self.search.read(cx).text().to_lowercase();
        let visible: Vec<&WindowInfo> =
            self.windows.iter().filter(|w| w.title.to_lowercase().contains(&filter)).collect();
        let count = visible.len();
        let rows: Vec<AnyElement> = visible
            .into_iter()
            .enumerate()
            .map(|(i, info)| self.window_row(i, info, c, t, width - GUTTER, window, cx))
            .collect();

        div()
            .flex_none()
            .w(px(width))
            .h_full()
            .pl(px(GUTTER))
            .pb(px(GUTTER))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .flex_none()
                    .h(px(32.0))
                    .pl(px(4.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(caption(t.windows, c.faint))
                    .child(
                        div()
                            .min_w(px(22.0))
                            .h(px(22.0))
                            .px(px(7.0))
                            .rounded_full()
                            .bg(c.control)
                            .flex()
                            .items_center()
                            .justify_center()
                            .ty(theme::SMALL_STRONG)
                            .text_color(c.muted)
                            .child(count.to_string()),
                    )
                    .child(div().flex_1())
                    .child(
                        ghost("refresh", t.refresh, c)
                            .h(px(32.0))
                            .px(px(12.0))
                            .rounded(px(6.0))
                            .ty(theme::SMALL)
                            .text_color(c.muted)
                            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)))
                            .child(t.refresh),
                    ),
            )
            .child(self.search_field(c, t, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("window-list")
                            .role(Role::List)
                            .aria_label(t.windows)
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.list_scroll)
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .children(rows)
                            .when(count == 0, |el| {
                                el.child(
                                    div().pt(px(12.0)).pl(px(10.0)).text_color(c.faint).child(t.no_windows),
                                )
                            }),
                    )
                    .children(scroll_thumb(&self.list_scroll, c)),
            )
            .child(
                ghost("settings-button", t.settings, c)
                    .justify_start()
                    .h(px(40.0))
                    .px(px(12.0))
                    .gap(px(12.0))
                    .rounded(px(8.0))
                    .text_color(c.muted)
                    .debug_selector(|| "settings-button".into())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.settings_open = true;
                        window.focus(&this.dialog_focus, cx);
                        cx.notify();
                    }))
                    .child(icon(ICON_SETTINGS, 16.0, c.muted))
                    .child(t.settings),
            )
    }

    /// Suchfeld der Fensterliste mit Lupe und Löschknopf.
    fn search_field(&self, c: &Palette, t: &'static Texts, cx: &mut Context<Self>) -> Div {
        let search = self.search.read(cx);
        div()
            .flex_none()
            .h(px(36.0))
            .pl(px(12.0))
            .flex()
            .items_center()
            .gap(px(10.0))
            .rounded(px(6.0))
            .bg(c.control)
            .border_1()
            .border_color(if search.focused { c.accent } else { c.border })
            .child(icon(ICON_SEARCH, 14.0, c.muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(input::view(&self.search, "search", t.search_hint, t.search_hint, c, cx)),
            )
            .when(!search.text().is_empty(), |el| {
                el.child(
                    ghost("search-clear", t.search_clear, c)
                        .size(px(32.0))
                        .rounded(px(6.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.search.update(cx, |search, cx| search.set_text("", cx));
                            cx.notify();
                        }))
                        .child(icon(ICON_CLOSE, 10.0, c.muted)),
                )
            })
    }

    /// Eintrag der Fensterliste. Der ausgewählte hebt sich wie die Editorfläche vom Grund ab,
    /// ein gesperrter ist ausgegraut und nicht anklickbar.
    #[allow(clippy::too_many_arguments)]
    fn window_row(
        &self,
        index: usize,
        info: &WindowInfo,
        c: &Palette,
        t: &'static Texts,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dark = self.dark(window);
        let hwnd = info.hwnd;
        let key = hwnd.0 as isize;
        let id = ("window", key as usize);
        let selected = self.selected == Some(hwnd);
        // Der Platz bleibt auch ohne Symbol frei, damit die Titel bündig stehen.
        let image = div().flex_none().size(px(16.0)).children(
            self.icons.get(&key).cloned().flatten().map(|image| {
                img(image).size_full().when(info.elevated, |el| el.opacity(0.35))
            }),
        );
        let title = div().flex_1().min_w_0().truncate().child(info.title.clone());
        let row = |el: Stateful<Div>| {
            el.w_full().h(px(40.0)).px(px(12.0)).gap(px(12.0)).rounded(px(8.0)).border_1()
        };

        if info.elevated {
            return row(div().id(id).flex().flex_none().items_center())
                .role(Role::ListItem)
                .aria_label(info.title.clone())
                .aria_description(t.elevated_hint)
                .border_color(gpui::transparent_black())
                .text_color(c.faint.opacity(0.7))
                .tooltip(tooltip(t.elevated_hint, dark))
                .child(image)
                .child(title)
                .child(icon(ICON_LOCK, 11.0, c.faint))
                .into_any_element();
        }

        // Mit der Tastatur erreichte Einträge rücken ins Bild.
        let focus = window
            .use_keyed_state(("window-focus", key as usize), cx, |_, cx| cx.focus_handle().tab_stop(true))
            .read(cx)
            .clone();
        if focus.is_focused(window) && window.last_input_was_keyboard() {
            self.list_scroll.scroll_to_item(index);
        }
        let hover = c.hover;
        row(clickable(id, Role::ListItem, info.title.clone(), c))
            .track_focus(&focus)
            .aria_selected(selected)
            .border_color(if selected { c.border } else { gpui::transparent_black() })
            .text_color(if selected { c.text } else { c.muted })
            .when(selected, |el| el.bg(c.control))
            .when(!selected, |el| el.hover(move |s| s.bg(hover)))
            // Breite ohne Ränder, Rahmen, Symbol und Abstand.
            .when(text_width(&info.title, theme::LABEL, window) > width - 54.0, |el| {
                el.tooltip(tooltip(info.title.clone(), dark))
            })
            .debug_selector(|| "window-row".into())
            .on_click(cx.listener(move |this, _, _, cx| this.select(hwnd, cx)))
            .child(image)
            .child(title)
            .into_any_element()
    }

    // -----------------------------------------------------------------------------------------
    // Editor

    fn editor(&self, c: &Palette, t: &'static Texts, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let panel = div()
            .flex_1()
            .min_w_0()
            .mb(px(GUTTER))
            .mr(px(GUTTER))
            .rounded(px(12.0))
            .border_1()
            .border_color(c.border)
            .bg(c.panel.opacity(if self.acrylic { c.panel_alpha } else { 1.0 }))
            .overflow_hidden()
            .flex()
            .flex_col();
        let Some(hwnd) = self.selected else {
            return panel.child(empty_state(c, t.select_window));
        };
        let Some(area) = win::work_area(hwnd) else {
            return panel.child(empty_state(c, t.window_gone));
        };

        let inner = width - 2.0 - 2.0 * PADDING;
        let target = self.geo.target_rect(area);
        panel
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("editor-scroll")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.editor_scroll)
                            .px(px(PADDING))
                            .pt(px(22.0))
                            .pb(px(24.0))
                            .flex()
                            .flex_col()
                            .gap(px(20.0))
                            .child(self.editor_header(hwnd, area, c, t, inner, window))
                            .child(stage(area, target, win::rect(hwnd), inner, c))
                            .child(self.fields(c, t, cx))
                            .child(self.options(c, t, window, cx))
                            .child(self.presets(c, t, area, target, window, cx)),
                    )
                    .children(scroll_thumb(&self.editor_scroll, c)),
            )
            .child(self.action_bar(c, t, cx))
    }

    fn editor_header(&self, hwnd: HWND, area: WinRect, c: &Palette, t: &'static Texts, width: f32, window: &Window) -> Div {
        let title = self.title(hwnd).to_owned();
        let elided = text_width(&title, theme::TITLE, window) > width;
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .id("title")
                    .role(Role::Heading)
                    .aria_label(title.clone())
                    .ty(theme::TITLE)
                    .truncate()
                    .when(elided, |el| el.tooltip(tooltip(title.clone(), self.dark(window))))
                    .child(title),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .ty(theme::SMALL)
                    .child(div().text_color(c.faint).child(t.work_area))
                    .child(
                        div()
                            .text_color(c.muted)
                            .child(format!("{} × {}  ·  {}, {}", area.w, area.h, area.x, area.y)),
                    ),
            )
    }

    /// Die vier Werte als 2×2-Raster.
    fn fields(&self, c: &Palette, t: &'static Texts, cx: &mut Context<Self>) -> Div {
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(caption(t.position_size, c.faint))
            .child(
                div()
                    .grid()
                    .grid_cols(2)
                    .gap(px(12.0))
                    .child(self.field_tile(X, "field-x", "X", c, cx))
                    .child(self.field_tile(Y, "field-y", "Y", c, cx))
                    .child(self.field_tile(W, "field-w", t.width, c, cx))
                    .child(self.field_tile(H, "field-h", t.height, c, cx)),
            )
    }

    /// Kachel eines Werts: oben die Beschriftung, an der sich der Wert ziehen lässt (nach
    /// rechts und oben mehr, mit Umschalt zehnmal feiner), und der Einheitenumschalter,
    /// darunter die Zahl.
    fn field_tile(&self, field: usize, id: &'static str, label: &'static str, c: &Palette, cx: &mut Context<Self>) -> Div {
        let scrubbing = self.scrub.as_ref().is_some_and(|scrub| scrub.field == field);
        let editing = self.inputs[field].read(cx).focused;
        let ink = if scrubbing { c.accent } else { c.faint };
        div()
            .group(id)
            .h(px(88.0))
            .pt(px(8.0))
            .rounded(px(10.0))
            .bg(c.field)
            .border_1()
            .border_color(if scrubbing || editing { c.accent } else { c.border })
            .child(
                div()
                    .h(px(32.0))
                    .pl(px(16.0))
                    .pr(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id(("scrub", field))
                            .flex_1()
                            .h_full()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .cursor(CursorStyle::ResizeColumn)
                            .debug_selector(move || format!("scrub-{field}"))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                                    // Ein getippter Wert gilt vor dem Ziehen, Esc braucht den Fokus.
                                    this.commit_edit(field, cx);
                                    window.focus(&this.focus, cx);
                                    this.start_scrub(field, event.position, cx);
                                }),
                            )
                            .child(caption(label, ink))
                            .child(
                                div()
                                    .flex()
                                    .when(!scrubbing, |el| {
                                        el.invisible().group_hover(id, |s| s.visible())
                                    })
                                    .child(icon(ICON_LEFT, 9.0, ink))
                                    .child(icon(ICON_RIGHT, 9.0, ink)),
                            ),
                    )
                    .child(self.unit_toggle(field, label, c, cx)),
            )
            .child(
                div()
                    .h(px(38.0))
                    .px(px(16.0))
                    .ty(theme::NUMBER)
                    .debug_selector(move || format!("input-{field}"))
                    .child(input::view(&self.inputs[field], id, label, "", c, cx)),
            )
    }

    /// Kleiner Umschalter zwischen Pixeln und Prozent.
    fn unit_toggle(&self, field: usize, label: &str, c: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let unit = self.geo.fields[field].unit;
        div()
            .id(("unit", field))
            .role(Role::RadioGroup)
            .aria_label(format!("{label}: px / %"))
            .flex_none()
            .p(px(3.0))
            .flex()
            .gap(px(2.0))
            .rounded(px(8.0))
            .bg(c.control)
            .children([("px", Unit::Px), ("%", Unit::Percent)].map(|(name, option)| {
                let on = unit == option;
                let hover = c.hover;
                clickable((name, field), Role::RadioButton, name, c)
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .justify_center()
                    .w(px(34.0))
                    .h(px(26.0))
                    .rounded(px(5.0))
                    .ty(theme::SMALL_STRONG)
                    .text_color(if on { c.text } else { c.faint })
                    .when(on, |el| el.bg(c.panel))
                    .when(!on, |el| el.hover(move |s| s.bg(hover)))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_unit(field, option, cx)))
                    .child(name)
            }))
    }

    /// Bezugspunkt von X/Y und Verhalten am Monitorrand.
    fn options(&self, c: &Palette, t: &'static Texts, window: &Window, cx: &mut Context<Self>) -> Div {
        let option = |label: &'static str, control: Stateful<Div>| {
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(8.0))
                .child(div().ty(theme::SMALL).text_color(c.muted).child(label))
                .child(control)
        };
        let anchor = segmented(
            "anchor",
            t.anchor_label,
            &[t.anchor_top_left, t.anchor_center],
            self.geo.anchor as usize,
            c,
            window,
            cx,
            |this, i, _, cx| {
                if let Some(area) = this.area() {
                    let anchor = if i == 0 { Anchor::TopLeft } else { Anchor::Center };
                    this.geo.set_anchor(anchor, area);
                    this.changed(cx);
                }
            },
        );
        let edge = segmented(
            "edge",
            t.edge_label,
            &[t.edge_stop, t.edge_push],
            self.geo.edge_mode as usize,
            c,
            window,
            cx,
            |this, i, _, cx| {
                this.geo.edge_mode = if i == 0 { EdgeMode::Stop } else { EdgeMode::Push };
                cx.notify();
            },
        )
        .tooltip(tooltip(t.edge_hint, self.dark(window)));
        div()
            .flex_none()
            .flex()
            .flex_wrap()
            .gap_x(px(24.0))
            .gap_y(px(16.0))
            .child(option(t.anchor_label, anchor))
            .child(option(t.edge_label, edge))
    }

    /// Schnellauswahl. Die Kachel, deren Lage das Ziel gerade hat, ist hervorgehoben.
    fn presets(&self, c: &Palette, t: &'static Texts, area: WinRect, target: WinRect, window: &Window, cx: &mut Context<Self>) -> Div {
        let dark = self.dark(window);
        let matches = |apply: &dyn Fn(&mut Geometry)| {
            let mut probe = Geometry {
                fields: self.geo.fields,
                anchor: self.geo.anchor,
                edge_mode: self.geo.edge_mode,
            };
            apply(&mut probe);
            probe.target_rect(area) == target
        };
        let mut any_active = false;
        let mut tiles: Vec<Stateful<Div>> = Vec::new();
        for (i, ((label, hint), preset)) in t.preset_tiles.into_iter().zip(PRESETS).enumerate() {
            let active = matches(&|g| g.preset(area, preset));
            any_active |= active;
            tiles.push(preset_tile(i, label, hint, preset, active, dark, c).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Some(area) = this.area() {
                        this.geo.preset(area, preset);
                        this.apply(area, cx);
                    }
                },
            )));
        }
        let (label, hint) = t.preset_center;
        // Zentrieren lässt etwa ein Vollbild unverändert; dann zählt die genauere Kachel.
        let active = !any_active && matches(&|g| g.center(area));
        let center = preset_tile(PRESETS.len(), label, hint, [25.0, 25.0, 50.0, 50.0], active, dark, c);
        tiles.push(center.on_click(cx.listener(|this, _, _, cx| {
            if let Some(area) = this.area() {
                this.geo.center(area);
                this.apply(area, cx);
            }
        })));
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(caption(t.presets, c.faint))
            .child(div().flex().flex_wrap().gap(px(10.0)).children(tiles))
    }

    // -----------------------------------------------------------------------------------------
    // Aktionsleiste

    /// Feste Leiste am unteren Rand der Fläche: Rückmeldung links, Aktionen rechts. Im
    /// Live-Modus folgt das Fenster den Feldern, Anwenden und Laden entfallen dort.
    fn action_bar(&self, c: &Palette, t: &'static Texts, cx: &mut Context<Self>) -> Div {
        let line = match &self.status {
            Some(Status::Applied(r)) => {
                let text = format!("{}: {} × {} px {} ({}, {})", t.applied, r.w, r.h, t.at, r.x, r.y);
                Some((c.success, c.muted, text))
            }
            Some(Status::AccessDenied) => Some((c.error, c.error, t.access_denied.to_owned())),
            Some(Status::Error(message)) => Some((c.error, c.error, format!("{}: {message}", t.error))),
            None if self.live => Some((c.accent, c.muted, t.live_active.to_owned())),
            None => None,
        };
        let accent = c.accent;
        div()
            .flex_none()
            .min_h(px(68.0))
            .px(px(PADDING))
            .py(px(14.0))
            .border_t_1()
            .border_color(c.border)
            .flex()
            .items_center()
            .flex_wrap()
            .justify_end()
            .gap(px(12.0))
            .child(
                div()
                    .id("status")
                    .role(Role::Status)
                    .aria_label(line.as_ref().map_or(String::new(), |(_, _, text)| text.clone()))
                    .flex_1()
                    .when(line.is_some(), |el| el.min_w(px(220.0)))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .ty(theme::SMALL)
                    .children(line.map(|(mark, color, text)| {
                        [dot(mark), div().flex_1().min_w_0().text_color(color).child(text)]
                    }).into_iter().flatten()),
            )
            .child(self.live_switch(c, t.live, cx))
            .when(!self.live, |el| {
                el.child(div().flex_none().w(px(1.0)).h(px(18.0)).bg(c.border))
                    .child(
                        ghost("load", t.load_current, c)
                            .h(px(36.0))
                            .px(px(16.0))
                            .rounded(px(8.0))
                            .text_color(c.muted)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(hwnd) = this.selected {
                                    this.load_current(hwnd, cx);
                                    this.status = None;
                                }
                            }))
                            .child(t.load_current),
                    )
                    .child(
                        clickable("apply", Role::Button, t.apply, c)
                            .h(px(36.0))
                            .px(px(24.0))
                            .rounded(px(8.0))
                            .bg(accent)
                            .ty(theme::LABEL_STRONG)
                            .text_color(gpui::white())
                            .hover(move |s| s.bg(accent.blend(gpui::white().opacity(0.12))))
                            .active(move |s| s.bg(accent.blend(gpui::black().opacity(0.15))))
                            .focus_visible(|s| s.border_2().border_color(gpui::white()))
                            .debug_selector(|| "apply".into())
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(area) = this.area() {
                                    this.apply(area, cx);
                                }
                            }))
                            .child(t.apply),
                    )
            })
    }

    /// Schalter für den Live-Modus. Beim Einschalten sofort anwenden: Die Felder können schon
    /// vom Fenster abweichen, wenn vorher ohne Live-Modus geändert wurde.
    fn live_switch(&self, c: &Palette, label: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.live;
        let thumb = div()
            .absolute()
            .top(px(2.0))
            .size(px(16.0))
            .rounded_full()
            .bg(gpui::white())
            .shadow(shadow(1.0, 3.0, c.shadow))
            .with_spring(
                "live-thumb",
                SpringAnimation::new(SNAPPY).to(px(if on { 22.0 } else { 2.0 })),
                |el, x| el.left(x),
            );
        let hover = c.hover;
        clickable("live", Role::Switch, label, c)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .h(px(36.0))
            .pl(px(12.0))
            .pr(px(8.0))
            .gap(px(12.0))
            .rounded(px(8.0))
            .text_color(if on { c.text } else { c.muted })
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(|this, _, _, cx| {
                this.live = !this.live;
                this.changed(cx);
            }))
            .child(label)
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w(px(40.0))
                    .h(px(20.0))
                    .rounded_full()
                    .bg(if on { c.accent } else { c.border_strong })
                    .child(thumb),
            )
    }

    // -----------------------------------------------------------------------------------------
    // Einstellungen

    fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_open = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn settings_dialog(&self, c: &Palette, t: &'static Texts, window: &Window, cx: &mut Context<Self>) -> Div {
        let row = |label: &'static str, control: Stateful<Div>| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_color(c.muted).child(label))
                .child(control)
        };
        let theme = segmented(
            "theme",
            t.theme,
            &[t.theme_system, t.theme_light, t.theme_dark],
            self.settings.theme as usize,
            c,
            window,
            cx,
            |this, i, window, cx| {
                this.settings.theme =
                    [ThemePreference::System, ThemePreference::Light, ThemePreference::Dark][i];
                this.settings.save();
                this.apply_look(window, cx);
                cx.notify();
            },
        );
        let language = segmented(
            "language",
            t.language,
            &["Deutsch", "English"],
            self.settings.language as usize,
            c,
            window,
            cx,
            |this, i, _, cx| {
                this.settings.language = [Lang::De, Lang::En][i];
                this.settings.save();
                cx.notify();
            },
        );
        div()
            .absolute()
            .size_full()
            .occlude()
            .bg(gpui::black().opacity(0.3))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("settings")
                    .role(Role::Dialog)
                    .aria_label(t.settings)
                    .track_focus(&self.dialog_focus)
                    .tab_group()
                    .debug_selector(|| "settings".into())
                    .w(px(480.0))
                    .p(px(24.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(c.border)
                    .bg(c.layer)
                    .shadow(shadow(8.0, 24.0, c.shadow))
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .on_mouse_down_out(cx.listener(|this, _, window, cx| this.close_settings(window, cx)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().ty(theme::TITLE).child(t.settings))
                            .child(
                                ghost("settings-close", t.close, c)
                                    .size(px(32.0))
                                    .rounded(px(6.0))
                                    .tooltip(tooltip(t.close, self.dark(window)))
                                    .on_click(cx.listener(|this, _, window, cx| this.close_settings(window, cx)))
                                    .child(icon(ICON_CLOSE, 12.0, c.text)),
                            ),
                    )
                    .child(row(t.theme, theme))
                    .child(row(t.language, language)),
            )
    }
}

/// Titelleiste mit Ziehfläche und Fensterknöpfen. Ziehen, Klicks und die Snap-Vorschläge
/// übernimmt Windows anhand der `window_control_area`.
fn titlebar(c: &Palette, t: &'static Texts, window: &Window) -> Div {
    let ink = if window.is_window_active() { c.text } else { c.faint };
    let button = |id: &'static str, area, glyph, label: &'static str, fill: Hsla, hover_ink: Hsla| {
        icon(glyph, 10.0, ink)
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .window_control_area(area)
            .w(px(46.0))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .hover(move |s| s.bg(fill).text_color(hover_ink))
    };
    let (max_icon, max_label) =
        if window.is_maximized() { (ICON_RESTORE, t.restore) } else { (ICON_MAXIMIZE, t.maximize) };
    let red = Hsla::from(gpui::rgb(0xC42B1C));
    div()
        .absolute()
        .top_0()
        .left_0()
        .w_full()
        .h(px(TITLEBAR))
        .flex()
        .child(
            div()
                .flex_1()
                .h_full()
                .pl(px(GUTTER + 4.0))
                .flex()
                .items_center()
                .ty(theme::SMALL)
                .text_color(ink)
                .window_control_area(WindowControlArea::Drag)
                .child(crate::APP_NAME),
        )
        .child(button("minimize", WindowControlArea::Min, ICON_MINIMIZE, t.minimize, c.pressed, ink))
        .child(button("maximize", WindowControlArea::Max, max_icon, max_label, c.pressed, ink))
        .child(button("close", WindowControlArea::Close, ICON_CLOSE_WINDOW, t.close, red, gpui::white()))
}

/// Hinweis in der leeren Editorfläche, über einem stillen Monitorsymbol.
fn empty_state(c: &Palette, message: &'static str) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(div().w(px(64.0)).h(px(40.0)).rounded(px(5.0)).border_2().border_color(c.border_strong))
        .child(div().w(px(2.0)).h(px(8.0)).bg(c.border_strong))
        .child(div().w(px(24.0)).h(px(2.0)).bg(c.border_strong))
        .child(div().pt(px(14.0)).ty(theme::BODY).text_color(c.muted).child(message))
}

/// Verkleinerter Monitor mit dem Zielrechteck und, falls abweichend, der aktuellen
/// Fensterlage als gestricheltem Umriss.
fn stage(area: WinRect, target: WinRect, current: Option<WinRect>, width: f32, c: &Palette) -> Div {
    let aspect = area.w.max(1) as f32 / area.h.max(1) as f32;
    let height = ((width - 40.0) / aspect).clamp(1.0, 124.0);
    let scale = height / area.h.max(1) as f32;
    let place = |r: WinRect| {
        [r.x - area.x, r.y - area.y, r.w, r.h].map(|v| px(v as f32 * scale))
    };

    let [x, y, w, h] = place(target);
    let accent = c.accent;
    // Die Griffe sitzen mittig auf den Ecken, der Rahmen zählt nach innen.
    let handle = || div().absolute().size(px(7.0)).rounded(px(2.0)).bg(c.panel).border_1().border_color(accent);
    let far = px(-4.0);
    let spring = |to| SpringAnimation::new(SNAPPY).to(to);
    // Das Ziel springt nicht, sondern gleitet an seine neue Lage.
    let target_box = div()
        .absolute()
        .rounded(px(3.0))
        .bg(c.accent_soft)
        .border_1()
        .border_color(accent)
        .flex()
        .items_center()
        .justify_center()
        .child(handle().left(far).top(far))
        .child(handle().right(far).top(far))
        .child(handle().left(far).bottom(far))
        .child(handle().right(far).bottom(far))
        .when(w > px(90.0) && h > px(28.0), |el| {
            el.child(
                div()
                    .px(px(7.0))
                    .py(px(2.0))
                    .rounded(px(5.0))
                    .bg(c.panel.opacity(0.9))
                    .ty(theme::SMALL_STRONG)
                    .child(format!("{} × {}", target.w, target.h)),
            )
        })
        .with_spring("stage-x", spring(x), |el, v| el.left(v))
        .with_spring("stage-y", spring(y), |el, v| el.map_element(|el| el.top(v)))
        .with_spring("stage-w", spring(w), |el, v| el.map_element(|el| el.map_element(|el| el.w(v))))
        .with_spring("stage-h", spring(h), |el, v| {
            el.map_element(|el| el.map_element(|el| el.map_element(|el| el.h(v))))
        });

    div()
        .flex_none()
        .pt(px(22.0))
        .pb(px(16.0))
        .rounded(px(12.0))
        .bg(c.field)
        .border_1()
        .border_color(c.border)
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .relative()
                // Der Rahmen liegt außen, die Kinder zählen ab seiner Innenkante.
                .w(px(height * aspect + 2.0))
                .h(px(height + 2.0))
                .rounded(px(5.0))
                .bg(c.control)
                .border_1()
                .border_color(c.border_strong)
                .children(current.filter(|current| *current != target).map(|current| {
                    let [x, y, w, h] = place(current);
                    div().absolute().left(x).top(y).w(w).h(h).border_1().border_dashed().border_color(c.muted)
                }))
                .child(target_box),
        )
        .child(div().w(px(3.0)).h(px(9.0)).bg(c.border_strong))
        .child(div().w(px(44.0)).h(px(3.0)).rounded_full().bg(c.border_strong))
}

const PRESETS: [[f64; 4]; 5] = [
    [0.0, 0.0, 50.0, 100.0],
    [50.0, 0.0, 50.0, 100.0],
    [0.0, 0.0, 100.0, 50.0],
    [0.0, 50.0, 100.0, 50.0],
    [0.0, 0.0, 100.0, 100.0],
];

/// Kachel der Schnellauswahl: Mini-Monitor mit der Ziellage (`glyph` in Prozent als
/// x, y, Breite, Höhe) und Beschriftung darunter.
fn preset_tile(
    index: usize,
    label: &'static str,
    hint: &'static str,
    glyph: [f64; 4],
    active: bool,
    dark: bool,
    c: &Palette,
) -> Stateful<Div> {
    let [x, y, w, h] = glyph.map(|percent| relative(percent as f32 / 100.0));
    let (hover, pressed) = (c.hover, c.pressed);
    clickable(("preset", index), Role::Button, hint, c)
        .flex_col()
        .w(px(92.0))
        .h(px(84.0))
        .pt(px(16.0))
        .gap(px(9.0))
        .rounded(px(10.0))
        .bg(if active { c.accent_soft } else { c.field })
        .border_1()
        .border_color(if active { c.accent.opacity(0.6) } else { c.border })
        .when(!active, |el| el.hover(move |s| s.bg(hover)).active(move |s| s.bg(pressed)))
        .tooltip(tooltip(hint, dark))
        .child(
            div()
                .w(px(40.0))
                .h(px(25.0))
                .p(px(2.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(if active { c.accent } else { c.border_strong })
                .child(
                    div().relative().size_full().child(
                        div()
                            .absolute()
                            .left(x)
                            .top(y)
                            .w(w)
                            .h(h)
                            .rounded(px(1.5))
                            .bg(if active { c.accent } else { c.muted.opacity(0.55) }),
                    ),
                ),
        )
        .child(
            div()
                .ty(theme::SMALL)
                .text_color(if active { c.text } else { c.muted })
                .child(label),
        )
}

#[cfg(test)]
mod tests;
