//! The padding of a leg: how thick the foam is at every height and in every direction around the
//! client's own leg. The leg is drawn like a cartoon animal's: from the side it is a few long
//! curves (a full thigh that runs from the waist to below the knee, then the calf), and around the
//! leg it is a plain egg. Knee, shin and calf of the client disappear under it. A digitigrade leg
//! bends the same curves into a zigzag: the thigh comes forward over the knee, the hock goes back.
//! Thigh and calf are two parts that know nothing of each other.

use crate::body::Body;
use crate::field::{Loft, NA, fast_atan2, smax, smin};
use crate::geom::*;
use std::f32::consts::{PI, TAU};

/// What to put on the leg; `None` = nothing.
#[derive(Clone, Copy, Debug, Default)]
pub struct LegPads {
    pub thigh: Option<Part>,
    pub calf: Option<Part>,
    /// height of the hock above the floor (cm)
    pub hock: f32,
    /// a leg without a calf: the thigh runs out at this height (cm)
    pub end: Option<f32>,
    /// the calf is in feet paws that are sewn to the leg at this height (cm), and has its whole
    /// shape below that
    pub boots: Option<f32>,
    /// the filling goes all the way around the leg, and is at least this thick there (cm)
    pub least: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    /// thickness (cm) at the fullest place
    pub t: f32,
    /// strength of the digitigrade shape, 0 = a human leg
    pub digi: f32,
    /// the pad is only behind and beside the leg, with a wall this thick (cm) in front
    pub front: Option<f32>,
}

/// Foam thickness by height and angle (0 = front, a quarter turn = outside).
pub struct LegFoam {
    y0: f32,
    dy: f32,
    rows: usize,
    t: Vec<f32>,
}

/// Heights count 0 at the ankle, 1 at the knee and 2 at the crotch; the waist is near 2.9.
/// The thigh runs out here.
const LOW: f32 = 0.50;

/// The front, the outside, the back and the inside of a leg at one height.
#[derive(Clone, Copy, Default)]
struct Sides([f32; 4]);

impl Sides {
    /// Around the leg the four flow into each other, so the leg is round like an egg.
    fn at(&self, th: f32) -> f32 {
        let (s, c) = th.sin_cos();
        let [front, out, back, inn] = self.0;
        c * c * if c > 0.0 { front } else { back } + s * s * if s > 0.0 { out } else { inn }
    }
}

/// A smooth line through points, level at both ends.
fn keys<const N: usize>(k: [(f32, f32); N], x: f32) -> f32 {
    let (mut xs, mut ys) = (Vec::with_capacity(N + 2), Vec::with_capacity(N + 2));
    xs.push(k[0].0 - 1.0);
    ys.push(k[0].1);
    for q in k {
        xs.push(q.0);
        ys.push(q.1);
    }
    xs.push(k[N - 1].0 + 1.0);
    ys.push(k[N - 1].1);
    pchip(&xs, &ys, x)
}

fn turn(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}

/// One long teardrop from the waist to under the knee.
fn thigh(q: &Part, a: f32, u: f32) -> Sides {
    let mut s = [
        q.t * keys([(LOW, 0.0), (0.72, 0.32), (1.0, 0.72), (1.28, 0.95), (1.55, 1.0), (1.85, 0.82), (2.20, 0.42), (2.75, 0.0)], a),
        q.t * keys([(LOW, 0.0), (0.72, 0.20), (1.0, 0.44), (1.40, 0.86), (1.76, 1.0), (2.10, 0.86), (2.50, 0.42), (2.95, 0.0)], a),
        q.t * keys([(LOW, 0.0), (0.80, 0.14), (1.05, 0.36), (1.42, 0.72), (1.72, 0.80), (2.05, 0.46), (2.55, 0.0)], a),
        q.t * keys([(LOW, 0.0), (0.80, 0.16), (1.15, 0.28), (1.50, 0.24), (1.75, 0.08), (1.95, 0.0)], a),
    ];
    if q.digi > 0.0 {
        let k = q.digi * u;
        // the knee comes forward and down, and is round underneath
        s[0] += k * keys([(LOW, 0.0), (0.62, 1.3), (0.77, 3.9), (0.94, 6.1), (1.12, 7.2), (1.34, 7.3), (1.62, 6.1), (1.95, 3.8), (2.32, 1.6), (2.80, 0.0)], a);
        s[1] += k * keys([(LOW, 0.0), (0.75, 0.3), (1.05, 1.2), (1.45, 2.8), (1.80, 3.0), (2.20, 1.8), (2.75, 0.0)], a);
        s[2] += k * keys([(1.05, 0.0), (1.35, 0.8), (1.68, 2.0), (1.92, 1.9), (2.20, 0.9), (2.60, 0.0)], a);
        s[3] += k * keys([(0.60, 0.0), (1.05, 0.6), (1.40, 0.4), (1.70, 0.0)], a);
        // the bend of the knee stays open
        let bend = (q.digi.min(1.0) * 0.75) * (1.0 - smoothstep(0.95, 1.35, a));
        s[2] *= 1.0 - bend;
    }
    Sides(s)
}

/// Where a calf has run out above.
const CALF_END: f32 = 1.12;

/// From the bend of the knee over the calf or the hock into the foot. It has run out at `end`.
fn calf(q: &Part, a: f32, hock: f32, u: f32, end: f32) -> Sides {
    let (at, a) = (a, if a > 0.0 { a * CALF_END / end } else { a });
    let mut s = [
        q.t * keys([(-0.15, 0.10), (0.10, 0.18), (0.45, 0.48), (0.72, 0.50), (0.95, 0.20), (1.12, 0.0)], a),
        q.t * keys([(-0.15, 0.10), (0.10, 0.18), (0.42, 0.62), (0.66, 0.70), (0.92, 0.26), (1.12, 0.0)], a),
        q.t * keys([(-0.15, 0.10), (0.10, 0.18), (0.38, 0.72), (0.62, 1.0), (0.84, 0.66), (1.02, 0.18), (1.12, 0.0)], a),
        q.t * keys([(-0.15, 0.10), (0.10, 0.16), (0.42, 0.52), (0.66, 0.58), (0.92, 0.20), (1.12, 0.0)], a),
    ];
    if q.digi > 0.0 {
        let k = q.digi * u;
        // a round hock high up behind, straight down from there to the heel
        let x = if at > hock { (at - hock) / (end - 0.08 - hock).max(0.1) } else { (at - hock) / (hock + 0.15) };
        s[2] += k * keys([(-1.0, 0.8), (-0.70, 3.0), (-0.38, 6.0), (-0.12, 7.8), (0.0, 8.0), (0.16, 7.6), (0.42, 5.3), (0.70, 2.0), (1.0, 0.0)], x);
        // in front the shin runs out into the foot
        s[0] += k * keys([(-0.15, 2.0), (0.04, 2.4), (0.20, 1.8), (0.40, 0.6), (0.60, 0.0)], a);
        s[1] += k * 0.9 * keys([(-1.0, 0.2), (-0.4, 0.8), (0.1, 1.0), (0.6, 0.5), (1.0, 0.0)], x);
        s[3] += k * 0.7 * keys([(-1.0, 0.2), (-0.4, 0.8), (0.1, 1.0), (0.6, 0.5), (1.0, 0.0)], x);
    }
    if q.front.is_some() {
        s[0] = 0.0;
    }
    Sides(s)
}

/// Weights of a bell curve, `s` steps wide.
fn bell(s: f32) -> Vec<f32> {
    let n = (s * 2.5).ceil() as i32;
    let w: Vec<f32> = (-n..=n).map(|i| (-0.5 * (i as f32 / s).powi(2)).exp()).collect();
    let sum: f32 = w.iter().sum();
    w.iter().map(|x| x / sum).collect()
}

/// Each value of a table with `NA` columns becomes the mean of those above and below it and beside
/// it, by the weights of two bell curves.
fn soften(t: &[f32], rows: usize, along: &[f32], around: &[f32]) -> Vec<f32> {
    let (ha, hr) = (along.len() as i32 / 2, around.len() as i32 / 2);
    let t: Vec<f32> = (0..t.len()).map(|k| around.iter().zip(-hr..).map(|(w, d)| w * t[k / NA * NA + ((k % NA) as i32 + d).rem_euclid(NA as i32) as usize]).sum()).collect();
    (0..t.len()).map(|k| along.iter().zip(-ha..).map(|(w, d)| w * t[((k / NA) as i32 + d).clamp(0, rows as i32 - 1) as usize * NA + k % NA]).sum()).collect()
}

impl LegFoam {
    pub fn new(body: &Body, p: &LegPads) -> LegFoam {
        let lm = body.lm;
        let u = lm.crotch / 77.0;
        let (y0, y1) = (lm.ankle * 0.4, lm.waist);
        let rows = ((y1 - y0) / 0.7).ceil() as usize + 1;
        let dy = (y1 - y0) / (rows - 1) as f32;
        let level = |y: f32| if y < lm.knee { (y - lm.ankle) / (lm.knee - lm.ankle) } else { 1.0 + (y - lm.knee) / (lm.crotch - lm.knee) };
        let boots = p.boots.map(level);
        // a thigh above the boots goes over into the calf, else that ends with them
        let end = boots.map_or(CALF_END, |b| (b + if p.thigh.is_some() { 0.22 } else { 0.04 }).clamp(0.30, CALF_END));
        let hock = level(p.hock).min(end - 0.35).clamp(0.12, 0.85);
        // without a calf the thigh goes under the knee and has run out where the suit ends
        let low = p.end.map_or(LOW, |e| level(e + 0.8).clamp(LOW, 0.92));
        const TOP: f32 = 1.30;
        let own = |a: f32| if a < TOP { TOP - (TOP - a) * (TOP - LOW) / (TOP - low) } else { a };

        // the client's leg, and the same leg without its knee, shin and calf muscles
        let bare: Vec<f32> = (0..rows).flat_map(|i| (0..NA).map(move |j| body.leg.radius((y0 + dy * i as f32).min(lm.crotch), TAU * j as f32 / NA as f32))).collect();
        let plain = soften(&bare, rows, &bell(5.0 * u / dy), &bell(NA as f32 / 14.0));

        let t: Vec<f32> = (0..rows)
            .flat_map(|i| {
                let a = level(y0 + dy * i as f32);
                let (up, down) = (p.thigh.map_or(Sides::default(), |q| thigh(&q, own(a), u)), p.calf.map_or(Sides::default(), |q| calf(&q, a, hock, u, end)));
                let s = Sides(std::array::from_fn(|k| up.0[k] + down.0[k]));
                let leg = 1.0 - smoothstep(1.55, 1.95, a);
                // a thigh of its own is closed from the knee up, and a calf everywhere
                let from = boots.map_or(0.84, |b| (b - 0.19).min(0.84));
                // (paws have a front of their own, below the padding of the suit)
                let wall = p.calf.and_then(|q| q.front).map_or(p.least, |w| lerp(w, p.least, boots.map_or(0.0, |b| smoothstep(b - 0.30, b, a))));
                let closed = p.thigh.map_or(0.0, |_| smoothstep(from, from + 0.19, a) * (1.0 - smoothstep(1.90, 2.10, a))).max(p.calf.map_or(0.0, |_| 1.0 - smoothstep(end - 0.14, end - 0.02, a)));
                let ring = wall * closed;
                let hip = smoothstep(1.50, 2.05, a);
                let (bare, plain) = (&bare, &plain);
                let middle = body.leg.center(y0 + dy * i as f32).0;
                (0..NA).map(move |j| {
                    let th = turn(TAU * j as f32 / NA as f32);
                    // above the crotch it fades towards the middle of the body
                    let t = s.at(th) * lerp(1.0, smoothstep(-0.9, 0.6, th.sin()), hip);
                    let on = smoothstep(0.0, 1.2, t) * leg;
                    let hollow = plain[i * NA + j] - bare[i * NA + j];
                    let t = lerp(t, smax(t + hollow, 0.0, 0.8), on);
                    // the legs leave each other a little room in the middle
                    let room = |k: f32| if th < -0.05 { ((middle - k) / -th.sin() - bare[i * NA + j]).max(0.0) } else { f32::MAX };
                    let t = if th < -0.05 { smin(t, room(1.6 * u), 2.0).max(0.0) } else { t };
                    if closed > 0.01 { smax(t, ring.min(room(0.4)), 0.3 * closed) } else { t }
                })
            })
            .collect();
        // no line shows where one curve goes over into the next
        LegFoam { y0, dy, rows, t: soften(&t, rows, &bell(1.6 * u / dy), &bell(2.5)) }
    }

    /// Thickness at a height and an angle.
    pub fn thick(&self, y: f32, th: f32) -> f32 {
        let x = (y - self.y0) / self.dy;
        if x < 0.0 || x > (self.rows - 1) as f32 {
            return 0.0;
        }
        let i = (x as usize).min(self.rows - 2);
        let f = x - i as f32;
        let a = (th / TAU + 1.0) * NA as f32;
        let j = a as usize;
        let g = a - j as f32;
        let (j0, j1) = (j % NA, (j + 1) % NA);
        let at = |i: usize| lerp(self.t[i * NA + j0], self.t[i * NA + j1], g);
        lerp(at(i), at(i + 1), f)
    }

    /// Thickness at a point beside the left leg.
    #[inline]
    pub fn at(&self, leg: &Loft, p: V3) -> f32 {
        let (cx, cz) = leg.center(p.y);
        self.thick(p.y, fast_atan2(p.x - cx, p.z - cz))
    }

    /// How far the middle of the padded leg lies in front of the client's own.
    pub fn shift(&self, y: f32) -> f32 {
        (self.thick(y, 0.0) - self.thick(y, PI)) * 0.5
    }
}
