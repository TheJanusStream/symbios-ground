//! Seeded gradient noise for the shapes, in metres and tied to the shape.
//!
//! Integer hashing, `+ - * /`, `floor` and nothing else, so it is the same on
//! every target without even a `libm` call.
//!
//! # Why the crags do not swim
//!
//! The obvious way to make a big hill's crags bigger than a small one's is to
//! stretch the noise with the hill - and then every crag slides outward while
//! somebody widens it. Here the octaves stand on a fixed ladder instead, 1, 2,
//! 4, 8 ... metres long, each with its own turn, offset and seed. A
//! [`Noise`] of some size *picks* its octaves from that ladder and fades them
//! in and out at both ends, so widening a shape brings larger swells in and
//! lets the finest go, while every crag stays where it is.

/// Rungs of the ladder: 1 m to 2048 m.
const RUNGS: u32 = 12;

#[inline]
fn hash(ix: i32, iz: i32, seed: u32) -> u32 {
    let mut h = (ix as u32).wrapping_mul(0x9E37_79B1)
        ^ (iz as u32).wrapping_mul(0x85EB_CA77)
        ^ seed.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

/// Half way between two axes.
const D: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// Sixteen even directions, written out so that no `sin` decides them.
const DIRECTIONS: [[f32; 2]; 16] = [
    [1.0, 0.0],
    [0.923_88, 0.382_683],
    [D, D],
    [0.382_683, 0.923_88],
    [0.0, 1.0],
    [-0.382_683, 0.923_88],
    [-D, D],
    [-0.923_88, 0.382_683],
    [-1.0, 0.0],
    [-0.923_88, -0.382_683],
    [-D, -D],
    [-0.382_683, -0.923_88],
    [0.0, -1.0],
    [0.382_683, -0.923_88],
    [D, -D],
    [0.923_88, -0.382_683],
];

/// One octave of gradient noise: -1 to 1, mean 0.
#[inline]
fn gradient(x: f32, z: f32, seed: u32) -> f32 {
    let (x0, z0) = (x.floor(), z.floor());
    let (ix, iz) = (x0 as i32, z0 as i32);
    let (fx, fz) = (x - x0, z - z0);
    let dot = |dx: i32, dz: i32| {
        let corner = hash(ix.wrapping_add(dx), iz.wrapping_add(dz), seed);
        let g = DIRECTIONS[(corner & 15) as usize];
        g[0] * (fx - dx as f32) + g[1] * (fz - dz as f32)
    };
    let u = fx * fx * fx * (fx * (fx * 6.0 - 15.0) + 10.0);
    let v = fz * fz * fz * (fz * (fz * 6.0 - 15.0) + 10.0);
    let (a, b) = (dot(0, 0), dot(1, 0));
    let near = a + (b - a) * u;
    let (a, b) = (dot(0, 1), dot(1, 1));
    let far = a + (b - a) * u;
    ((near + (far - near) * v) * 1.5).clamp(-1.0, 1.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Octave {
    /// The turn of this rung and its scale: a place in metres to the rung's
    /// own squares.
    turn: [f32; 2],
    offset: [f32; 2],
    seed: u32,
    amplitude: f32,
    /// How far this octave is faded in at the coarse end, 0 to 1.
    present: f32,
}

/// Noise whose largest swells are about `size` metres long.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Noise {
    /// Coarse to fine.
    octaves: Vec<Octave>,
    top: f32,
}

impl Noise {
    /// `octaves` of them from `size` metres down, none finer than two cells
    /// of `cell` metres, which a grid could not draw.
    pub(super) fn new(size: f32, cell: f32, octaves: u32, seed: u32) -> Self {
        let mut found = Vec::new();
        let (mut length, mut c, mut s) = (1.0f32, 1.0f32, 0.0f32);
        let finest = (1u32 << octaves.min(16)) as f32;
        for rung in 0..RUNGS {
            let share = length / size;
            // Nothing of a rung twice too long, all of one that fits; and the
            // finest goes as softly as the coarsest comes.
            let present = (2.0 - share).clamp(0.0, 1.0);
            let kept = (share * finest - 1.0).clamp(0.0, 1.0);
            let amplitude = share * present * kept;
            if amplitude > 0.0 && length >= 2.0 * cell {
                found.push(Octave {
                    turn: [c / length, s / length],
                    offset: [
                        0.31 + 17.3 * (rung + 1) as f32,
                        0.57 - 9.1 * (rung + 1) as f32,
                    ],
                    seed: seed.wrapping_add((rung + 1).wrapping_mul(7919)),
                    amplitude,
                    present,
                });
            }
            length *= 2.0;
            // A 3-4-5 turn a rung, so no axis of the grid shows.
            (c, s) = (0.8 * c - 0.6 * s, 0.6 * c + 0.8 * s);
        }
        found.reverse();
        let top = found.iter().map(|o| o.amplitude).sum::<f32>();
        Self {
            octaves: found,
            top: if top > 0.0 { top } else { 1.0 },
        }
    }

    #[inline]
    fn read(octave: &Octave, [x, z]: [f32; 2]) -> f32 {
        let [c, s] = octave.turn;
        gradient(
            c * x - s * z + octave.offset[0],
            s * x + c * z + octave.offset[1],
            octave.seed,
        )
    }

    /// Swells, -1 to 1.
    pub(super) fn swells(&self, at: [f32; 2]) -> f32 {
        let sum: f32 = self
            .octaves
            .iter()
            .map(|octave| octave.amplitude * Self::read(octave, at))
            .sum();
        sum / self.top
    }

    /// Sharp crests and round hollows, 0 to 1. Each finer octave only shows
    /// where the coarser one is high, so hollows stay smooth.
    pub(super) fn crests(&self, at: [f32; 2]) -> f32 {
        let (mut sum, mut gate) = (0.0, 1.0f32);
        for octave in &self.octaves {
            let r = 1.0 - Self::read(octave, at).abs();
            let r = r * r * gate;
            gate += ((r * 1.6).clamp(0.0, 1.0) - gate) * octave.present;
            sum += octave.amplitude * r;
        }
        sum / self.top
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Widening a shape by a little changes its noise by a little, everywhere:
    /// also where a rung of the ladder comes in or goes, which is where a
    /// picked set of octaves would jump.
    #[test]
    fn a_size_changed_a_little_changes_the_noise_a_little() {
        let places: Vec<[f32; 2]> = (0..200)
            .map(|i| [i as f32 * 3.7 - 300.0, i as f32 * 1.3 + 11.0])
            .collect();
        let mut size = 9.0f32;
        while size < 700.0 {
            let (a, b) = (
                Noise::new(size, 2.0, 5, 7),
                Noise::new(size * 1.01, 2.0, 5, 7),
            );
            for &at in &places {
                assert!((a.swells(at) - b.swells(at)).abs() < 0.04, "{size} {at:?}");
                assert!((a.crests(at) - b.crests(at)).abs() < 0.04, "{size} {at:?}");
            }
            size *= 1.01;
        }
    }

    #[test]
    fn noise_keeps_its_range_at_any_size_and_place() {
        for size in [1e-3, 1.0, 8.0, 90.0, 4000.0, 1e9] {
            let noise = Noise::new(size, 2.0, 5, 3);
            for at in [[0.0, 0.0], [1e9, -1e9], [12.3, 45.6], [-777.0, 0.1]] {
                assert!(noise.swells(at).abs() <= 1.0);
                assert!((0.0..=1.0).contains(&noise.crests(at)));
            }
        }
    }
}
