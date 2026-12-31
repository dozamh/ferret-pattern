//! Client measurements (all in centimetres) and presets.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum BodyBase {
    #[default]
    Female,
    Male,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Measurements {
    pub client: String,
    pub base: BodyBase,
    pub height: f32,
    pub neck: f32,
    pub shoulder_width: f32,
    pub bust: f32,
    pub underbust: f32,
    pub waist: f32,
    pub hip: f32,
    pub back_waist_length: f32,
    pub arm_length: f32,
    pub upper_arm: f32,
    pub wrist: f32,
    pub inseam: f32,
    pub thigh: f32,
    pub knee: f32,
    pub calf: f32,
    pub ankle: f32,
    pub head: f32,
    pub foot_length: f32,
    // Head and hands in detail. 0 = not in the file; `sanitize` fills in what is usual.
    #[serde(default)]
    pub head_height: f32,
    #[serde(default)]
    pub head_width: f32,
    #[serde(default)]
    pub head_depth: f32,
    #[serde(default)]
    pub eye_distance: f32,
    #[serde(default)]
    pub hand_length: f32,
    #[serde(default)]
    pub hand_width: f32,
    #[serde(default)]
    pub hand_girth: f32,
    #[serde(default)]
    pub index_finger: f32,
    #[serde(default)]
    pub middle_finger: f32,
    #[serde(default)]
    pub ring_finger: f32,
    #[serde(default)]
    pub little_finger: f32,
    #[serde(default)]
    pub thumb: f32,
    #[serde(default)]
    pub finger_girth: f32,
    #[serde(default)]
    pub hand_tucked: f32,
    // Feet in detail, for boots and paws
    #[serde(default)]
    pub foot_width: f32,
    #[serde(default)]
    pub foot_girth: f32,
    #[serde(default)]
    pub instep: f32,
    #[serde(default)]
    pub heel_girth: f32,
    /// Pose: arm angle away from the body, in degrees.
    pub arm_angle: f32,
    /// Pose: how far each leg stands out, in degrees.
    pub leg_angle: f32,
    /// Pose inside hand paws: how far index to little finger are held apart (extra slope
    /// sideways) and the thumb (extra angle). Set while building, never saved.
    #[serde(skip)]
    pub splay: [f32; 5],
}

impl Default for Measurements {
    fn default() -> Self {
        Self::female()
    }
}

/// Description of each editable measurement for the UI and the exported file.
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub min: f32,
    pub max: f32,
    pub group: &'static str,
}

pub const FINGERS: [&str; 5] = ["thumb", "index_finger", "middle_finger", "ring_finger", "little_finger"];

pub const FIELDS: &[Field] = &[
    Field { key: "height", label: "Height", help: "Floor to top of head", min: 120.0, max: 215.0, group: "Lengths" },
    Field { key: "back_waist_length", label: "Back waist length", help: "Neck base (back) down to natural waist", min: 28.0, max: 60.0, group: "Lengths" },
    Field { key: "inseam", label: "Inseam", help: "Crotch to floor", min: 50.0, max: 105.0, group: "Lengths" },
    Field { key: "arm_length", label: "Arm length", help: "Shoulder tip to wrist bone", min: 40.0, max: 80.0, group: "Lengths" },
    Field { key: "shoulder_width", label: "Shoulder width", help: "Across the back, shoulder tip to shoulder tip", min: 28.0, max: 60.0, group: "Upper body" },
    Field { key: "neck", label: "Neck", help: "Girth at the base of the neck", min: 26.0, max: 52.0, group: "Upper body" },
    Field { key: "bust", label: "Bust / chest", help: "Girth at the fullest part of bust or chest", min: 60.0, max: 160.0, group: "Upper body" },
    Field { key: "underbust", label: "Underbust", help: "Girth just under the bust", min: 55.0, max: 150.0, group: "Upper body" },
    Field { key: "waist", label: "Waist", help: "Girth at the natural waist", min: 45.0, max: 160.0, group: "Upper body" },
    Field { key: "hip", label: "Hip", help: "Girth at the fullest part of the seat", min: 65.0, max: 170.0, group: "Lower body" },
    Field { key: "thigh", label: "Thigh", help: "Girth at the top of the thigh", min: 35.0, max: 95.0, group: "Lower body" },
    Field { key: "knee", label: "Knee", help: "Girth around the knee", min: 25.0, max: 65.0, group: "Lower body" },
    Field { key: "calf", label: "Calf", help: "Girth at the fullest part of the calf", min: 22.0, max: 65.0, group: "Lower body" },
    Field { key: "ankle", label: "Ankle", help: "Girth just above the ankle bone", min: 16.0, max: 40.0, group: "Lower body" },
    Field { key: "upper_arm", label: "Upper arm", help: "Girth at the fullest part of the upper arm", min: 18.0, max: 55.0, group: "Arms" },
    Field { key: "wrist", label: "Wrist", help: "Girth around the wrist", min: 11.0, max: 25.0, group: "Arms" },
    Field { key: "head", label: "Head girth", help: "Around the brow: the size a mask or suit head must clear", min: 46.0, max: 68.0, group: "Head" },
    Field { key: "head_height", label: "Head height", help: "Under the chin to the top of the head, straight up", min: 17.0, max: 28.0, group: "Head" },
    Field { key: "head_width", label: "Head width", help: "Straight across from temple to temple, above the ears", min: 12.0, max: 19.0, group: "Head" },
    Field { key: "head_depth", label: "Head depth", help: "Straight from the brow to the back of the head", min: 15.0, max: 24.0, group: "Head" },
    Field { key: "eye_distance", label: "Between the eyes", help: "From pupil to pupil, looking straight ahead", min: 5.0, max: 8.0, group: "Head" },
    Field { key: "hand_length", label: "Hand length", help: "Wrist crease to the tip of the middle finger", min: 13.0, max: 27.0, group: "Hands" },
    Field { key: "hand_width", label: "Hand width", help: "Across the knuckles, without the thumb", min: 5.5, max: 12.0, group: "Hands" },
    Field { key: "hand_girth", label: "Hand girth", help: "Around the knuckles, without the thumb", min: 14.0, max: 29.0, group: "Hands" },
    Field { key: "thumb", label: "Thumb", help: "From the crease at the palm to the tip", min: 3.5, max: 11.0, group: "Hands" },
    Field { key: "index_finger", label: "Index finger", help: "From the crease at the palm to the tip", min: 4.5, max: 13.0, group: "Hands" },
    Field { key: "middle_finger", label: "Middle finger", help: "From the crease at the palm to the tip", min: 5.0, max: 14.0, group: "Hands" },
    Field { key: "ring_finger", label: "Ring finger", help: "From the crease at the palm to the tip", min: 4.5, max: 13.0, group: "Hands" },
    Field { key: "little_finger", label: "Little finger", help: "From the crease at the palm to the tip", min: 3.5, max: 11.0, group: "Hands" },
    Field { key: "finger_girth", label: "Finger girth", help: "Around the middle finger at its thickest joint", min: 4.0, max: 9.0, group: "Hands" },
    Field { key: "hand_tucked", label: "Hand, thumb tucked in", help: "Around the knuckles with the thumb laid across the palm: this has to pass through a cuff", min: 16.0, max: 34.0, group: "Hands" },
    Field { key: "foot_length", label: "Foot length", help: "Heel to the longest toe", min: 18.0, max: 34.0, group: "Feet" },
    Field { key: "foot_width", label: "Foot width", help: "Straight across the ball of the foot", min: 6.5, max: 14.0, group: "Feet" },
    Field { key: "foot_girth", label: "Foot girth", help: "Around the ball of the foot", min: 16.0, max: 34.0, group: "Feet" },
    Field { key: "instep", label: "Instep", help: "Around the middle of the foot, over the arch", min: 16.0, max: 36.0, group: "Feet" },
    Field { key: "heel_girth", label: "Heel and instep", help: "Around the heel and over the bend of the ankle: this has to pass through a boot", min: 22.0, max: 46.0, group: "Feet" },
];

pub const SIZES: &[&str] = &["XS", "S", "M", "L", "XL", "XXL"];

impl Measurements {
    pub fn female() -> Self {
        Self {
            client: "New client".into(),
            base: BodyBase::Female,
            height: 168.0,
            neck: 34.0,
            shoulder_width: 39.0,
            bust: 88.0,
            underbust: 74.0,
            waist: 70.0,
            hip: 96.0,
            back_waist_length: 39.5,
            arm_length: 58.0,
            upper_arm: 27.0,
            wrist: 15.5,
            inseam: 77.0,
            thigh: 55.0,
            knee: 36.0,
            calf: 35.0,
            ankle: 22.0,
            head: 56.0,
            foot_length: 24.5,
            head_height: 21.8,
            head_width: 14.6,
            head_depth: 18.7,
            eye_distance: 6.2,
            hand_length: 17.4,
            hand_width: 7.7,
            hand_girth: 18.2,
            index_finger: 7.1,
            middle_finger: 7.7,
            ring_finger: 7.1,
            little_finger: 5.7,
            thumb: 5.8,
            finger_girth: 5.6,
            hand_tucked: 20.6,
            foot_width: 9.0,
            foot_girth: 22.6,
            instep: 22.8,
            heel_girth: 30.5,
            arm_angle: 40.0,
            leg_angle: 4.0,
            splay: [0.0; 5],
        }
    }

    pub fn male() -> Self {
        Self {
            client: "New client".into(),
            base: BodyBase::Male,
            height: 178.0,
            neck: 39.0,
            shoulder_width: 46.0,
            bust: 98.0,
            underbust: 90.0,
            waist: 84.0,
            hip: 98.0,
            back_waist_length: 44.0,
            arm_length: 62.0,
            upper_arm: 31.0,
            wrist: 17.0,
            inseam: 81.0,
            thigh: 56.0,
            knee: 38.0,
            calf: 37.0,
            ankle: 23.5,
            head: 58.0,
            foot_length: 27.0,
            head_height: 23.1,
            head_width: 15.2,
            head_depth: 19.6,
            eye_distance: 6.4,
            hand_length: 18.9,
            hand_width: 8.7,
            hand_girth: 21.0,
            index_finger: 7.6,
            middle_finger: 8.3,
            ring_finger: 7.7,
            little_finger: 6.1,
            thumb: 6.6,
            finger_girth: 6.4,
            hand_tucked: 23.8,
            foot_width: 10.0,
            foot_girth: 25.0,
            instep: 25.2,
            heel_girth: 33.5,
            arm_angle: 40.0,
            leg_angle: 4.0,
            splay: [0.0; 5],
        }
    }

    /// Standard body for a base and size index (0 = XS .. 5 = XXL, 2 = M).
    pub fn sized(base: BodyBase, size: usize) -> Self {
        let mut m = match base {
            BodyBase::Female => Self::female(),
            BodyBase::Male => Self::male(),
        };
        let step = size as f32 - 2.0;
        let d = if step < 0.0 { step * 4.0 } else { step * 6.0 };
        m.bust += d;
        m.underbust += d * 0.9;
        m.waist += d * 1.05;
        m.hip += d * 0.95;
        m.neck += d * 0.15;
        m.shoulder_width += d * 0.2;
        m.thigh += d * 0.55;
        m.knee += d * 0.25;
        m.calf += d * 0.3;
        m.ankle += d * 0.1;
        m.upper_arm += d * 0.35;
        m.wrist += d * 0.08;
        m.head += d * 0.05;
        m.head_width += d * 0.013;
        m.head_depth += d * 0.017;
        m.hand_width += d * 0.02;
        m.hand_girth += d * 0.06;
        m.hand_tucked += d * 0.07;
        m.finger_girth += d * 0.015;
        m.foot_width += d * 0.02;
        m.foot_girth += d * 0.06;
        m.instep += d * 0.06;
        m.heel_girth += d * 0.08;
        m.client = format!("Standard {} {}", if base == BodyBase::Female { "female" } else { "male" }, SIZES[size]);
        m
    }

    pub fn get(&self, key: &str) -> f32 {
        match key {
            "height" => self.height,
            "neck" => self.neck,
            "shoulder_width" => self.shoulder_width,
            "bust" => self.bust,
            "underbust" => self.underbust,
            "waist" => self.waist,
            "hip" => self.hip,
            "back_waist_length" => self.back_waist_length,
            "arm_length" => self.arm_length,
            "upper_arm" => self.upper_arm,
            "wrist" => self.wrist,
            "inseam" => self.inseam,
            "thigh" => self.thigh,
            "knee" => self.knee,
            "calf" => self.calf,
            "ankle" => self.ankle,
            "head" => self.head,
            "foot_length" => self.foot_length,
            "head_height" => self.head_height,
            "head_width" => self.head_width,
            "head_depth" => self.head_depth,
            "eye_distance" => self.eye_distance,
            "hand_length" => self.hand_length,
            "hand_width" => self.hand_width,
            "hand_girth" => self.hand_girth,
            "index_finger" => self.index_finger,
            "middle_finger" => self.middle_finger,
            "ring_finger" => self.ring_finger,
            "little_finger" => self.little_finger,
            "thumb" => self.thumb,
            "finger_girth" => self.finger_girth,
            "hand_tucked" => self.hand_tucked,
            "foot_width" => self.foot_width,
            "foot_girth" => self.foot_girth,
            "instep" => self.instep,
            "heel_girth" => self.heel_girth,
            _ => 0.0,
        }
    }

    pub fn get_mut(&mut self, key: &str) -> &mut f32 {
        match key {
            "height" => &mut self.height,
            "neck" => &mut self.neck,
            "shoulder_width" => &mut self.shoulder_width,
            "bust" => &mut self.bust,
            "underbust" => &mut self.underbust,
            "waist" => &mut self.waist,
            "hip" => &mut self.hip,
            "back_waist_length" => &mut self.back_waist_length,
            "arm_length" => &mut self.arm_length,
            "upper_arm" => &mut self.upper_arm,
            "wrist" => &mut self.wrist,
            "inseam" => &mut self.inseam,
            "thigh" => &mut self.thigh,
            "knee" => &mut self.knee,
            "calf" => &mut self.calf,
            "ankle" => &mut self.ankle,
            "head" => &mut self.head,
            "foot_length" => &mut self.foot_length,
            "head_height" => &mut self.head_height,
            "head_width" => &mut self.head_width,
            "head_depth" => &mut self.head_depth,
            "eye_distance" => &mut self.eye_distance,
            "hand_length" => &mut self.hand_length,
            "hand_width" => &mut self.hand_width,
            "hand_girth" => &mut self.hand_girth,
            "index_finger" => &mut self.index_finger,
            "middle_finger" => &mut self.middle_finger,
            "ring_finger" => &mut self.ring_finger,
            "little_finger" => &mut self.little_finger,
            "thumb" => &mut self.thumb,
            "finger_girth" => &mut self.finger_girth,
            "hand_tucked" => &mut self.hand_tucked,
            "foot_width" => &mut self.foot_width,
            "foot_girth" => &mut self.foot_girth,
            "instep" => &mut self.instep,
            "heel_girth" => &mut self.heel_girth,
            _ => &mut self.arm_angle,
        }
    }

    /// The palm without the fingers. The hand is a little longer than palm and middle finger, as
    /// the crease lies beyond the knuckle.
    fn palm(&self) -> f32 {
        self.hand_length - 1.085 * self.middle_finger
    }

    /// Length of the fingers beside what is usual for this palm; 1 = usual.
    pub fn fingers(&self) -> f32 {
        let usual = if self.base == BodyBase::Male { Self::male() } else { Self::female() };
        self.middle_finger / self.palm().max(1.0) * usual.palm() / usual.middle_finger
    }

    /// Make all fingers longer or shorter together. The palm stays, so the hand grows with them.
    pub fn set_fingers(&mut self, share: f32) {
        let mut by = share / self.fingers().max(0.01);
        for f in FIELDS.iter().filter(|f| FINGERS.contains(&f.key)) {
            let v = self.get(f.key).max(0.1);
            by = if by > 1.0 { by.min((f.max / v).max(1.0)) } else { by.max((f.min / v).min(1.0)) };
        }
        let palm = self.palm();
        for key in FINGERS {
            *self.get_mut(key) *= by;
        }
        self.hand_length = palm + 1.085 * self.middle_finger;
    }

    /// Keep every value inside sane limits so the avatar can always be built.
    pub fn sanitize(&mut self) {
        // files from before the head, hands and feet were measured
        let usual = if self.base == BodyBase::Male { Self::male() } else { Self::female() };
        for key in ["head_height", "head_width", "head_depth", "eye_distance", "hand_length", "hand_width", "hand_girth", "middle_finger", "thumb", "index_finger", "ring_finger", "little_finger", "finger_girth", "hand_tucked", "foot_width", "foot_girth", "instep", "heel_girth"] {
            let by = match key {
                "head_width" | "head_depth" => self.head / usual.head,
                "hand_width" | "hand_girth" => self.wrist / usual.wrist,
                "finger_girth" | "hand_tucked" => self.hand_girth / usual.hand_girth,
                "foot_width" | "foot_girth" | "instep" | "heel_girth" => (self.foot_length / usual.foot_length + self.ankle / usual.ankle) * 0.5,
                "hand_length" | "middle_finger" | "thumb" => self.height / usual.height,
                "index_finger" | "ring_finger" | "little_finger" => self.middle_finger / usual.middle_finger,
                _ => 1.0,
            };
            if self.get(key) <= 0.0 {
                *self.get_mut(key) = usual.get(key) * by;
            }
        }
        for f in FIELDS {
            let v = self.get_mut(f.key);
            if !v.is_finite() {
                *v = (f.min + f.max) * 0.5;
            }
            *v = v.clamp(f.min, f.max);
        }
        self.arm_angle = self.arm_angle.clamp(15.0, 85.0);
        self.leg_angle = self.leg_angle.clamp(1.0, 16.0);
        self.inseam = self.inseam.min(self.height * 0.56);
        self.back_waist_length = self.back_waist_length.min(self.height * 0.848 - self.inseam - 14.0).max(20.0);
        self.underbust = self.underbust.min(self.bust);
        self.head_height = self.head_height.clamp(self.height * 0.095, self.height * 0.145);
        self.middle_finger = self.middle_finger.clamp(self.hand_length * 0.33, self.hand_length * 0.58);
        // a foot is no wider than half its girth, and no rounder than a ball
        self.foot_width = self.foot_width.clamp((self.foot_girth * 0.32).max(6.5), (self.foot_girth * 0.45).min(14.0));
    }
}
