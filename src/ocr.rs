use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

use crate::desktop::{Monitor, monitor_at};

pub const LINE_PSM: u8 = 11;
pub const BLOCK_PSM: u8 = 6;

const LINE_HEIGHT: u32 = 48;
const MIN_WORD_CONF: f32 = 40.0;
const MAX_SCALED_PIXELS: u64 = 4_000_000;
const TESSERACT_TIMEOUT: Duration = Duration::from_secs(15);
const BAND_MAX_WIDTH: u32 = 1600;

#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub block: u32,
    pub par: u32,
    pub line: u32,
    pub conf: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum OcrError {
    #[error("OCR needs tesseract: sudo pacman -S tesseract tesseract-data-eng tesseract-data-ara")]
    Missing,
    #[error("OCR failed: {0}")]
    Failed(String),
}

pub fn parse_tsv(tsv: &str) -> Vec<Word> {
    tsv.lines()
        .skip(1)
        .filter_map(|row| {
            let f: Vec<&str> = row.split('\t').collect();
            if f.len() < 12 || f[0] != "5" || f[10].trim() == "-1" {
                return None;
            }
            let text: String = f[11].chars().filter(|c| !is_direction_mark(*c)).collect();
            let text = text.trim();
            let conf: f32 = f[10].trim().parse().ok()?;
            if conf < MIN_WORD_CONF || !text.chars().any(char::is_alphanumeric) {
                return None;
            }
            let n = |i: usize| f[i].trim().parse::<i32>().ok();
            Some(Word {
                text: text.to_string(),
                left: n(6)?,
                top: n(7)?,
                width: n(8)?,
                height: n(9)?,
                block: n(2)? as u32,
                par: n(3)? as u32,
                line: n(4)? as u32,
                conf,
            })
        })
        .collect()
}

fn is_direction_mark(c: char) -> bool {
    matches!(c, '\u{200e}' | '\u{200f}' | '\u{061c}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

struct Line<'a> {
    key: (u32, u32, u32),
    words: Vec<&'a Word>,
}

impl Line<'_> {
    fn span(&self, from: impl Fn(&Word) -> i32, size: impl Fn(&Word) -> i32) -> (i32, i32) {
        let lo = self.words.iter().map(|w| from(w)).min().unwrap_or(0);
        let hi = self.words.iter().map(|w| from(w) + size(w)).max().unwrap_or(0);
        (lo, hi)
    }

    fn text(&self) -> String {
        self.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
    }
}

fn lines(words: &[Word]) -> Vec<Line<'_>> {
    let mut out: Vec<Line> = Vec::new();
    for w in words {
        let key = (w.block, w.par, w.line);
        match out.iter_mut().find(|l| l.key == key) {
            Some(l) => l.words.push(w),
            None => out.push(Line { key, words: vec![w] }),
        }
    }
    out
}

fn distance(v: i32, (lo, hi): (i32, i32)) -> i32 {
    if v < lo {
        lo - v
    } else if v > hi {
        v - hi
    } else {
        0
    }
}

pub fn pick_line(words: &[Word], x: i32, y: i32) -> String {
    lines(words)
        .iter()
        .min_by_key(|l| {
            let (top, bottom) = l.span(|w| w.top, |w| w.height);
            let inside = y >= top && y <= bottom;
            let vertical = if inside { 0 } else { (y * 2 - top - bottom).abs() };
            (!inside, vertical, distance(x, l.span(|w| w.left, |w| w.width)))
        })
        .map(|l| l.text())
        .unwrap_or_default()
}

pub fn block_text(words: &[Word]) -> String {
    let mut out = String::new();
    let mut last: Option<((u32, u32), (i32, i32))> = None;
    for l in lines(words) {
        let par = (l.key.0, l.key.1);
        let rows = l.span(|w| w.top, |w| w.height);
        match last {
            Some((p, above)) if p == par && rows.0 - above.1 <= (above.1 - above.0) * 6 / 5 => out.push(' '),
            Some(_) => out.push('\n'),
            None => {}
        }
        out.push_str(&l.text());
        last = Some((par, rows));
    }
    out
}

fn centred(c: i32, size: u32, start: i32, len: u32) -> (i32, u32) {
    let size = size.min(len);
    let lo = (c - size as i32 / 2).min(start + len as i32 - size as i32).max(start);
    (lo, size)
}

pub fn line_band(click: (i16, i16), monitor: &Monitor) -> Region {
    let (x, w) = centred(click.0 as i32, BAND_MAX_WIDTH, monitor.x as i32, monitor.w as u32);
    let (y, h) = centred(click.1 as i32, LINE_HEIGHT * 3, monitor.y as i32, monitor.h as u32);
    Region { x, y, w, h }
}

pub fn line_target(click: (i16, i16), monitors: &[Monitor]) -> (Region, (i32, i32)) {
    let band = line_band(click, &monitor_at(monitors, click));
    (band, (click.0 as i32 - band.x, click.1 as i32 - band.y))
}

const PANEL_TOLERANCE: u8 = 24;
const PANEL_WINDOW: (i32, i32) = (24, 12);
const PANEL_MIN: (u32, u32) = (24, 12);

fn close_colour(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= PANEL_TOLERANCE)
}

pub fn panel_region(bgrx: &[u8], stride: usize, full: (u32, u32), band: Region, click: (i32, i32)) -> Region {
    let x0 = band.x.max(0);
    let y0 = band.y.max(0);
    let x1 = (band.x + band.w as i32).min(full.0 as i32);
    let y1 = (band.y + band.h as i32).min(full.1 as i32);
    if x1 <= x0 || y1 <= y0 {
        return band;
    }
    let colour = |x: i32, y: i32| -> [u8; 3] {
        let i = y as usize * stride + x as usize * 4;
        bgrx.get(i..i + 3).map_or([0; 3], |c| [c[0], c[1], c[2]])
    };
    let (cx, cy) = (click.0.clamp(x0, x1 - 1), click.1.clamp(y0, y1 - 1));
    let near = |f: &mut dyn FnMut(i32, i32)| {
        for y in (cy - PANEL_WINDOW.1).max(y0)..=(cy + PANEL_WINDOW.1).min(y1 - 1) {
            for x in (cx - PANEL_WINDOW.0).max(x0)..=(cx + PANEL_WINDOW.0).min(x1 - 1) {
                f(x, y);
            }
        }
    };
    let mut counts: std::collections::HashMap<[u8; 3], u32> = std::collections::HashMap::new();
    near(&mut |x, y| *counts.entry(colour(x, y)).or_default() += 1);
    let Some(bg) = counts.into_iter().max_by_key(|(c, n)| (*n, *c)).map(|(c, _)| c) else { return band };
    let mut seed = None;
    near(&mut |x, y| {
        let d = (x - cx).abs() + (y - cy).abs();
        if close_colour(colour(x, y), bg) && seed.is_none_or(|(_, _, best)| d < best) {
            seed = Some((x, y, d));
        }
    });
    let Some((sx, sy, _)) = seed else { return band };
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let mut seen = vec![false; w * h];
    let mut queue = std::collections::VecDeque::from([(sx, sy)]);
    seen[(sy - y0) as usize * w + (sx - x0) as usize] = true;
    let (mut lx, mut ly, mut hx, mut hy) = (sx, sy, sx, sy);
    while let Some((x, y)) = queue.pop_front() {
        (lx, ly, hx, hy) = (lx.min(x), ly.min(y), hx.max(x), hy.max(y));
        for (nx, ny) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
            if nx < x0 || ny < y0 || nx >= x1 || ny >= y1 {
                continue;
            }
            let k = (ny - y0) as usize * w + (nx - x0) as usize;
            if !seen[k] && close_colour(colour(nx, ny), bg) {
                seen[k] = true;
                queue.push_back((nx, ny));
            }
        }
    }
    let panel = Region { x: lx, y: ly, w: (hx - lx + 1) as u32, h: (hy - ly + 1) as u32 };
    if panel.w < PANEL_MIN.0 || panel.h < PANEL_MIN.1 || (panel.w as usize, panel.h as usize) == (w, h) {
        return band;
    }
    panel
}

pub fn crop_scaled(bgrx: &[u8], stride: usize, full: (u32, u32), region: Region, scale: u32) -> Option<Pixmap> {
    let x0 = region.x.max(0) as u32;
    let y0 = region.y.max(0) as u32;
    let x1 = (region.x + region.w as i32).clamp(0, full.0 as i32) as u32;
    let y1 = (region.y + region.h as i32).clamp(0, full.1 as i32) as u32;
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let (w, h) = (x1 - x0, y1 - y0);
    let mut src = Pixmap::new(w, h)?;
    let out = src.data_mut();
    for row in 0..h {
        let from = (y0 + row) as usize * stride + x0 as usize * 4;
        let line = bgrx.get(from..from + w as usize * 4)?;
        for (i, px) in line.as_chunks::<4>().0.iter().enumerate() {
            let o = (row as usize * w as usize + i) * 4;
            out[o..o + 4].copy_from_slice(&[px[2], px[1], px[0], 255]);
        }
    }
    let scale = scale.max(1);
    if scale == 1 {
        return Some(src);
    }
    let mut dst = Pixmap::new(w * scale, h * scale)?;
    let paint = PixmapPaint { quality: FilterQuality::Bilinear, ..PixmapPaint::default() };
    dst.draw_pixmap(0, 0, src.as_ref(), &paint, Transform::from_scale(scale as f32, scale as f32), None);
    Some(dst)
}

pub fn installed_languages(list_langs_output: &str) -> Vec<String> {
    list_langs_output.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("List of")).map(String::from).collect()
}

pub fn choose_languages(wanted: &[String], installed: &[String]) -> Result<Vec<String>, OcrError> {
    let chosen: Vec<String> = wanted.iter().filter(|w| installed.contains(w)).cloned().collect();
    if chosen.is_empty() { Err(OcrError::Missing) } else { Ok(chosen) }
}

fn spawn_error(e: std::io::Error) -> OcrError {
    if e.kind() == std::io::ErrorKind::NotFound { OcrError::Missing } else { OcrError::Failed(e.to_string()) }
}

pub fn available_languages() -> Result<Vec<String>, OcrError> {
    let out = Command::new("tesseract").arg("--list-langs").stdin(Stdio::null()).output().map_err(spawn_error)?;
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    Ok(installed_languages(&text))
}

fn overlap(a: (i32, i32), b: (i32, i32)) -> i32 {
    a.1.min(b.1) - a.0.max(b.0)
}

pub fn merge_readings(readings: Vec<Vec<Word>>) -> Vec<Word> {
    struct Candidate {
        conf: f32,
        rows: (i32, i32),
        cols: (i32, i32),
        words: Vec<Word>,
    }
    let mut candidates = Vec::new();
    for (i, reading) in readings.iter().enumerate() {
        for line in lines(reading) {
            let conf = line.words.iter().map(|w| w.conf).sum::<f32>() / line.words.len() as f32;
            let words = line.words.iter().map(|w| Word { block: w.block + i as u32 * 10_000, ..(*w).clone() }).collect();
            candidates.push(Candidate { conf, rows: line.span(|w| w.top, |w| w.height), cols: line.span(|w| w.left, |w| w.width), words });
        }
    }
    candidates.sort_by(|a, b| b.conf.total_cmp(&a.conf));
    let mut kept: Vec<Candidate> = Vec::new();
    for c in candidates {
        let clash = kept.iter().any(|k| {
            let shorter = (c.rows.1 - c.rows.0).min(k.rows.1 - k.rows.0);
            overlap(c.rows, k.rows) * 2 > shorter && overlap(c.cols, k.cols) > 0
        });
        if !clash {
            kept.push(c);
        }
    }
    kept.sort_by_key(|k| (k.rows.0, k.cols.0));
    kept.into_iter().flat_map(|k| k.words).collect()
}

pub fn effective_scale(size: (u32, u32), scale: u32) -> u32 {
    let area = size.0 as u64 * size.1 as u64;
    let mut s = scale.max(1);
    while s > 1 && area * (s as u64).pow(2) > MAX_SCALED_PIXELS {
        s -= 1;
    }
    s
}

fn run_tool(program: &str, args: &[&str], input: &[u8], timeout: Duration) -> Result<String, OcrError> {
    let mut child = Command::new(program)
        .args(args)
        .env("OMP_THREAD_LIMIT", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(spawn_error)?;
    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut out = Vec::new();
            if let Some(mut p) = pipe {
                let _ = p.read_to_end(&mut out);
            }
            out
        })
    };
    let stdout = drain(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let stderr = drain(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let status = std::thread::scope(|scope| {
        if let Some(mut stdin) = child.stdin.take() {
            scope.spawn(move || {
                let _ = stdin.write_all(input);
            });
        }
        let deadline = Instant::now() + timeout;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return Ok(status),
                Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(OcrError::Failed("tesseract took too long".to_string()));
                }
                Err(e) => return Err(OcrError::Failed(e.to_string())),
            }
        }
    })?;
    let out = stdout.join().unwrap_or_default();
    let err = String::from_utf8_lossy(&stderr.join().unwrap_or_default()).into_owned();
    if err.contains("Failed loading language") {
        return Err(OcrError::Missing);
    }
    if !status.success() {
        let msg = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("tesseract exited with an error");
        return Err(OcrError::Failed(msg.trim().to_string()));
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

fn recognise_one(png: &[u8], lang: &str, psm: u8) -> Result<Vec<Word>, OcrError> {
    let psm = psm.to_string();
    let tsv = run_tool("tesseract", &["stdin", "stdout", "-l", lang, "--psm", &psm, "tsv"], png, TESSERACT_TIMEOUT)?;
    Ok(parse_tsv(&tsv))
}

pub fn combine(results: Vec<Result<Vec<Word>, OcrError>>) -> Result<Vec<Word>, OcrError> {
    let mut readings = Vec::new();
    let mut first_error = None;
    for r in results {
        match r {
            Ok(w) => readings.push(w),
            Err(e) => {
                first_error.get_or_insert(e);
            }
        }
    }
    let found = readings.iter().any(|r| !r.is_empty());
    match first_error {
        Some(e) if !found => Err(e),
        _ if readings.is_empty() => Err(OcrError::Missing),
        _ => Ok(merge_readings(readings)),
    }
}

pub fn recognise(png: &[u8], langs: &[String], psm: u8) -> Result<Vec<Word>, OcrError> {
    let results: Vec<Result<Vec<Word>, OcrError>> = std::thread::scope(|s| {
        let runs: Vec<_> = langs.iter().map(|l| s.spawn(move || recognise_one(png, l, psm))).collect();
        runs.into_iter().map(|r| r.join().unwrap_or_else(|_| Err(OcrError::Failed("tesseract worker panicked".into())))).collect()
    });
    combine(results)
}

pub struct Screen<'a> {
    pub data: &'a [u8],
    pub stride: usize,
    pub size: (u32, u32),
}

pub fn read_screen(
    screen: &Screen,
    region: Region,
    click: Option<(i32, i32)>,
    scale: u32,
    mut recognise: impl FnMut(Region, u8) -> Result<Vec<Word>, String>,
) -> Result<String, String> {
    let panel = |at: (i32, i32)| panel_region(screen.data, screen.stride, screen.size, region, at);
    let Some(at) = click else {
        let text = block_text(&recognise(region, BLOCK_PSM)?);
        if !text.trim().is_empty() {
            return Ok(text);
        }
        let p = panel((region.x + region.w as i32 / 2, region.y + region.h as i32 / 2));
        if p != region {
            let text = block_text(&recognise(p, BLOCK_PSM)?);
            if !text.trim().is_empty() {
                return Ok(text);
            }
        }
        return Ok(block_text(&recognise(region, LINE_PSM)?));
    };
    let mut line = |r: Region| -> Result<String, String> {
        let s = effective_scale((r.w, r.h), scale) as i32;
        let words = recognise(r, LINE_PSM)?;
        Ok(pick_line(&words, (at.0 - r.x.max(0)) * s, (at.1 - r.y.max(0)) * s))
    };
    let p = panel(at);
    let text = line(p)?;
    if !text.trim().is_empty() || p == region {
        return Ok(text);
    }
    line(region)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const FIXTURE: &str = include_str!("../tests/fixtures/tesseract_lines.tsv");

    #[test]
    fn tsv_words_parse() {
        let w = parse_tsv(FIXTURE);
        assert_eq!(w.len(), 6);
        assert_eq!(w[0].text, "File");
        assert_eq!(w[5], Word { text: "Close".into(), left: 10, top: 60, width: 50, height: 14, block: 2, par: 1, line: 2, conf: 91.0 });
    }

    #[test]
    fn direction_marks_are_stripped() {
        let tsv = "h\n5\t1\t1\t1\t1\t1\t0\t0\t9\t9\t80\t\u{200e}b\u{200f}\n5\t1\t1\t1\t1\t2\t0\t0\t9\t9\t80\t\u{200f}\n";
        let w = parse_tsv(tsv);
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].text, "b");
    }

    fn word(t: &str, top: i32, line: u32, conf: f32) -> Word {
        Word { text: t.into(), left: 0, top, width: 50, height: 14, block: 1, par: 1, line, conf }
    }

    #[test]
    fn most_confident_reading_wins() {
        let eng = vec![word("sl", 0, 1, 20.0), word("pluo", 0, 1, 35.0)];
        let ara = vec![word("صباح", 0, 1, 92.0), word("الخير", 0, 1, 90.0)];
        assert_eq!(merge_readings(vec![eng.clone(), ara.clone()]).iter().map(|w| &w.text).collect::<Vec<_>>(), ["صباح", "الخير"]);
        assert_eq!(merge_readings(vec![vec![], eng.clone()]).len(), 2);
        assert!(merge_readings(vec![]).is_empty());
    }

    #[test]
    fn mixed_block_keeps_best_line_of_each_language() {
        let eng = vec![word("Good", 0, 1, 90.0), word("morning", 0, 1, 91.0), word("sl", 40, 2, 25.0)];
        let ara = vec![word("6000", 0, 1, 40.0), word("صباح", 40, 2, 92.0), word("الخير", 40, 2, 90.0)];
        let merged = merge_readings(vec![eng, ara]);
        assert_eq!(block_text(&merged), "Good morning\nصباح الخير");
        assert_eq!(pick_line(&merged, 10, 45), "صباح الخير");
    }

    #[test]
    fn side_by_side_lines_both_survive() {
        let mut left = word("File", 0, 1, 90.0);
        left.left = 0;
        let mut right = word("ملف", 0, 1, 90.0);
        right.left = 300;
        let merged = merge_readings(vec![vec![left], vec![right]]);
        assert_eq!(merged.len(), 2);
    }

    #[test]
    #[ignore]
    fn mixed_languages_read_each_script() {
        let both = ["eng", "ara"];
        assert_eq!(read_rendered("صباح الخير يا أصدقاء", &both), "صباح الخير يا أصدقاء");
        assert_eq!(read_rendered("Good morning everyone", &both), "Good morning everyone");
    }

    #[test]
    fn junk_words_are_dropped() {
        let tsv = "h\n5\t1\t1\t1\t1\t1\t0\t0\t9\t9\t35\tH\n5\t1\t1\t1\t1\t2\t20\t0\t9\t9\t83\t=•\n5\t1\t1\t1\t1\t3\t40\t0\t9\t9\t0\t#«\n5\t1\t1\t1\t2\t1\t0\t20\t9\t9\t88\tSave\n5\t1\t1\t1\t2\t2\t20\t20\t9\t9\t90\t٣\n5\t1\t1\t1\t2\t3\t40\t20\t9\t9\t91\t10%\n";
        let w: Vec<String> = parse_tsv(tsv).into_iter().map(|w| w.text).collect();
        assert_eq!(w, ["Save", "٣", "10%"]);
    }

    #[test]
    fn tesseract_that_never_reads_stdin_is_not_an_error() {
        let big = vec![7u8; 4 << 20];
        let out = run_tool("true", &[], &big, Duration::from_secs(5)).unwrap();
        assert!(out.is_empty());
    }

    #[test]
    fn tesseract_failure_reports_its_stderr() {
        let e = run_tool("sh", &["-c", "cat >/dev/null; echo boom >&2; exit 3"], b"x", Duration::from_secs(5)).unwrap_err();
        assert_eq!(e.to_string(), "OCR failed: boom");
    }

    #[test]
    fn hung_tesseract_times_out() {
        let start = std::time::Instant::now();
        let e = run_tool("sleep", &["5"], b"", Duration::from_millis(200)).unwrap_err();
        assert!(start.elapsed() < Duration::from_secs(2));
        assert_eq!(e.to_string(), "OCR failed: tesseract took too long");
    }

    #[test]
    fn crash_is_not_hidden_by_an_empty_reading() {
        let crash = || Err(OcrError::Failed("boom".into()));
        assert_eq!(combine(vec![Ok(vec![]), crash()]).unwrap_err().to_string(), "OCR failed: boom");
        let word = Word { text: "hi".into(), left: 0, top: 0, width: 9, height: 9, block: 1, par: 1, line: 1, conf: 90.0 };
        assert_eq!(combine(vec![Ok(vec![word.clone()]), crash()]).unwrap(), vec![word]);
        assert!(combine(vec![Ok(vec![]), Ok(vec![])]).unwrap().is_empty());
        assert!(matches!(combine(vec![Err(OcrError::Missing)]), Err(OcrError::Missing)));
    }

    #[test]
    fn big_regions_are_scaled_less() {
        assert_eq!(effective_scale((1600, 144), 2), 2);
        assert_eq!(effective_scale((1600, 144), 4), 4);
        assert_eq!(effective_scale((2560, 1440), 2), 1);
        assert_eq!(effective_scale((1200, 800), 3), 2);
        assert_eq!(effective_scale((8000, 8000), 2), 1);
        assert_eq!(effective_scale((10, 10), 0), 1);
    }

    fn screen_with_box(d: &mut Vec<u8>) -> (u32, u32) {
        let (w, h) = (400, 144);
        *d = canvas(w, h, [0, 0, 0]);
        fill(d, w, Region { x: 100, y: 40, w: 120, h: 50 }, [255, 255, 255]);
        (w, h)
    }

    #[test]
    fn line_read_falls_back_to_the_band() {
        let mut d = Vec::new();
        let (w, h) = screen_with_box(&mut d);
        let screen = Screen { data: &d, stride: w as usize * 4, size: (w, h) };
        let band = Region { x: 0, y: 0, w, h };
        let mut asked = Vec::new();
        let text = read_screen(&screen, band, Some((150, 62)), 2, |r, _| {
            asked.push(r);
            Ok(if r == band {
                vec![Word { text: "Hello".into(), left: 280, top: 110, width: 60, height: 20, block: 1, par: 1, line: 1, conf: 90.0 }]
            } else {
                vec![]
            })
        })
        .unwrap();
        assert_eq!(asked, [Region { x: 100, y: 40, w: 120, h: 50 }, band]);
        assert_eq!(text, "Hello");
    }

    #[test]
    fn line_read_uses_panel_and_scaled_click() {
        let mut d = Vec::new();
        let (w, h) = screen_with_box(&mut d);
        let screen = Screen { data: &d, stride: w as usize * 4, size: (w, h) };
        let near = Word { text: "Near".into(), left: 90, top: 30, width: 60, height: 30, block: 1, par: 1, line: 1, conf: 90.0 };
        let far = Word { text: "Far".into(), left: 90, top: 80, width: 60, height: 30, block: 1, par: 1, line: 2, conf: 90.0 };
        let text = read_screen(&screen, Region { x: 0, y: 0, w, h }, Some((150, 62)), 2, |_, psm| {
            assert_eq!(psm, LINE_PSM);
            Ok(vec![near.clone(), far.clone()])
        })
        .unwrap();
        assert_eq!(text, "Near");
    }

    #[test]
    fn box_read_falls_back_to_sparse_text() {
        let d = canvas(400, 144, [230, 226, 212]);
        let screen = Screen { data: &d, stride: 400 * 4, size: (400, 144) };
        let dragged = Region { x: 20, y: 20, w: 300, h: 80 };
        let mut asked = Vec::new();
        let text = read_screen(&screen, dragged, None, 2, |r, psm| {
            asked.push((r, psm));
            Ok(if psm == LINE_PSM {
                vec![Word { text: "مرحبا".into(), left: 0, top: 0, width: 9, height: 9, block: 1, par: 1, line: 1, conf: 92.0 }]
            } else {
                vec![]
            })
        })
        .unwrap();
        assert_eq!(asked, [(dragged, BLOCK_PSM), (dragged, LINE_PSM)]);
        assert_eq!(text, "مرحبا");
    }

    #[test]
    fn box_read_retries_the_panel() {
        let mut d = Vec::new();
        let (w, h) = screen_with_box(&mut d);
        let screen = Screen { data: &d, stride: w as usize * 4, size: (w, h) };
        let dragged = Region { x: 90, y: 30, w: 140, h: 70 };
        let mut asked = Vec::new();
        let text = read_screen(&screen, dragged, None, 2, |r, psm| {
            assert_eq!(psm, BLOCK_PSM);
            asked.push(r);
            Ok(if asked.len() == 2 {
                vec![Word { text: "Inside".into(), left: 0, top: 0, width: 9, height: 9, block: 1, par: 1, line: 1, conf: 90.0 }]
            } else {
                vec![]
            })
        })
        .unwrap();
        assert_eq!(asked, [dragged, Region { x: 100, y: 40, w: 120, h: 50 }]);
        assert_eq!(text, "Inside");
    }

    #[test]
    fn box_read_in_a_panel_falls_back_to_sparse_text_of_the_box() {
        let mut d = Vec::new();
        let (w, h) = screen_with_box(&mut d);
        let screen = Screen { data: &d, stride: w as usize * 4, size: (w, h) };
        let dragged = Region { x: 90, y: 30, w: 140, h: 70 };
        let panel = Region { x: 100, y: 40, w: 120, h: 50 };
        let mut asked = Vec::new();
        let text = read_screen(&screen, dragged, None, 2, |r, psm| {
            asked.push((r, psm));
            Ok(if psm == LINE_PSM {
                vec![Word { text: "Sparse".into(), left: 0, top: 0, width: 9, height: 9, block: 1, par: 1, line: 1, conf: 90.0 }]
            } else {
                vec![]
            })
        })
        .unwrap();
        assert_eq!(asked, [(dragged, BLOCK_PSM), (panel, BLOCK_PSM), (dragged, LINE_PSM)]);
        assert_eq!(text, "Sparse");
    }

    #[test]
    fn pick_line_containing_click() {
        assert_eq!(pick_line(&parse_tsv(FIXTURE), 60, 35), "Save as copy");
    }

    #[test]
    fn pick_line_nearest_when_between() {
        assert_eq!(pick_line(&parse_tsv(FIXTURE), 60, 51), "Save as copy");
        assert_eq!(pick_line(&parse_tsv(FIXTURE), 60, 56), "Close");
    }

    #[test]
    fn pick_line_empty() {
        assert_eq!(pick_line(&[], 0, 0), "");
    }

    #[test]
    fn a_blank_line_inside_one_block_starts_a_paragraph() {
        let words =
            vec![word("meeting", 0, 1, 90.0), word("moved.", 0, 1, 90.0), word("Please", 40, 2, 90.0), word("bring", 40, 2, 90.0), word("notes.", 58, 3, 90.0)];
        assert_eq!(block_text(&words), "meeting moved.\nPlease bring notes.");
    }

    #[test]
    fn block_text_joins_lines_and_paragraphs() {
        assert_eq!(block_text(&parse_tsv(FIXTURE)), "File Edit\nSave as copy Close");
    }

    #[test]
    fn band_is_centred_and_clamped() {
        let m = Monitor { x: 0, y: 0, w: 1920, h: 1080 };
        assert_eq!(line_band((960, 540), &m), Region { x: 160, y: 468, w: 1600, h: 144 });
        assert_eq!(line_band((10, 5), &m), Region { x: 0, y: 0, w: 1600, h: 144 });
        let right = Monitor { x: 1920, y: 0, w: 1280, h: 1024 };
        assert_eq!(line_band((2500, 1020), &right), Region { x: 1920, y: 880, w: 1280, h: 144 });
    }

    #[test]
    fn line_target_uses_monitor_under_click() {
        let monitors = [Monitor { x: 0, y: 0, w: 1920, h: 1080 }, Monitor { x: 1920, y: 0, w: 2560, h: 1440 }];
        assert_eq!(line_target((2500, 700), &monitors), (Region { x: 1920, y: 628, w: 1600, h: 144 }, (580, 72)));
        assert_eq!(line_target((4470, 1430), &monitors), (Region { x: 2880, y: 1296, w: 1600, h: 144 }, (1590, 134)));
        assert_eq!(line_target((100, 100), &monitors).0.x, 0);
    }

    fn canvas(w: u32, h: u32, bg: [u8; 3]) -> Vec<u8> {
        (0..w * h).flat_map(|_| [bg[0], bg[1], bg[2], 0]).collect()
    }

    fn fill(data: &mut [u8], w: u32, r: Region, c: [u8; 3]) {
        for y in r.y..r.y + r.h as i32 {
            for x in r.x..r.x + r.w as i32 {
                let i = (y as usize * w as usize + x as usize) * 4;
                data[i..i + 3].copy_from_slice(&c);
            }
        }
    }

    fn strokes(data: &mut [u8], w: u32, x0: i32, y0: i32, c: [u8; 3]) {
        for k in 0..6 {
            fill(data, w, Region { x: x0 + k * 12, y: y0, w: 3, h: 14 }, c);
        }
    }

    #[test]
    fn panel_is_the_box_around_the_click() {
        let (w, h) = (400, 144);
        let mut d = canvas(w, h, [0, 0, 0]);
        fill(&mut d, w, Region { x: 100, y: 40, w: 120, h: 50 }, [255, 255, 255]);
        strokes(&mut d, w, 120, 58, [0, 0, 0]);
        let band = Region { x: 0, y: 0, w, h };
        assert_eq!(panel_region(&d, w as usize * 4, (w, h), band, (150, 62)), Region { x: 100, y: 40, w: 120, h: 50 });
        assert_eq!(panel_region(&d, w as usize * 4, (w, h), band, (121, 60)), Region { x: 100, y: 40, w: 120, h: 50 });
    }

    #[test]
    fn plain_background_keeps_the_band() {
        let (w, h) = (400, 144);
        let mut d = canvas(w, h, [0x17, 0x17, 0x16]);
        strokes(&mut d, w, 120, 58, [0xd8, 0xd8, 0xd8]);
        let band = Region { x: 0, y: 0, w, h };
        assert_eq!(panel_region(&d, w as usize * 4, (w, h), band, (150, 62)), band);
    }

    #[test]
    fn panel_stays_inside_the_band() {
        let (w, h) = (400, 300);
        let mut d = canvas(w, h, [0, 0, 0]);
        fill(&mut d, w, Region { x: 50, y: 20, w: 300, h: 260 }, [240, 240, 240]);
        let band = Region { x: 0, y: 100, w: 400, h: 144 };
        assert_eq!(panel_region(&d, w as usize * 4, (w, h), band, (200, 170)), Region { x: 50, y: 100, w: 300, h: 144 });
    }

    #[test]
    fn tiny_panel_falls_back_to_the_band() {
        let (w, h) = (400, 144);
        let mut d = canvas(w, h, [0, 0, 0]);
        fill(&mut d, w, Region { x: 148, y: 60, w: 6, h: 6 }, [255, 255, 255]);
        let band = Region { x: 0, y: 0, w, h };
        assert_eq!(panel_region(&d, w as usize * 4, (w, h), band, (150, 62)), band);
    }

    #[test]
    fn crop_scales_region() {
        let mut data = Vec::new();
        for i in 0..8u8 {
            data.extend_from_slice(&[i * 30, 200 - i * 20, i * 10, 0]);
        }
        let p = crop_scaled(&data, 16, (4, 2), Region { x: 1, y: 0, w: 2, h: 2 }, 2).unwrap();
        assert_eq!((p.width(), p.height()), (4, 4));
        let c = p.pixel(0, 0).unwrap();
        assert_eq!((c.red(), c.green(), c.blue(), c.alpha()), (10, 180, 30, 255));
        assert!(p.pixels().iter().all(|c| c.alpha() == 255));
    }

    #[test]
    fn crop_outside_is_none() {
        let data = vec![0u8; 16 * 2];
        assert!(crop_scaled(&data, 16, (4, 2), Region { x: 10, y: 0, w: 2, h: 2 }, 2).is_none());
    }

    #[test]
    fn languages_parse_and_choose() {
        let out = "List of available languages in \"/usr/share/tessdata/\" (3):\nara\neng\nosd\n";
        assert_eq!(installed_languages(out), vec!["ara", "eng", "osd"]);
        let want = vec!["eng".to_string(), "ara".to_string(), "fra".to_string()];
        assert_eq!(choose_languages(&want, &installed_languages(out)).unwrap(), vec!["eng", "ara"]);
        assert!(matches!(choose_languages(&want, &[]), Err(OcrError::Missing)));
    }

    #[test]
    fn missing_message_is_exact() {
        assert_eq!(OcrError::Missing.to_string(), "OCR needs tesseract: sudo pacman -S tesseract tesseract-data-eng tesseract-data-ara");
    }

    fn render_line(text: &str, px: f32) -> (Vec<u8>, (u32, u32), (i32, i32)) {
        use cosmic_text::{Attrs, Buffer, Color, FontSystem, Metrics, Shaping, SwashCache};
        let mut fonts = FontSystem::new();
        let mut cache = SwashCache::new();
        let mut buffer = Buffer::new(&mut fonts, Metrics::new(px, px * 1.4));
        buffer.set_size(None, None);
        buffer.set_text(text, &Attrs::new(), Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut fonts, false);
        let tw = buffer.layout_runs().map(|r| r.line_w).fold(0.0, f32::max).ceil() as i32;
        let (w, h) = (tw as u32 + 40, (px * 1.4) as u32 + 40);
        let mut data = vec![255u8; (w * h * 4) as usize];
        buffer.draw(&mut fonts, &mut cache, Color::rgb(0, 0, 0), |x, y, gw, gh, c| {
            for dy in 0..gh as i32 {
                for dx in 0..gw as i32 {
                    let (px, py) = (x + dx + 20, y + dy + 20);
                    if px < 0 || py < 0 || px >= w as i32 || py >= h as i32 {
                        continue;
                    }
                    let i = (py as usize * w as usize + px as usize) * 4;
                    let a = c.a() as u32;
                    for k in 0..3 {
                        data[i + k] = ((data[i + k] as u32 * (255 - a)) / 255) as u8;
                    }
                }
            }
        });
        (data, (w, h), (20 + tw / 2, 20 + (px * 0.7) as i32))
    }

    fn read_rendered(text: &str, langs: &[&str]) -> String {
        let (data, (w, h), centre) = render_line(text, 16.0);
        let p = crop_scaled(&data, w as usize * 4, (w, h), Region { x: 0, y: 0, w, h }, 2).unwrap();
        let png = p.encode_png().unwrap();
        let langs: Vec<String> = langs.iter().map(|s| s.to_string()).collect();
        let start = std::time::Instant::now();
        let words = recognise(&png, &langs, LINE_PSM).unwrap();
        eprintln!("{text}: {:?}", start.elapsed());
        pick_line(&words, centre.0 * 2, centre.1 * 2)
    }

    #[test]
    #[ignore]
    fn reads_english_line() {
        assert_eq!(read_rendered("Good morning everyone", &["eng"]), "Good morning everyone");
    }

    #[test]
    #[ignore]
    fn reads_arabic_in_reading_order() {
        assert_eq!(read_rendered("صباح الخير يا أصدقاء", &["ara"]), "صباح الخير يا أصدقاء");
    }

    #[test]
    #[ignore]
    fn available_languages_lists_installed() {
        let langs = available_languages().unwrap();
        assert!(langs.contains(&"eng".to_string()));
    }
}
