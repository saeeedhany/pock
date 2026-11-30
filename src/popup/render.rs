use cosmic_text::{Align, Attrs, Buffer, Color as TextColor, Family, FontSystem, Metrics, Shaping, SwashCache, Wrap};
use tiny_skia::{Paint, Path, PathBuilder, Pixmap, PremultipliedColorU8, Stroke, Transform};

use crate::config::{KeysConfig, PopupConfig};
use crate::lang;
use crate::popup::{Action, Phase, Popup, buttons};
use crate::theme::{Color, Theme};

const SOURCE_PREVIEW_CHARS: usize = 240;
const SOURCE_MAX_LINES: usize = 3;
const DICT_GROUPS: usize = 3;
const DICT_WORDS: usize = 6;
const ALTERNATIVES: usize = 5;
const EXAMPLES: usize = 3;
const BUTTON_GAP: f32 = 6.0;
const BUTTON_PAD_X: f32 = 10.0;
const BUTTON_PAD_Y: f32 = 5.0;
const SECTION_GAP: f32 = 10.0;
const PIN_RADIUS: f32 = 3.5;
const PIN_ROOM: f32 = 12.0;
const CARET_W: f32 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

pub struct Frame {
    pub pixmap: Pixmap,
    pub buttons: Vec<(Rect, Action)>,
    pub content_height: f32,
    pub max_scroll: f32,
    pub translation_span: (f32, f32),
}

struct Block {
    buffer: Buffer,
    height: f32,
    width: f32,
    color: Color,
}

enum Item {
    Text { block: Block, x: f32, y: f32 },
    Divider { y: f32 },
    Highlight { rect: Rect, color: Color },
    Bar { rect: Rect, color: Color },
}

struct Style<'a> {
    size: f32,
    color: Color,
    align: Align,
    width: f32,
    max_lines: Option<usize>,
    font: &'a str,
}

pub struct Renderer {
    fonts: FontSystem,
    cache: SwashCache,
}

impl Default for Renderer {
    fn default() -> Renderer {
        Renderer::new()
    }
}

fn text_color(c: Color) -> TextColor {
    TextColor::rgba(c.r, c.g, c.b, c.a)
}

fn with_alpha(c: Color, a: u8) -> Color {
    Color { a, ..c }
}

fn align_for(code: &str) -> Align {
    if lang::is_rtl(code) { Align::Right } else { Align::Left }
}

fn lang_name(code: &str) -> String {
    lang::info(code).map_or_else(|| code.to_string(), |l| l.name.to_string())
}

fn preview(text: &str) -> String {
    let mut out: String = text.chars().take(SOURCE_PREVIEW_CHARS).collect();
    if text.chars().count() > SOURCE_PREVIEW_CHARS {
        out.push('\u{2026}');
    }
    out
}

fn star_path(cx: f32, cy: f32, outer: f32) -> Option<Path> {
    let inner = outer * 0.45;
    let mut pb = PathBuilder::new();
    for i in 0..10 {
        let r = if i % 2 == 0 { outer } else { inner };
        let angle = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
        let (x, y) = (cx + r * angle.cos(), cy + r * angle.sin());
        if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
    }
    pb.close();
    pb.finish()
}

impl Renderer {
    pub fn new() -> Renderer {
        Renderer { fonts: FontSystem::new(), cache: SwashCache::new() }
    }

    fn measure(buffer: &Buffer) -> (f32, f32) {
        let mut height: f32 = 0.0;
        let mut width: f32 = 0.0;
        for run in buffer.layout_runs() {
            height = height.max(run.line_top + run.line_height);
            width = width.max(run.line_w);
        }
        (width, height)
    }

    fn block(&mut self, text: &str, style: &Style) -> Block {
        self.rich(&[(text, style.color)], style)
    }

    fn rich(&mut self, spans: &[(&str, Color)], style: &Style) -> Block {
        let line_height = (style.size * 1.35).ceil();
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(style.size, line_height));
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_size(Some(style.width), style.max_lines.map(|n| n as f32 * line_height));
        let base = Attrs::new().family(Family::Name(style.font));
        let attrs: Vec<(&str, Attrs)> = spans.iter().map(|(t, c)| (*t, base.clone().color(text_color(*c)))).collect();
        buffer.set_rich_text(attrs, &base, Shaping::Advanced, Some(style.align));
        buffer.shape_until_scroll(&mut self.fonts, false);
        let (width, height) = Renderer::measure(&buffer);
        Block { buffer, height, width, color: style.color }
    }

    pub fn render(&mut self, popup: &Popup, theme: &Theme, cfg: &PopupConfig, keys: &KeysConfig, max_height: u32, rounded: bool) -> Frame {
        let width = cfg.width as f32;
        let pad = cfg.padding;
        let content_w = (width - 2.0 * pad).max(40.0);
        let fs = cfg.font_size;
        let font = cfg.font.as_str();
        let style = |size: f32, color: Color, align: Align| Style { size, color, align, width: content_w, max_lines: None, font };

        let ready = match &popup.phase {
            Phase::Ready(t) => Some(t.as_ref()),
            _ => None,
        };
        let source_lang =
            ready.map(|t| t.source_lang.clone()).filter(|s| !s.is_empty()).or_else(|| popup.source.clone()).or_else(|| lang::detect(&popup.source_text));
        let target_lang = ready.map(|t| t.target_lang.clone()).or_else(|| popup.target.clone());

        let header_left = format!(
            "{}  \u{2192}  {}",
            source_lang
                .as_deref()
                .map_or_else(|| if matches!(popup.phase, Phase::Loading | Phase::Reading) { "Detecting".to_string() } else { "Auto".to_string() }, lang_name),
            target_lang.as_deref().map_or_else(|| "Auto".to_string(), lang_name)
        );
        let small = (fs * 0.8).max(6.0);
        let head_l = self.block(&header_left, &style(small, theme.dim, Align::Left));
        let engine = ready.map_or(String::new(), |t| if t.saved { format!("{} (saved)", t.engine) } else { t.engine.clone() });
        let head_r = self.block(&engine, &style(small, theme.dim, Align::Right));
        let header_h = head_l.height.max(head_r.height);

        let mut items: Vec<Item> = Vec::new();
        let mut y = 0.0;
        let span: (f32, f32);
        let push = |items: &mut Vec<Item>, y: &mut f32, block: Block, gap: f32| {
            let h = block.height;
            items.push(Item::Text { block, x: pad, y: *y });
            *y += h + gap;
            (*y - h - gap, *y - gap)
        };

        if let Some(line) = &popup.edit {
            let align = align_for(lang::detect(line).as_deref().unwrap_or("en"));
            let b = self.block(line, &style(fs, theme.foreground, align));
            let line_h = (fs * 1.35).ceil();
            let (caret_x, caret_y) = match b.buffer.layout_runs().last() {
                Some(run) if align == Align::Right => (pad + content_w - run.line_w - CARET_W - 1.0, run.line_top),
                Some(run) => (pad + run.line_w + 1.0, run.line_top),
                None if align == Align::Right => (pad + content_w - CARET_W, 0.0),
                None => (pad, 0.0),
            };
            items.push(Item::Bar { rect: Rect { x: caret_x, y: y + caret_y, w: CARET_W, h: line_h }, color: theme.accent });
            let h = b.height.max(line_h);
            items.push(Item::Text { block: b, x: pad, y });
            y += h + 4.0;
            let b = self.block("Enter translate, Escape cancel", &style(fs * 0.8, theme.dim, Align::Left));
            push(&mut items, &mut y, b, 8.0);
            items.push(Item::Divider { y });
            y += 1.0 + SECTION_GAP;
        } else if !popup.source_text.is_empty() {
            let mut st = style(fs, theme.dim, align_for(source_lang.as_deref().unwrap_or("en")));
            st.max_lines = Some(SOURCE_MAX_LINES);
            let b = self.block(&preview(&popup.source_text), &st);
            push(&mut items, &mut y, b, 8.0);
            items.push(Item::Divider { y });
            y += 1.0 + SECTION_GAP;
        }

        if let Some(picker) = &popup.picker {
            let prompt = format!("Translate to: {}\u{258F}", picker.query);
            let b = self.block(&prompt, &style(fs, theme.foreground, Align::Left));
            span = push(&mut items, &mut y, b, 6.0);
            for (i, l) in picker.matches().iter().enumerate() {
                let label = format!("{}  {}", l.name, l.code);
                let b = self.block(&label, &style(fs * 0.95, theme.foreground, Align::Left));
                if i == picker.selected {
                    items.push(Item::Highlight { rect: Rect { x: pad - 6.0, y, w: content_w + 12.0, h: b.height }, color: with_alpha(theme.accent, 56) });
                }
                push(&mut items, &mut y, b, 0.0);
            }
            y += 4.0;
        } else {
            match &popup.phase {
                Phase::Empty => {
                    let b = self.block("Nothing selected", &style(fs * 1.1, theme.foreground, Align::Left));
                    span = push(&mut items, &mut y, b, 4.0);
                    let b = self.block("Highlight text, then press your shortcut", &style(fs * 0.9, theme.dim, Align::Left));
                    push(&mut items, &mut y, b, 4.0);
                }
                Phase::Loading => {
                    let b = self.block("Translating\u{2026}", &style(fs, theme.dim, Align::Left));
                    span = push(&mut items, &mut y, b, 4.0);
                }
                Phase::Reading => {
                    let b = self.block("Reading text\u{2026}", &style(fs, theme.dim, Align::Left));
                    span = push(&mut items, &mut y, b, 4.0);
                }
                Phase::Failed(message) => {
                    let b = self.block(message, &style(fs, theme.foreground, Align::Left));
                    span = push(&mut items, &mut y, b, 4.0);
                    let hint =
                        if popup.source_text.is_empty() { format!("Press {} to type the text", keys.edit) } else { format!("Press {} to retry", keys.retry) };
                    let b = self.block(&hint, &style(fs * 0.9, theme.dim, Align::Left));
                    push(&mut items, &mut y, b, 4.0);
                }
                Phase::Ready(t) => {
                    let target_align = align_for(&t.target_lang);
                    let b = self.block(&t.text, &style(fs * 1.35, theme.foreground, target_align));
                    span = push(&mut items, &mut y, b, 4.0);
                    if let Some(tr) = &t.target_translit {
                        let b = self.block(tr, &style(fs * 0.9, theme.dim, target_align));
                        push(&mut items, &mut y, b, 4.0);
                    }
                    let sep = if lang::is_rtl(&t.target_lang) { "\u{060C} " } else { ", " };
                    if !t.dictionary.is_empty() || !t.alternatives.is_empty() || (popup.expanded && !t.definitions.is_empty()) {
                        y += SECTION_GAP - 4.0;
                    }
                    if !popup.expanded {
                        for g in t.dictionary.iter().take(DICT_GROUPS) {
                            let words: Vec<&str> = g.entries.iter().take(DICT_WORDS).map(|e| e.word.as_str()).collect();
                            let head = format!("{}  ", g.pos);
                            let body = words.join(sep);
                            let b = self.rich(&[(&head, theme.accent), (&body, theme.foreground)], &style(fs * 0.9, theme.foreground, target_align));
                            push(&mut items, &mut y, b, 3.0);
                        }
                        if t.dictionary.is_empty() && !t.alternatives.is_empty() {
                            let alts: Vec<&str> = t.alternatives.iter().take(ALTERNATIVES).map(String::as_str).collect();
                            let body = alts.join(" \u{00B7} ");
                            let b = self.rich(&[("Also  ", theme.accent), (&body, theme.dim)], &style(fs * 0.9, theme.dim, target_align));
                            push(&mut items, &mut y, b, 3.0);
                        }
                    } else {
                        for g in &t.dictionary {
                            let b = self.block(&g.pos, &style(fs * 0.85, theme.accent, target_align));
                            push(&mut items, &mut y, b, 2.0);
                            for e in &g.entries {
                                let reverse = if e.reverse.is_empty() { String::new() } else { format!("  {}", e.reverse.join(", ")) };
                                let b = self.rich(
                                    &[(e.word.as_str(), theme.foreground), (reverse.as_str(), theme.dim)],
                                    &style(fs * 0.9, theme.foreground, target_align),
                                );
                                push(&mut items, &mut y, b, 1.0);
                            }
                            y += 6.0;
                        }
                        if t.dictionary.is_empty() && !t.alternatives.is_empty() {
                            let body = t.alternatives.join(" \u{00B7} ");
                            let b = self.rich(&[("Also  ", theme.accent), (&body, theme.dim)], &style(fs * 0.9, theme.dim, target_align));
                            push(&mut items, &mut y, b, 6.0);
                        }
                        let source_align = align_for(&t.source_lang);
                        for g in &t.definitions {
                            let b = self.block(&g.pos, &style(fs * 0.85, theme.accent, source_align));
                            push(&mut items, &mut y, b, 2.0);
                            for d in &g.items {
                                let b = self.block(&d.gloss, &style(fs * 0.9, theme.foreground, source_align));
                                push(&mut items, &mut y, b, 1.0);
                                if let Some(ex) = &d.example {
                                    let quoted = format!("\u{201C}{ex}\u{201D}");
                                    let b = self.block(&quoted, &style(fs * 0.85, theme.dim, source_align));
                                    push(&mut items, &mut y, b, 3.0);
                                }
                            }
                            y += 4.0;
                        }
                        for ex in t.examples.iter().take(EXAMPLES) {
                            let b = self.block(ex, &style(fs * 0.85, theme.dim, source_align));
                            push(&mut items, &mut y, b, 3.0);
                        }
                    }
                }
            }
        }
        if let Some(n) = &popup.notice {
            let b = self.block(n, &style(fs * 0.85, theme.accent, Align::Left));
            push(&mut items, &mut y, b, 2.0);
        }
        let body_h = (y - 2.0).max(0.0);

        let labels: Vec<(String, Action)> = buttons(popup)
            .into_iter()
            .map(|a| {
                let label = match a {
                    Action::Copy => format!("Copy {}", keys.copy),
                    Action::Swap => format!("Swap {}", keys.swap),
                    Action::Speak => format!("Speak {}", keys.speak),
                    Action::PickTarget => format!("Language {}", keys.target),
                    Action::ToggleAlternatives => format!("More {}", keys.alternatives),
                    Action::Retry => format!("Retry {}", keys.retry),
                    _ => format!("Edit {}", keys.edit),
                };
                (label, a)
            })
            .collect();
        let button_size = (fs * 0.8).max(6.0);
        let mut natural: Vec<f32> = Vec::new();
        for (label, _) in &labels {
            let mut st = style(button_size, theme.foreground, Align::Left);
            st.width = content_w;
            natural.push(self.block(label, &st).width + 2.0 * BUTTON_PAD_X);
        }
        let gaps = BUTTON_GAP * (labels.len() as f32 - 1.0);
        let fits = natural.iter().sum::<f32>() + gaps <= content_w;
        let equal = (content_w - gaps) / labels.len() as f32;
        let button_h = if labels.is_empty() { 0.0 } else { (button_size * 1.35).ceil() + 2.0 * BUTTON_PAD_Y };
        let button_gap = if labels.is_empty() { 0.0 } else { SECTION_GAP };

        let total = pad + header_h + SECTION_GAP + body_h + button_gap + button_h + pad;
        let height = total.min(max_height as f32).max(button_h + header_h + 2.0 * pad).ceil();
        let max_scroll = (total - height).max(0.0);
        let scroll = popup.scroll.clamp(0.0, max_scroll);
        let body_top = pad + header_h + SECTION_GAP;
        let body_bottom = height - pad - button_h - button_gap;
        let buttons_y = height - pad - button_h;

        let mut pixmap = Pixmap::new(cfg.width, height as u32).unwrap_or_else(|| Pixmap::new(1, 1).expect("1x1 pixmap"));
        let radius = if rounded { cfg.corner_radius } else { 0.0 };
        let inset = cfg.border_width / 2.0;
        if let Some(path) = rounded_rect(0.0, 0.0, width, height, radius) {
            pixmap.fill_path(&path, &paint(theme.background), tiny_skia::FillRule::Winding, Transform::identity(), None);
        }

        let clip = (body_top, body_bottom);
        for item in items.iter_mut() {
            match item {
                Item::Divider { y } => {
                    let yy = body_top + *y - scroll;
                    if yy >= clip.0 && yy < clip.1 {
                        fill_rect(&mut pixmap, pad, yy, content_w, 1.0, theme.border);
                    }
                }
                Item::Highlight { rect, color } => {
                    let r = Rect { y: body_top + rect.y - scroll, ..*rect };
                    if let Some(path) = rounded_rect(r.x, r.y.max(clip.0), r.w, (r.y + r.h).min(clip.1) - r.y.max(clip.0), 5.0) {
                        pixmap.fill_path(&path, &paint(*color), tiny_skia::FillRule::Winding, Transform::identity(), None);
                    }
                }
                Item::Bar { rect, color } => {
                    let top = (body_top + rect.y - scroll).max(clip.0);
                    let bottom = (body_top + rect.y + rect.h - scroll).min(clip.1);
                    if bottom > top {
                        fill_rect(&mut pixmap, rect.x, top, rect.w, bottom - top, *color);
                    }
                }
                Item::Text { block, x, y } => {
                    let oy = body_top + *y - scroll;
                    if oy + block.height < clip.0 || oy > clip.1 {
                        continue;
                    }
                    self.draw(&mut pixmap, block, *x, oy, Some(clip));
                }
            }
        }

        let mut l = head_l;
        self.draw(&mut pixmap, &mut l, pad, pad, None);
        let mut r = head_r;
        let pin_room = if popup.pinned { PIN_ROOM } else { 0.0 };
        let engine_w = r.width;
        self.draw(&mut pixmap, &mut r, pad - pin_room, pad, None);
        if popup.starred {
            let radius = small * 0.48;
            let gap = if engine_w > 0.0 { 7.0 } else { 0.0 };
            let cx = pad + content_w - pin_room - engine_w - gap - radius;
            if let Some(star) = star_path(cx, pad + header_h / 2.0, radius) {
                pixmap.fill_path(&star, &paint(theme.accent), tiny_skia::FillRule::Winding, Transform::identity(), None);
            }
        }
        if popup.pinned
            && let Some(dot) = PathBuilder::from_circle(pad + content_w - PIN_RADIUS, pad + header_h / 2.0, PIN_RADIUS)
        {
            pixmap.fill_path(&dot, &paint(theme.accent), tiny_skia::FillRule::Winding, Transform::identity(), None);
        }

        let mut buttons = Vec::new();
        let mut bx = pad;
        for (i, (label, action)) in labels.iter().enumerate() {
            let bw = if fits { natural[i] } else { equal };
            let rect = Rect { x: bx, y: buttons_y, w: bw, h: button_h };
            if let Some(path) = rounded_rect(rect.x, rect.y, rect.w, rect.h, 6.0) {
                pixmap.fill_path(&path, &paint(with_alpha(theme.accent, 40)), tiny_skia::FillRule::Winding, Transform::identity(), None);
            }
            let mut st = style(button_size, theme.foreground, Align::Center);
            st.width = bw;
            st.max_lines = Some(1);
            let mut b = self.block(label, &st);
            let ty = rect.y + (rect.h - b.height) / 2.0;
            self.draw(&mut pixmap, &mut b, rect.x, ty, Some((rect.y, rect.y + rect.h)));
            buttons.push((rect, *action));
            bx += bw + BUTTON_GAP;
        }

        if cfg.border_width > 0.0
            && let Some(path) = rounded_rect(inset, inset, width - 2.0 * inset, height - 2.0 * inset, (radius - inset).max(0.0))
        {
            let stroke = Stroke { width: cfg.border_width, ..Stroke::default() };
            pixmap.stroke_path(&path, &paint(theme.border), &stroke, Transform::identity(), None);
        }

        let span = (body_top + span.0 - scroll, body_top + span.1 - scroll);
        Frame { pixmap, buttons, content_height: total, max_scroll, translation_span: span }
    }

    fn draw(&mut self, pixmap: &mut Pixmap, block: &mut Block, ox: f32, oy: f32, clip: Option<(f32, f32)>) {
        let w = pixmap.width() as i32;
        let h = pixmap.height() as i32;
        let (y_min, y_max) = clip.map_or((0, h), |(a, b)| (a.max(0.0) as i32, (b.min(h as f32)) as i32));
        let base = text_color(block.color);
        let (ox, oy) = (ox.round() as i32, oy.round() as i32);
        let pixels = pixmap.pixels_mut();
        block.buffer.draw(&mut self.fonts, &mut self.cache, base, |x, y, gw, gh, color| {
            let a = color.a();
            if a == 0 {
                return;
            }
            for dy in 0..gh as i32 {
                let py = oy + y + dy;
                if py < y_min || py >= y_max {
                    continue;
                }
                for dx in 0..gw as i32 {
                    let px = ox + x + dx;
                    if px < 0 || px >= w {
                        continue;
                    }
                    let idx = (py * w + px) as usize;
                    pixels[idx] = blend(pixels[idx], color.r(), color.g(), color.b(), a);
                }
            }
        });
    }
}

fn blend(dst: PremultipliedColorU8, r: u8, g: u8, b: u8, a: u8) -> PremultipliedColorU8 {
    let a32 = a as u32;
    let inv = 255 - a32;
    let mix = |s: u8, d: u8| ((s as u32 * a32 + d as u32 * inv + 127) / 255) as u8;
    let out_a = (a32 + (dst.alpha() as u32 * inv + 127) / 255) as u8;
    let pr = mix(r, dst.red()).min(out_a);
    let pg = mix(g, dst.green()).min(out_a);
    let pb = mix(b, dst.blue()).min(out_a);
    PremultipliedColorU8::from_rgba(pr, pg, pb, out_a).unwrap_or(dst)
}

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c.r, c.g, c.b, c.a);
    p.anti_alias = true;
    p
}

fn fill_rect(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, c: Color) {
    if let Some(r) = tiny_skia::Rect::from_xywh(x, y, w, h) {
        pixmap.fill_rect(r, &paint(c), Transform::identity(), None);
    }
}

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r == 0.0 {
        return tiny_skia::Rect::from_xywh(x, y, w, h).map(PathBuilder::from_rect);
    }
    let k = r * 0.552_284_8;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

pub fn to_bgra(pixmap: &Pixmap) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixmap.data().len());
    for px in pixmap.data().as_chunks::<4>().0 {
        out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }
    out
}

pub fn hit(frame: &Frame, x: f32, y: f32) -> Option<Action> {
    frame.buttons.iter().find(|(r, _)| r.contains(x, y)).map(|(_, a)| *a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{self, Config};
    use crate::model::{DictEntry, DictGroup, Translation};
    use crate::popup::{Phase, Picker, Popup};
    use std::collections::HashMap;

    fn setup() -> (Renderer, Config, Theme) {
        let config = config::defaults(None);
        let theme = crate::theme::resolve(&config.colors, &HashMap::new(), None);
        (Renderer::new(), config, theme)
    }

    fn popup(source: &str, phase: Phase) -> Popup {
        Popup {
            id: 1,
            source_text: source.into(),
            source: None,
            target: None,
            phase,
            expanded: false,
            picker: None,
            scroll: 0.0,
            notice: None,
            pinned: false,
            origin: crate::history::Origin::Popup,
            edit: None,
            starred: false,
            truncated: false,
        }
    }

    fn ready(source: &str, text: &str, sl: &str, tl: &str) -> Popup {
        popup(
            source,
            Phase::Ready(Box::new(Translation {
                source_text: source.into(),
                text: text.into(),
                source_lang: sl.into(),
                target_lang: tl.into(),
                engine: "google".into(),
                ..Default::default()
            })),
        )
    }

    fn draw(r: &mut Renderer, c: &Config, t: &Theme, p: &Popup, max_h: u32, rounded: bool) -> Frame {
        r.render(p, t, &c.popup, &c.keys, max_h, rounded)
    }

    fn ink_columns(f: &Frame, y0: f32, y1: f32) -> (u32, u32) {
        let bg = f.pixmap.pixel(4, f.pixmap.height() / 2).unwrap();
        let (mut min_x, mut max_x) = (u32::MAX, 0);
        for y in (y0.max(0.0) as u32)..(y1.min(f.pixmap.height() as f32) as u32) {
            for x in 2..f.pixmap.width() - 2 {
                if f.pixmap.pixel(x, y).unwrap() != bg {
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                }
            }
        }
        (min_x, max_x)
    }

    fn count_color(f: &Frame, y0: f32, y1: f32, c: Color) -> usize {
        let close = |a: u8, b: u8| a.abs_diff(b) <= 8;
        let mut n = 0;
        for y in (y0.max(0.0) as u32)..(y1.min(f.pixmap.height() as f32) as u32) {
            for x in 0..f.pixmap.width() {
                let p = f.pixmap.pixel(x, y).unwrap().demultiply();
                if close(p.red(), c.r) && close(p.green(), c.g) && close(p.blue(), c.b) {
                    n += 1;
                }
            }
        }
        n
    }

    #[test]
    fn pinned_popup_shows_pin_mark() {
        let (mut r, c, t) = setup();
        let mut p = ready("hello", "مرحبا", "en", "ar");
        let accent_in_header = |f: &Frame| count_color(f, 0.0, c.popup.padding + 24.0, t.accent);
        let plain = draw(&mut r, &c, &t, &p, 600, false);
        p.pinned = true;
        let pinned = draw(&mut r, &c, &t, &p, 600, false);
        assert!(accent_in_header(&pinned) >= 20, "{}", accent_in_header(&pinned));
        assert!(accent_in_header(&pinned) > accent_in_header(&plain) + 15);
    }

    #[test]
    fn reading_shows_label() {
        let (mut r, c, t) = setup();
        let reading = draw(&mut r, &c, &t, &popup("", Phase::Reading), 600, false);
        let loading = draw(&mut r, &c, &t, &popup("", Phase::Loading), 600, false);
        assert_ne!(reading.pixmap.data(), loading.pixmap.data());
    }

    #[test]
    fn edit_line_draws_caret() {
        let (mut r, c, t) = setup();
        let mut p = ready("hello", "مرحبا", "en", "ar");
        let band = |f: &Frame| count_color(f, c.popup.padding + 20.0, f.translation_span.0 - 8.0, t.accent);
        let plain = draw(&mut r, &c, &t, &p, 600, false);
        p.edit = Some("hello".into());
        let editing = draw(&mut r, &c, &t, &p, 600, false);
        assert!(band(&editing) >= 20, "{}", band(&editing));
        assert!(band(&editing) > band(&plain) + 15);
        p.edit = Some(String::new());
        let empty = draw(&mut r, &c, &t, &p, 600, false);
        assert!(band(&empty) >= 20, "{}", band(&empty));
    }

    #[test]
    fn bgra_swaps_channels() {
        let mut p = tiny_skia::Pixmap::new(1, 1).unwrap();
        p.fill(tiny_skia::Color::from_rgba8(10, 20, 30, 255));
        assert_eq!(to_bgra(&p), vec![30, 20, 10, 255]);
    }

    #[test]
    fn arabic_translation_is_right_aligned() {
        let (mut r, c, t) = setup();
        let f = draw(&mut r, &c, &t, &ready("hello world", "مرحبا بالعالم", "en", "ar"), 600, true);
        let (y0, y1) = f.translation_span;
        let (min_x, _) = ink_columns(&f, y0, y1);
        assert!(min_x != u32::MAX && min_x > c.popup.width / 2, "min_x {min_x}");
    }

    #[test]
    fn english_translation_is_left_aligned() {
        let (mut r, c, t) = setup();
        let f = draw(&mut r, &c, &t, &ready("مرحبا بالعالم", "hello world", "ar", "en"), 600, true);
        let (y0, y1) = f.translation_span;
        let (min_x, max_x) = ink_columns(&f, y0, y1);
        assert!((min_x as f32) < c.popup.padding + 4.0, "min_x {min_x}");
        assert!(max_x < c.popup.width / 2);
    }

    #[test]
    fn width_matches_config() {
        let (mut r, c, t) = setup();
        assert_eq!(draw(&mut r, &c, &t, &ready("hi", "مرحبا", "en", "ar"), 600, true).pixmap.width(), 460);
    }

    #[test]
    fn long_translation_scrolls() {
        let (mut r, c, t) = setup();
        let f = draw(&mut r, &c, &t, &ready("x", &"word ".repeat(2000), "ar", "en"), 400, true);
        assert_eq!(f.pixmap.height(), 400);
        assert!(f.max_scroll > 0.0);
        assert!(f.content_height > 400.0);
    }

    #[test]
    fn short_popup_is_compact() {
        let (mut r, c, t) = setup();
        let f = draw(&mut r, &c, &t, &ready("hi", "مرحبا", "en", "ar"), 600, true);
        assert!(f.pixmap.height() < 300, "{}", f.pixmap.height());
        assert_eq!(f.max_scroll, 0.0);
    }

    #[test]
    fn buttons_hit() {
        let (mut r, c, t) = setup();
        let f = draw(&mut r, &c, &t, &ready("hi", "مرحبا", "en", "ar"), 600, true);
        assert_eq!(f.buttons.len(), 4);
        let (r0, a0) = f.buttons[0];
        assert_eq!(a0, Action::Copy);
        assert_eq!(hit(&f, r0.x + 2.0, r0.y + 2.0), Some(Action::Copy));
        assert_eq!(hit(&f, -5.0, -5.0), None);
        assert!(f.buttons.windows(2).all(|w| w[0].0.x + w[0].0.w <= w[1].0.x));
        assert!(f.buttons.iter().all(|(b, _)| b.y + b.h <= f.pixmap.height() as f32 && b.x + b.w <= f.pixmap.width() as f32));
    }

    #[test]
    fn starred_popup_shows_the_mark() {
        let (mut r, c, t) = setup();
        let plain = ready("hi", "مرحبا", "en", "ar");
        let mut starred = plain.clone();
        starred.starred = true;
        let accent = |f: &Frame| count_color(f, 0.0, c.popup.padding + 24.0, t.accent);
        let a = accent(&draw(&mut r, &c, &t, &plain, 600, true));
        let b = accent(&draw(&mut r, &c, &t, &starred, 600, true));
        assert!(b > a + 20, "{a} {b}");
    }

    #[test]
    fn saved_answer_says_so_in_the_header() {
        let (mut r, c, t) = setup();
        let plain = ready("hi", "مرحبا", "en", "ar");
        let mut saved = plain.clone();
        if let Phase::Ready(tr) = &mut saved.phase {
            tr.saved = true;
        }
        let header_ink = |f: &Frame| count_color(f, 0.0, c.popup.padding + 24.0, t.dim);
        let a = header_ink(&draw(&mut r, &c, &t, &plain, 600, true));
        let b = header_ink(&draw(&mut r, &c, &t, &saved, 600, true));
        assert!(b > a + 20, "{a} {b}");
    }

    #[test]
    fn loading_popup_has_no_button_row() {
        let (mut r, c, t) = setup();
        let loading = draw(&mut r, &c, &t, &popup("hello", Phase::Loading), 600, true);
        let failed = draw(&mut r, &c, &t, &popup("hello", Phase::Failed("x".into())), 600, true);
        assert!(loading.buttons.is_empty());
        assert!(loading.pixmap.height() + 20 < failed.pixmap.height(), "{} {}", loading.pixmap.height(), failed.pixmap.height());
    }

    #[test]
    fn failed_popup_draws_retry_and_language() {
        let (mut r, c, t) = setup();
        let f = draw(&mut r, &c, &t, &popup("hello", Phase::Failed("Google can't be reached.".into())), 600, true);
        let actions: Vec<Action> = f.buttons.iter().map(|(_, a)| *a).collect();
        assert_eq!(actions, vec![Action::Retry, Action::PickTarget]);
    }

    #[test]
    fn rounded_corners_are_transparent() {
        let (mut r, c, t) = setup();
        let p = ready("hi", "مرحبا", "en", "ar");
        assert_eq!(draw(&mut r, &c, &t, &p, 600, true).pixmap.pixel(0, 0).unwrap().alpha(), 0);
        assert_eq!(draw(&mut r, &c, &t, &p, 600, false).pixmap.pixel(0, 0).unwrap().alpha(), 255);
    }

    #[test]
    fn every_phase_renders() {
        let (mut r, c, t) = setup();
        for phase in [Phase::Empty, Phase::Loading, Phase::Reading, Phase::Failed("all engines failed".into())] {
            let f = draw(&mut r, &c, &t, &popup("hello", phase.clone()), 600, true);
            let (y0, y1) = f.translation_span;
            assert!(ink_columns(&f, y0, y1).0 != u32::MAX, "{phase:?}");
        }
    }

    #[test]
    fn dictionary_adds_height_and_expanding_adds_more() {
        let (mut r, c, t) = setup();
        let plain = ready("run", "يجري", "en", "ar");
        let mut rich = plain.clone();
        if let Phase::Ready(tr) = &mut rich.phase {
            tr.dictionary = vec![DictGroup {
                pos: "verb".into(),
                entries: ["ركض", "جري", "شغل"]
                    .iter()
                    .map(|w| DictEntry { word: w.to_string(), reverse: vec!["run".into(), "race".into()], score: 0.1 })
                    .collect(),
            }];
        }
        let h0 = draw(&mut r, &c, &t, &plain, 900, true).content_height;
        let h1 = draw(&mut r, &c, &t, &rich, 900, true).content_height;
        rich.expanded = true;
        let h2 = draw(&mut r, &c, &t, &rich, 900, true).content_height;
        assert!(h1 > h0 && h2 > h1, "{h0} {h1} {h2}");
    }

    #[test]
    fn picker_renders_matches() {
        let (mut r, c, t) = setup();
        let mut p = ready("hi", "مرحبا", "en", "ar");
        let base = draw(&mut r, &c, &t, &p, 900, true).content_height;
        p.picker = Some(Picker { query: "ar".into(), selected: 0 });
        assert!(draw(&mut r, &c, &t, &p, 900, true).content_height > base);
    }

    #[test]
    #[ignore]
    fn render_speed() {
        let (mut r, c, t) = setup();
        let p = ready("The weather is nice today.", "الطقس جميل اليوم.", "en", "ar");
        draw(&mut r, &c, &t, &p, 600, true);
        let start = std::time::Instant::now();
        for _ in 0..20 {
            draw(&mut r, &c, &t, &p, 600, true);
        }
        println!("render: {:?} per frame", start.elapsed() / 20);
    }

    #[test]
    #[ignore]
    fn render_preview() {
        let Some(dir) = std::env::var_os("POCK_PREVIEW_DIR") else { return };
        let dir = std::path::PathBuf::from(dir);
        let mut config = config::defaults(None);
        let wal = std::fs::read_to_string(crate::theme::pywal_path()).ok().and_then(|j| crate::theme::pywal(&j));
        let theme = crate::theme::resolve(&config.colors, &HashMap::new(), wal.as_ref());
        let mut r = Renderer::new();
        let mut en = ready("run", "يجري", "en", "ar");
        if let Phase::Ready(t) = &mut en.phase {
            t.target_translit = Some("yajri".into());
            t.dictionary = vec![
                DictGroup {
                    pos: "verb".into(),
                    entries: ["شغل", "ركض", "ترشح", "جري", "سحب", "أدار", "هرول"]
                        .iter()
                        .map(|w| DictEntry { word: w.to_string(), reverse: vec!["run".into(), "race".into()], score: 0.1 })
                        .collect(),
                },
                DictGroup {
                    pos: "noun".into(),
                    entries: ["جولة", "تشغيل", "ركض"].iter().map(|w| DictEntry { word: w.to_string(), reverse: vec!["run".into()], score: 0.1 }).collect(),
                },
            ];
        }
        let ar = ready("الجو جميل اليوم، هيا نتمشى قليلا", "The weather is nice today, let's take a little walk", "ar", "en");
        let mut picker = ready("hello", "مرحبا", "en", "ar");
        picker.picker = Some(Picker { query: "fr".into(), selected: 0 });
        let mut pinned = ar.clone();
        pinned.pinned = true;
        let failed = popup("good morning", Phase::Failed("all engines failed: google: timed out; mymemory: timed out".into()));
        let reading = popup("", Phase::Reading);
        let mut editing = ready("Good mornng", "صباح الخير", "en", "ar");
        editing.edit = Some("Good morning".into());
        let mut editing_ar = ready("صباح", "morning", "ar", "en");
        editing_ar.edit = Some("صباح الخير".into());
        let no_text = popup("", Phase::Failed("No text found here".into()));
        let mut starred = en.clone();
        starred.starred = true;
        if let Phase::Ready(t) = &mut starred.phase {
            t.saved = true;
        }
        let mut starred_pinned = starred.clone();
        starred_pinned.pinned = true;
        for (name, p) in [
            ("en_ar", &en),
            ("ar_en", &ar),
            ("picker", &picker),
            ("pinned", &pinned),
            ("failed", &failed),
            ("reading", &reading),
            ("editing", &editing),
            ("editing_ar", &editing_ar),
            ("no_text", &no_text),
            ("starred", &starred),
            ("starred_pinned", &starred_pinned),
        ] {
            r.render(p, &theme, &config.popup, &config.keys, 700, true).pixmap.save_png(dir.join(format!("{name}.png"))).unwrap();
        }
        let mut expanded = en.clone();
        expanded.expanded = true;
        config.popup.width = 460;
        r.render(&expanded, &theme, &config.popup, &config.keys, 700, true).pixmap.save_png(dir.join("expanded.png")).unwrap();
    }
}
