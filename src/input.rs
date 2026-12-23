//! Einzeiliges Textfeld. GPUI bringt keines mit; Aufbau nach dessen Beispiel `input.rs`.

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, EntityInputHandler,
    EventEmitter, FocusHandle, KeyBinding, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Role, ShapedLine, SharedString, Subscription,
    TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, actions, canvas, div, fill, point,
    prelude::*, px, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::theme::Palette;

actions!(
    text_input,
    [
        Backspace, DeleteWord, Delete, Left, Right, SelectLeft, SelectRight, Home, End, SelectHome, SelectEnd,
        SelectAll, Paste, Cut, Copy, DeleteNextWord, WordLeft, WordRight, SelectWordLeft,
        SelectWordRight,
    ]
);

const CONTEXT: &str = "TextInput";

pub fn bind_keys(cx: &mut App) {
    let context = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("ctrl-backspace", DeleteWord, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("ctrl-delete", DeleteNextWord, context),
        KeyBinding::new("ctrl-left", WordLeft, context),
        KeyBinding::new("ctrl-right", WordRight, context),
        KeyBinding::new("ctrl-shift-left", SelectWordLeft, context),
        KeyBinding::new("ctrl-shift-right", SelectWordRight, context),
        KeyBinding::new("home", Home, context),
        KeyBinding::new("end", End, context),
        KeyBinding::new("shift-home", SelectHome, context),
        KeyBinding::new("shift-end", SelectEnd, context),
        KeyBinding::new("ctrl-a", SelectAll, context),
        KeyBinding::new("ctrl-v", Paste, context),
        KeyBinding::new("ctrl-x", Cut, context),
        KeyBinding::new("ctrl-c", Copy, context),
    ]);
}

pub enum InputEvent {
    Changed,
    /// Eingabetaste
    Submit,
    /// Esc
    Cancel,
    Blur,
    /// Pfeil nach oben (1) oder unten (-1), mit Umschalt grob.
    Step { direction: f64, coarse: bool },
}

pub struct TextInput {
    pub focus: FocusHandle,
    pub focused: bool,
    /// Seit dem letzten `set_text` wurde der Text vom Benutzer geändert.
    pub edited: bool,
    text: SharedString,
    selection: Range<usize>,
    /// Die Schreibmarke steht am Anfang der Auswahl statt am Ende.
    reversed: bool,
    /// Noch nicht bestätigter Text einer Eingabemethode.
    marked: Option<Range<usize>>,
    selecting: bool,
    line: Option<ShapedLine>,
    /// Lage der ganzen Zeile, auch des weggeschobenen Teils.
    line_bounds: Bounds<Pixels>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<InputEvent> for TextInput {}

impl TextInput {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        let subscriptions = [
            cx.on_focus(&focus, window, |this, _, cx| {
                this.focused = true;
                cx.notify();
            }),
            cx.on_blur(&focus, window, |this, _, cx| {
                this.focused = false;
                this.selecting = false;
                cx.emit(InputEvent::Blur);
                cx.notify();
            }),
        ];
        Self {
            focus,
            focused: false,
            edited: false,
            text: SharedString::default(),
            selection: 0..0,
            reversed: false,
            marked: None,
            selecting: false,
            line: None,
            line_bounds: Bounds::default(),
            _subscriptions: subscriptions,
        }
    }

    pub fn text(&self) -> &SharedString {
        &self.text
    }

    /// Ersetzt den Text, ohne `Changed` zu melden.
    pub fn set_text(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text = text.into();
        self.edited = false;
        if text != self.text {
            self.selection = text.len()..text.len();
            self.marked = None;
            self.text = text;
            cx.notify();
        }
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selection = 0..self.text.len();
        self.reversed = false;
        cx.notify();
    }

    fn cursor(&self) -> usize {
        if self.reversed { self.selection.start } else { self.selection.end }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.selection = offset..offset;
        self.reversed = false;
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let anchor = if self.reversed { self.selection.end } else { self.selection.start };
        self.reversed = offset < anchor;
        self.selection = offset.min(anchor)..offset.max(anchor);
        cx.notify();
    }

    fn previous(&self) -> usize {
        let cursor = self.cursor();
        self.text[..cursor].grapheme_indices(true).next_back().map_or(0, |(i, _)| i)
    }

    /// Anfang des Worts vor der Schreibmarke, Leerraum dazwischen zählt mit.
    fn previous_word(&self) -> usize {
        self.text[..self.cursor()]
            .split_word_bound_indices()
            .rfind(|(_, word)| !word.trim().is_empty())
            .map_or(0, |(i, _)| i)
    }

    fn next(&self) -> usize {
        let cursor = self.cursor();
        cursor + self.text[cursor..].graphemes(true).next().map_or(0, str::len)
    }

    /// Anfang des nächsten Worts, sonst das Ende des Texts.
    fn next_word(&self) -> usize {
        let cursor = self.cursor();
        self.text[cursor..]
            .split_word_bound_indices()
            .skip(1)
            .find(|(_, word)| !word.trim().is_empty())
            .map_or(self.text.len(), |(i, _)| cursor + i)
    }

    /// Löscht die Auswahl oder, wenn es keine gibt, bis `offset`.
    fn delete_to(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.selection.is_empty() {
            self.select_to(offset, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn copy(&self, cx: &mut Context<Self>) {
        if !self.selection.is_empty() {
            let text = self.text[self.selection.clone()].to_owned();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn index_at(&self, position: Point<Pixels>) -> usize {
        self.line
            .as_ref()
            .map_or(0, |line| line.closest_index_for_x(position.x - self.line_bounds.left()))
            .min(self.text.len())
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let index = self.index_at(event.position);
        if event.click_count > 1 {
            self.select_all(cx);
        } else if event.modifiers.shift {
            self.select_to(index, cx);
        } else {
            self.move_to(index, cx);
        }
        self.selecting = event.click_count == 1;
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.selecting {
            self.select_to(self.index_at(event.position), cx);
        }
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let coarse = event.keystroke.modifiers.shift;
        cx.emit(match event.keystroke.key.as_str() {
            "enter" => InputEvent::Submit,
            "escape" => InputEvent::Cancel,
            "up" => InputEvent::Step { direction: 1.0, coarse },
            "down" => InputEvent::Step { direction: -1.0, coarse },
            _ => return,
        });
        cx.stop_propagation();
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut units = 0;
        self.text
            .char_indices()
            .find(|(_, ch)| {
                let reached = units >= offset;
                units += ch.len_utf16();
                reached
            })
            .map_or(self.text.len(), |(i, _)| i)
    }

    fn to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        let units = |offset: usize| self.text[..offset].encode_utf16().count();
        units(range.start)..units(range.end)
    }

    /// Ersetzt den genannten, sonst den unbestätigten, sonst den ausgewählten Bereich und
    /// gibt zurück, wo der neue Text steht.
    fn splice(&mut self, range: Option<Range<usize>>, new: &str, cx: &mut Context<Self>) -> Range<usize> {
        let range = range
            .map(|r| self.offset_from_utf16(r.start)..self.offset_from_utf16(r.end))
            .or(self.marked.take())
            .unwrap_or(self.selection.clone());
        let new = new.replace(['\r', '\n'], " ");
        self.text = format!("{}{new}{}", &self.text[..range.start], &self.text[range.end..]).into();
        self.edited = true;
        let inserted = range.start..range.start + new.len();
        self.move_to(inserted.end, cx);
        cx.emit(InputEvent::Changed);
        inserted
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.offset_from_utf16(range.start)..self.offset_from_utf16(range.end);
        *actual = Some(self.to_utf16(&range));
        Some(self.text[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.to_utf16(&self.selection), reversed: self.reversed })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|range| self.to_utf16(range))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.splice(range, text, cx);
        self.marked = None;
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let inserted = self.splice(range, text, cx);
        if let Some(selected) = selected {
            // Zählt ab dem Anfang des eingefügten Texts.
            let start = self.to_utf16(&inserted).start;
            self.selection =
                self.offset_from_utf16(start + selected.start)..self.offset_from_utf16(start + selected.end);
        }
        self.marked = (!inserted.is_empty()).then_some(inserted);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let line = self.line.as_ref()?;
        let x = |offset| self.line_bounds.left() + line.x_for_index(self.offset_from_utf16(offset));
        Some(Bounds::from_corners(
            point(x(range.start), self.line_bounds.top()),
            point(x(range.end), self.line_bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let index = self.index_at(point);
        Some(self.to_utf16(&(0..index)).end)
    }
}

/// Das Textfeld ohne Rahmen, so groß wie sein Platz. Schrift und Farbe erbt es.
pub fn view(
    input: &gpui::Entity<TextInput>,
    id: &'static str,
    label: &'static str,
    placeholder: &'static str,
    c: &Palette,
    cx: &App,
) -> impl IntoElement + use<> {
    let (hint, caret, selected) = (c.faint, c.text, c.accent.opacity(0.35));
    let this = input.read(cx);
    let entity = input.clone();
    macro_rules! on {
        ($div:expr, $($action:ident => $f:expr),* $(,)?) => {
            $div$(.on_action({
                let input = input.clone();
                move |_: &$action, window: &mut Window, cx: &mut App| {
                    #[allow(clippy::redundant_closure_call)]
                    input.update(cx, |this, cx| ($f as fn(&mut TextInput, &mut Window, &mut Context<TextInput>))(this, window, cx))
                }
            }))*
        };
    }
    macro_rules! mouse {
        ($method:ident) => {{
            let input = input.clone();
            move |event: &_, window: &mut Window, cx: &mut App| {
                input.update(cx, |this, cx| this.$method(event, window, cx))
            }
        }};
    }
    on!(
        div().id(id).key_context(CONTEXT).track_focus(&this.focus),
        Backspace => |this, window, cx| this.delete_to(this.previous(), window, cx),
        DeleteWord => |this, window, cx| this.delete_to(this.previous_word(), window, cx),
        Delete => |this, window, cx| this.delete_to(this.next(), window, cx),
        Left => |this, _, cx| {
            let to = if this.selection.is_empty() { this.previous() } else { this.selection.start };
            this.move_to(to, cx)
        },
        Right => |this, _, cx| {
            let to = if this.selection.is_empty() { this.next() } else { this.selection.end };
            this.move_to(to, cx)
        },
        SelectLeft => |this, _, cx| this.select_to(this.previous(), cx),
        SelectRight => |this, _, cx| this.select_to(this.next(), cx),
        DeleteNextWord => |this, window, cx| this.delete_to(this.next_word(), window, cx),
        WordLeft => |this, _, cx| this.move_to(this.previous_word(), cx),
        WordRight => |this, _, cx| this.move_to(this.next_word(), cx),
        SelectWordLeft => |this, _, cx| this.select_to(this.previous_word(), cx),
        SelectWordRight => |this, _, cx| this.select_to(this.next_word(), cx),
        Home => |this, _, cx| this.move_to(0, cx),
        End => |this, _, cx| this.move_to(this.text.len(), cx),
        SelectHome => |this, _, cx| this.select_to(0, cx),
        SelectEnd => |this, _, cx| this.select_to(this.text.len(), cx),
        SelectAll => |this, _, cx| this.select_all(cx),
        Copy => |this, _, cx| this.copy(cx),
        Cut => |this, window, cx| {
            this.copy(cx);
            if !this.selection.is_empty() {
                this.replace_text_in_range(None, "", window, cx);
            }
        },
        Paste => |this, window, cx| {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                this.replace_text_in_range(None, &text, window, cx);
            }
        },
    )
    .on_key_down(mouse!(key_down))
    .on_mouse_down(MouseButton::Left, mouse!(mouse_down))
    .on_mouse_move(mouse!(mouse_move))
    .on_mouse_up(MouseButton::Left, mouse!(mouse_up))
    .on_mouse_up_out(MouseButton::Left, mouse!(mouse_up))
    .role(Role::TextInput)
    .aria_label(label)
    .aria_value(this.text.clone())
    .cursor(CursorStyle::IBeam)
    .size_full()
    .overflow_hidden()
    .child(
        canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| paint(&entity, placeholder, hint, caret, selected, bounds, window, cx),
        )
        .size_full(),
    )
}

#[allow(clippy::too_many_arguments)]
fn paint(
    entity: &gpui::Entity<TextInput>,
    placeholder: &'static str,
    hint: gpui::Hsla,
    caret: gpui::Hsla,
    selected: gpui::Hsla,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let this = entity.read(cx);
    let (focus, selection, cursor) = (this.focus.clone(), this.selection.clone(), this.cursor());
    let empty = this.text.is_empty();
    let text = if empty { placeholder.into() } else { this.text.clone() };
    let marked = this.marked.clone().unwrap_or(0..0);
    let scrolled = this.line_bounds.left() - bounds.left();

    let style = window.text_style();
    let color = if empty { hint } else { style.color };
    let run = |len, underlined: bool| TextRun {
        len,
        font: style.font(),
        color,
        background_color: None,
        underline: underlined.then_some(UnderlineStyle {
            color: Some(color),
            thickness: px(1.0),
            wavy: false,
        }),
        strikethrough: None,
    };
    let runs: Vec<TextRun> = [
        run(marked.start, false),
        run(marked.len(), true),
        run(text.len() - marked.end, false),
    ]
    .into_iter()
    .filter(|run| run.len > 0)
    .collect();
    let font_size = style.font_size.to_pixels(window.rem_size());
    let line = window.text_system().shape_line(text, font_size, &runs, None);

    // Langer Text rückt so weit nach links, dass die Schreibmarke sichtbar bleibt.
    let caret_x = if empty { px(0.0) } else { line.x_for_index(cursor) };
    let room = bounds.size.width - px(2.0);
    let shift = scrolled
        .max((room - line.width).min(px(0.0)))
        .min(px(0.0))
        .min(room - caret_x)
        .max(-caret_x);

    let height = window.line_height();
    let origin = point(bounds.left() + shift, bounds.top() + (bounds.size.height - height) / 2.0);
    let line_bounds = Bounds::new(origin, size(line.width, height));

    window.handle_input(&focus, ElementInputHandler::new(bounds, entity.clone()), cx);
    let focused = focus.is_focused(window);
    if focused && !selection.is_empty() {
        let (from, to) = (line.x_for_index(selection.start), line.x_for_index(selection.end));
        let area = Bounds::new(point(origin.x + from, origin.y), size(to - from, height));
        window.paint_quad(fill(area, selected));
    }
    let _ = line.paint(origin, height, TextAlign::Left, None, window, cx);
    if focused && selection.is_empty() {
        let at = point(origin.x + caret_x, origin.y);
        window.paint_quad(fill(Bounds::new(at, size(px(1.5), height)), caret));
    }
    entity.update(cx, |this, _| {
        this.line = Some(line);
        this.line_bounds = line_bounds;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Empty, TestAppContext};

    impl Render for TextInput {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            Empty
        }
    }

    #[gpui::test]
    fn deleting_a_word_takes_the_space_after_it(cx: &mut TestAppContext) {
        let window = cx.add_window(TextInput::new);
        window
            .update(cx, |input, window, cx| {
                input.set_text("eins zwei  für", cx);
                for expected in ["eins zwei  ", "eins ", "", ""] {
                    input.delete_to(input.previous_word(), window, cx);
                    assert_eq!(input.text, expected);
                }
            })
            .unwrap();
    }

    #[gpui::test]
    fn editing_respects_graphemes_and_utf16(cx: &mut TestAppContext) {
        let window = cx.add_window(TextInput::new);
        window
            .update(cx, |input, window, cx| {
                input.replace_text_in_range(None, "e🙂漢\nz", window, cx);
                assert_eq!(input.text, "e🙂漢 z", "eine Zeile bleibt eine Zeile");
                // 🙂 belegt in UTF-16 zwei Einheiten, hier vier Bytes.
                input.replace_text_in_range(Some(1..3), "ü", window, cx);
                assert_eq!(input.text, "eü漢 z");
                assert_eq!(input.cursor(), 3);
                input.delete_to(input.previous(), window, cx);
                assert_eq!(input.text, "e漢 z");

                // Eine Eingabemethode ersetzt ihren vorläufigen Text.
                input.replace_and_mark_text_in_range(None, "か", Some(1..1), window, cx);
                input.replace_and_mark_text_in_range(None, "かん", Some(2..2), window, cx);
                assert_eq!(input.text, "eかん漢 z");
                input.replace_text_in_range(None, "感", window, cx);
                assert_eq!(input.text, "e感漢 z");
                assert_eq!(input.marked, None);
            })
            .unwrap();
    }
}
