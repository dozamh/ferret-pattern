//! Turns assets/icon.png into the app icon: the white paper around the drawing is made
//! transparent and trimmed, then the build writes
//! - OUT_DIR/icon_256.rgba (window icon, raw 256 x 256 RGBA)
//! - OUT_DIR/icon.ico (Windows .exe icon, PNG images 16 to 256 px), linked in on Windows.

use image::{imageops, ImageBuffer, Rgba, RgbaImage};
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.png");
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let src = image::open("assets/icon.png").expect("assets/icon.png").to_rgba8();
    let icon = square(trim(clear_background(src)));

    let big = imageops::resize(&icon, 256, 256, imageops::FilterType::Lanczos3);
    std::fs::write(out.join("icon_256.rgba"), big.as_raw()).unwrap();

    let sizes = [16u32, 24, 32, 48, 64, 128, 256];
    let pngs: Vec<Vec<u8>> = sizes.iter().map(|&s| png_bytes(&imageops::resize(&icon, s, s, imageops::FilterType::Lanczos3))).collect();
    let ico = out.join("icon.ico");
    std::fs::write(&ico, ico_bytes(&sizes, &pngs)).unwrap();

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let rc = out.join("app.rc");
        let path = ico.display().to_string().replace('\\', "/");
        std::fs::write(&rc, format!("1 ICON \"{path}\"\n")).unwrap();
        let _ = embed_resource::compile(&rc, embed_resource::NONE).manifest_optional();
    }
}

/// Near-white pixels connected to the border become transparent (the paper, not the face).
fn clear_background(mut img: RgbaImage) -> RgbaImage {
    let (w, h) = img.dimensions();
    let white = |p: &Rgba<u8>| p[0] > 244 && p[1] > 244 && p[2] > 244;
    let mut seen = vec![false; (w * h) as usize];
    let mut stack: Vec<(u32, u32)> = Vec::new();
    for x in 0..w {
        stack.push((x, 0));
        stack.push((x, h - 1));
    }
    for y in 0..h {
        stack.push((0, y));
        stack.push((w - 1, y));
    }
    while let Some((x, y)) = stack.pop() {
        let i = (y * w + x) as usize;
        if seen[i] || !white(img.get_pixel(x, y)) {
            continue;
        }
        seen[i] = true;
        img.put_pixel(x, y, Rgba([255, 255, 255, 0]));
        if x > 0 {
            stack.push((x - 1, y));
        }
        if y > 0 {
            stack.push((x, y - 1));
        }
        if x + 1 < w {
            stack.push((x + 1, y));
        }
        if y + 1 < h {
            stack.push((x, y + 1));
        }
    }
    img
}

/// Crop to the drawing, with a small margin.
fn trim(img: RgbaImage) -> RgbaImage {
    let (w, h) = img.dimensions();
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for (x, y, p) in img.enumerate_pixels() {
        if p[3] > 0 {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
    }
    if x0 > x1 {
        return img;
    }
    let m = ((x1 - x0).max(y1 - y0) / 40).max(1);
    let (x0, y0) = (x0.saturating_sub(m), y0.saturating_sub(m));
    let (x1, y1) = ((x1 + m).min(w - 1), (y1 + m).min(h - 1));
    imageops::crop_imm(&img, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image()
}

/// Centre on a transparent square.
fn square(img: RgbaImage) -> RgbaImage {
    let (w, h) = img.dimensions();
    let s = w.max(h);
    let mut out: RgbaImage = ImageBuffer::from_pixel(s, s, Rgba([0, 0, 0, 0]));
    imageops::overlay(&mut out, &img, ((s - w) / 2) as i64, ((s - h) / 2) as i64);
    out
}

fn png_bytes(img: &RgbaImage) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
    buf.into_inner()
}

/// An .ico file holding PNG images (supported since Windows Vista).
fn ico_bytes(sizes: &[u32], pngs: &[Vec<u8>]) -> Vec<u8> {
    let n = sizes.len() as u16;
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&n.to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (s, png) in sizes.iter().zip(pngs) {
        let d = if *s >= 256 { 0 } else { *s as u8 };
        out.extend_from_slice(&[d, d, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for png in pngs {
        out.extend_from_slice(png);
    }
    out
}
