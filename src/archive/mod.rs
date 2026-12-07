pub mod model;
pub mod review;

use std::time::Duration;

use iced::alignment::Horizontal;
use iced::futures::channel::oneshot;
use iced::keyboard::{self, key::Named};
use iced::widget::{Space, button, column, container, operation, row, rule, scrollable, text, text_input};
use iced::{Background, Border, Color, Element, Event, Font, Length, Padding, Point, Size, Subscription, Task, Theme, event, window};

use crate::config::{self, Config};
use crate::desktop::Monitor;
use crate::history::{Entry, Query, Store};
use crate::lang;
use crate::model::Translation;
use crate::theme::{self, Color as PockColor};
use model::{Archive, Effect, Key, LIMIT};
use review::{ReviewEffect, SESSION_LIMIT, Session};

const SEARCH: &str = "search";
const LIST: &str = "list";
const ROW: f32 = 58.0;
const TOP: f32 = 68.0;
const BOTTOM: f32 = 42.0;
const PAD: u16 = 20;
const HOLD: Duration = Duration::from_secs(10);
const LIST_SHARE: f32 = 4.0 / 9.0;

#[derive(Debug, Clone)]
enum Msg {
    Key(Key),
    Query(String),
    Select(usize),
    Scrolled(f32),
    Resized(Size),
    Starred(i64, bool, String),
    Due(i64),
    Refreshed(i64, Box<Result<Translation, String>>),
    Opened(Result<(), String>),
    CloseRequested,
}

struct State {
    archive: Archive,
    review: Option<Session>,
    review_note: Option<String>,
    speaker: crate::speech::Speaker,
    store: Store,
    config: Config,
    colors: Colors,
    font: Font,
    size: f32,
    offset: f32,
    window: Size,
}

#[derive(Debug, Clone, Copy)]
struct Colors {
    bg: Color,
    fg: Color,
    dim: Color,
    accent: Color,
    border: Color,
}

fn color(c: PockColor) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a as f32 / 255.0)
}

pub fn window_size(monitor_w: f32, monitor_h: f32) -> Size {
    let w = (monitor_w * 0.5).clamp(820.0, 1280.0).min(monitor_w * 0.95);
    let h = (monitor_h * 0.6).clamp(480.0, 880.0).min(monitor_h * 0.9);
    Size::new(w.round(), h.round())
}

pub fn fit(s: &str, max_chars: usize) -> String {
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max_chars {
        return flat;
    }
    let keep: String = flat.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{}\u{2026}", keep.trim_end())
}

fn screen(config: &Config) -> (Colors, Option<Monitor>) {
    use x11rb::connection::Connection;
    let (xres, monitor) = x11rb::connect(None)
        .ok()
        .and_then(|(conn, screen)| {
            let root = conn.setup().roots.get(screen)?.root;
            let atoms = crate::x11::Atoms::new(&conn).ok()?.reply().ok()?;
            let xres = crate::x11::resource_text(&conn, root, &atoms);
            let monitor = crate::x11::pointer(&conn, root).ok().and_then(|p| crate::x11::monitors(&conn, root).ok().map(|m| crate::x11::monitor_at(&m, p)));
            Some((xres, monitor))
        })
        .unwrap_or_default();
    let monitor = if crate::wayland::wanted() { crate::wayland::active_monitor().or(monitor) } else { monitor };
    let t = theme::load(config, &xres);
    let colors = Colors { bg: color(t.background), fg: color(t.foreground), dim: color(t.dim), accent: color(t.accent), border: color(t.border) };
    (colors, monitor)
}

pub fn run(config: Config, review: bool) -> Result<(), String> {
    if std::env::var_os("WINIT_X11_SCALE_FACTOR").is_none() {
        unsafe { std::env::set_var("WINIT_X11_SCALE_FACTOR", "1") };
    }
    let store = Store::open(&config::history_path()).map_err(|e| e.to_string())?;
    let (colors, monitor) = screen(&config);
    let font = Font::with_name(Box::leak(config.popup.font.clone().into_boxed_str()));
    let size = config.popup.font_size;
    let (start, position) = match monitor {
        Some(m) => {
            let s = window_size(m.w as f32, m.h as f32);
            let at = Point::new(m.x as f32 + (m.w as f32 - s.width) / 2.0, m.y as f32 + (m.h as f32 - s.height) / 2.0);
            (s, window::Position::Specific(at))
        }
        None => (window_size(1920.0, 1080.0), window::Position::Centered),
    };
    let cell = std::sync::Mutex::new(Some((store, config)));
    let boot = move || {
        let (store, config) = cell.lock().unwrap_or_else(|e| e.into_inner()).take().expect("the archive starts once");
        let speaker =
            crate::speech::Speaker::new(config.speech.provider, Duration::from_millis(config.engines.timeout_ms)).with_url(config.speech.google_url.clone());
        let mut state =
            State { archive: Archive::new(), review: None, review_note: None, speaker, store, config, colors, font, size, offset: 0.0, window: start };
        state.search(String::new());
        if review {
            state.start_review();
        }
        state
    };
    let window = window::Settings {
        size: start,
        position,
        resizable: false,
        exit_on_close_request: false,
        platform_specific: window::settings::PlatformSpecific { application_id: "pock".to_string(), ..Default::default() },
        ..Default::default()
    };
    iced::application(boot, State::update, State::view)
        .title(|_: &State| "pock".to_string())
        .theme(State::theme)
        .subscription(State::subscription)
        .default_font(font)
        .window(window)
        .run()
        .map_err(|e| e.to_string())
}

fn open_in_popup(text: String, target: String) -> Task<Msg> {
    let (tx, rx) = oneshot::channel();
    std::thread::spawn(move || {
        let socket = crate::ipc::socket_path();
        let request = crate::ipc::Request::Popup { text: Some(text), target: Some(target) };
        let result = std::env::current_exe()
            .map_err(|e| e.to_string())
            .and_then(|exe| crate::ipc::ensure_daemon(&socket, &exe, Duration::from_secs(3)).map_err(|e| e.to_string()))
            .and_then(|()| crate::ipc::send(&socket, &request, Some(Duration::from_secs(5))).map_err(|e| e.to_string()))
            .and_then(|r| if r.ok { Ok(()) } else { Err(r.error.unwrap_or_else(|| "the popup did not open".to_string())) });
        let _ = tx.send(result);
    });
    Task::perform(async move { rx.await.unwrap_or(Ok(())) }, Msg::Opened)
}

fn key_of(event: Event, status: event::Status, _id: window::Id) -> Option<Msg> {
    match event {
        Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, text, .. }) => {
            if modifiers.control() || modifiers.alt() || modifiers.logo() {
                return None;
            }
            let k = match key.as_ref() {
                keyboard::Key::Named(Named::Escape) => Key::Escape,
                keyboard::Key::Named(Named::Enter) => Key::Enter,
                keyboard::Key::Named(Named::ArrowUp) => Key::Up,
                keyboard::Key::Named(Named::ArrowDown) => Key::Down,
                _ if status == event::Status::Captured => return None,
                _ => Key::Char(text.as_deref().and_then(|t| t.chars().next())?),
            };
            Some(Msg::Key(k))
        }
        Event::Window(window::Event::Resized(size)) => Some(Msg::Resized(size)),
        Event::Window(window::Event::CloseRequested) => Some(Msg::CloseRequested),
        _ => None,
    }
}

fn side<'a>(t: iced::widget::Text<'a>, code: &str) -> container::Container<'a, Msg> {
    container(t).width(Length::Fill).align_x(if lang::is_rtl(code) { Horizontal::Right } else { Horizontal::Left })
}

impl State {
    fn subscription(&self) -> Subscription<Msg> {
        event::listen_with(key_of)
    }

    fn theme(&self) -> Theme {
        let c = self.colors;
        Theme::custom("pock", iced::theme::Palette { background: c.bg, text: c.fg, primary: c.accent, success: c.accent, warning: c.accent, danger: c.accent })
    }

    fn search(&mut self, text: String) {
        self.archive.set_pairs(self.store.language_pairs().unwrap_or_default());
        let filter = self.archive.filter();
        let (from, to) = filter.pair.clone().unzip();
        let q = Query { text: (!text.trim().is_empty()).then_some(text), from, to, starred_only: filter.starred, limit: Some(LIMIT + 1), ..Default::default() };
        match self.store.search(&q) {
            Ok(entries) => self.archive.results(entries),
            Err(e) => {
                self.archive.results(Vec::new());
                self.archive.notify(e.to_string());
            }
        }
        self.offset = 0.0;
    }

    fn start_review(&mut self) {
        let now = crate::history::now();
        let (cards, note) = match self.store.due_reviews(now, SESSION_LIMIT) {
            Ok(cards) => (cards, None),
            Err(e) => (Vec::new(), Some(e.to_string())),
        };
        self.review = Some(Session::new(cards));
        self.review_note = note;
    }

    fn apply_review(&mut self, effects: Vec<ReviewEffect>) -> Task<Msg> {
        for effect in effects {
            match effect {
                ReviewEffect::Save { id, due, interval } => {
                    if let Err(e) = self.store.set_review(id, due, interval) {
                        self.review_note = Some(e.to_string());
                    }
                }
                ReviewEffect::Speak { text, lang } => {
                    if self.speaker.is_playing() {
                        self.speaker.stop();
                    } else if let Err(e) = self.speaker.speak(&text, &lang) {
                        self.review_note = Some(e.to_string());
                    }
                }
                ReviewEffect::Leave => {
                    self.speaker.stop();
                    self.review = None;
                    self.review_note = None;
                    self.search(self.archive.query_text().to_string());
                }
            }
        }
        Task::none()
    }

    fn update(&mut self, msg: Msg) -> Task<Msg> {
        if let (Msg::Key(k), Some(session)) = (&msg, self.review.as_mut()) {
            let effects = session.key(*k, crate::history::now());
            return self.apply_review(effects);
        }
        let effects = match msg {
            Msg::Key(k) => {
                let before = self.archive.selected();
                let effects = self.archive.key(k);
                if self.archive.selected() != before {
                    return Task::batch([self.apply(effects), self.reveal()]);
                }
                effects
            }
            Msg::Query(q) => self.archive.query(q),
            Msg::Select(i) => self.archive.select(i),
            Msg::Scrolled(y) => {
                self.offset = y;
                Vec::new()
            }
            Msg::Resized(s) => {
                self.window = s;
                Vec::new()
            }
            Msg::Starred(id, on, notice) => {
                self.archive.starred(id, on, notice);
                Vec::new()
            }
            Msg::Due(id) => self.archive.due(id),
            Msg::Refreshed(id, result) => {
                self.refreshed(id, *result);
                Vec::new()
            }
            Msg::Opened(result) => {
                if let Err(e) = result {
                    self.archive.notify(e);
                }
                Vec::new()
            }
            Msg::CloseRequested => self.archive.close(),
        };
        self.apply(effects)
    }

    fn reveal(&mut self) -> Task<Msg> {
        let view = (self.window.height - TOP - BOTTOM).max(ROW);
        let top = self.archive.selected() as f32 * ROW;
        let target = if top < self.offset {
            top
        } else if top + ROW > self.offset + view {
            top + ROW - view
        } else {
            return Task::none();
        };
        self.offset = target;
        operation::scroll_to(LIST, scrollable::AbsoluteOffset { x: None, y: Some(target) })
    }

    fn apply(&mut self, effects: Vec<Effect>) -> Task<Msg> {
        let mut tasks = Vec::new();
        for effect in effects {
            match effect {
                Effect::Search(q) => {
                    self.search(q);
                    tasks.push(operation::scroll_to(LIST, scrollable::AbsoluteOffset { x: None, y: Some(0.0) }));
                }
                Effect::Star { id, on } => tasks.push(self.star(id, on)),
                Effect::Copy(t) => tasks.push(iced::clipboard::write(t)),
                Effect::Hold(id) => {
                    let (tx, rx) = oneshot::channel();
                    std::thread::spawn(move || {
                        std::thread::sleep(HOLD);
                        let _ = tx.send(());
                    });
                    tasks.push(Task::perform(async move { rx.await.ok() }, move |_| Msg::Due(id)));
                }
                Effect::Commit(id) => {
                    if let Err(e) = self.store.delete(id) {
                        self.archive.notify(e.to_string());
                    }
                }
                Effect::FocusSearch => tasks.push(operation::focus(SEARCH)),
                Effect::LeaveSearch => tasks.push(operation::focus(LIST)),
                Effect::Refresh(id) => tasks.push(self.refresh(id)),
                Effect::Review => self.start_review(),
                Effect::Open { text, target } => tasks.push(open_in_popup(text, target)),
                Effect::Close => tasks.push(iced::exit()),
            }
        }
        Task::batch(tasks)
    }

    fn refresh(&mut self, id: i64) -> Task<Msg> {
        let entry = match self.store.get(id) {
            Ok(Some(e)) => e,
            Ok(None) => return Task::none(),
            Err(e) => {
                self.archive.notify(e.to_string());
                return Task::none();
            }
        };
        let config = self.config.clone();
        let (tx, rx) = oneshot::channel();
        std::thread::spawn(move || {
            let t = &entry.translation;
            let result = crate::engine::build_chain(&config.engines, None).map_err(|e| e.to_string()).and_then(|chain| {
                crate::route::translate_routed(&chain, &t.source_text, Some(&t.source_lang), Some(&t.target_lang), &config.languages).map_err(|e| e.summary())
            });
            let _ = tx.send(result);
        });
        Task::perform(async move { rx.await.unwrap_or_else(|_| Err("the engines did not answer".to_string())) }, move |r| Msg::Refreshed(id, Box::new(r)))
    }

    fn refreshed(&mut self, id: i64, result: Result<Translation, String>) {
        let mut t = match result {
            Ok(t) => t,
            Err(e) => return self.archive.notify(e),
        };
        let saved = match self.store.get(id) {
            Ok(Some(e)) => e,
            Ok(None) => return,
            Err(e) => return self.archive.notify(e.to_string()),
        };
        t.source_text = saved.translation.source_text.clone();
        t.source_lang = saved.translation.source_lang.clone();
        t.target_lang = saved.translation.target_lang.clone();
        let engine = t.engine.clone();
        match self.store.record(&t, saved.origin, crate::history::now()).and_then(|_| self.store.get(id)) {
            Ok(Some(e)) => self.archive.refreshed(e, format!("Updated from {engine}")),
            Ok(None) => {}
            Err(e) => self.archive.notify(e.to_string()),
        }
    }

    fn star(&mut self, id: i64, on: bool) -> Task<Msg> {
        if let Err(e) = self.store.set_starred(id, on) {
            self.archive.notify(e.to_string());
            return Task::none();
        }
        if !on || !self.config.anki.enabled {
            self.archive.starred(id, on, if on { "Starred" } else { "Unstarred" }.to_string());
            return Task::none();
        }
        self.archive.starred(id, on, "Starred, sending to Anki".to_string());
        let config = self.config.clone();
        let (tx, rx) = oneshot::channel();
        std::thread::spawn(move || {
            let report = crate::anki::send_starred(&config, id);
            let notice =
                crate::anki::star_notice(&report, id).or_else(|| report.failed.first().map(|(_, why)| why.clone())).unwrap_or_else(|| "Starred".to_string());
            let _ = tx.send(notice);
        });
        Task::perform(async move { rx.await.unwrap_or_else(|_| "Starred".to_string()) }, move |notice| Msg::Starred(id, true, notice))
    }

    fn label(&self, s: impl Into<String>, color: Color) -> iced::widget::Text<'static> {
        text(s.into()).size(self.size).color(color)
    }

    fn bold(&self) -> Font {
        Font { weight: iced::font::Weight::Bold, ..self.font }
    }

    fn line(&self) -> Element<'static, Msg> {
        let c = self.colors.border;
        rule::horizontal(1).style(move |_| rule::Style { color: c, radius: 0.0.into(), fill_mode: rule::FillMode::Full, snap: true }).into()
    }

    fn view(&self) -> Element<'_, Msg> {
        if let Some(session) = &self.review {
            return self.review_view(session);
        }
        let c = self.colors;
        let search =
            text_input("search your history", self.archive.query_text()).id(SEARCH).on_input(Msg::Query).size(self.size).padding(Padding::from([8, 12])).style(
                move |_, status| text_input::Style {
                    background: Background::Color(Color { a: 0.04, ..c.fg }),
                    border: Border {
                        color: if matches!(status, text_input::Status::Focused { .. }) { c.accent } else { c.border },
                        width: 1.0,
                        radius: 8.0.into(),
                    },
                    icon: c.dim,
                    placeholder: c.dim,
                    value: c.fg,
                    selection: Color { a: 0.35, ..c.accent },
                },
            );
        let filter = self.label(self.archive.filter_label().unwrap_or_default(), c.accent).size(self.size * 0.9);
        let top = container(row![search, filter, self.label(self.archive.count_label(), c.dim).size(self.size * 0.9)].spacing(16).align_y(iced::Center))
            .padding(Padding::from([0, PAD]))
            .height(TOP)
            .align_y(iced::Center);
        let divider = rule::vertical(1).style(move |_| rule::Style { color: c.border, radius: 0.0.into(), fill_mode: rule::FillMode::Full, snap: true });
        let body =
            row![container(self.list()).width(Length::FillPortion(4)), divider, container(self.detail()).width(Length::FillPortion(5)),].height(Length::Fill);
        container(column![top, self.line(), body, self.line(), self.footer()])
            .style(move |_| container::Style { background: Some(Background::Color(c.bg)), text_color: Some(c.fg), ..Default::default() })
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn footer(&self) -> Element<'_, Msg> {
        let keys = [
            ("k j", "move"),
            ("/", "search"),
            ("enter", "popup"),
            ("s", "star"),
            ("S", "starred"),
            ("l", "languages"),
            ("r", "refresh"),
            ("v", "review"),
            ("d", "delete"),
            ("esc", "close"),
        ];
        self.hints(self.archive.notice(), &keys)
    }

    fn hints(&self, notice: Option<&str>, keys: &[(&'static str, &'static str)]) -> Element<'_, Msg> {
        let c = self.colors;
        let small = self.size * 0.85;
        let content: Element<'_, Msg> = match notice {
            Some(n) => self.label(n.to_string(), c.accent).size(small).into(),
            None => row(keys
                .iter()
                .map(|(k, what)| row![self.label(*k, c.accent).size(small).font(self.bold()), self.label(*what, c.dim).size(small)].spacing(6).into()))
            .spacing(20)
            .into(),
        };
        container(content).padding(Padding::from([0, PAD])).height(BOTTOM).align_y(iced::Center).into()
    }

    fn review_view(&self, session: &Session) -> Element<'_, Msg> {
        let c = self.colors;
        let counts = format!("{} left  \u{00B7}  {} reviewed", session.left(), session.reviewed());
        let top = container(
            row![self.label("review", c.accent).font(self.bold()), Space::new().width(Length::Fill), self.label(counts, c.dim).size(self.size * 0.9)]
                .align_y(iced::Center),
        )
        .padding(Padding::from([0, PAD]))
        .height(TOP)
        .align_y(iced::Center);
        let body: Element<'_, Msg> = match session.current() {
            Some(card) => {
                let t = &card.entry.translation;
                let mut col = column![self.label(t.source_text.clone(), c.fg).size(self.size * 2.0).font(self.bold())].spacing(14).align_x(iced::Center);
                if session.shown() {
                    col = col.push(container(self.line()).width(320)).push(self.label(t.text.clone(), c.fg).size(self.size * 1.6));
                    if let Some(r) = t.source_translit.as_ref().or(t.target_translit.as_ref()) {
                        col = col.push(self.label(r.clone(), c.dim));
                    }
                    let sep = if lang::is_rtl(&t.target_lang) { "\u{060C} " } else { ", " };
                    for g in t.dictionary.iter().take(2) {
                        let words: Vec<&str> = g.entries.iter().take(6).map(|w| w.word.as_str()).collect();
                        col = col.push(
                            row![self.label(g.pos.clone(), c.accent).size(self.size * 0.85), self.label(words.join(sep), c.fg)]
                                .spacing(10)
                                .align_y(iced::Center),
                        );
                    }
                    if let Some(x) = t.examples.first() {
                        col = col.push(self.label(format!("\u{201C}{x}\u{201D}"), c.dim).size(self.size * 0.92));
                    }
                    let pair = format!("{} \u{2192} {}", lang::name(&t.source_lang), lang::name(&t.target_lang)).to_lowercase();
                    col = col.push(self.label(pair, c.dim).size(self.size * 0.85));
                }
                col.into()
            }
            None => {
                let title = if session.reviewed() == 0 { "nothing to review right now" } else { "all done for now" };
                let now = crate::history::now();
                let next = match self.store.next_review(now) {
                    Ok(Some(due)) => format!("the next word is due {}", crate::review::when(due, now)),
                    _ => "star words with f in the popup or s in the list to review them here".to_string(),
                };
                column![self.label(title, c.fg).size(self.size * 1.4), self.label(next, c.dim)].spacing(10).align_x(iced::Center).into()
            }
        };
        let body = container(body).width(Length::Fill).height(Length::Fill).padding(PAD).align_x(iced::Center).align_y(iced::Center);
        let keys: &[(&'static str, &'static str)] = match (session.current(), session.shown()) {
            (None, _) => &[("esc", "back to the list")],
            (Some(_), false) => &[("space", "show"), ("p", "hear"), ("esc", "back to the list")],
            (Some(_), true) => &[("1", "again"), ("2", "hard"), ("3", "good"), ("4", "easy"), ("p", "hear"), ("esc", "back to the list")],
        };
        container(column![top, self.line(), body, self.line(), self.hints(self.review_note.as_deref(), keys)])
            .style(move |_| container::Style { background: Some(Background::Color(c.bg)), text_color: Some(c.fg), ..Default::default() })
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn row_chars(&self) -> usize {
        let width = self.window.width * LIST_SHARE - f32::from(PAD) * 2.0 - 24.0;
        (width / (self.size * 0.56)).max(8.0) as usize
    }

    fn list(&self) -> Element<'_, Msg> {
        let c = self.colors;
        if self.archive.entries().is_empty() {
            let empty = if self.archive.query_text().is_empty() && !self.archive.filtered() { "nothing translated yet" } else { "nothing matches" };
            return container(self.label(empty, c.dim)).padding(PAD).into();
        }
        let chars = self.row_chars();
        let rows = self.archive.entries().iter().enumerate().map(|(i, e)| self.list_row(i, e, chars));
        scrollable(column(rows)).id(LIST).on_scroll(|v| Msg::Scrolled(v.absolute_offset().y)).height(Length::Fill).into()
    }

    fn list_row(&self, i: usize, e: &Entry, chars: usize) -> Element<'_, Msg> {
        let c = self.colors;
        let selected = i == self.archive.selected();
        let t = &e.translation;
        let mark = container(self.label(if e.starred { "\u{2605}" } else { "" }, c.accent).size(self.size * 0.8)).width(16);
        let lines = column![
            side(self.label(fit(&t.source_text, chars), c.fg).wrapping(text::Wrapping::None), &t.source_lang),
            side(self.label(fit(&t.text, chars), if selected { c.fg } else { c.dim }).size(self.size * 0.92).wrapping(text::Wrapping::None), &t.source_lang),
        ]
        .spacing(2);
        button(row![mark, lines].spacing(8).height(Length::Fill).align_y(iced::Center))
            .on_press(Msg::Select(i))
            .height(ROW)
            .width(Length::Fill)
            .padding(Padding::from([0, PAD]))
            .style(move |_, status| button::Style {
                background: Some(Background::Color(if selected {
                    Color { a: 0.18, ..c.accent }
                } else if matches!(status, button::Status::Hovered) {
                    Color { a: 0.05, ..c.fg }
                } else {
                    c.bg
                })),
                text_color: c.fg,
                border: Border::default(),
                ..Default::default()
            })
            .into()
    }

    fn detail(&self) -> Element<'_, Msg> {
        let c = self.colors;
        let Some(e) = self.archive.selected_entry() else { return Space::new().into() };
        let t = &e.translation;
        let mut head = column![
            side(self.label(t.source_text.clone(), c.fg).size(self.size * 1.4).font(self.bold()), &t.source_lang),
            side(self.label(t.text.clone(), c.fg).size(self.size * 1.25), &t.source_lang),
        ]
        .spacing(8);
        if let Some(r) = t.source_translit.as_ref().or(t.target_translit.as_ref()) {
            head = head.push(side(self.label(r.clone(), c.dim).size(self.size * 0.92), &t.source_lang));
        }
        let mut col = column![head].spacing(18);
        if !t.dictionary.is_empty() {
            let sep = if lang::is_rtl(&t.target_lang) { "\u{060C} " } else { ", " };
            let lines = t.dictionary.iter().take(4).map(|g| {
                let words: Vec<&str> = g.entries.iter().take(6).map(|w| w.word.as_str()).collect();
                row![container(self.label(g.pos.clone(), c.accent).size(self.size * 0.85)).width(72), side(self.label(words.join(sep), c.fg), &t.source_lang),]
                    .spacing(12)
                    .align_y(iced::Center)
                    .into()
            });
            col = col.push(self.line()).push(column(lines).spacing(8));
        }
        if let Some(x) = t.examples.first() {
            col = col.push(self.label(format!("\u{201C}{x}\u{201D}"), c.dim).size(self.size * 0.92));
        }
        let name = |code: &str| lang::name(code).to_lowercase();
        let mut pair = format!("{} \u{2192} {}", name(&t.source_lang), name(&t.target_lang));
        if !t.engine.is_empty() {
            pair.push_str(&format!("  \u{00B7}  {}", t.engine));
        }
        let times = if e.use_count == 1 { "used once".to_string() } else { format!("used {} times", e.use_count) };
        let mut meta = column![
            self.label(pair, c.dim).size(self.size * 0.85),
            self.label(format!("{times}  \u{00B7}  last on {}", day(e.last_used)), c.dim).size(self.size * 0.85)
        ]
        .spacing(4);
        if e.starred {
            meta = meta.push(self.label("\u{2605} starred", c.accent).size(self.size * 0.85));
        }
        col = col.push(self.line()).push(meta);
        scrollable(container(col).padding(Padding::from([PAD, PAD + 4]))).height(Length::Fill).into()
    }
}

fn day(unix: i64) -> String {
    let local = crate::output::local_time(unix);
    let month = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"][local.month() as usize - 1];
    format!("{} {month} {}", local.day(), local.year())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_is_about_half_the_screen() {
        assert_eq!(window_size(1920.0, 1080.0), Size::new(960.0, 648.0));
        assert_eq!(window_size(2560.0, 1440.0), Size::new(1280.0, 864.0));
        assert_eq!(window_size(3840.0, 2160.0), Size::new(1280.0, 880.0));
    }

    #[test]
    fn small_screens_get_a_usable_window_that_still_fits() {
        assert_eq!(window_size(1366.0, 768.0), Size::new(820.0, 480.0));
        assert_eq!(window_size(800.0, 500.0), Size::new(760.0, 450.0));
    }

    #[test]
    fn long_text_is_shortened_with_an_ellipsis() {
        assert_eq!(fit("good morning", 20), "good morning");
        assert_eq!(fit("The market wakes up before the sun does.", 15), "The market wak\u{2026}");
        assert_eq!(fit("one\n  two", 20), "one two");
        assert_eq!(fit("كيف حالك اليوم؟", 8), "كيف حال\u{2026}");
    }
}
