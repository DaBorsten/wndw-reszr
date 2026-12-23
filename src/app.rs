//! Zustand der App und alles, was er tut: Fenster auflisten, auswählen, Werte übernehmen und
//! anwenden. Die Ansicht in `ui.rs` liest ihn und ruft die Methoden hier auf.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui::{
    AppContext, Context, Entity, FocusHandle, Pixels, Point, RenderImage, ScrollHandle,
    Subscription, Window, WindowAppearance,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::HWND;

use crate::geometry::{self, Field, Geometry, Unit};
use crate::input::{InputEvent, TextInput};
use crate::settings::{Settings, ThemePreference};
use crate::win::{self, Rect, WindowInfo};

pub const REFRESH_INTERVAL: Duration = Duration::from_secs(1);
pub const SIDEBAR_MIN_WIDTH: f32 = 220.0;
pub const SIDEBAR_MAX_WIDTH: f32 = 400.0;
pub const SIDEBAR_DEFAULT_WIDTH: f32 = 280.0;
pub const EDITOR_MIN_WIDTH: f32 = 600.0;

/// Ergebnis des letzten Anwendens. Der Text entsteht erst bei der Anzeige, damit er
/// einem Sprachwechsel folgt.
pub enum Status {
    Applied(Rect),
    AccessDenied,
    Error(String),
}

/// Ein laufendes Ziehen an der Beschriftung eines Felds.
pub struct Scrub {
    pub field: usize,
    /// Alle Felder beim Drücken, für Esc: Am Rand kann das Ziehen auch die Position verschieben.
    pub start: [Field; 4],
    /// Ungerundeter Wert, damit langsames Ziehen nicht an der Rundung hängen bleibt.
    pub precise: f64,
    /// Hier bleibt der Mauszeiger stehen, damit der Weg nicht am Bildschirmrand endet.
    pub anchor: Option<(i32, i32)>,
    /// Letzte Zeigerposition im Fenster, zählt nur ohne `anchor`.
    pub last: Point<Pixels>,
}

pub struct Resizer {
    pub windows: Vec<WindowInfo>,
    /// Symbole je Fensterhandle; `None`, wenn das Fenster keines liefert.
    pub icons: HashMap<isize, Option<Arc<RenderImage>>>,
    pub search: Entity<TextInput>,
    pub selected: Option<HWND>,
    /// Zuletzt gesehene Lage des gewählten Fensters und sein Arbeitsbereich.
    observed: Option<(Rect, Rect)>,
    mover: Option<win::Mover>,
    /// Weckt `poll`, auch aus anderen Threads.
    wake: UnboundedSender<()>,
    pub geo: Geometry,
    pub live: bool,
    pub status: Option<Status>,
    pub settings: Settings,
    pub settings_open: bool,
    /// Die vier Eingabefelder X, Y, Breite, Höhe.
    pub inputs: [Entity<TextInput>; 4],
    pub scrub: Option<Scrub>,
    pub sidebar_width: f32,
    /// Ob Windows Acryl hinter das Fenster legt; sonst sind die Flächen deckend.
    pub acrylic: bool,
    pub focus: FocusHandle,
    pub dialog_focus: FocusHandle,
    pub list_scroll: ScrollHandle,
    pub editor_scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl Resizer {
    pub fn new(settings: Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let inputs = std::array::from_fn(|_| cx.new(|cx| TextInput::new(window, cx)));
        let search = cx.new(|cx| TextInput::new(window, cx));

        let mut subscriptions = vec![
            cx.subscribe_in(&search, window, |this, search, event, window, cx| match event {
                InputEvent::Changed => cx.notify(),
                InputEvent::Submit => window.focus(&this.focus, cx),
                InputEvent::Cancel => {
                    search.update(cx, |search, cx| search.set_text("", cx));
                    window.focus(&this.focus, cx);
                }
                InputEvent::Blur | InputEvent::Step { .. } => {}
            }),
            // GPUI stellt den Rahmen nach dieser Meldung selbst um, deshalb erst im nächsten Bild.
            cx.observe_window_appearance(window, |_, window, cx| {
                cx.on_next_frame(window, |this, window, cx| this.apply_look(window, cx));
                cx.notify();
            }),
        ];
        for (field, input) in inputs.iter().enumerate() {
            subscriptions.push(cx.subscribe_in(input, window, move |this, input, event, window, cx| {
                match *event {
                    InputEvent::Changed => {}
                    InputEvent::Submit => {
                        this.commit_edit(field, cx);
                        window.focus(&this.focus, cx);
                    }
                    InputEvent::Cancel => {
                        this.show_value(field, cx);
                        window.focus(&this.focus, cx);
                    }
                    InputEvent::Blur => this.commit_edit(field, cx),
                    InputEvent::Step { direction, coarse } => {
                        this.commit_edit(field, cx);
                        this.step(field, direction, coarse, cx);
                        input.update(cx, |input, cx| input.select_all(cx));
                    }
                }
            }));
        }

        // Über einen Kanal: Die Meldungen von Windows treffen auch mitten in einem Update ein,
        // dann ließe sich der Zustand nicht anfassen.
        let (wake, woken) = unbounded();
        cx.spawn(async move |this, cx| {
            let mut woken = woken.ready_chunks(64);
            while woken.next().await.is_some() {
                if this.update(cx, |this, cx| this.poll(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(REFRESH_INTERVAL).await;
                let refreshed = this.update(cx, |this, cx| {
                    this.refresh(cx);
                    this.poll(cx);
                });
                if refreshed.is_err() {
                    break;
                }
            }
        })
        .detach();

        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut app = Self {
            windows: Vec::new(),
            icons: HashMap::new(),
            search,
            selected: None,
            observed: None,
            mover: None,
            wake,
            geo: Geometry::default(),
            live: true,
            status: None,
            settings,
            settings_open: false,
            inputs,
            scrub: None,
            sidebar_width: SIDEBAR_DEFAULT_WIDTH,
            acrylic: false,
            focus,
            dialog_focus: cx.focus_handle(),
            list_scroll: ScrollHandle::new(),
            editor_scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        app.apply_look(window, cx);
        app.refresh(cx);
        app.sync_edits(cx);
        app
    }

    pub fn dark(&self, window: &Window) -> bool {
        match self.settings.theme {
            ThemePreference::System => matches!(
                window.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
            ThemePreference::Light => false,
            ThemePreference::Dark => true,
        }
    }

    /// Stellt Fensterrahmen und Acryl auf das gewählte Design ein.
    pub fn apply_look(&mut self, window: &Window, cx: &mut Context<Self>) {
        // Testfenster haben kein Handle.
        if cx.is_test() {
            return;
        }
        if let Ok(handle) = HasWindowHandle::window_handle(window)
            && let RawWindowHandle::Win32(handle) = handle.as_raw()
        {
            let hwnd = HWND(handle.hwnd.get() as *mut _);
            self.acrylic = win::set_acrylic(hwnd, self.dark(window));
        }
        cx.notify();
    }

    /// Holt ab, was am gewählten Fenster passiert ist.
    pub fn poll(&mut self, cx: &mut Context<Self>) {
        if let Some(hwnd) = self.selected
            && let Some(area) = win::work_area(hwnd)
        {
            self.finish_apply(hwnd);
            self.follow(hwnd, area);
        }
        self.sync_edits(cx);
        cx.notify();
    }

    /// Liest die Fensterliste neu und holt Symbole für neue Fenster.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.windows = win::list_windows();
        // Windows vergibt Handles neu, ein altes Symbol darf nicht am neuen Fenster kleben.
        let list = &self.windows;
        let gone = self
            .icons
            .extract_if(|&key, _| !list.iter().any(|w| w.hwnd.0 as isize == key));
        for image in gone.filter_map(|(_, icon)| icon) {
            cx.drop_image(image, None);
        }
        for window in &self.windows {
            self.icons.entry(window.hwnd.0 as isize).or_insert_with(|| {
                let side = win::ICON_SIZE as u32;
                let image = image::RgbaImage::from_raw(side, side, win::icon(window.hwnd)?)?;
                Some(Arc::new(RenderImage::new(vec![image::Frame::new(image)])))
            });
        }
        if self.selected.is_some_and(|hwnd| !win::exists(hwnd)) {
            self.selected = None;
            self.status = None;
            self.mover = None;
            self.scrub = None;
            win::unwatch();
        }
        cx.notify();
    }

    pub fn select(&mut self, hwnd: HWND, cx: &mut Context<Self>) {
        self.selected = Some(hwnd);
        self.status = None;
        self.load_current(hwnd, cx);
        self.observed = observe(hwnd);
        let wake = self.wake.clone();
        win::watch(hwnd, move || {
            let _ = wake.unbounded_send(());
        });
        // Je Auswahl ein eigener: Hängt das alte Fenster, bleibt nur dessen Thread stehen.
        let wake = self.wake.clone();
        self.mover = Some(win::Mover::new(hwnd, move || {
            let _ = wake.unbounded_send(());
        }));
    }

    /// Übernimmt die aktuelle Fensterposition in die Eingabefelder (Einheiten bleiben).
    pub fn load_current(&mut self, hwnd: HWND, cx: &mut Context<Self>) {
        if let (Some(rect), Some(area)) = (win::rect(hwnd), win::work_area(hwnd)) {
            self.geo.load(rect, area);
        }
        for field in 0..4 {
            self.show_value(field, cx);
        }
        cx.notify();
    }

    pub fn area(&self) -> Option<Rect> {
        win::work_area(self.selected?)
    }

    /// Übernimmt im Live-Modus Änderungen, die nicht von dieser App stammen, etwa wenn
    /// das Fenster verschoben oder die Skalierung in Windows umgestellt wurde.
    fn follow(&mut self, hwnd: HWND, area: Rect) {
        let observed = win::rect(hwnd).map(|rect| (rect, area));
        if observed == self.observed {
            return;
        }
        self.observed = observed;
        // Solange eine eigene Änderung aussteht, ist jede Bewegung des Fensters deren Folge.
        let busy = self.mover.as_ref().is_some_and(win::Mover::busy);
        if self.live
            && !busy
            && self.scrub.is_none()
            && let Some((rect, _)) = observed
        {
            self.geo.set_target(rect, area);
            self.status = None;
        }
    }

    /// Das Ergebnis holt `finish_apply` ab, sobald das Fenster reagiert hat.
    pub fn apply(&mut self, area: Rect, cx: &mut Context<Self>) {
        self.geo.clamp_to_area(area);
        let target = self.geo.target_rect(area);
        if let Some(mover) = &mut self.mover {
            mover.request(target);
        }
        self.sync_edits(cx);
        cx.notify();
    }

    fn finish_apply(&mut self, hwnd: HWND) {
        let Some((target, result)) = self.mover.as_mut().and_then(win::Mover::poll) else {
            return;
        };
        // Die eigene Änderung soll nicht als fremde gelten.
        self.observed = observe(hwnd);
        self.status = Some(match result {
            // Das Fenster kann abweichen, etwa wegen seiner Mindestgröße.
            Ok(()) => Status::Applied(self.observed.map_or(target, |(rect, _)| rect)),
            Err(win::SetError::AccessDenied) => Status::AccessDenied,
            Err(win::SetError::Other(message)) => Status::Error(message),
        });
    }

    /// Nach jeder Änderung eines Werts: im Arbeitsbereich halten und im Live-Modus anwenden.
    pub fn changed(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let Some(area) = self.area() else { return };
        // Bei „Position nachrücken“ kann die neue Größe über den Rand ragen.
        self.geo.clamp_to_area(area);
        if self.live {
            self.apply(area, cx);
        }
        self.sync_edits(cx);
    }

    /// Setzt ein Feld auf `value` in seiner Einheit, begrenzt auf die zulässigen Werte.
    pub fn set_value(&mut self, field: usize, value: f64, cx: &mut Context<Self>) {
        let Some(area) = self.area() else { return };
        let (min, max) = self.geo.bounds(field, area);
        self.geo.fields[field].value = value.max(min).min(max);
        self.changed(cx);
    }

    pub fn set_unit(&mut self, field: usize, unit: Unit, cx: &mut Context<Self>) {
        let Some(area) = self.area() else { return };
        let (origin, extent) = geometry::axis(field, area);
        self.geo.fields[field].set_unit(unit, origin, extent);
        self.show_value(field, cx);
        cx.notify();
    }

    /// Übernimmt den getippten Wert eines Felds. Unlesbares stellt den alten Wert wieder her.
    pub fn commit_edit(&mut self, field: usize, cx: &mut Context<Self>) {
        let text = self.inputs[field].read(cx).text().clone();
        // Unverändert heißt nicht anwenden: Der Text ist gerundet, der Wert nicht.
        if text != self.geo.fields[field].text()
            && let Some(value) = Field::parse(&text)
        {
            self.set_value(field, value, cx);
        }
        self.show_value(field, cx);
    }

    /// Eine Stufe mit den Pfeiltasten: 1 px oder 0,1 %, mit Umschalt zehnmal so viel.
    pub fn step(&mut self, field: usize, direction: f64, coarse: bool, cx: &mut Context<Self>) {
        let base = match self.geo.fields[field].unit {
            Unit::Px => 1.0,
            Unit::Percent => 0.1,
        };
        let step = if coarse { base * 10.0 } else { base };
        let value = self.geo.fields[field].value + direction * step;
        let value = (value * 100.0).round() / 100.0;
        self.set_value(field, value, cx);
        self.show_value(field, cx);
    }

    pub fn start_scrub(&mut self, field: usize, at: Point<Pixels>, cx: &mut Context<Self>) {
        let value = self.geo.fields[field].value;
        // In Tests liefe sonst der Mauszeiger des Rechners mit.
        let anchor = if cx.is_test() { None } else { win::cursor_pos() };
        self.scrub = Some(Scrub { field, start: self.geo.fields, precise: value, anchor, last: at });
        cx.notify();
    }

    /// Verrechnet den Weg der Maus seit dem letzten Aufruf: nach rechts und oben mehr.
    pub fn drag_scrub(&mut self, at: Point<Pixels>, slow: bool, scale: f32, cx: &mut Context<Self>) {
        let Some(area) = self.area() else { return };
        let Some(scrub) = &mut self.scrub else { return };
        let points = match scrub.anchor {
            Some(anchor) => match win::cursor_pos() {
                Some(pos) if pos != anchor => {
                    win::set_cursor_pos(anchor);
                    ((pos.0 - anchor.0) - (pos.1 - anchor.1)) as f32 / scale
                }
                _ => return,
            },
            None => {
                let d = at - std::mem::replace(&mut scrub.last, at);
                f32::from(d.x - d.y)
            }
        };
        let field = scrub.field;
        let (speed, step) = match (self.geo.fields[field].unit, slow) {
            (Unit::Px, false) => (1.0, 1.0),
            (Unit::Px, true) => (0.1, 1.0),
            (Unit::Percent, false) => (0.1, 10.0),
            (Unit::Percent, true) => (0.01, 100.0),
        };
        let (min, max) = self.geo.bounds(field, area);
        scrub.precise = (scrub.precise + points as f64 * speed).max(min).min(max);
        let value = (scrub.precise * step).round() / step;
        self.set_value(field, value, cx);
    }

    /// Bricht das Ziehen ab, es gelten wieder die Werte vom Beginn.
    pub fn cancel_scrub(&mut self, cx: &mut Context<Self>) {
        if let Some(scrub) = self.scrub.take() {
            self.geo.fields = scrub.start;
            self.changed(cx);
        }
    }

    /// Hält die Eingabefelder auf dem Stand der Werte. Ein Feld mit getipptem,
    /// noch nicht übernommenem Text behält ihn.
    pub fn sync_edits(&mut self, cx: &mut Context<Self>) {
        for field in 0..4 {
            if !self.inputs[field].read(cx).edited {
                self.show_value(field, cx);
            }
        }
    }

    /// Zeigt den Wert eines Felds, auch wenn es gerade bearbeitet wird.
    fn show_value(&mut self, field: usize, cx: &mut Context<Self>) {
        let text = self.geo.fields[field].text();
        self.inputs[field].update(cx, |input, cx| input.set_text(text, cx));
    }

    pub fn title(&self, hwnd: HWND) -> &str {
        self.windows
            .iter()
            .find(|window| window.hwnd == hwnd)
            .map_or("", |window| window.title.as_str())
    }

    /// Größte Breite der Seitenleiste, bei der der Editor seine Mindestbreite behält.
    pub fn sidebar_max(window_width: f32) -> f32 {
        (window_width - EDITOR_MIN_WIDTH).clamp(SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH)
    }
}

fn observe(hwnd: HWND) -> Option<(Rect, Rect)> {
    Some((win::rect(hwnd)?, win::work_area(hwnd)?))
}
