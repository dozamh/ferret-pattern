//! The avatar: one smooth, closed body shaped by the client's measurements.
//!
//! Torso, neck, head, arms and legs are lofts with anatomical sections; breasts, seat, hands,
//! feet and the face are small shapes melted into them. After building, the girths are measured
//! with a virtual tape and the sections are corrected until the tape agrees with the client.
//! Everything is modelled for x >= 0 and mirrored. Y is up, +Z is the front, units are cm.

use crate::face::Face;
use crate::field::*;
use crate::geom::*;
use crate::measure::{BodyBase, Measurements};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// A horizontal torso envelope: half width `a`, front depth `bf`, back depth `bb`, centre `zc`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ring {
    pub y: f32,
    pub a: f32,
    pub bf: f32,
    pub bb: f32,
    pub zc: f32,
}

impl Ring {
    pub fn lerp(&self, o: &Ring, t: f32) -> Ring {
        Ring {
            y: lerp(self.y, o.y, t),
            a: lerp(self.a, o.a, t),
            bf: lerp(self.bf, o.bf, t),
            bb: lerp(self.bb, o.bb, t),
            zc: lerp(self.zc, o.zc, t),
        }
    }
    pub fn max(&self, o: &Ring) -> Ring {
        Ring { y: self.y, a: self.a.max(o.a), bf: self.bf.max(o.bf), bb: self.bb.max(o.bb), zc: self.zc }
    }
    pub fn point(&self, theta: f32, inflate: f32) -> V3 {
        let (s, c) = theta.sin_cos();
        let b = if c >= 0.0 { self.bf } else { self.bb };
        v3((self.a + inflate) * s, self.y, self.zc + (b + inflate) * c)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Landmarks {
    pub height: f32,
    pub crotch: f32,
    pub hip: f32,
    pub waist: f32,
    pub underbust: f32,
    pub bust: f32,
    pub armpit: f32,
    pub shoulder: f32,
    /// base of the neck at the back
    pub neck: f32,
    /// where the neck girth is taken
    pub neck_mid: f32,
    pub neck_top: f32,
    pub chin: f32,
    pub brow: f32,
    pub thigh: f32,
    pub knee: f32,
    pub calf: f32,
    pub ankle: f32,
}

/// The left hand: wrist point, along the fingers, towards the thumb, back of the hand, length.
#[derive(Clone, Copy, Debug, Default)]
pub struct HandFrame {
    pub o: V3,
    pub dir: V3,
    pub wide: V3,
    pub up: V3,
    pub len: f32,
    /// where the knuckles are, from the wrist
    pub knuckles: f32,
    /// along the back of the thumb, from the crease at the palm to the tip
    pub thumb: [V3; 2],
    /// index to little finger: crease at the palm, both joints and the tip
    pub fingers: [[V3; 4]; 4],
    /// what they turn around when the hand opens, and the thumb
    pub hinges: [V3; 5],
    /// the middle of the thumb: in the palm, at its root, at its joint and its tip
    pub thumb_line: [V3; 4],
    /// thickness of a finger and of the hand at the knuckles (half, cm)
    pub finger_r: f32,
    pub thick: f32,
    /// from the middle of the hand to the index finger's knuckle, over 0.72
    pub half: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ArmFrame {
    pub joint: V3,
    pub dir: V3,
    pub top: V3,
    pub front: V3,
}

/// Parts of the body (bit mask), so a tape or a garment can look at only some of them.
pub const TORSO: u32 = 1;
pub const HEAD: u32 = 2;
pub const BREAST: u32 = 4;
pub const SEAT: u32 = 8;
pub const LEG: u32 = 16;
pub const FOOT: u32 = 32;
pub const ARM: u32 = 64;
pub const HAND: u32 = 128;
pub const TRUNK: u32 = TORSO | BREAST | SEAT;
pub const ALL: u32 = 255;
const N_PARTS: usize = 8;
/// How far each part melts into the rest (cm).
const MELT: [f32; N_PARTS] = [0.0, 2.4, 3.0, 4.0, 3.0, 1.6, 3.6, 1.8];

/// A soft ball: ellipsoid in its own frame.
#[derive(Clone, Copy)]
pub struct Blob {
    c: V3,
    r: V3,
    /// tilt around the X axis (sin, cos)
    tilt: (f32, f32),
}

impl Blob {
    pub fn new(c: V3, r: V3, tilt: f32) -> Blob {
        Blob { c, r, tilt: tilt.sin_cos() }
    }
    #[inline]
    pub fn eval(&self, p: V3) -> f32 {
        let q = p - self.c;
        let (s, c) = self.tilt;
        ellipsoid(v3(q.x, q.y * c + q.z * s, q.z * c - q.y * s), self.r)
    }
}

#[derive(Clone, Default)]
struct Hand {
    /// centre and reach of the whole hand, to skip far points quickly
    c: V3,
    reach: f32,
    palm: Vec<Cone>,
    fingers: Vec<[Cone; 3]>,
    thumb: Vec<Cone>,
}

#[derive(Clone, Default)]
struct Foot {
    o: V3,
    /// (sin, cos) of the toe-out angle
    turn: (f32, f32),
    len: f32,
    blobs: Vec<(Blob, f32)>,
    toes: Vec<Cone>,
}

#[derive(Clone)]
pub struct Body {
    pub m: Measurements,
    pub lm: Landmarks,
    torso: Loft,
    head: Loft,
    pub leg: Loft,
    pub arm: Loft,
    breast: Vec<Blob>,
    seat: Blob,
    face: Face,
    hand: Hand,
    foot: Foot,
    rings: Vec<Ring>,
    pub arm_frame: ArmFrame,
    pub arm_len: f32,
    pub hand_frame: HandFrame,
    pub shoulder_half: f32,
}

pub const SKIN: [f32; 3] = [0.74, 0.69, 0.65];

fn bell(x: f32, c: f32, w: f32) -> f32 {
    (-((x - c) / w).powi(2)).exp()
}

/// Half width that gives this girth for a section with the given depth ratios.
fn half_width(girth: f32, kf: f32, kb: f32, nf: f32, nb: f32) -> f32 {
    let q = Sec { s: 0.0, cu: 0.0, cv: 0.0, out: 1.0, inn: 1.0, front: kf, back: kb, nf, nb };
    let n = 96;
    let pts: Vec<(f32, f32)> = (0..n)
        .map(|j| {
            let t = TAU * j as f32 / n as f32;
            let r = q.radius(t);
            (r * t.sin(), r * t.cos())
        })
        .collect();
    girth / hull_len(&hull(&pts))
}

impl Body {
    pub fn new(m: &Measurements) -> Body {
        let mut m = m.clone();
        m.sanitize();
        let h = m.height;
        let female = m.base == BodyBase::Female;
        let u = h / 168.0;

        // --- heights ---
        let neck = 0.848 * h;
        let waist = neck - m.back_waist_length;
        let crotch = m.inseam.min(waist - 12.0);
        let hip = crotch + 0.36 * (waist - crotch);
        let armpit = (neck - 0.105 * h).max(waist + 10.0);
        let bust = armpit - 0.03 * h;
        let underbust = (bust - 0.045 * h).max(waist + 3.0);
        let head_h = m.head_height;
        let chin = h - head_h;
        let lm = Landmarks {
            height: h,
            crotch,
            hip,
            waist,
            underbust,
            bust,
            armpit,
            shoulder: neck - 0.034 * h,
            neck,
            neck_mid: neck + 0.017 * h,
            neck_top: chin + 0.028 * h,
            chin,
            brow: chin + 0.64 * head_h,
            thigh: crotch - 3.0,
            knee: 0.285 * h,
            calf: 0.205 * h,
            ankle: 0.052 * h,
        };

        let sh_half = m.shoulder_width * 0.5;
        let r_n = m.neck / TAU;

        // --- legs: horizontal sections, `u` = outwards from the leg's centre line ---
        let r_t = m.thigh / TAU;
        let r_k = m.knee / TAU;
        let r_c = m.calf / TAU;
        let r_a = m.ankle / TAU;
        let spread = m.leg_angle.to_radians().tan();
        let cx = |y: f32| r_t * 0.92 + 0.25 + spread * (crotch - y).max(0.0) - (crotch - y).max(0.0).min(crotch - lm.knee) * 0.045;
        let sec = |y: f32, r: f32, cz: f32, out: f32, inn: f32, f: f32, b: f32| Sec {
            s: y,
            cu: cx(y),
            cv: cz * u,
            out: r * out,
            inn: r * inn,
            front: r * f,
            back: r * b,
            nf: 2.0,
            nb: 2.0,
        };
        let top = hip + 0.10 * h;
        let leg_secs = [
            sec(0.018 * h, r_a * 1.02, -3.4, 0.86, 0.90, 1.05, 1.10),
            sec(0.030 * h, r_a * 1.08, -3.5, 0.92, 0.95, 1.00, 1.15),
            sec(lm.ankle, r_a, -3.7, 0.88, 0.90, 0.95, 1.20),
            sec(0.085 * h, r_a * 1.06, -3.6, 0.92, 0.94, 0.95, 1.15),
            sec(0.135 * h, lerp(r_a, r_c, 0.60), -3.2, 0.98, 0.98, 0.96, 1.06),
            sec(lm.calf, r_c, -2.7, 1.03, 1.00, 0.90, 1.06),
            sec(0.248 * h, lerp(r_c, r_k, 0.55), -1.7, 1.00, 0.98, 0.98, 1.02),
            sec(lm.knee, r_k, -0.8, 0.98, 0.98, 1.06, 0.98),
            sec(0.325 * h, lerp(r_k, r_t, 0.24), -0.1, 1.0, 1.0, 1.05, 0.95),
            sec(lerp(lm.knee, crotch, 0.55), lerp(r_k, r_t, 0.62), 0.4, 1.00, 0.94, 1.05, 1.00),
            sec(lm.thigh, r_t, 0.0, 0.98, 0.90, 1.04, 1.08),
            sec(crotch + 3.0, r_t * 0.99, -0.4, 0.97, 0.86, 0.98, 1.05),
            sec(lerp(crotch, hip, 0.95), r_t * 0.90, -0.7, 0.98, 0.74, 0.94, 0.95),
            sec(lerp(hip, top, 0.35), r_t * 0.72, -0.8, 0.95, 0.7, 0.90, 0.90),
            sec(lerp(hip, top, 0.70), r_t * 0.44, -0.8, 0.92, 0.7, 0.85, 0.85),
            sec(top, r_t * 0.14, -0.8, 0.9, 0.7, 0.8, 0.8),
        ];
        let ms = if female { 0.75 } else { 1.05 };
        let mut leg = Loft::build(&leg_secs, 0.6, |y| lerp(0.9, 2.8, smoothstep(lm.ankle, lm.calf, y)) * u, |y, t| {
            let k = u;
            let mut b = 0.0;
            // kneecap and the hollow behind the knee
            b += 0.55 * k * bell(y, lm.knee + 0.4, 2.6 * u) * bell(t, 0.0, 0.55);
            b -= 0.45 * k * bell(y, lm.knee, 3.4 * u) * bell(t.abs(), PI, 0.55);
            // the two heads of the calf; the inner one sits lower
            b += 0.75 * ms * k * bell(y, lm.calf + 1.0 * u, 6.5 * u) * bell(t, 2.55, 0.42);
            b += 0.80 * ms * k * bell(y, lm.calf - 1.0 * u, 6.0 * u) * bell(t, -2.50, 0.45);
            // shin bone
            b += 0.22 * k * bell(y, 0.17 * h, 0.08 * h) * bell(t, -0.15, 0.22);
            // thigh muscles above the knee
            b += 0.55 * ms * k * bell(y, 0.335 * h, 4.5 * u) * bell(t, -0.75, 0.42);
            b += 0.45 * ms * k * bell(y, 0.36 * h, 6.5 * u) * bell(t, 0.75, 0.45);
            b += 0.35 * ms * k * bell(y, 0.40 * h, 8.0 * u) * bell(t, 0.05, 0.4);
            // ankle bones and the hollows beside the heel tendon
            b += 0.55 * k * bell(y, 0.048 * h, 1.5 * u) * bell(t, -1.35, 0.38);
            b += 0.55 * k * bell(y, 0.041 * h, 1.5 * u) * bell(t, 1.65, 0.38);
            b -= 0.35 * k * bell(y, 0.055 * h, 3.2 * u) * (bell(t, 2.35, 0.32) + bell(t, -2.35, 0.32));
            b
        });
        let targets = [(lm.ankle, m.ankle), (lm.calf, m.calf), (lm.knee, m.knee), (lm.thigh, m.thigh)];
        correct_girths(&mut leg, &targets);

        // --- arms: sections across the arm, `u` = towards the top, `v` = front ---
        let r_up = m.upper_arm / TAU;
        let r_w = m.wrist / TAU;
        let alpha = m.arm_angle.to_radians();
        let dir = v3(alpha.sin(), -alpha.cos(), 0.0);
        let topv = v3(alpha.cos(), alpha.sin(), 0.0);
        let joint = v3(sh_half - r_up * 0.95, lm.shoulder - r_up * 0.92, -2.6 * u);
        let al = m.arm_length - 1.0;
        let elbow = al * 0.55;
        let bend = 10f32.to_radians();
        let cz = |s: f32| {
            let d = (s - elbow).max(0.0);
            bend.tan() * d * d / (d + 4.0)
        };
        let r_e = lerp(r_up * 0.83, r_w * 1.45, 0.45);
        let r_f = lerp(r_up * 0.90, r_w * 1.50, 0.45);
        let asec = |s: f32, r: f32, out: f32, inn: f32, f: f32, b: f32| Sec { s, cu: 0.0, cv: cz(s), out: r * out, inn: r * inn, front: r * f, back: r * b, nf: 2.0, nb: 2.0 };
        let arm_secs = [
            asec(-r_up * 1.25, r_up * 0.45, 1.0, 0.9, 1.0, 1.0),
            asec(-r_up * 0.55, r_up * 0.90, 1.0, 0.9, 1.0, 1.0),
            asec(al * 0.03, r_up * 1.03, 1.05, 0.95, 1.05, 1.03),
            asec(al * 0.13, r_up * 1.04, 1.06, 0.96, 1.02, 1.04),
            asec(al * 0.24, r_up * 1.00, 1.00, 0.96, 1.00, 1.05),
            asec(al * 0.34, r_up, 0.96, 0.96, 1.04, 1.04),
            asec(al * 0.46, lerp(r_up, r_e, 0.65), 0.96, 0.97, 1.0, 1.0),
            asec(elbow, r_e, 0.98, 1.02, 0.94, 1.02),
            asec(al * 0.655, r_f, 1.02, 0.98, 1.0, 0.98),
            asec(al * 0.80, lerp(r_f, r_w, 0.55), 0.96, 0.94, 1.03, 1.03),
            asec(al * 0.93, r_w * 1.03, 0.86, 0.86, 1.12, 1.12),
            asec(al, r_w, 0.80, 0.80, 1.17, 1.17),
            asec(al + 1.6, r_w, 0.74, 0.76, 1.20, 1.20),
            asec(al + 4.6, r_w * 0.62, 0.70, 0.70, 1.20, 1.20),
            asec(al + 6.0, r_w * 0.20, 0.70, 0.70, 1.20, 1.20),
        ];
        let mut arm = Loft::build(&arm_secs, 0.6, |s| lerp(2.4, 1.2, smoothstep(al * 0.7, al * 0.9, s)) * u, |s, t| {
            let q = s / al;
            let mut b = 0.35 * ms * u * bell(q, 0.36, 0.11) * bell(t, 0.0, 0.7);
            b += 0.30 * ms * u * bell(q, 0.28, 0.12) * bell(t.abs(), PI, 0.7);
            b += 0.40 * ms * u * bell(q, 0.12, 0.08) * bell(t, 1.1, 0.8);
            b += 0.45 * u * bell(q, 0.555, 0.03) * bell(t.abs(), PI, 0.45);
            b += 0.35 * ms * u * bell(q, 0.64, 0.07) * bell(t, 0.8, 0.6);
            b += 0.22 * u * bell(q, 0.97, 0.025) * bell(t, 2.4, 0.4);
            b
        });
        correct_girths(&mut arm, &[(al * 0.34, m.upper_arm), (al, m.wrist)]);

        let mut body = Body {
            lm,
            torso: Loft::default(),
            head: Loft::default(),
            leg,
            arm,
            breast: vec![],
            seat: Blob::new(V3::default(), v3(1.0, 1.0, 1.0), 0.0),
            face: Face::default(),
            hand: Hand::default(),
            foot: Foot::default(),
            rings: vec![],
            arm_frame: ArmFrame { joint, dir, top: topv, front: v3(0.0, 0.0, 1.0) },
            arm_len: al,
            hand_frame: HandFrame::default(),
            shoulder_half: sh_half,
            m,
        };
        body.make_hand(cz(al), bend);
        body.make_foot();
        body.make_head(r_n);
        body.fit_torso();
        body.make_rings();
        body
    }

    /// Torso sections for the given girth corrections (hip, waist, underbust, bust) and cup.
    fn make_torso(&mut self, k: [f32; 4], cup: f32, floor: f32) {
        let m = &self.m;
        let lm = self.lm;
        let h = m.height;
        let u = h / 168.0;
        let female = m.base == BodyBase::Female;
        let sh = self.shoulder_half;
        let r_n = m.neck / TAU;
        let sec = |y: f32, a: f32, kf: f32, kb: f32, zc: f32, nf: f32, nb: f32| Sec::sym(y, a, a * kf, a * kb, zc * u).n(nf, nb);

        // proportions: half width from the girth, then front and back depth as a share of it
        let (hf, hb) = if female { (0.64, 0.60) } else { (0.66, 0.62) };
        let a_hip = half_width(m.hip * 0.985, hf, hb, 2.15, 2.1) * k[0];
        let (wf, wb) = if female { (0.76, 0.66) } else { (0.80, 0.70) };
        let a_waist = half_width(m.waist, wf, wb, 2.1, 2.1) * k[1];
        let (uf, ub) = if female { (0.74, 0.70) } else { (0.74, 0.70) };
        let a_under = half_width(m.underbust, uf, ub, 2.15, 2.2) * k[2];
        let chest = if female { (m.underbust * 1.05).min(m.bust * 0.985) } else { m.bust };
        let (cf, cb) = if female { (0.60, 0.68) } else { (0.70, 0.66) };
        let a_chest = half_width(chest, cf, cb, 2.25, 2.35) * k[3];
        let a_high = lerp(a_waist, a_hip, if female { 0.66 } else { 0.58 });
        let a_arm = lerp(a_chest, sh - 1.6, 0.35).min(a_chest * 1.04);
        let depth = a_chest * 0.55;
        // the trunk narrows towards the crotch along the groin; the thighs carry the hips
        let low = |y: f32, w: f32, d: f32, zc: f32| Sec::sym(y, a_hip * w, a_hip * hf * d, a_hip * hb * d, zc * u).n(lerp(2.0, 2.15, w), lerp(2.0, 2.1, w));
        let ty = |t: f32| lerp(lm.shoulder, lm.neck, t);
        let secs = [
            low(floor, 0.06, 0.10, -1.2),
            low(floor + 0.9, 0.17, 0.27, -1.2),
            low(floor + 3.0, 0.34, 0.56, -1.1),
            low(lerp(floor + 3.0, lm.hip, 0.5), 0.58, 0.83, -0.9),
            low(lm.hip, 0.84, 0.99, -0.6),
            sec(lerp(lm.hip, lm.waist, 0.48), a_high * 0.98, 0.68, 0.62, -0.1, 2.15, 2.1),
            sec(lm.waist, a_waist, wf, wb, 0.6, 2.1, 2.1),
            sec(lm.underbust, a_under, uf, ub, -0.6, 2.15, 2.2),
            sec(lm.bust, a_chest, cf, cb, -2.0, 2.25, 2.35),
            sec(lm.armpit + 1.0, a_arm, cf * 0.93, cb * 0.98, -2.3, 2.25, 2.4),
            sec(lerp(lm.armpit, lm.shoulder, 0.62), lerp(a_arm, sh - 2.0, 0.75), 0.48, 0.56, -3.0, 2.2, 2.4),
            Sec::sym(ty(0.0), sh - 2.4, depth * 0.62, depth * 0.72, -3.7 * u).n(2.1, 2.3),
            Sec::sym(ty(0.28), lerp(sh - 2.4, r_n, 0.36), depth * 0.55, depth * 0.66, -3.7 * u).n(2.0, 2.2),
            Sec::sym(ty(0.62), lerp(sh - 2.4, r_n, 0.72), lerp(depth * 0.5, r_n, 0.4), lerp(depth * 0.58, r_n, 0.3), -3.4 * u),
            Sec::sym(ty(1.0), r_n * 1.18, r_n * 1.02, r_n * 1.06, -2.9 * u),
            Sec::sym(lm.neck_mid, r_n, r_n, r_n, -2.2 * u),
            Sec::sym(lerp(lm.neck_mid, lm.neck_top, 0.6), r_n * 0.96, r_n * 0.98, r_n * 0.98, -1.4 * u),
            Sec::sym(lm.neck_top, r_n * 0.96, r_n * 0.96, r_n * 1.0, -0.8 * u),
            Sec::sym(lm.neck_top + 0.02 * h, r_n * 0.8, r_n * 0.8, r_n * 0.9, -0.3 * u),
        ];
        let soft = ((m.waist / h - 0.42) / 0.12).clamp(0.0, 1.2);
        self.torso = Loft::build(&secs, 0.6, |y| lerp(3.6, 1.5, smoothstep(lm.armpit, lm.shoulder, y)) * u * smoothstep(floor - 1.0, lm.hip, y).max(0.25), |y, t| {
            let at = t.abs();
            let mut b = 0.0;
            // spine, shoulder blades and the long back muscles
            let back = smoothstep(lm.hip + 2.0, lm.waist, y) * (1.0 - smoothstep(lm.shoulder - 2.0, lm.neck, y));
            b -= 0.75 * u * back * bell(at, PI, 0.17);
            b += 0.35 * u * bell(y, lm.waist, 9.0 * u) * bell(at, PI - 0.42, 0.24);
            b += 0.70 * u * bell(y, lerp(lm.bust, lm.shoulder, 0.42), 6.5 * u) * bell(at, PI - 0.72, 0.34);
            // belly line, navel and soft lower belly
            b -= 0.28 * u * (1.0 - soft * 0.7).max(0.0) * bell(y, lerp(lm.waist, lm.underbust, 0.45), 8.0 * u) * bell(t, 0.0, 0.13);
            b -= 0.75 * u * bell(y, lm.waist - 3.6 * u, 0.95 * u) * bell(t, 0.0, 0.085);
            b += (0.15 + 1.5 * soft) * u * bell(y, lerp(lm.hip, lm.waist, 0.45), 6.0 * u) * bell(t, 0.0, 0.75);
            // hip bones
            b += 0.30 * u * bell(y, lerp(lm.hip, lm.waist, 0.42), 2.6 * u) * bell(at, 0.95, 0.22) * (1.0 - soft * 0.8).max(0.0);
            // rib edge and breastbone
            b -= 0.22 * u * bell(y, lm.armpit, 7.5 * u) * bell(t, 0.0, 0.14);
            // neck: the two front cords and the hollow between the collar bones
            b += 0.30 * u * bell(y, lm.neck_mid, 3.2 * u) * bell(at, 0.62, 0.24);
            b -= 0.45 * u * bell(y, lm.neck - 0.030 * h, 1.8 * u) * bell(t, 0.0, 0.30);
            if female {
                b += 0.2 * u * bell(y, lm.hip - 1.0, 5.0 * u) * bell(at, 1.35, 0.4);
            } else {
                // chest muscles
                b += 1.25 * u * bell(y, lm.bust + 2.2 * u, 5.2 * u) * bell(at, 0.52, 0.36);
                b -= 0.45 * u * bell(y, lm.bust - 4.6 * u, 1.9 * u) * bell(at, 0.52, 0.42);
                                b += 0.40 * u * bell(y, lm.neck_mid + 1.6 * u, 1.6 * u) * bell(t, 0.0, 0.26);
            }
            b
        });

        // seat
        let s = a_hip / 16.6;
        let back = -0.6 * u - a_hip * hb;
        let fat = if female { 1.0 } else { 0.9 };
        self.seat = Blob::new(v3(a_hip * 0.45, lm.hip - 1.4 * u, back + 5.6 * s), v3(7.3 * s, 8.8 * u.max(s * 0.9), 7.3 * s * fat), -0.18);

        // breasts: a low full ball and a flatter slope above it
        self.breast.clear();
        if female && cup > 0.3 {
            let front = |y: f32, x: f32| {
                let (_, zc) = self.torso.center(y);
                let th = (x / (a_chest * cf)).atan();
                zc + self.torso.radius(y, th) * th.cos()
            };
            let x = (m.bust * 0.104).max(cup * 0.92);
            let y = lm.bust;
            let z = front(y, x);
            self.breast.push(Blob::new(v3(x, y - cup * 0.08, z - cup * 0.18), v3(cup * 1.06, cup * 1.0, cup * 0.98), 0.0));
            self.breast.push(Blob::new(v3(x * 0.98, y + cup * 0.72, front(y + cup * 0.72, x) - cup * 0.52), v3(cup * 0.95, cup * 1.25, cup * 0.66), 0.42));
        }
    }

    /// Correct the torso until the tape measures the client's girths and inseam.
    fn fit_torso(&mut self) {
        let lm = self.lm;
        let m = self.m.clone();
        let female = m.base == BodyBase::Female;
        let mut k = [1.0f32; 4];
        let mut cup = ((m.bust - m.underbust) * 0.38).max(0.0);
        let mut floor = lm.crotch;
        for it in 0..7 {
            self.make_torso(k, cup, floor);
            if it == 6 {
                break;
            }
            let g = |y: f32, parts: u32| self.girth_level(y, parts);
            k[0] *= (m.hip / g(lm.hip, TRUNK | LEG)).clamp(0.85, 1.2);
            k[1] *= (m.waist / g(lm.waist, TRUNK | LEG)).clamp(0.85, 1.2);
            k[2] *= (m.underbust / g(lm.underbust, TRUNK)).clamp(0.85, 1.2);
            let b = g(lm.bust, TRUNK);
            if female && (cup > 0.5 || b < m.bust) && m.bust - m.underbust > 2.0 {
                cup = (cup + (m.bust - b) * 0.36).clamp(0.0, 14.0);
            } else {
                k[3] *= (m.bust / b).clamp(0.85, 1.2);
            }
            // lowest point between the legs
            let f = |p: V3| self.parts(p, TRUNK | LEG);
            let low = exit_ray(&f, v3(0.0, lm.hip, -1.0), v3(0.0, -1.0, 0.0), 0.4, lm.hip - lm.crotch + 12.0);
            floor += (lm.crotch - (lm.hip - low)).clamp(-4.0, 4.0) * 0.9;
        }
    }

    fn make_head(&mut self, r_n: f32) {
        let m = &self.m;
        let female = m.base == BodyBase::Female;
        let y0 = self.lm.chin;
        let hh = m.height - y0;
        let male = if female { 0.0 } else { 1.0 };
        // the girth decides the size; width and depth decide how round the head is
        let round = (m.head_width / m.head_depth / 0.776).clamp(0.82, 1.22);
        let (wide, deep) = (round.sqrt(), 1.0 / round.sqrt());
        // what is left of the girth after width and depth says how square the skull is
        let square = (2.25 + (m.head / (m.head_width + m.head_depth) - 1.611) * 9.7).clamp(2.0, 3.3);
        // from above it is an egg, round at the brow and fuller at the back
        let brow = lerp(2.15, square, 0.4);
        let nape = 2.0 * square - brow;
        // height, half width of a woman's and a man's, front, back (shares of the head height)
        let rows = [
            // the jaw's outline goes on below the chin; `Face` cuts it off
            (-0.150, 0.130, 0.152, 0.335, -0.030),
            (0.000, 0.142, 0.166, 0.352, -0.050),
            (0.060, 0.182, 0.212, 0.372, -0.100),
            (0.150, 0.236, 0.264, 0.384, -0.190),
            (0.250, 0.282, 0.298, 0.392, -0.280),
            (0.350, 0.312, 0.316, 0.396, -0.345),
            (0.450, 0.328, 0.328, 0.396, -0.400),
            (0.550, 0.337, 0.336, 0.400, -0.440),
            (0.640, 0.343, 0.343, 0.408, -0.455),
            (0.740, 0.334, 0.334, 0.396, -0.442),
            (0.820, 0.301, 0.301, 0.355, -0.402),
            (0.890, 0.248, 0.248, 0.291, -0.334),
            (0.945, 0.183, 0.183, 0.211, -0.247),
            (0.980, 0.113, 0.113, 0.124, -0.158),
            (0.992, 0.073, 0.073, 0.074, -0.108),
            (0.998, 0.038, 0.038, 0.028, -0.066),
            (1.000, 0.016, 0.016, -0.002, -0.038),
        ];
        let secs: Vec<Sec> = rows
            .iter()
            .map(|&(t, w, wm, f, b)| {
                let c = lerp((f + b) * 0.5, 0.0, smoothstep(0.1, 0.4, t));
                let w = lerp(w, wm, male);
                let round = |from: f32| smoothstep(from, 0.62, t) * smoothstep(1.02, 0.70, t);
                Sec::sym(y0 + t * hh, w * hh * wide, (f - c) * hh * deep, (c - b) * hh * deep, c * hh * deep).n(lerp(2.2, brow, round(0.45)), lerp(2.1, nape, round(0.35)))
            })
            .collect();
        let mut l = Loft::build(&secs, 0.35, |y| lerp(0.55, 1.3, bell(y, y0 + 0.78 * hh, 0.13 * hh)), |y, t| {
            let q = (y - y0) / hh;
            let at = t.abs();
            // temples
            -0.010 * hh * bell(q, 0.60, 0.07) * bell(at, 1.0, 0.25)
        });
        let k = m.head / l.girth(self.lm.brow);
        l.scale_rows(|y| lerp(k.clamp(0.9, 1.1), k, smoothstep(self.lm.chin, self.lm.brow, y)));
        self.head = l;

        // face, in shares of the head height, origin at the chin on the head axis
        let z_axis = 0.4 * m.height / 168.0 + (r_n - 5.4) * 0.2;
        let front = |x: f32, y: f32| {
            let (mut a, mut b) = (0.0, hh);
            for _ in 0..18 {
                let z = (a + b) * 0.5;
                if self.head.eval(y0 + y, x, z) < 0.0 { a = z } else { b = z }
            }
            a
        };
        let ear = self.head.radius(y0 + 0.45 * hh, FRAC_PI_2) + 0.012 * hh;
        self.face = Face::new(v3(0.0, y0, z_axis), hh, k * wide, male, m.eye_distance * 0.5, ear, front);
    }

    /// Half the thickness of the hand at the knuckles, and how far they are apart: the outer ones
    /// are 1.42 of the second.
    pub fn knuckles(m: &Measurements) -> (f32, f32) {
        let rf = 0.335 * m.wrist / TAU;
        // thickness from the girth and the width
        let kr = ((m.hand_girth - 2.0 * m.hand_width) / (PI - 2.0) * 0.5).clamp(rf * 1.10, rf * 1.42);
        (kr, ((m.hand_width - 1.86 * kr) / 1.42).max(m.hand_length * 0.12))
    }

    /// The knuckles from index to little finger: sideways, how far from the wrist, and which way
    /// the finger goes from there (as a slope).
    pub const ROW: [(f32, f32, f32); 4] = [(0.72, 0.50, 0.10), (0.24, 0.52, 0.02), (-0.24, 0.505, -0.07), (-0.70, 0.465, -0.17)];
    /// The root of the thumb and its tip: how far from the wrist, and sideways.
    pub const THUMB: [(f32, f32); 2] = [(0.33, 1.22), (0.62, 1.50)];

    /// Half the thickness of a finger, and how much further away from the wrist than usual the
    /// knuckles are: longer fingers start nearer to it.
    pub fn finger(m: &Measurements) -> (f32, f32) {
        let rf = 0.335 * m.wrist / TAU;
        let (_, pw) = Body::knuckles(m);
        // room between the fingers
        ((m.finger_girth / TAU / 1.05).min(pw * 0.215).max(rf * 0.6), 0.48 * (1.0 - m.middle_finger / m.hand_length / 0.4425))
    }

    fn make_hand(&mut self, cz: f32, bend: f32) {
        let f = self.arm_frame;
        let hl = self.m.hand_length;
        let rw = self.m.wrist / TAU;
        let o = f.joint + f.dir * self.arm_len + f.front * cz;
        let dir = (f.dir + f.front * bend.tan()).norm();
        let wide = (f.front - dir * f.front.dot(dir)).norm();
        let up = f.top;
        let at = |a: f32, w: f32, n: f32| o + dir * a + wide * w + up * n;
        let mut hand = Hand::default();
        hand.c = at(hl * 0.55, 0.0, -0.5);
        let (kr, pw) = Body::knuckles(&self.m);
        let (rf, further) = Body::finger(&self.m);
        let splay = self.m.splay;
        let mut lines = [[V3::default(); 4]; 4];
        let mut hinges = [V3::default(); 5];
        let lengths = [self.m.index_finger, self.m.middle_finger, self.m.ring_finger, self.m.little_finger];
        // knuckle row: (sideways, start, slope), index to little finger
        for (k, (w, st, sp)) in Body::ROW.into_iter().enumerate() {
            let r = if w < -0.5 { rf * 0.86 } else { rf };
            let sp = sp + splay[k];
            let (st, len) = (st + further, 1.085 * lengths[k] / hl);
            let mut p = at(hl * st, pw * w, 0.0);
            hinges[k] = p;
            hand.palm.push(Cone { a: at(hl * 0.02, pw * w * 0.42, 0.0), b: p + dir * (rf * 0.75 - kr), ra: rw * 0.50, rb: kr * r / rf });
            let mut cone = [Cone { a: p, b: p, ra: r, rb: r }; 3];
            let mut bendf = 0.05f32;
            for (i, (seg, add)) in [(0.46, 0.13), (0.29, 0.20), (0.25, 0.12)].into_iter().enumerate() {
                bendf += add;
                let d = ((dir * bendf.cos() - up * bendf.sin()) + wide * sp).norm();
                let q = p + d * (hl * len * seg);
                cone[i] = Cone { a: p, b: q, ra: r * (1.05 - 0.085 * i as f32), rb: r * (0.965 - 0.085 * i as f32) };
                p = q;
            }
            // the crease is the finger's length away from the tip
            let last = cone[2].b - cone[2].a;
            let tip = cone[2].b + last.norm() * cone[2].rb;
            let first = (cone[0].a - cone[0].b).norm();
            let rest = (tip - cone[1].b).len() + (cone[1].b - cone[1].a).len();
            lines[k] = [cone[0].b + first * (lengths[k] - rest).max(0.1), cone[0].b, cone[1].b, tip];
            hand.fingers.push(cone);
        }
        let t0 = at(hl * 0.10, pw * 0.55, -0.4);
        let [(a1, w1), (a3, w3)] = Body::THUMB;
        let t1 = at(hl * a1, pw * w1, -1.3);
        hinges[4] = t1;
        let (t2, t3) = (at(hl * 0.50, pw * 1.45, -1.8) - t1, at(hl * a3, pw * w3, -2.1) - t1);
        let thumb = ((self.m.thumb - 0.88 * rf) / t3.len()).clamp(0.5, 1.7);
        let turned = |v: V3| v.turn(dir.cross(wide), splay[4]);
        let (t2, t3) = (t1 + turned(t2 * thumb), t1 + turned(t3 * thumb));
        let (along, on) = ((t3 - t1).norm(), up * (rf * 1.2));
        self.hand_frame = HandFrame { o, dir, wide, up, len: hl, knuckles: hl * (0.50 + further) - rf, thumb: [t1 + on, t3 + along * (rf * 0.88) + on], fingers: lines, hinges, thumb_line: [t0, t1, t2, t3 + along * (rf * 0.88)], finger_r: rf * 1.05, thick: kr, half: pw };
        hand.thumb = vec![Cone { a: t0, b: t1, ra: rf * 1.75, rb: rf * 1.2 }, Cone { a: t1, b: t2, ra: rf * 1.15, rb: rf * 1.05 }, Cone { a: t2, b: t3, ra: rf * 1.05, rb: rf * 0.88 }];
        let ends = hand.fingers.iter().flatten().chain(&hand.palm).chain(&hand.thumb);
        hand.reach = ends.map(|c| ((c.a - hand.c).len() + c.ra).max((c.b - hand.c).len() + c.rb)).fold(0.0, f32::max) + 0.6;
        self.hand = hand;
    }

    /// The foot with the client's girths: made a few times, each time closer to them.
    fn make_foot(&mut self) {
        // width and height of the ball, height of the instep, size of the heel
        let mut k = [1.0f32; 4];
        for _ in 0..7 {
            self.shape_foot(k);
            let got = self.foot_sizes();
            let want = [self.m.foot_width, self.m.foot_girth, self.m.instep, self.m.heel_girth];
            for i in 0..4 {
                let pull = [1.0, 1.7, 1.3, 1.6][i];
                k[i] = (k[i] * (want[i] / got[i].max(1.0)).powf(pull)).clamp(0.55, 1.9);
            }
        }
        self.shape_foot(k);
    }

    /// Width and girth at the ball, girth of the instep and around the heel, as they came out.
    pub fn foot_sizes(&self) -> [f32; 4] {
        let l = self.foot.len;
        let foot = |q: V3| self.d_foot(self.foot_point(q));
        let ball = v3(0.0, 0.05 * l, 0.43 * l);
        let side = |x: f32| exit_ray(&foot, ball, v3(x, 0.0, 0.0), 0.2, 12.0);
        let [_, a, b, c] = self.foot_tapes().map(|t| loop_len(&t));
        [side(1.0) + side(-1.0), a, b, c]
    }

    /// Tape lines on the foot: across the ball, around it, around the instep and the heel.
    pub fn foot_tapes(&self) -> [Vec<V3>; 4] {
        let l = self.foot.len;
        let around = |c: V3, up: V3, clip: bool| -> Vec<V3> {
            let f = |q: V3| {
                let p = self.foot_point(q);
                if clip { smin(self.d_foot(p), self.leg.eval(p.y, p.x, p.z), 1.6) } else { self.d_foot(p) }
            };
            let pts: Vec<V3> = (0..64)
                .map(|i| {
                    let (s, k) = (TAU * i as f32 / 64.0).sin_cos();
                    let d = v3(s, 0.0, 0.0) + up * k;
                    c + d * exit_ray(&f, c, d, 0.25, 20.0)
                })
                .collect();
            // a tape does not follow hollows
            let flat: Vec<(f32, f32)> = pts.iter().map(|p| (p.x - c.x, (*p - c).dot(up))).collect();
            hull(&flat).into_iter().map(|(x, y)| self.foot_point(c + v3(x, 0.0, 0.0) + up * y)).collect()
        };
        let ball = around(v3(0.0, 0.05 * l, 0.43 * l), v3(0.0, 1.0, 0.0), false);
        let over = {
            let mut t: Vec<V3> = ball.iter().copied().filter(|p| p.y > 0.05 * l).collect();
            t.sort_by(|a, b| a.x.total_cmp(&b.x));
            t
        };
        let heel = around(v3(0.0, 0.125 * l, -0.045 * l), v3(0.0, 0.75, 0.66).norm(), true);
        [over, ball, around(v3(0.0, 0.08 * l, 0.20 * l), v3(0.0, 1.0, 0.0), false), heel]
    }

    fn shape_foot(&mut self, k: [f32; 4]) {
        let l = self.m.foot_length;
        let (cx, cz) = self.leg.center(self.lm.ankle);
        let wd = (self.m.ankle / 22.0).clamp(0.85, 1.25);
        // each ball has its own share of the scales for width and height
        let e = |x: f32, y: f32, z: f32, rx: f32, ry: f32, rz: f32, w: f32, h: f32, d: f32| Blob::new(v3(x * l * w, y * l * h, z * l), v3(rx * l * w, ry * l * h, rz * l * d), 0.0);
        let mut f = Foot { o: v3(cx, 0.0, cz + 0.01 * l), turn: 9f32.to_radians().sin_cos(), len: l, ..Default::default() };
        let [w, ball, instep, heel] = k;
        // a bigger heel grows forwards and up, so the foot stays as long as it is
        let long = heel.min(1.35);
        let deep = 0.125 * long;
        f.blobs.push((e(0.0, 0.110, deep - 0.255, 0.118, 0.135, 0.125, wd * heel.sqrt(), lerp(1.0, heel, 0.8), long), 0.0));
        f.blobs.push((e(0.006, 0.150, 0.080, 0.128, 0.130, 0.190, lerp(wd, w, 0.35), instep, 1.0), 0.10 * l));
        f.blobs.push((e(0.012, 0.085, 0.240, 0.158, 0.105, 0.230, lerp(wd, w, 0.7), instep, 1.0), 0.10 * l));
        f.blobs.push((e(0.004, 0.062, 0.430, 0.186, 0.072, 0.150, w, ball, 1.0), 0.09 * l));
        let wd = w;
        for (x, z0, z1, r) in [(-0.112, 0.52, 0.690, 0.047), (-0.030, 0.53, 0.685, 0.034), (0.040, 0.51, 0.655, 0.032), (0.102, 0.48, 0.615, 0.030), (0.154, 0.44, 0.565, 0.028)] {
            let x = x * wd;
            f.toes.push(Cone { a: v3(x * 0.96 * l, r * 1.25 * l, z0 * l), b: v3(x * l, r * 0.95 * l, z1 * l), ra: r * l, rb: r * l * 0.95 });
        }
        self.foot = f;
    }

    // ------------------------------------------------------------ distances

    #[inline]
    fn d_head(&self, p: V3) -> f32 {
        let f = &self.face;
        let z = p.z - f.c.z;
        let d = self.head.eval(p.y, p.x, z);
        if d > 0.25 * f.h {
            return d;
        }
        f.eval(v3(p.x, p.y - f.c.y, z), d)
    }

    #[inline]
    fn d_hand(&self, p: V3) -> f32 {
        let h = &self.hand;
        let far = (p - h.c).len() - h.reach;
        if far > 2.5 {
            return far;
        }
        // palm: four rays from the wrist to the knuckles, melted into a slab
        let mut d = h.palm[0].eval(p);
        for c in &h.palm[1..] {
            d = smin(d, c.eval(p), 1.7);
        }
        let mut fing = f32::MAX;
        for f in &h.fingers {
            fing = fing.min(f[0].eval(p)).min(f[1].eval(p)).min(f[2].eval(p));
        }
        d = smin(d, fing, 0.7);
        let mut th = h.thumb[0].eval(p);
        for c in &h.thumb[1..] {
            th = smin(th, c.eval(p), 0.4);
        }
        smin(d, th, 1.3)
    }

    /// Coordinates of a point in the left foot's frame (x outwards, y up, z towards the toes).
    #[inline]
    pub fn foot_local(&self, p: V3) -> V3 {
        let f = &self.foot;
        let q = p - f.o;
        let (s, c) = f.turn;
        v3(q.x * c - q.z * s, q.y, q.z * c + q.x * s)
    }

    /// The place of a point given in the left foot's frame.
    #[inline]
    pub fn foot_point(&self, q: V3) -> V3 {
        let f = &self.foot;
        let (s, c) = f.turn;
        f.o + v3(q.x * c + q.z * s, q.y, q.z * c - q.x * s)
    }

    /// The left foot: origin under the ankle, direction of the toes.
    pub fn foot_frame(&self) -> (V3, V3) {
        (self.foot.o, v3(self.foot.turn.0, 0.0, self.foot.turn.1))
    }

    #[inline]
    fn d_foot(&self, p: V3) -> f32 {
        let f = &self.foot;
        let q = self.foot_local(p);
        let far = (q - v3(0.0, 0.1 * f.len, 0.25 * f.len)).len() - 0.6 * f.len;
        // (feet paws melt the foot into the leg from this far)
        if far > 9.0 {
            return far;
        }
        let mut d = f.blobs[0].0.eval(q);
        for (b, k) in &f.blobs[1..] {
            d = smin(d, b.eval(q), *k);
        }
        let mut t = f32::MAX;
        for c in &f.toes {
            t = t.min(c.eval(q));
        }
        d = smin(d, t, 0.045 * f.len);
        smax(d, -q.y, 0.7)
    }

    #[inline]
    fn part(&self, i: usize, p: V3) -> f32 {
        match i {
            0 => self.torso.eval(p.y, p.x, p.z),
            1 => self.d_head(p),
            2 => self.breast.iter().fold(f32::MAX, |d, b| if d == f32::MAX { b.eval(p) } else { smin(d, b.eval(p), 4.5) }),
            3 => self.seat.eval(p),
            4 => self.leg.eval(p.y, p.x, p.z),
            5 => self.d_foot(p),
            6 => {
                let q = p - self.arm_frame.joint;
                self.arm.eval(q.dot(self.arm_frame.dir), q.dot(self.arm_frame.top), q.z)
            }
            _ => self.d_hand(p),
        }
    }

    /// Distance to the chosen parts of the body (negative inside).
    #[inline]
    pub fn parts(&self, p: V3, mask: u32) -> f32 {
        self.left_parts(v3(p.x.abs(), p.y, p.z), mask)
    }

    /// The same without the right side: a left leg on its own, also where the other one stands.
    pub fn left_parts(&self, p: V3, mask: u32) -> f32 {
        let mut d = f32::MAX;
        for (i, melt) in MELT.iter().enumerate() {
            if mask & (1 << i) != 0 {
                let e = self.part(i, p);
                d = if d == f32::MAX || e == f32::MAX { d.min(e) } else {
                    // hips flow into the thighs on the outside; the legs stay apart on the inside
                    let k = if i == 4 { lerp(*melt, 6.5, smoothstep(2.5, 10.0, p.x)) } else { melt.max(0.1) };
                    smin(d, e, k)
                };
            }
        }
        d
    }

    /// Distance to the whole body.
    pub fn dist(&self, p: V3) -> f32 {
        self.parts(p, ALL)
    }

    /// Which parts matter within `r` of `c`; also the distance there.
    pub fn near(&self, c: V3, r: f32) -> (u32, f32) {
        let p = v3(c.x.abs(), c.y, c.z);
        let d: [f32; N_PARTS] = std::array::from_fn(|i| self.part(i, p));
        let lo = d.iter().fold(f32::MAX, |a, &b| a.min(b));
        let mut m = 0;
        for i in 0..N_PARTS {
            if d[i] < f32::MAX && d[i] < lo + 3.2 * r + if i == 4 { 7.0 } else { 4.5 } {
                m |= 1 << i;
            }
        }
        (m, lo)
    }

    // ------------------------------------------------------------ measuring

    /// Tape measure at height y around the chosen parts, as points on the body.
    pub fn tape(&self, y: f32, parts: u32) -> Vec<V3> {
        let (_, zc) = self.torso.center(y);
        tape_around(&|p| self.parts(p, parts), v3(0.0, y, zc))
    }

    fn girth_level(&self, y: f32, parts: u32) -> f32 {
        loop_len(&self.tape(y, parts))
    }

    #[cfg(test)]
    pub fn torso_girth(&self, y: f32) -> f32 {
        self.girth_level(y, TRUNK | LEG)
    }

    /// Vertical trunk loop: from the shoulder, through the legs and back up (bodysuit length).
    pub fn trunk_loop(&self) -> f32 {
        let f = |p: V3| self.parts(p, TRUNK | LEG);
        let c = v3(0.0, lerp(self.lm.crotch, self.lm.neck, 0.5), -1.0);
        let n = 160;
        let pts: Vec<(f32, f32)> = (0..n)
            .map(|i| {
                let a = TAU * i as f32 / n as f32;
                let mut t = exit_ray(&f, c, v3(0.0, a.cos(), a.sin()), 0.5, 90.0);
                // over the shoulder beside the neck, not over the head
                if a.cos() > 0.0 {
                    t = t.min((self.lm.neck - c.y) / a.cos());
                }
                (t * a.sin(), t * a.cos())
            })
            .collect();
        hull_len(&hull(&pts))
    }

    fn make_rings(&mut self) {
        let (y0, y1) = (self.lm.crotch - 4.0, self.lm.neck_top);
        let n = ((y1 - y0) / 1.0) as usize + 1;
        let f = |p: V3| self.parts(p, TRUNK);
        self.rings = (0..n)
            .map(|i| {
                let y = lerp(y0, y1, i as f32 / (n - 1) as f32);
                let yy = y.max(self.lm.crotch + 3.0);
                let (_, zc) = self.torso.center(yy);
                let o = v3(0.0, yy, zc);
                // widest reach in each direction, looking a little to both sides
                let reach = |a: f32| {
                    let d = v3(a.sin(), 0.0, a.cos());
                    exit_ray(&f, o, d, 0.5, 60.0)
                };
                let fwd = (0..6).map(|k| reach(0.14 * k as f32) * (0.14 * k as f32).cos()).fold(0.0, f32::max);
                let bwd = (0..6).map(|k| reach(PI - 0.14 * k as f32) * (0.14 * k as f32).cos()).fold(0.0, f32::max);
                let side = (0..5).map(|k| FRAC_PI_2 + (k as f32 - 2.0) * 0.12).map(|a| reach(a) * a.sin()).fold(0.0, f32::max);
                Ring { y, a: side, bf: fwd, bb: bwd, zc }
            })
            .collect();
    }

    pub fn ring_at(&self, y: f32) -> Ring {
        let r = &self.rings;
        let n = r.len();
        let t = ((y - r[0].y) / (r[n - 1].y - r[0].y) * (n - 1) as f32).clamp(0.0, (n - 1) as f32);
        let i = (t as usize).min(n - 2);
        Ring { y, ..r[i].lerp(&r[i + 1], t - i as f32) }
    }

    /// Left leg section at height y: (centre x, centre z, radius)
    pub fn leg_at(&self, y: f32) -> (f32, f32, f32) {
        let y = y.max(self.lm.ankle);
        let (cx, cz) = self.leg.center(y);
        let y2 = y.min(self.lm.crotch);
        let r = (0..12).map(|i| self.leg.radius(y2, TAU * i as f32 / 12.0)).fold(0.0, f32::max);
        (cx, cz, r)
    }

    /// Arm section radii at distance d along the axis: (towards top, towards front)
    pub fn arm_at(&self, d: f32) -> (f32, f32) {
        let r = |a: f32| self.arm.radius(d, a);
        let (_, cv) = self.arm.center(d);
        (r(FRAC_PI_2).max(r(-FRAC_PI_2)), r(0.0).max(r(PI)) + cv * 0.0)
    }

    /// Point on a tube around the left arm (mirror x for the right arm). phi = 0 is the underarm.
    pub fn arm_point(&self, d: f32, phi: f32, rt: f32, rf: f32) -> V3 {
        let f = &self.arm_frame;
        let (_, cv) = self.arm.center(d);
        f.joint + f.dir * d + f.front * cv + f.top * (-phi.cos() * rt) + f.front * (phi.sin() * rf)
    }

    /// Keep a cloth point at least `clear` cm outside the body.
    pub fn push_out(&self, p: V3, clear: f32, legs: bool) -> V3 {
        let mask = if legs { ALL } else { ALL & !(TORSO | SEAT) | TORSO | SEAT };
        let f = |q: V3| self.parts(q, mask) - clear;
        if f(p) >= 0.0 { p } else { project(&f, p, 6, 1.5) }
    }

    // ------------------------------------------------------------ mesh

    pub fn bounds(&self) -> (V3, V3) {
        let x = (self.hand.c.x + self.hand.reach + 2.0).max(self.shoulder_half + 4.0).max(self.foot.o.x + 14.0);
        let z = self.ring_at(self.lm.hip).bb.max(self.ring_at(self.lm.bust).bb) + 8.0;
        let zf = (self.ring_at(self.lm.bust).bf + 6.0).max(self.foot.o.z + self.foot.len * 0.8 + 2.0).max(self.hand.c.z + self.hand.reach);
        (v3(-x, -1.0, -z), v3(x, self.lm.height + 1.5, zf))
    }

    /// The closed body surface with cells of `cell` cm, a good deal smaller ones at the head.
    pub fn build_mesh(&self, cell: f32) -> QuadMesh {
        // the net is even in a room that is blown up around the head
        const ZOOM: f32 = 0.5;
        const REACH: f32 = 45.0;
        let c = self.face.middle();
        let real = |q: V3| {
            let r = q - c;
            c + r * (1.0 - ZOOM / (1.0 + r.dot(r) / (REACH * REACH)))
        };
        let (lo, hi) = self.bounds();
        let more = v3(1.0, 1.0, 1.0) * (ZOOM * REACH * 0.5);
        // nothing gets longer than this on the way back
        const MOST: f32 = 1.1;
        let mut m = mesh_field(lo - more, hi + more, cell, &|q, m| self.parts(real(q), m), &|q, r| {
            let (m, d) = self.near(real(q), r * MOST);
            if touches(&|q| self.parts(real(q), m) / MOST, q, r, d / MOST) { Some(m) } else { None }
        });
        // the shapes are tables with small steps; around the head and neck the light would show them
        let made = par_map(m.pos.len(), 2048, |i| {
            let p = real(m.pos[i]);
            (p, grad(&|q| self.dist(q), p, 0.15 + 0.25 * bell((p - c).len(), 0.0, 26.0)).0.norm())
        });
        (m.pos, m.nrm) = made.into_iter().unzip();
        m
    }
}

fn correct_girths(l: &mut Loft, targets: &[(f32, f32)]) {
    let ys: Vec<f32> = targets.iter().map(|t| t.0).collect();
    let ks: Vec<f32> = targets.iter().map(|t| t.1 / l.girth(t.0)).collect();
    l.scale_rows(|y| pchip(&ys, &ks, y));
}

/// A level tape around a solid: points on the tape, first one at the front.
pub fn tape_around(f: &impl Fn(V3) -> f32, c: V3) -> Vec<V3> {
    let n = 120;
    // odd bodies can be hollow in the middle: then start inside both halves
    let from = if f(c) < 0.0 {
        vec![c]
    } else {
        let near = (0..=14).flat_map(|x| (-10..=10).map(move |z| v3(x as f32, 0.0, z as f32)));
        let d = near.min_by(|a, b| f(c + *a).total_cmp(&f(c + *b))).unwrap_or_default();
        vec![c + d, c + d.mirror_x()]
    };
    let pts: Vec<(f32, f32)> = from
        .iter()
        .flat_map(|c| {
            (0..n).map(move |i| {
                let a = TAU * i as f32 / n as f32;
                let t = exit_ray(f, *c, v3(a.sin(), 0.0, a.cos()), 0.6, 70.0);
                (c.x + t * a.sin(), c.z + t * a.cos())
            })
        })
        .collect();
    hull(&pts).into_iter().map(|(x, z)| v3(x, c.y, z)).collect()
}

pub fn loop_len(p: &[V3]) -> f32 {
    (0..p.len()).map(|i| (p[(i + 1) % p.len()] - p[i]).len()).sum()
}
