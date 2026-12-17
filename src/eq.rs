//! A graphic equalizer: eight bands of peaking filters between a low and a high shelf, then an
//! optional character stage (band limits, drive, hiss, bit crushing) for the fun presets.
//!
//! Gains move gradually toward their targets and the character stage crossfades, so dragging a
//! band or switching a preset never clicks. A preamp, set from the curve's real peak, leaves
//! headroom for boosts; the limiter after it catches the rest.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

pub const BANDS: usize = 8;
/// Centre frequencies; the first and last bands are shelves.
pub const FREQUENCIES: [f32; BANDS] = [60., 150., 400., 1000., 2400., 6000., 10000., 16000.];
pub const MAX_DB: f32 = 12.;
const Q: f32 = 1.05;
const SHELF_Q: f32 = 0.75;
/// Share of the curve's peak taken off the whole signal, so boosting sounds louder only a
/// little, as in Apple Music, instead of hitting the limiter.
const PREAMP: f32 = 0.6;
/// Gains are smoothed and filters recomputed every this many samples.
const BLOCK: usize = 96;
const SMOOTH: f32 = 0.12;
/// Character crossfade, per sample frame.
const FADE: f32 = 1. / 2400.;
const MAX_CHANNELS: usize = 8;
/// Two Butterworth sections make a fourth-order filter.
const BUTTERWORTH: [f32; 2] = [0.541_196_1, 1.306_563];

/// The non-EQ part of a preset.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Character {
    /// Cuts below this, in Hz; 0 for none.
    pub highpass: f32,
    /// Cuts above this, in Hz; 0 for none.
    pub lowpass: f32,
    /// Saturation; 1 for none.
    pub drive: f32,
    /// Hiss level; 0 for none.
    pub noise: f32,
    /// Sample depth; 0 for none.
    pub bits: u32,
    /// Keeps each sample for this many frames, lowering the rate; 0 or 1 for none.
    pub hold: u32,
}

impl Character {
    pub const NONE: Self = Self {
        highpass: 0.,
        lowpass: 0.,
        drive: 1.,
        noise: 0.,
        bits: 0,
        hold: 0,
    };

    pub fn is_none(&self) -> bool {
        *self == Self::NONE
    }
}

impl Default for Character {
    fn default() -> Self {
        Self::NONE
    }
}

pub struct Preset {
    pub name: &'static str,
    pub gains: [f32; BANDS],
    pub character: Character,
    /// Listed apart: for laughs, not for listening.
    pub fun: bool,
}

const fn plain(name: &'static str, gains: [f32; BANDS]) -> Preset {
    Preset {
        name,
        gains,
        character: Character::NONE,
        fun: false,
    }
}

const fn fun(name: &'static str, gains: [f32; BANDS], character: Character) -> Preset {
    Preset {
        name,
        gains,
        character,
        fun: true,
    }
}

/// Shapes after Apple's presets, tuned to these bands, then the fun ones.
pub const PRESETS: &[Preset] = &[
    plain("Flat", [0.; BANDS]),
    Preset {
        name: "Bass Booster",
        // Deep and full but not boomy: the shelf and 150 Hz carry it, the low mids stay clear,
        // a touch of air keeps it from sounding muffled, and the rumble no speaker can play is
        // cut so it does not eat the headroom.
        gains: [7.5, 5., 1., -1., 0., 0., 0.5, 1.],
        character: Character {
            highpass: 24.,
            ..Character::NONE
        },
        fun: false,
    },
    plain("Bass Reducer", [-6., -4.5, -2., 0., 0., 0., 0., 0.]),
    plain("Treble Booster", [0., 0., 0., 0., 1.5, 3.5, 5., 6.]),
    plain("Vocal Booster", [-2., -1., 1.5, 3.5, 3.5, 2., 0., -1.]),
    plain("Hip-Hop", [5., 4., 1., -1., 0.5, 1., 1.5, 2.]),
    plain("Electronic", [4.5, 3., 0., -1.5, 1., 2., 3.5, 4.]),
    plain("Rock", [4., 2.5, -1., -1.5, 0.5, 2.5, 3.5, 4.]),
    plain("Pop", [-1., 1., 3., 3.5, 2., 0., -0.5, -1.]),
    plain("Acoustic", [3.5, 2.5, 1., 1., 2., 2.5, 3., 2.]),
    plain("Late Night", [-2.5, -1., 1., 2., 2., 1., -1.5, -2.5]),
    plain("Small Speakers", [5.5, 4., 2.5, 1., 0., -1., -2., -3.]),
    fun(
        "Radio",
        [0., 0., 2., 4., 3., 0., 0., 0.],
        Character {
            highpass: 320.,
            lowpass: 4200.,
            drive: 2.2,
            noise: 0.004,
            ..Character::NONE
        },
    ),
    fun(
        "Telephone",
        [0., 0., 0., 3., 2., 0., 0., 0.],
        Character {
            highpass: 480.,
            lowpass: 3200.,
            drive: 3.,
            ..Character::NONE
        },
    ),
    fun(
        "Megaphone",
        [0., 0., 0., 5., 4., 0., 0., 0.],
        Character {
            highpass: 650.,
            lowpass: 2800.,
            drive: 7.,
            noise: 0.002,
            ..Character::NONE
        },
    ),
    fun(
        "Through the Wall",
        [6., 3., 0., 0., 0., 0., 0., 0.],
        Character {
            lowpass: 230.,
            ..Character::NONE
        },
    ),
    fun(
        "8-bit",
        [0.; BANDS],
        Character {
            bits: 6,
            hold: 4,
            ..Character::NONE
        },
    ),
    fun(
        "Potato",
        [0., 0., 2., 3., 2., 0., 0., 0.],
        Character {
            highpass: 200.,
            lowpass: 2600.,
            drive: 3.,
            noise: 0.006,
            bits: 4,
            hold: 6,
        },
    ),
];

pub fn preset(name: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|preset| preset.name == name)
}

/// The character of the preset named, none for an unknown name.
pub fn character(name: &str) -> Character {
    preset(name).map_or(Character::NONE, |preset| preset.character)
}

/// The preset these gains and this character make, if any.
pub fn matching(gains: &[f32; BANDS], character: &Character) -> Option<&'static Preset> {
    PRESETS
        .iter()
        .find(|preset| preset.gains == *gains && preset.character == *character)
}

struct Target {
    gains: [f32; BANDS],
    character: Character,
}

static TARGET: Mutex<Target> = Mutex::new(Target {
    gains: [0.; BANDS],
    character: Character::NONE,
});
/// Bumped on every change, so the audio thread only looks when there is something new.
static GENERATION: AtomicU32 = AtomicU32::new(0);

/// What the player should sound like; `None` turns the equalizer off (it fades out first).
pub fn set(settings: Option<([f32; BANDS], Character)>) {
    let (gains, character) = settings.unwrap_or(([0.; BANDS], Character::NONE));
    if let Ok(mut target) = TARGET.lock() {
        target.gains = gains.map(|gain| {
            if gain.is_finite() {
                gain.clamp(-MAX_DB, MAX_DB)
            } else {
                0.
            }
        });
        target.character = character;
    }
    GENERATION.fetch_add(1, Ordering::Release);
}

fn target() -> ([f32; BANDS], Character) {
    TARGET
        .lock()
        .map(|target| (target.gains, target.character))
        .unwrap_or(([0.; BANDS], Character::NONE))
}

#[derive(Clone, Copy, Default)]
struct Coefficients {
    b: [f32; 3],
    a: [f32; 2],
}

impl Coefficients {
    fn normalized(b: [f32; 3], a0: f32, a: [f32; 2]) -> Self {
        Self {
            b: [b[0] / a0, b[1] / a0, b[2] / a0],
            a: [a[0] / a0, a[1] / a0],
        }
    }

    /// Power gain at angular frequency `w`.
    fn power(&self, w: f32) -> f32 {
        let (z1, z2) = ((w.cos(), -w.sin()), ((2. * w).cos(), -(2. * w).sin()));
        let num = (
            self.b[0] + self.b[1] * z1.0 + self.b[2] * z2.0,
            self.b[1] * z1.1 + self.b[2] * z2.1,
        );
        let den = (
            1. + self.a[0] * z1.0 + self.a[1] * z2.0,
            self.a[0] * z1.1 + self.a[1] * z2.1,
        );
        (num.0 * num.0 + num.1 * num.1) / (den.0 * den.0 + den.1 * den.1).max(1e-12)
    }
}

/// RBJ cookbook filters.
fn coefficients(band: usize, gain_db: f32, rate: f32) -> Coefficients {
    let frequency = FREQUENCIES[band].min(rate * 0.45);
    let amp = 10f32.powf(gain_db / 40.);
    let w0 = std::f32::consts::TAU * frequency / rate;
    let (sin, cos) = w0.sin_cos();
    if band == 0 || band == BANDS - 1 {
        let alpha = sin / (2. * SHELF_Q);
        let root = 2. * amp.sqrt() * alpha;
        let (p, m) = (amp + 1., amp - 1.);
        if band == 0 {
            Coefficients::normalized(
                [
                    amp * (p - m * cos + root),
                    2. * amp * (m - p * cos),
                    amp * (p - m * cos - root),
                ],
                p + m * cos + root,
                [-2. * (m + p * cos), p + m * cos - root],
            )
        } else {
            Coefficients::normalized(
                [
                    amp * (p + m * cos + root),
                    -2. * amp * (m + p * cos),
                    amp * (p + m * cos - root),
                ],
                p - m * cos + root,
                [2. * (m - p * cos), p - m * cos - root],
            )
        }
    } else {
        let alpha = sin / (2. * Q);
        Coefficients::normalized(
            [1. + alpha * amp, -2. * cos, 1. - alpha * amp],
            1. + alpha / amp,
            [-2. * cos, 1. - alpha / amp],
        )
    }
}

fn pass(high: bool, frequency: f32, q: f32, rate: f32) -> Coefficients {
    let w0 = std::f32::consts::TAU * frequency.min(rate * 0.45) / rate;
    let (sin, cos) = w0.sin_cos();
    let alpha = sin / (2. * q);
    let b = if high {
        [(1. + cos) / 2., -(1. + cos), (1. + cos) / 2.]
    } else {
        [(1. - cos) / 2., 1. - cos, (1. - cos) / 2.]
    };
    Coefficients::normalized(b, 1. + alpha, [-2. * cos, 1. - alpha])
}

/// The level in dB the curve gives at `frequency`, for drawing it: the bands and the
/// character's band limits.
pub fn response(gains: &[f32; BANDS], character: &Character, frequency: f32) -> f32 {
    const RATE: f32 = 48000.;
    let w = std::f32::consts::TAU * frequency / RATE;
    let mut power = 1f32;
    for (band, gain) in gains.iter().enumerate() {
        if gain.abs() >= 0.001 {
            power *= coefficients(band, *gain, RATE).power(w);
        }
    }
    for q in BUTTERWORTH {
        if character.highpass > 0. {
            power *= pass(true, character.highpass, q, RATE).power(w);
        }
        if character.lowpass > 0. {
            power *= pass(false, character.lowpass, q, RATE).power(w);
        }
    }
    10. * power.max(1e-12).log10()
}

/// How far the curve rises at its highest, in dB, for the preamp.
fn peak(gains: &[f32; BANDS]) -> f32 {
    (0..48)
        .map(|i| 20. * (1000f32).powf(i as f32 / 47.))
        .map(|frequency| response(gains, &Character::NONE, frequency))
        .fold(0f32, f32::max)
}

#[derive(Clone, Copy, Default)]
struct Section {
    c: Coefficients,
    s: [[f32; 2]; MAX_CHANNELS],
}

impl Section {
    fn run(&mut self, channel: usize, x: f32) -> f32 {
        let s = &mut self.s[channel];
        let y = self.c.b[0] * x + s[0];
        s[0] = self.c.b[1] * x - self.c.a[0] * y + s[1];
        s[1] = self.c.b[2] * x - self.c.a[1] * y;
        y
    }
}

struct Stage {
    character: Character,
    highpass: [Section; 2],
    lowpass: [Section; 2],
    held: [f32; MAX_CHANNELS],
    count: [u32; MAX_CHANNELS],
    seed: u32,
}

impl Stage {
    fn new(character: Character, rate: f32) -> Self {
        let make = |high: bool, frequency: f32| {
            BUTTERWORTH.map(|q| Section {
                c: if frequency > 0. {
                    pass(high, frequency, q, rate)
                } else {
                    Coefficients::default()
                },
                s: [[0.; 2]; MAX_CHANNELS],
            })
        };
        Self {
            character,
            highpass: make(true, character.highpass),
            lowpass: make(false, character.lowpass),
            held: [0.; MAX_CHANNELS],
            count: [0; MAX_CHANNELS],
            seed: 0x9e37_79b9,
        }
    }

    fn run(&mut self, channel: usize, mut x: f32) -> f32 {
        let c = self.character;
        if c.highpass > 0. {
            for section in &mut self.highpass {
                x = section.run(channel, x);
            }
        }
        if c.lowpass > 0. {
            for section in &mut self.lowpass {
                x = section.run(channel, x);
            }
        }
        if c.drive > 1. {
            x = (x * c.drive).tanh() / c.drive.tanh();
        }
        if c.noise > 0. {
            self.seed ^= self.seed << 13;
            self.seed ^= self.seed >> 17;
            self.seed ^= self.seed << 5;
            x += (self.seed as f32 / u32::MAX as f32 - 0.5) * 2. * c.noise;
        }
        if c.bits > 0 || c.hold > 1 {
            if self.count[channel] == 0 {
                self.held[channel] = if c.bits > 0 {
                    let levels = (1u32 << (c.bits - 1).min(15)) as f32;
                    (x * levels).round() / levels
                } else {
                    x
                };
            }
            self.count[channel] = (self.count[channel] + 1) % c.hold.max(1);
            x = self.held[channel];
        }
        x
    }
}

pub struct Equalizer {
    rate: f32,
    channels: usize,
    count: usize,
    generation: u32,
    gains: [f32; BANDS],
    goal: [f32; BANDS],
    preamp: f32,
    goal_preamp: f32,
    filters: [Section; BANDS],
    /// The character playing, the one wanted, and how much of the playing one is heard.
    stage: Stage,
    wanted: Character,
    mix: f32,
    idle: bool,
}

impl Equalizer {
    pub fn new(rate: u32, channels: usize) -> Self {
        let rate = rate.max(1) as f32;
        let (gains, character) = target();
        let mut eq = Self {
            rate,
            channels: channels.clamp(1, MAX_CHANNELS),
            count: 0,
            generation: GENERATION.load(Ordering::Acquire),
            gains,
            goal: gains,
            preamp: 1.,
            goal_preamp: 1.,
            filters: [Section::default(); BANDS],
            stage: Stage::new(character, rate),
            wanted: character,
            mix: if character.is_none() { 0. } else { 1. },
            idle: false,
        };
        eq.goal_preamp = Self::preamp_for(&gains);
        eq.preamp = eq.goal_preamp;
        eq.refresh();
        eq.idle = eq.settled_flat();
        eq
    }

    fn preamp_for(gains: &[f32; BANDS]) -> f32 {
        10f32.powf(-peak(gains) * PREAMP / 20.)
    }

    fn settled_flat(&self) -> bool {
        self.goal.iter().all(|gain| *gain == 0.)
            && self.gains == self.goal
            && self.wanted.is_none()
            && self.mix == 0.
            && self.preamp == 1.
    }

    /// Nothing to do: flat and meant to stay flat.
    pub fn idle(&self) -> bool {
        self.idle
    }

    /// Call once per chunk of samples; picks up new settings.
    pub fn update(&mut self) {
        let generation = GENERATION.load(Ordering::Acquire);
        if generation == self.generation {
            return;
        }
        self.generation = generation;
        let (gains, character) = target();
        self.goal = gains;
        self.goal_preamp = Self::preamp_for(&gains);
        self.wanted = character;
        if self.idle && !self.settled_flat() {
            self.idle = false;
            for filter in &mut self.filters {
                filter.s = [[0.; 2]; MAX_CHANNELS];
            }
        }
    }

    fn refresh(&mut self) {
        for band in 0..BANDS {
            self.filters[band].c = coefficients(band, self.gains[band], self.rate);
        }
    }

    fn glide(&mut self) {
        let mut moved = false;
        for (gain, goal) in self.gains.iter_mut().zip(self.goal) {
            if *gain != goal {
                let step = (goal - *gain) * SMOOTH;
                *gain = if step.abs() < 0.002 {
                    goal
                } else {
                    *gain + step
                };
                moved = true;
            }
        }
        if self.preamp != self.goal_preamp {
            let step = (self.goal_preamp - self.preamp) * SMOOTH;
            self.preamp = if step.abs() < 0.0002 {
                self.goal_preamp
            } else {
                self.preamp + step
            };
        }
        if moved {
            self.refresh();
        } else if self.settled_flat() {
            self.idle = true;
        }
    }

    /// `channel` is the sample's place in its frame; the caller keeps count, as the
    /// equalizer is skipped while idle.
    pub fn process(&mut self, channel: usize, sample: f32) -> f32 {
        let channel = channel.min(MAX_CHANNELS - 1);
        if channel == 0 {
            self.count += 1;
            if self.count >= BLOCK / self.channels.max(1) {
                self.count = 0;
                self.glide();
            }
            self.fade();
        }
        let shaped = self.run(channel, sample);
        if self.mix <= 0. {
            return shaped;
        }
        let colored = self.stage.run(channel, shaped);
        shaped + (colored - shaped) * self.mix
    }

    /// Fades the playing character out before switching to another, then in.
    fn fade(&mut self) {
        if self.stage.character != self.wanted {
            self.mix = (self.mix - FADE).max(0.);
            if self.mix == 0. {
                self.stage = Stage::new(self.wanted, self.rate);
            }
        } else if !self.wanted.is_none() && self.mix < 1. {
            self.mix = (self.mix + FADE).min(1.);
        }
    }

    fn run(&mut self, channel: usize, sample: f32) -> f32 {
        let mut out = sample * self.preamp;
        for band in 0..BANDS {
            if self.gains[band] != 0. {
                out = self.filters[band].run(channel, out);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Character = Character::NONE;

    #[test]
    fn flat_is_silent_and_bands_land_where_set() {
        assert!(response(&[0.; BANDS], &NONE, 1000.).abs() < 0.01);
        for band in 0..BANDS {
            let mut gains = [0.; BANDS];
            gains[band] = 6.;
            let at = response(&gains, &NONE, FREQUENCIES[band]);
            // Shelves reach about half their gain at their corner.
            let expected = if band == 0 || band == BANDS - 1 {
                3.
            } else {
                6.
            };
            assert!((at - expected).abs() < 1., "band {band}: {at}");
        }
        let mut bass = [0.; BANDS];
        bass[0] = 9.;
        assert!(response(&bass, &NONE, 30.) > 8.);
        assert!(response(&bass, &NONE, 4000.).abs() < 0.3);
    }

    #[test]
    fn band_limits_show_in_the_curve() {
        let radio = character("Radio");
        let flat = [0.; BANDS];
        assert!(response(&flat, &radio, 1000.).abs() < 0.5);
        assert!(response(&flat, &radio, 60.) < -30.);
        assert!(response(&flat, &radio, 12000.) < -25.);
    }

    #[test]
    fn presets_stay_in_range_and_are_unique() {
        for preset in PRESETS {
            assert!(
                preset.gains.iter().all(|gain| gain.abs() <= MAX_DB),
                "{}",
                preset.name
            );
            assert_eq!(
                matching(&preset.gains, &preset.character).map(|p| p.name),
                Some(preset.name)
            );
        }
        assert!(preset("Flat").is_some_and(|flat| flat.gains == [0.; BANDS]));
        assert!(character("nothing").is_none());
    }

    #[test]
    fn preamp_follows_the_real_peak() {
        // Neighbouring boosts add up above either band, and the preamp knows it.
        let gains = [0., 6., 6., 0., 0., 0., 0., 0.];
        assert!(peak(&gains) > 6.5);
        assert_eq!(peak(&[-3.; BANDS]), 0.);
    }

    #[test]
    fn processing_matches_the_curve() {
        let mut eq = Equalizer::new(48000, 1);
        eq.gains = [6., 0., 0., 0., 0., 0., 0., 0.];
        eq.goal = eq.gains;
        eq.preamp = Equalizer::preamp_for(&eq.gains);
        eq.refresh();
        let mut peak_out = 0f32;
        for i in 0..48000 {
            let x = (std::f32::consts::TAU * 60. * i as f32 / 48000.).sin() * 0.5;
            let y = eq.run(0, x);
            if i > 24000 {
                peak_out = peak_out.max(y.abs());
            }
        }
        let db = 20. * (peak_out / 0.5).log10();
        let expected = response(&eq.gains, &NONE, 60.) - peak(&eq.gains) * PREAMP;
        assert!((db - expected).abs() < 0.5, "{db} vs {expected}");
    }

    #[test]
    fn character_crossfades_and_stays_bounded() {
        let mut eq = Equalizer::new(48000, 2);
        eq.wanted = character("Potato");
        eq.idle = false;
        let mut most = 0f32;
        for i in 0..48000 {
            let x = (std::f32::consts::TAU * 440. * i as f32 / 48000.).sin() * 0.9;
            for channel in 0..2 {
                most = most.max(eq.process(channel, x).abs());
            }
        }
        assert_eq!(eq.mix, 1.);
        assert!(eq.stage.character == character("Potato"));
        assert!(most < 1.2, "{most}");
    }
}
