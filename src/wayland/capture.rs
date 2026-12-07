use crate::desktop::{Capture, Monitor};
use crate::ocr::Region;
use crate::theme::Color;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shot {
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub rgb_order: bool,
    pub y_invert: bool,
}

pub fn canvas(monitors: &[Monitor]) -> Capture {
    let width = monitors.iter().map(|m| (m.x as i32 + m.w as i32).max(0) as u32).max().unwrap_or(1).max(1);
    let height = monitors.iter().map(|m| (m.y as i32 + m.h as i32).max(0) as u32).max().unwrap_or(1).max(1);
    let stride = width as usize * 4;
    Capture { width, height, stride, data: vec![0; stride * height as usize] }
}

pub fn blit(dst: &mut Capture, at: &Monitor, shot: &Shot, src: &[u8]) {
    if shot.width == 0 || shot.height == 0 || at.w == 0 || at.h == 0 {
        return;
    }
    for ly in 0..at.h as u32 {
        let gy = at.y as i32 + ly as i32;
        if gy < 0 || gy >= dst.height as i32 {
            continue;
        }
        let mut sy = (ly as u64 * shot.height as u64 / at.h as u64) as u32;
        if shot.y_invert {
            sy = shot.height - 1 - sy;
        }
        for lx in 0..at.w as u32 {
            let gx = at.x as i32 + lx as i32;
            if gx < 0 || gx >= dst.width as i32 {
                continue;
            }
            let sx = (lx as u64 * shot.width as u64 / at.w as u64) as u32;
            let s = (sy * shot.stride + sx * 4) as usize;
            let Some(px) = src.get(s..s + 4) else { continue };
            let d = gy as usize * dst.stride + gx as usize * 4;
            let (b, g, r) = if shot.rgb_order { (px[2], px[1], px[0]) } else { (px[0], px[1], px[2]) };
            dst.data[d..d + 4].copy_from_slice(&[b, g, r, 255]);
        }
    }
}

pub fn overlay_image(capture: &Capture, dimmed: &[u8], at: (i32, i32), size: (u32, u32), shown: Option<Region>, accent: Color) -> Vec<u8> {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let mut out = vec![0u8; w * h * 4];
    let inside = |r: &Region, x: i32, y: i32| x >= r.x && y >= r.y && x < r.x + r.w as i32 && y < r.y + r.h as i32;
    let edge = |r: &Region, x: i32, y: i32| inside(r, x, y) && (x == r.x || y == r.y || x == r.x + r.w as i32 - 1 || y == r.y + r.h as i32 - 1);
    for ly in 0..h {
        let gy = at.1 + ly as i32;
        for lx in 0..w {
            let gx = at.0 + lx as i32;
            let o = (ly * w + lx) * 4;
            if gx < 0 || gy < 0 || gx >= capture.width as i32 || gy >= capture.height as i32 {
                out[o + 3] = 255;
                continue;
            }
            let s = gy as usize * capture.stride + gx as usize * 4;
            let px = match shown {
                Some(r) if r.w > 1 && r.h > 1 && edge(&r, gx, gy) => [accent.b, accent.g, accent.r],
                Some(r) if inside(&r, gx, gy) => [capture.data[s], capture.data[s + 1], capture.data[s + 2]],
                _ => [dimmed[s], dimmed[s + 1], dimmed[s + 2]],
            };
            out[o..o + 4].copy_from_slice(&[px[0], px[1], px[2], 255]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, bgrx: [u8; 4]) -> Vec<u8> {
        bgrx.repeat((w * h) as usize)
    }

    fn px(c: &Capture, x: u32, y: u32) -> [u8; 4] {
        let i = y as usize * c.stride + x as usize * 4;
        c.data[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn canvas_spans_every_output() {
        let c = canvas(&[Monitor { x: 0, y: 0, w: 1920, h: 1080 }, Monitor { x: 1920, y: 0, w: 1280, h: 1024 }]);
        assert_eq!((c.width, c.height, c.stride), (3200, 1080, 3200 * 4));
    }

    #[test]
    fn outputs_land_side_by_side() {
        let left = Monitor { x: 0, y: 0, w: 4, h: 2 };
        let right = Monitor { x: 4, y: 0, w: 4, h: 2 };
        let mut c = canvas(&[left, right]);
        let shot = Shot { width: 4, height: 2, stride: 16, rgb_order: false, y_invert: false };
        blit(&mut c, &left, &shot, &solid(4, 2, [1, 2, 3, 0]));
        blit(&mut c, &right, &shot, &solid(4, 2, [7, 8, 9, 0]));
        assert_eq!(px(&c, 3, 1), [1, 2, 3, 255]);
        assert_eq!(px(&c, 4, 0), [7, 8, 9, 255]);
    }

    #[test]
    fn scaled_output_is_shrunk_to_logical_size() {
        let at = Monitor { x: 0, y: 0, w: 2, h: 2 };
        let mut c = canvas(&[at]);
        let mut src = solid(4, 4, [0, 0, 0, 0]);
        src[(2 * 4 + 2) * 4..(2 * 4 + 2) * 4 + 4].copy_from_slice(&[50, 60, 70, 0]);
        blit(&mut c, &at, &Shot { width: 4, height: 4, stride: 16, rgb_order: false, y_invert: false }, &src);
        assert_eq!(px(&c, 1, 1), [50, 60, 70, 255]);
        assert_eq!(px(&c, 0, 0), [0, 0, 0, 255]);
    }

    #[test]
    fn rgb_order_and_flipped_rows() {
        let at = Monitor { x: 0, y: 0, w: 1, h: 2 };
        let mut c = canvas(&[at]);
        let src = [10, 20, 30, 0, 40, 50, 60, 0];
        blit(&mut c, &at, &Shot { width: 1, height: 2, stride: 4, rgb_order: true, y_invert: true }, &src);
        assert_eq!(px(&c, 0, 0), [60, 50, 40, 255]);
        assert_eq!(px(&c, 0, 1), [30, 20, 10, 255]);
    }

    #[test]
    fn overlay_shows_the_box_bright_with_an_outline() {
        let at = Monitor { x: 0, y: 0, w: 6, h: 6 };
        let mut c = canvas(&[at]);
        c.data = solid(6, 6, [200, 200, 200, 255]);
        let dimmed = solid(6, 6, [100, 100, 100, 255]);
        let accent = Color { r: 255, g: 0, b: 0, a: 255 };
        let img = overlay_image(&c, &dimmed, (0, 0), (6, 6), Some(Region { x: 1, y: 1, w: 4, h: 4 }), accent);
        let at = |x: usize, y: usize| img[(y * 6 + x) * 4..(y * 6 + x) * 4 + 4].to_vec();
        assert_eq!(at(0, 0), [100, 100, 100, 255]);
        assert_eq!(at(1, 1), [0, 0, 255, 255]);
        assert_eq!(at(2, 2), [200, 200, 200, 255]);
        let plain = overlay_image(&c, &dimmed, (0, 0), (6, 6), None, accent);
        assert!(plain.chunks(4).all(|p| p == [100, 100, 100, 255]));
    }
}
