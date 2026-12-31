//! A small software renderer (z-buffer, smooth shading, depth-tested lines and fur strands).
//! Rendering on the CPU keeps the viewer simple and makes window captures reliable; the image
//! is split into horizontal bands that are drawn on all cores.

use crate::field::{par_map, threads};
use crate::geom::*;
use eframe::egui::{Color32, ColorImage};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
    pub target: V3,
    pub fov: f32,
    /// What is this much nearer than the target (cm) is left out, to see a hand and not the hip
    /// before it, and what is further behind pales. From further away than `close` this soon ends,
    /// and all is there again.
    pub clip: f32,
    pub close: f32,
}

/// Nothing is left out.
pub const FAR: f32 = 1e6;

impl Camera {
    fn room(&self) -> f32 {
        self.clip * (self.dist / self.close).max(1.0).powi(4)
    }
    fn near(&self) -> f32 {
        (self.dist - self.room()).max(1.0)
    }
    /// How pale something is at this distance from the eye.
    fn pale(&self, z: f32) -> f32 {
        0.85 * smoothstep(self.dist + self.room(), self.dist + 3.0 * self.room(), z)
    }
    pub fn basis(&self) -> (V3, V3, V3, V3) {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let eye = self.target + v3(cp * sy, sp, cp * cy) * self.dist;
        let fwd = (self.target - eye).norm();
        let right = v3(cy, 0.0, -sy);
        let up = right.cross(fwd);
        (eye, right, up, fwd)
    }

    /// Where a point is in a picture of this size.
    pub fn on_screen(&self, p: V3, (w, h): (f32, f32)) -> Option<(f32, f32)> {
        let (eye, right, up, fwd) = self.basis();
        let d = p - eye;
        let k = h * 0.5 / (self.fov * 0.5).tan() / d.dot(fwd);
        (d.dot(fwd) > self.near()).then(|| (w * 0.5 + d.dot(right) * k, h * 0.5 - d.dot(up) * k))
    }
}

pub struct DrawMesh<'a> {
    pub mesh: &'a Mesh,
    /// Cloth: the inside of the surface is drawn darker.
    pub cloth: bool,
    pub shininess: f32,
    /// Which pixels of every 2 x 2 block are drawn, one bit each. Meshes with different bits show
    /// through each other.
    pub cover: u8,
    /// How far back it is moved (cm), so that what lies just inside a garment stays hidden by it.
    pub behind: f32,
}

pub struct Line3 {
    pub a: V3,
    pub b: V3,
    pub color: [u8; 3],
    pub width: f32,
    /// Dash length in pixels (0 = solid).
    pub dash: f32,
    /// Depth tolerance in cm (lines this far behind a surface still show).
    pub bias: f32,
}

/// One hair: from the skin to the tip, with a colour at each end (0..1).
#[derive(Clone, Copy)]
pub struct Strand {
    pub p: [V3; 3],
    pub n: V3,
    pub root: [f32; 3],
    pub tip: [f32; 3],
}

#[derive(Clone, Copy)]
struct Proj {
    sx: f32,
    sy: f32,
    z: f32,
}

struct Band<'a> {
    w: usize,
    h: usize,
    y0: usize,
    y1: usize,
    col: &'a mut [[u8; 3]],
    depth: &'a mut [f32],
}

/// Every pixel drawn (see `DrawMesh::cover`).
pub const SOLID: u8 = 0b1111;

/// Colours of the 3D view background, top and bottom.
pub const VIEW: [[u8; 3]; 2] = [[0x45; 3], [0x2b; 3]];

pub struct Scene<'a> {
    pub meshes: Vec<DrawMesh<'a>>,
    pub lines: Vec<Line3>,
    pub strands: &'a [Strand],
    /// Colours of the background, top and bottom.
    pub back: [[u8; 3]; 2],
}

pub fn render(width: usize, height: usize, ss: usize, cam: &Camera, scene: &Scene) -> ColorImage {
    let w = (width * ss).max(1);
    let h = (height * ss).max(1);
    let (eye, right, up, fwd) = cam.basis();
    let near = cam.near();
    let f = 1.0 / (cam.fov * 0.5).tan();
    let half_w = w as f32 * 0.5;
    let half_h = h as f32 * 0.5;
    let project = |p: V3| -> Proj {
        let d = p - eye;
        let z = d.dot(fwd);
        let zz = z.max(0.01);
        Proj { sx: half_w + d.dot(right) / zz * f * half_h, sy: half_h - d.dot(up) / zz * f * half_h, z }
    };
    let key = (right * -0.45 + up * 0.72 + (-fwd) * 0.55).norm();
    let fill = (right * 0.85 + up * 0.05 + (-fwd) * 0.35).norm();
    let view = -fwd;
    let half_vec = (key + view).norm();
    let shade = |n: V3, base: [f32; 3], inside: bool, shine: f32| -> [f32; 3] {
        let n = if inside { -n } else { n };
        let diff = (n.dot(key) * 0.85 + 0.15).max(0.0);
        let fil = n.dot(fill).max(0.0);
        let amb = 0.27 + 0.10 * n.y;
        let edge = 1.0 - n.dot(view).abs();
        let rim = edge * edge * edge * 0.14;
        let spec = n.dot(half_vec).max(0.0).powi(30) * shine;
        let k = if inside { 0.45 } else { 1.0 };
        std::array::from_fn(|i| (base[i] * (amb + 0.68 * diff + 0.17 * fil) * k + spec + rim * 0.5).clamp(0.0, 1.0))
    };

    let behind: [f32; 3] = std::array::from_fn(|i| (scene.back[0][i] as f32 + scene.back[1][i] as f32) / 510.0);
    let fade = |c: [f32; 3], z: f32| -> [f32; 3] {
        let k = cam.pale(z);
        std::array::from_fn(|i| lerp(c[i], behind[i], k))
    };

    struct Ready<'a> {
        m: &'a Mesh,
        pr: Vec<Proj>,
        front: Vec<[f32; 3]>,
        back: Vec<[f32; 3]>,
        cover: u8,
    }
    let ready: Vec<Ready> = scene
        .meshes
        .iter()
        .map(|dm| {
            let m = dm.mesh;
            let all = par_map(m.pos.len(), 4096, |i| {
                let q = project(m.pos[i]);
                (Proj { z: q.z + dm.behind, ..q }, fade(shade(m.nrm[i], m.col[i], false, dm.shininess), q.z), if dm.cloth { fade(shade(m.nrm[i], m.col[i], true, 0.0), q.z) } else { [0.0; 3] })
            });
            let mut r = Ready { m, pr: Vec::with_capacity(all.len()), front: Vec::with_capacity(all.len()), back: Vec::with_capacity(all.len()), cover: dm.cover };
            for (p, a, b) in all {
                r.pr.push(p);
                r.front.push(a);
                r.back.push(if dm.cloth { b } else { a });
            }
            r
        })
        .collect();
    let lines: Vec<(Proj, Proj, &Line3, [[f32; 3]; 2])> = scene
        .lines
        .iter()
        .map(|l| (project(l.a), project(l.b), l))
        .filter(|q| q.0.z > near && q.1.z > near)
        .map(|(p, q, l)| (p, q, l, [p.z, q.z].map(|z| fade(l.color.map(|c| c as f32 / 255.0), z))))
        .collect();
    let strands: Vec<Option<([Proj; 3], [[f32; 3]; 2])>> = par_map(scene.strands.len(), 2048, |i| {
        let s = &scene.strands[i];
        // hairs on the far side never show
        if s.n.dot(eye - s.p[0]) < -0.35 * (eye - s.p[0]).len() {
            return None;
        }
        let q = s.p.map(project);
        if q.iter().any(|q| q.z < near) {
            return None;
        }
        let dir = (s.p[2] - s.p[0]).norm();
        // hair lit from the side across the strand
        let kd = (1.0 - dir.dot(key).powi(2)).max(0.0).sqrt() * (0.45 + 0.55 * (s.n.dot(key) * 0.7 + 0.3).max(0.0));
        let l = 0.36 + 0.72 * kd + 0.10 * s.n.dot(fill).max(0.0);
        Some((q, [s.root.map(|c| (c * l * 0.62).min(1.0)), s.tip.map(|c| (c * l).min(1.0))].map(|c| fade(c, q[0].z))))
    });

    // draw in bands
    let nb = threads().min(height.max(1));
    let rows = height.div_ceil(nb) * ss;
    let mut col = vec![[0u8; 3]; w * h];
    let mut depth = vec![0.0f32; w * h];
    std::thread::scope(|sc| {
        for (bi, (c, d)) in col.chunks_mut(rows * w).zip(depth.chunks_mut(rows * w)).enumerate() {
            let (ready, lines, strands) = (&ready, &lines, &strands);
            sc.spawn(move || {
                let y0 = bi * rows;
                let mut b = Band { w, h, y0, y1: y0 + c.len() / w, col: c, depth: d };
                for y in b.y0..b.y1 {
                    let t = y as f32 / h as f32;
                    let q: [u8; 3] = std::array::from_fn(|i| lerp(scene.back[0][i] as f32, scene.back[1][i] as f32, t) as u8);
                    b.col[(y - y0) * w..(y - y0 + 1) * w].fill(q);
                }
                for r in ready {
                    for t in &r.m.tris {
                        let (i0, i1, i2) = (t[0] as usize, t[1] as usize, t[2] as usize);
                        let p = [r.pr[i0], r.pr[i1], r.pr[i2]];
                        let (lo, hi) = (p[0].sy.min(p[1].sy).min(p[2].sy), p[0].sy.max(p[1].sy).max(p[2].sy));
                        if hi < b.y0 as f32 || lo > b.y1 as f32 || p[0].z < near || p[1].z < near || p[2].z < near {
                            continue;
                        }
                        let area = (p[1].sx - p[0].sx) * (p[2].sy - p[0].sy) - (p[2].sx - p[0].sx) * (p[1].sy - p[0].sy);
                        // counter-clockwise faces look at the camera (screen y points down)
                        let cs = if area <= 0.0 { &r.front } else { &r.back };
                        raster_tri(&mut b, p, area, [cs[i0], cs[i1], cs[i2]], r.cover);
                    }
                }
                for (p, c) in strands.iter().flatten() {
                    let mid: [f32; 3] = std::array::from_fn(|i| lerp(c[0][i], c[1][i], 0.6));
                    raster_hair(&mut b, &p[0], &p[1], c[0], mid);
                    raster_hair(&mut b, &p[1], &p[2], mid, c[1]);
                }
                for (p, q, l, c) in lines {
                    raster_line(&mut b, p, q, l, c, ss as f32);
                }
            });
        }
    });

    // downsample
    let n = (ss * ss) as u32;
    let pixels: Vec<Color32> = par_map(height, 16, |y| {
        (0..width)
            .map(|x| {
                let mut acc = [0u32; 3];
                for sy in 0..ss {
                    for c in &col[(y * ss + sy) * w + x * ss..(y * ss + sy) * w + (x + 1) * ss] {
                        for k in 0..3 {
                            acc[k] += c[k] as u32;
                        }
                    }
                }
                Color32::from_rgb((acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8)
            })
            .collect::<Vec<_>>()
    })
    .into_iter()
    .flatten()
    .collect();
    ColorImage::new([width, height], pixels)
}

fn raster_tri(b: &mut Band, p: [Proj; 3], area: f32, c: [[f32; 3]; 3], cover: u8) {
    if area.abs() < 1e-8 {
        return;
    }
    let minx = p.iter().map(|q| q.sx).fold(f32::MAX, f32::min).floor().max(0.0) as i32;
    let maxx = p.iter().map(|q| q.sx).fold(f32::MIN, f32::max).ceil().min(b.w as f32 - 1.0) as i32;
    let miny = p.iter().map(|q| q.sy).fold(f32::MAX, f32::min).floor().max(b.y0 as f32) as i32;
    let maxy = p.iter().map(|q| q.sy).fold(f32::MIN, f32::max).ceil().min(b.y1 as f32 - 1.0) as i32;
    if minx > maxx || miny > maxy {
        return;
    }
    let inv = 1.0 / area;
    let iz = [1.0 / p[0].z, 1.0 / p[1].z, 1.0 / p[2].z];
    let edge = |a: &Proj, b: &Proj, x: f32, y: f32| (b.sx - a.sx) * (y - a.sy) - (b.sy - a.sy) * (x - a.sx);
    for y in miny..=maxy {
        let fy = y as f32 + 0.5;
        let row = (y as usize - b.y0) * b.w;
        for x in minx..=maxx {
            if cover != SOLID && cover >> ((y & 1) * 2 + ((x ^ y) & 1)) & 1 == 0 {
                continue;
            }
            let fx = x as f32 + 0.5;
            let w0 = edge(&p[1], &p[2], fx, fy) * inv;
            let w1 = edge(&p[2], &p[0], fx, fy) * inv;
            let w2 = 1.0 - w0 - w1;
            if w0 < -1e-5 || w1 < -1e-5 || w2 < -1e-5 {
                continue;
            }
            let z = w0 * iz[0] + w1 * iz[1] + w2 * iz[2];
            let i = row + x as usize;
            if z <= b.depth[i] {
                continue;
            }
            b.depth[i] = z;
            b.col[i] = std::array::from_fn(|k| ((w0 * c[0][k] + w1 * c[1][k] + w2 * c[2][k]) * 255.0).clamp(0.0, 255.0) as u8);
        }
    }
}

fn raster_hair(b: &mut Band, p: &Proj, q: &Proj, c0: [f32; 3], c1: [f32; 3]) {
    if p.sy.max(q.sy) < b.y0 as f32 || p.sy.min(q.sy) > b.y1 as f32 {
        return;
    }
    let (dx, dy) = (q.sx - p.sx, q.sy - p.sy);
    let steps = dx.abs().max(dy.abs()).ceil().max(1.0) as i32;
    if steps > 4000 {
        return;
    }
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        let (x, y) = (p.sx + dx * t, p.sy + dy * t);
        if x < 0.0 || y < b.y0 as f32 || x >= b.w as f32 || y >= b.y1 as f32 {
            continue;
        }
        let i = (y as usize - b.y0) * b.w + x as usize;
        let iz = lerp(1.0 / p.z, 1.0 / q.z, t);
        if iz <= b.depth[i] {
            continue;
        }
        b.depth[i] = iz;
        b.col[i] = std::array::from_fn(|k| (lerp(c0[k], c1[k], t) * 255.0) as u8);
    }
}

fn raster_line(b: &mut Band, p: &Proj, q: &Proj, l: &Line3, c: &[[f32; 3]; 2], ss: f32) {
    let half = (l.width * ss * 0.5).max(0.5);
    let r = half.ceil() as i32 - 1;
    if p.sy.max(q.sy) + half < b.y0 as f32 - 1.0 || p.sy.min(q.sy) - half > b.y1 as f32 + 1.0 {
        return;
    }
    let (dx, dy) = (q.sx - p.sx, q.sy - p.sy);
    let steps = dx.abs().max(dy.abs()).ceil().clamp(1.0, 20000.0) as i32;
    for s in 0..=steps {
        if l.dash > 0.0 && ((s as f32 / (l.dash * ss)) as i32) % 2 == 1 {
            continue;
        }
        let t = s as f32 / steps as f32;
        let (x, y) = (p.sx + dx * t, p.sy + dy * t);
        let z = 1.0 / lerp(1.0 / p.z, 1.0 / q.z, t);
        let color = std::array::from_fn(|k| (lerp(c[0][k], c[1][k], t) * 255.0).round() as u8);
        for oy in -r..=r {
            for ox in -r..=r {
                let (px, py) = (x as i32 + ox, y as i32 + oy);
                if px < 0 || py < b.y0 as i32 || px >= b.w as i32 || py >= (b.y1.min(b.h)) as i32 {
                    continue;
                }
                let i = (py as usize - b.y0) * b.w + px as usize;
                let dz = b.depth[i];
                if dz > 0.0 && z > 1.0 / dz + l.bias {
                    continue;
                }
                b.col[i] = color;
            }
        }
    }
}
