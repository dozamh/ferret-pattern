//! Blender-style 3D camera (turntable orbit, Z up) and screen projection.

use crate::mesh::{self, V3};
use egui::{Pos2, Rect};

#[derive(Clone, Copy)]
pub struct Camera {
    pub target: V3,
    pub dist: f64,
    /// degrees; 0 = front view (looking along +Y)
    pub yaw: f64,
    /// degrees; 90 = top view
    pub pitch: f64,
    pub ortho: bool,
    pub fov: f64,
}

impl Default for Camera {
    fn default() -> Self {
        // Blender's start-up view angle
        Camera {
            target: [0.0; 3],
            dist: 60.0,
            yaw: 45.0,
            pitch: 25.0,
            ortho: false,
            fov: 39.6,
        }
    }
}

pub struct Basis {
    pub eye: V3,
    pub r: V3,
    pub u: V3,
    pub f: V3,
}

impl Camera {
    pub fn basis(&self) -> Basis {
        let (y, p) = (self.yaw.to_radians(), self.pitch.to_radians());
        let off = [p.cos() * y.sin(), -p.cos() * y.cos(), p.sin()];
        let eye = mesh::add(self.target, mesh::scale(off, self.dist));
        let f = mesh::scale(off, -1.0);
        let r = [y.cos(), y.sin(), 0.0];
        let u = mesh::cross(r, f);
        Basis { eye, r, u, f }
    }

    /// world -> (screen point, depth). None when behind the camera.
    pub fn project(&self, b: &Basis, rect: Rect, p: V3) -> Option<(Pos2, f64)> {
        let v = mesh::sub(p, b.eye);
        let x = mesh::dot(v, b.r);
        let y = mesh::dot(v, b.u);
        let z = mesh::dot(v, b.f);
        let half_h = rect.height() as f64 * 0.5;
        let t = (self.fov.to_radians() * 0.5).tan();
        let c = rect.center();
        if self.ortho {
            let s = half_h / (self.dist * t);
            Some((Pos2::new(c.x + (x * s) as f32, c.y - (y * s) as f32), z))
        } else {
            if z < self.dist * 0.01 {
                return None;
            }
            let s = half_h / (z * t);
            Some((Pos2::new(c.x + (x * s) as f32, c.y - (y * s) as f32), z))
        }
    }

    /// world units per screen pixel at the target distance
    pub fn px_size(&self, rect: Rect) -> f64 {
        let t = (self.fov.to_radians() * 0.5).tan();
        self.dist * t / (rect.height() as f64 * 0.5)
    }

    pub fn orbit(&mut self, dx: f32, dy: f32) {
        // ~0.4 degree per pixel (estimated, feels like Blender's default)
        self.yaw -= dx as f64 * 0.4;
        self.pitch = (self.pitch + dy as f64 * 0.4).clamp(-90.0, 90.0);
        self.yaw = (self.yaw + 540.0) % 360.0 - 180.0;
    }

    pub fn pan(&mut self, rect: Rect, dx: f32, dy: f32) {
        let b = self.basis();
        let s = self.px_size(rect);
        let mv = mesh::add(
            mesh::scale(b.r, -dx as f64 * s),
            mesh::scale(b.u, dy as f64 * s),
        );
        self.target = mesh::add(self.target, mv);
    }

    pub fn zoom(&mut self, factor: f64) {
        self.dist = (self.dist / factor).clamp(0.05, 1.0e6);
    }

    pub fn frame(&mut self, lo: V3, hi: V3) {
        self.target = mesh::scale(mesh::add(lo, hi), 0.5);
        let r = mesh::len(mesh::sub(hi, lo)) * 0.5;
        let t = (self.fov.to_radians() * 0.5).tan();
        // margin also covers views narrower than they are tall
        self.dist = (r / t * 1.5).max(1.0);
    }

    pub fn set_view(&mut self, yaw: f64, pitch: f64) {
        self.yaw = yaw;
        self.pitch = pitch;
    }
}

pub fn seg_dist(p: Pos2, a: Pos2, b: Pos2) -> (f32, f32) {
    let ab = b - a;
    let l2 = ab.length_sq();
    let t = if l2 < 1e-6 {
        0.0
    } else {
        ((p - a).dot(ab) / l2).clamp(0.0, 1.0)
    };
    let q = a + ab * t;
    ((p - q).length(), t)
}

/// Barycentric containment test; returns weights when p is inside the triangle.
pub fn in_tri(p: Pos2, a: Pos2, b: Pos2, c: Pos2) -> Option<[f32; 3]> {
    let v0 = b - a;
    let v1 = c - a;
    let v2 = p - a;
    let d = v0.x * v1.y - v1.x * v0.y;
    if d.abs() < 1e-9 {
        return None;
    }
    let l1 = (v2.x * v1.y - v1.x * v2.y) / d;
    let l2 = (v0.x * v2.y - v2.x * v0.y) / d;
    let l0 = 1.0 - l1 - l2;
    if l0 >= -1e-4 && l1 >= -1e-4 && l2 >= -1e-4 {
        Some([l0, l1, l2])
    } else {
        None
    }
}
