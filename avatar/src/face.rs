//! The avatar's head is a blank one, like a mannequin's: brow, sockets, nose, cheeks and chin
//! are only soft forms pushed out of the plain head, without eyes or a mouth. All sizes are
//! shares of the head height, with the origin at the chin on the head's axis; x is the same for
//! both sides.

use crate::field::*;
use crate::geom::*;

#[derive(Clone, Default)]
pub struct Face {
    /// where the origin is, and the head height (cm)
    pub c: V3,
    pub h: f32,
    /// how much wider than usual the head is
    wide: f32,
    /// 0 = female, 1 = male
    male: f32,
    /// half the distance between the eyes
    eye: f32,
    /// middle of the ear
    ear: V3,
    /// bridge and tip, and how softly each goes over into the head
    nose: Vec<(Cone, f32)>,
    /// the underside of the jaw: how high it is below the front of the chin, and where that is
    under: (f32, f32),
}

fn hill(x: f32, y: f32, cx: f32, cy: f32, sx: f32, sy: f32) -> f32 {
    (-((x - cx) / sx).powi(2) - ((y - cy) / sy).powi(2)).exp()
}

/// (cos, sin) of the way the underside of the jaw rises to the back.
const RISE: (f32, f32) = (0.956, 0.292);

impl Face {
    /// `front(x, y)` is where the bare head's surface is, in cm.
    pub fn new(c: V3, h: f32, wide: f32, male: f32, eye_x: f32, ear_x: f32, front: impl Fn(f32, f32) -> f32) -> Face {
        // so far in front of the head's middle line
        let at = |x: f32, y: f32, out: f32| v3(x * wide, y, front(0.0, y * h) / h + out);
        let m = |a: f32, b: f32| lerp(a, b, male);
        let (low, tip) = (at(0.0, 0.420, m(-0.002, 0.004)), at(0.0, 0.362, m(0.006, 0.012)));
        let nose = vec![
            (Cone { a: at(0.0, 0.570, -0.034), b: low, ra: 0.022, rb: m(0.025, 0.028) }, 0.085),
            (Cone { a: low, b: tip, ra: m(0.025, 0.028), rb: m(0.031, 0.034) }, 0.080),
            // no sharp underside: it runs out towards the lip
            (Cone { a: tip, b: at(0.0, 0.275, -0.034), ra: m(0.031, 0.034), rb: 0.036 }, 0.080),
        ];
        Face { c, h, wide, male, eye: eye_x / h, ear: v3(ear_x / h, 0.450, -0.030), nose, under: (0.0, front(0.0, 0.04 * h) / h - 0.05) }
    }

    /// How far the skin stands out over the plain head.
    fn relief(&self, p: V3) -> f32 {
        let (x, y) = (p.x / self.wide, p.y);
        let m = |a: f32, b: f32| lerp(a, b, self.male);
        let ex = self.eye / self.wide;
        // sockets, brow, cheeks, around the mouth, chin
        -0.017 * hill(x, y, ex, 0.500, 0.105, 0.070) + m(0.002, 0.007) * hill(x, y, 0.10, 0.600, 0.14, 0.050) + 0.008 * hill(x, y, 0.19, 0.375, 0.11, 0.085)
            - m(0.002, 0.005) * hill(x, y, 0.21, 0.19, 0.09, 0.08)
            + 0.012 * hill(x, y, 0.0, 0.205, 0.11, 0.065)
            - 0.003 * hill(x, y, 0.0, 0.125, 0.10, 0.032)
            + m(0.010, 0.012) * hill(x, y, 0.0, 0.055, m(0.075, 0.095), 0.050)
    }

    /// Give a head its form: `d` is the distance to the plain head, `p` a point from the origin.
    pub fn eval(&self, p: V3, d: f32) -> f32 {
        let mut d = d / self.h;
        let p = p * (1.0 / self.h);
        if p.z > 0.0 {
            d -= self.relief(p) * smoothstep(0.0, 0.18, p.z);
            for (c, k) in &self.nose {
                d = smin(d, c.eval(p), *k);
            }
        }
        d = smax(d, (self.under.0 - p.y) * RISE.0 + (self.under.1 - p.z) * RISE.1, 0.085);
        let e = p - self.ear;
        if e.dot(e) < 0.09 {
            d = smin(d, ear(e), 0.025);
        }
        d * self.h
    }

    /// The middle of the head (cm).
    pub fn middle(&self) -> V3 {
        self.c + v3(0.0, 0.42, 0.10) * self.h
    }
}

/// The outer ear around its middle: a shell with a rolled rim, narrow at the lobe.
fn ear(e: V3) -> f32 {
    // tilt back and open towards the front
    let e = v3(e.x * 0.94 + e.z * 0.34, e.y * 0.97 - e.z * 0.24, e.z * 0.92 + e.y * 0.22 - e.x * 0.34);
    let k = lerp(0.72, 1.08, smoothstep(-0.13, 0.05, e.y));
    let e = v3(e.x, e.y, e.z / k);
    let d = ellipsoid(e, v3(0.028, 0.132, 0.076));
    smax(d, -ellipsoid(e - v3(0.034, 0.016, 0.006), v3(0.026, 0.090, 0.050)), 0.022) * k.min(1.0)
}
