pub mod model;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use iced::alignment::Horizontal;
use iced::futures::channel::oneshot;
use iced::keyboard::{self, key::Named};
use iced::widget::{Space, button, column, container, operation, row, rule, scrollable, text, text_input};
use iced::{Background, Border, Color, Element, Event, Font, Length, Padding, Size, Subscription, Task, Theme, event, window};

use crate::config::{self, Config};
use crate::history::{Query, Store};
use crate::lang;
use crate::theme::{self, Color as PockColor};
use model::{Archive, Effect, Key, LIMIT};

const SEARCH: &str = "search";
const LIST: &str = "list";
const ROW: f32 = 40.0;
const TOP: f32 = 64.0;
const BOTTOM: f32 = 44.0;
const HOLD: Duration = Duration::from_secs(10);
const START: Size = Size::new(1000.0, 640.0);

#[derive(Debug, Clone)]
enum Msg {
    Key(Key),
    Query(String),
    Select(usize),
    Scrolled(f32),
    Resized(f32),
    Starred(i64, bool, String),
    Due(i64),
    CloseRequested,
}

struct State {
    archive: Archive,
    store: Store,
    config: Config,
    colors: Colors,
    font: Font,
    size: f32,
    offset: f32,
    height: f32,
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

fn load_colors(config: &Config) -> Colors {
    use x11rb::connection::Connection;
    let xres = x11rb::connect(None)
        .ok()
        .and_then(|(conn, screen)| {
            let root = conn.setup().roots.get(screen)?.root;
            let atoms = crate::x11::Atoms::new(&conn).ok()?.reply().ok()?;
            Some(crate::x11::resource_text(&conn, root, &atoms))
        })
        .unwrap_or_default();
    let wal = if config.theme.pywal { std::fs::read_to_string(theme::pywal_path()).ok().and_then(|j| theme::pywal(&j)) } else { None };
    let t = theme::resolve(&config.colors, &theme::xresources(&xres), wal.as_ref());
    Colors { bg: color(t.background), fg: color(t.foreground), dim: color(t.dim), accent: color(t.accent), border: color(t.border) }
}

pub fn run(config: Config) -> Result<(), String> {
    let store = Store::open(&config::history_path()).map_err(|e| e.to_string())?;
    let colors = load_colors(&config);
    let font = Font::with_name(Box::leak(config.popup.font.clone().into_boxed_str()));
    let size = config.popup.font_size;
    let cell = std::sync::Mutex::new(Some((store, config)));
    let boot = move || {
        let (store, config) = cell.lock().unwrap_or_else(|e| e.into_inner()).take().expect("the archive starts once");
        let mut state = State { archive: Archive::new(), store, config, colors, font, size, offset: 0.0, height: START.height };
        state.search(String::new());
        state
    };
    let window = window::Settings {
        size: START,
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

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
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
        Event::Window(window::Event::Resized(size)) => Some(Msg::Resized(size.height)),
        Event::Window(window::Event::CloseRequested) => Some(Msg::CloseRequested),
        _ => None,
    }
}

impl State {
    fn subscription(&self) -> Subscription<Msg> {
        event::listen_with(key_of)
    }

    fn theme(&self) -> Theme {
        let c = self.colors;
        Theme::custom(
            "pock",
            iced::theme::Palette { background: c.bg, text: c.fg, primary: c.accent, success: c.accent, warning: c.accent, danger: c.accent },
        )
    }

    fn search(&mut self, text: String) {
        let q = Query { text: (!text.trim().is_empty()).then_some(text), limit: Some(LIMIT + 1), ..Default::default() };
        match self.store.search(&q) {
            Ok(entries) => self.archive.results(entries),
            Err(e) => {
                self.archive.results(Vec::new());
                self.archive.notify(e.to_string());
            }
        }
        self.offset = 0.0;
    }

    fn update(&mut self, msg: Msg) -> Task<Msg> {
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
            Msg::Resized(h) => {
                self.height = h;
                Vec::new()
            }
            Msg::Starred(id, on, notice) => {
                self.archive.starred(id, on, notice);
                Vec::new()
            }
            Msg::Due(id) => self.archive.due(id),
            Msg::CloseRequested => self.archive.close(),
        };
        self.apply(effects)
    }

    fn reveal(&mut self) -> Task<Msg> {
        let view = (self.height - TOP - BOTTOM).max(ROW);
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
                Effect::Close => tasks.push(iced::exit()),
            }
        }
        Task::batch(tasks)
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
            let timeout = Duration::from_millis(config.engines.timeout_ms);
            let anki = crate::anki::Anki::new(&config.anki, timeout);
            let sound = crate::anki::pronunciation(&config.speech, timeout);
            let notice = match Store::open(&config::history_path()) {
                Ok(store) => {
                    let report = crate::anki::sync(&anki, &store, &sound, now(), Some(id), Some(crate::anki::POPUP_LIMIT));
                    crate::anki::star_notice(&report, id).unwrap_or_else(|| "Starred".to_string())
                }
                Err(e) => e.to_string(),
            };
            let _ = tx.send(notice);
        });
        Task::perform(async move { rx.await.unwrap_or_else(|_| "Starred".to_string()) }, move |notice| Msg::Starred(id, true, notice))
    }

    fn label(&self, s: impl Into<String>, color: Color) -> iced::widget::Text<'static> {
        text(s.into()).size(self.size).color(color)
    }

    fn view(&self) -> Element<'_, Msg> {
        let c = self.colors;
        let search = text_input("search your history", self.archive.query_text())
            .id(SEARCH)
            .on_input(Msg::Query)
            .size(self.size)
            .padding(Padding::from([6, 10]))
            .style(move |_, status| text_input::Style {
                background: Background::Color(c.bg),
                border: Border {
                    color: if matches!(status, text_input::Status::Focused { .. }) { c.accent } else { c.border },
                    width: 1.0,
                    radius: 6.0.into(),
                },
                icon: c.dim,
                placeholder: c.dim,
                value: c.fg,
                selection: Color { a: 0.35, ..c.accent },
            });
        let top = container(
            row![self.label("/", c.accent).font(Font { weight: iced::font::Weight::Bold, ..self.font }), search, self.label(self.archive.count_label(), c.dim)]
                .spacing(14)
                .align_y(iced::Center),
        )
        .padding(Padding::from([12, 18]))
        .height(TOP);
        let body = row![
            container(self.list()).width(Length::FillPortion(5)),
            rule::vertical(1).style(move |_| rule::Style { color: c.border, radius: 0.0.into(), fill_mode: rule::FillMode::Full, snap: true }),
            container(self.detail()).width(Length::FillPortion(6)),
        ]
        .height(Length::Fill);
        let hint = match self.archive.notice() {
            Some(n) => self.label(n.to_string(), c.accent),
            None => self.label("j k move   s star   y copy   d delete   u undo   / search   esc clear or close", c.dim),
        };
        let bottom = container(hint.size(self.size * 0.85)).padding(Padding::from([12, 18])).height(BOTTOM);
        let line = || rule::horizontal(1).style(move |_| rule::Style { color: c.border, radius: 0.0.into(), fill_mode: rule::FillMode::Full, snap: true });
        container(column![top, line(), body, line(), bottom])
            .style(move |_| container::Style { background: Some(Background::Color(c.bg)), text_color: Some(c.fg), ..Default::default() })
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn list(&self) -> Element<'_, Msg> {
        let c = self.colors;
        if self.archive.entries().is_empty() {
            let empty = if self.archive.query_text().is_empty() { "nothing translated yet" } else { "nothing matches" };
            return container(self.label(empty, c.dim)).padding(18).into();
        }
        let rows = self.archive.entries().iter().enumerate().map(|(i, e)| {
            let selected = i == self.archive.selected();
            let t = &e.translation;
            let mark = self.label(if e.starred { "★" } else { " " }, c.accent).width(18);
            let source = side(self.label(one_line(&t.source_text), c.fg).wrapping(text::Wrapping::None), &t.source_lang).width(Length::FillPortion(1)).clip(true);
            let target = side(self.label(one_line(&t.text), if selected { c.fg } else { c.dim }).wrapping(text::Wrapping::None), &t.target_lang)
                .width(Length::FillPortion(1))
                .clip(true);
            button(row![mark, source, target].spacing(12).height(Length::Fill).align_y(iced::Center))
                .on_press(Msg::Select(i))
                .height(ROW)
                .width(Length::Fill)
                .padding(Padding::from([0, 18]))
                .style(move |_, status| button::Style {
                    background: Some(Background::Color(if selected {
                        Color { a: 0.22, ..c.accent }
                    } else if matches!(status, button::Status::Hovered) {
                        Color { a: 0.08, ..c.fg }
                    } else {
                        c.bg
                    })),
                    text_color: c.fg,
                    border: Border::default(),
                    ..Default::default()
                })
                .into()
        });
        scrollable(column(rows)).id(LIST).on_scroll(|v| Msg::Scrolled(v.absolute_offset().y)).height(Length::Fill).into()
    }

    fn detail(&self) -> Element<'_, Msg> {
        let c = self.colors;
        let Some(e) = self.archive.selected_entry() else { return Space::new().into() };
        let t = &e.translation;
        let bold = Font { weight: iced::font::Weight::Bold, ..self.font };
        let mut col = column![
            side(self.label(t.source_text.clone(), c.fg).size(self.size * 1.35).font(bold), &t.source_lang),
            side(self.label(t.text.clone(), c.fg).size(self.size * 1.35), &t.target_lang),
        ]
        .spacing(10);
        if let Some(r) = t.source_translit.as_ref().or(t.target_translit.as_ref()) {
            col = col.push(side(self.label(r.clone(), c.dim), &t.target_lang));
        }
        for g in t.dictionary.iter().take(4) {
            let words: Vec<&str> = g.entries.iter().take(6).map(|w| w.word.as_str()).collect();
            let sep = if lang::is_rtl(&t.target_lang) { "\u{060C} " } else { ", " };
            col = col.push(row![self.label(g.pos.clone(), c.accent), side(self.label(words.join(sep), c.fg), &t.target_lang)].spacing(12));
        }
        if let Some(x) = t.examples.first() {
            col = col.push(self.label(format!("\u{201C}{x}\u{201D}"), c.dim));
        }
        let name = |code: &str| lang::info(code).map_or_else(|| code.to_string(), |i| i.name.to_lowercase());
        let mut meta = format!("{} \u{2192} {}", name(&t.source_lang), name(&t.target_lang));
        if !t.engine.is_empty() {
            meta.push_str(&format!(", {}", t.engine));
        }
        col = col.push(Space::new().height(6)).push(self.label(meta, c.dim));
        let times = if e.use_count == 1 { "used once".to_string() } else { format!("used {} times", e.use_count) };
        col = col.push(self.label(format!("{times}, last on {}", day(e.last_used)), c.dim));
        if e.starred {
            col = col.push(self.label("★ starred", c.accent));
        }
        scrollable(container(col).padding(Padding::from([18, 22]))).height(Length::Fill).into()
    }
}

fn side<'a>(t: iced::widget::Text<'a>, code: &str) -> container::Container<'a, Msg> {
    container(t).width(Length::Fill).align_x(if lang::is_rtl(code) { Horizontal::Right } else { Horizontal::Left })
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn day(unix: i64) -> String {
    let utc = time::OffsetDateTime::from_unix_timestamp(unix).unwrap_or(time::OffsetDateTime::UNIX_EPOCH);
    let local = time::UtcOffset::current_local_offset().map_or(utc, |o| utc.to_offset(o));
    let month = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"][local.month() as usize - 1];
    format!("{} {month} {}", local.day(), local.year())
}
