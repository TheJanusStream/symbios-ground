//! What one shape does to one place.
//!
//! Each shape is a function `(height, place) -> height`, so any place can be
//! asked alone, in any order, and a piece of land redone by itself is the land
//! built anew. What a shape has to read off the land first - a level place's
//! height, a river's fall - is read once, by [`place`], through the very same
//! functions of the shapes before it.

use super::noise::Noise;
use super::{MAX_SHAPE_SIDES, Shape, ShapeKind};
use crate::HeightMap;

/// The most stretches one line is drawn with.
const MAX_STRETCHES: usize = 128;

/// A shape with its heights read off the land it stands on.
///
/// Two equal ones do the same to every place, which is how
/// [`ShapedLand`](super::ShapedLand) tells what changed.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Placed {
    shape: Shape,
    /// Half the shape's width.
    half: f32,
    line: Vec<[f32; 2]>,
    /// How far along `line` each of its points is (m).
    run: Vec<f32>,
    /// The height the shape aims at, at each point of `line`.
    level: Vec<f32>,
    /// How far its sides run out there: a river's valley opens as its cut
    /// deepens.
    sides: Vec<f32>,
    sea: f32,
    /// What the noise is tied to.
    pin: [f32; 2],
    wander: [Noise; 2],
    spurs: Noise,
    /// How far the outline wanders (m).
    stray: f32,
    /// The box it can touch, in world coordinates.
    lo: [f32; 2],
    hi: [f32; 2],
}

/// The nearest place on a shape's line.
struct Near {
    distance: f32,
    stretch: usize,
    share: f32,
}

#[inline]
pub(super) fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[inline]
pub(super) fn mix(a: f32, b: f32, share: f32) -> f32 {
    a + (b - a) * share
}

#[inline]
fn apart(a: [f32; 2], b: [f32; 2]) -> f32 {
    let (x, z) = (b[0] - a[0], b[1] - a[1]);
    (x * x + z * z).sqrt()
}

/// The hand's few points as a smooth curve through all of them (Catmull-Rom).
/// `shape` is bounded already.
pub(super) fn curve(shape: &Shape) -> Vec<[f32; 2]> {
    let points = &shape.points;
    // Two points are a straight line, but a river has to look at the land on
    // the way, so it is drawn in stretches all the same.
    if points.len() < 2 || points.len() == 2 && shape.kind != ShapeKind::River {
        return points.clone();
    }
    let long: f32 = points.windows(2).map(|w| apart(w[0], w[1])).sum();
    let step = (shape.width * 0.5 + shape.sides * 0.3)
        .max(4.0)
        .max(long / (MAX_STRETCHES - points.len()) as f32);
    let last = points.len() - 1;
    let mut line = Vec::new();
    for i in 0..last {
        let (a, b) = (points[i.saturating_sub(1)], points[i]);
        let (c, d) = (points[i + 1], points[(i + 2).min(last)]);
        let stretches = ((apart(b, c) / step).ceil() as usize).clamp(1, MAX_STRETCHES);
        for k in 0..stretches {
            let t = k as f32 / stretches as f32;
            line.push([0, 1].map(|j: usize| {
                0.5 * (2.0 * b[j]
                    + (c[j] - a[j]) * t
                    + (2.0 * a[j] - 5.0 * b[j] + 4.0 * c[j] - d[j]) * t * t
                    + (3.0 * b[j] - a[j] - 3.0 * c[j] + d[j]) * t * t * t)
            }));
        }
    }
    line.push(points[last]);
    line
}

impl Placed {
    /// The nearest place of the line to `p`, among `stretches` of it. The
    /// first of two equally near ones, so a shorter list that still holds the
    /// nearest gives the same answer.
    #[inline]
    fn near(&self, p: [f32; 2], stretches: impl Iterator<Item = usize>) -> Near {
        if self.line.len() == 1 {
            return Near {
                distance: apart(self.line[0], p),
                stretch: 0,
                share: 0.0,
            };
        }
        let mut best = Near {
            distance: f32::MAX,
            stretch: 0,
            share: 0.0,
        };
        for stretch in stretches {
            let (square, share) = self.off_stretch(p, stretch);
            if square < best.distance {
                best = Near {
                    distance: square,
                    stretch,
                    share,
                };
            }
        }
        best.distance = best.distance.sqrt();
        best
    }

    /// How far `p` is from a stretch, squared, and how far along it that is.
    #[inline]
    fn off_stretch(&self, p: [f32; 2], stretch: usize) -> (f32, f32) {
        let (a, b) = (self.line[stretch], self.line[stretch + 1]);
        let (vx, vz) = (b[0] - a[0], b[1] - a[1]);
        let long = vx * vx + vz * vz;
        let share = if long > 0.0 {
            (((p[0] - a[0]) * vx + (p[1] - a[1]) * vz) / long).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (x, z) = (p[0] - a[0] - vx * share, p[1] - a[1] - vz * share);
        (x * x + z * z, share)
    }

    fn stretches(&self) -> usize {
        self.line.len().max(2) - 1
    }

    /// Which stretches can be the nearest to any place within `round` of
    /// `middle`, written to `out`; `false` where this shape reaches none.
    pub(super) fn stretches_near(
        &self,
        middle: [f32; 2],
        round: f32,
        out: &mut Vec<usize>,
    ) -> bool {
        // A place, and the place its wandering outline makes of it.
        let round = round + 1.5 * self.stray;
        let nearest = self.near(middle, 0..self.stretches()).distance;
        if nearest > self.reach() + round {
            return false;
        }
        let most = nearest + 2.0 * round + 0.01;
        if self.line.len() == 1 {
            out.push(0);
        } else {
            out.extend(
                (0..self.stretches()).filter(|&i| self.off_stretch(middle, i).0 <= most * most),
            );
        }
        true
    }

    #[inline]
    fn along(values: &[f32], near: &Near) -> f32 {
        if values.len() == 1 {
            values[0]
        } else {
            mix(values[near.stretch], values[near.stretch + 1], near.share)
        }
    }

    /// Whether the outline wanders by moving its middle outward only, never
    /// inward: the kinds somebody stands on or water runs in, which must be as
    /// wide as they were asked to be.
    fn keeps_its_middle(&self) -> bool {
        matches!(
            self.shape.kind,
            ShapeKind::Level | ShapeKind::River | ShapeKind::Ramp
        )
    }

    /// Nothing further than this from the line is touched (m).
    fn reach(&self) -> f32 {
        let sides = self.sides.iter().fold(0.0f32, |a, &b| a.max(b));
        let n = self.shape.weathered;
        if self.keeps_its_middle() {
            self.half * (1.0 + 0.5 * n) + sides * (1.0 + 0.4 * n)
        } else {
            self.half + sides + 1.5 * self.stray
        }
    }

    /// Whether [`place`] would read the same again for `shape`: it is this
    /// shape, and no land it stands on is among what `changed`.
    pub(super) fn is_still(
        &self,
        shape: &Shape,
        sea: f32,
        changed: &[([f32; 2], [f32; 2])],
    ) -> bool {
        self.shape == *shape
            && (shape.kind != ShapeKind::Bay || self.sea == sea)
            && changed
                .iter()
                .all(|(lo, hi)| (0..2).any(|j| hi[j] < self.lo[j] || lo[j] > self.hi[j]))
    }

    /// About how much work it is, in cells of `scale` metres: those it can
    /// touch, a strip along its line, which for a ridge across a land is far
    /// less than the `most` its box holds; and what it read off the land, once through every
    /// shape `before` it that stands in the same place.
    pub(super) fn work(&self, scale: f32, most: usize, before: &[Placed]) -> usize {
        let across = 2.0 * self.reach();
        let strip = (self.run[self.run.len() - 1] + across) * across / (scale * scale);
        let reads = match self.shape.kind {
            ShapeKind::Hill | ShapeKind::Bay => 0,
            _ => 10 * self.line.len(),
        };
        let under = before
            .iter()
            .filter(|other| (0..2).all(|j| other.lo[j] <= self.hi[j] && other.hi[j] >= self.lo[j]))
            .count();
        (strip as usize).min(most) + reads * under
    }

    pub(super) fn bounds(&self) -> ([f32; 2], [f32; 2]) {
        (self.lo, self.hi)
    }

    /// `height` at `p` with this shape laid on it, and how much the weather
    /// may do there. `grain` is the land's own fine relief, which the slopes
    /// of a levelled place keep.
    pub(super) fn lay(
        &self,
        (height, wear): (f32, f32),
        p: [f32; 2],
        grain: f32,
        stretches: impl Iterator<Item = usize>,
    ) -> (f32, f32) {
        if p[0] < self.lo[0] || p[0] > self.hi[0] || p[1] < self.lo[1] || p[1] > self.hi[1] {
            return (height, wear);
        }
        let n = self.shape.weathered;
        // Where `p` is as the shape sees it, whatever its place in the world.
        let own = [p[0] - self.pin[0], p[1] - self.pin[1]];
        if self.keeps_its_middle() {
            let near = self.near(p, stretches);
            let mut sides = Self::along(&self.sides, &near);
            let mut half = self.half;
            if near.distance > half + 1.4 * sides + 0.5 * half {
                return (height, wear);
            }
            if n > 0.0 {
                // Swells seldom come near their ends; twice as much makes an
                // outline nobody drew with a pair of compasses.
                let [wide, far] =
                    [0, 1].map(|i: usize| (self.wander[i].swells(own) * 2.0).clamp(-1.0, 1.0));
                half *= 1.0 + 0.25 * n * (1.0 + wide);
                sides *= 1.0 + 0.4 * n * far;
            }
            let out = (near.distance - half) / sides;
            if out >= 1.0 {
                return (height, wear);
            }
            return match self.shape.kind {
                ShapeKind::River => self.river(height, wear, own, near, half, out),
                _ => self.flat(height, wear, own, near, out, grain),
            };
        }
        let q = if n > 0.0 {
            [
                p[0] + self.stray * self.wander[0].swells(own),
                p[1] + self.stray * self.wander[1].swells(own),
            ]
        } else {
            p
        };
        let near = self.near(q, stretches);
        let out = (near.distance - self.half) / Self::along(&self.sides, &near);
        if out >= 1.0 {
            return (height, wear);
        }
        match self.shape.kind {
            ShapeKind::Hill => self.hill(height, wear, own, near, out),
            ShapeKind::Crater => self.crater(height, wear, own, near, out),
            _ => self.bay(height, wear, near, out),
        }
    }

    fn hill(&self, h: f32, wear: f32, own: [f32; 2], near: Near, out: f32) -> (f32, f32) {
        let (n, up) = (self.shape.weathered, self.shape.height);
        let m = 1.0 - smooth(out);
        if self.line.len() == 1 && n == 0.0 {
            return (h + up * m, wear);
        }
        let mut raise = up * m;
        if self.line.len() > 1 {
            // A ridge is sharper than a hill the more it is weathered, has
            // peaks and saddles along its crest, and its ends run out.
            let sharp = (1.0 - out.clamp(0.0, 1.0)) * m.sqrt();
            raise = up * mix(m, sharp, 0.6 * n);
            if n > 0.0 {
                let along = Self::along(&self.run, &near);
                let left = along.min(self.run[self.run.len() - 1] - along);
                let ends = smooth(left / (self.shape.sides * 1.2) + 0.45);
                let (a, b) = (self.line[near.stretch], self.line[near.stretch + 1]);
                let crest = self.wander[0].swells([
                    mix(a[0], b[0], near.share) - self.pin[0],
                    mix(a[1], b[1], near.share) - self.pin[1],
                ]);
                raise *= mix(1.0, (0.86 + 0.42 * crest) * ends, n);
            }
        }
        // Spurs on the slopes, none at the foot or on the very top. The steeper
        // it is asked to be the more rock shows: a low hill stays a hill.
        let steep = (up.abs() / self.shape.sides * 1.9 - 0.22).clamp(0.0, 0.9);
        if n > 0.0 && steep > 0.0 {
            let spurs = self.spurs.crests(own) - 0.42;
            raise += up * n * steep * spurs * (m * (1.0 - m * 0.75));
        }
        // The rain carries the slopes to the bottom of a hollow and would fill
        // it: its floor stays as deep as it was asked to be.
        let floor = if up < 0.0 { smooth(m * 1.6 - 0.6) } else { 0.0 };
        let worn = n * (0.25 + steep).min(1.0) * (1.0 - floor);
        (h + raise, mix(wear, worn, smooth(m * 3.0)))
    }

    /// A level place and a ramp: the height they aim at, reached over slopes
    /// that keep the land's own grain.
    fn flat(
        &self,
        h: f32,
        wear: f32,
        own: [f32; 2],
        near: Near,
        out: f32,
        grain: f32,
    ) -> (f32, f32) {
        let n = self.shape.weathered;
        let level = Self::along(&self.level, &near);
        if out <= 0.0 {
            // Not a blend that comes to the same: the very number, so that
            // level is level.
            return (level, 0.0);
        }
        let m = 1.0 - smooth(out);
        let mut to = level;
        if n > 0.0 {
            to += grain * n * (1.0 - m);
            if self.shape.kind == ShapeKind::Level {
                let spurs = self.spurs.crests(own) - 0.4;
                to += (level - h).abs().min(30.0) * 2.0 * n * spurs * (1.0 - m) * m;
            }
        }
        (
            mix(h, to, m),
            mix(wear, n * (1.0 - smooth(m * 1.02)), smooth(m * 4.0)),
        )
    }

    fn river(
        &self,
        h: f32,
        wear: f32,
        own: [f32; 2],
        near: Near,
        half: f32,
        out: f32,
    ) -> (f32, f32) {
        let n = self.shape.weathered;
        let bed = Self::along(&self.level, &near);
        if out <= 0.0 {
            // The bed is laid, not cut: where the land lies lower it is filled,
            // or the water would have to climb out of the dip again.
            let across = near.distance / half.max(0.01);
            let deep = 0.25 * self.shape.height.abs();
            return (bed - deep * (1.0 - across * across).max(0.0), 0.0);
        }
        if h < bed {
            // A low bank, down to land lower than the river.
            return (mix(bed, h, smooth(out)), wear);
        }
        // Flat beside the water, then the valley's side, which ends in the land
        // as it is: the land's height over the bed, let in by degrees.
        let ragged = if n > 0.0 {
            (self.spurs.crests(own) - 0.4) * n * 0.35 * out * (1.0 - out)
        } else {
            0.0
        };
        let y = (out + ragged).clamp(0.0, 1.0);
        let to = bed + (h - bed) * mix(y * y, smooth(y), 0.45);
        (
            to,
            mix(wear, n * 0.8 * smooth(out * 2.0), smooth((h - to) * 0.5)),
        )
    }

    fn bay(&self, h: f32, wear: f32, near: Near, out: f32) -> (f32, f32) {
        let n = self.shape.weathered;
        let beside = out.max(0.0);
        let to = if out < 0.0 {
            let half = self.half.max(1.0);
            self.sea - self.shape.height.abs() * smooth((self.half - near.distance) / half)
        } else {
            // A beach, then a slope that ends in the land as it is.
            let rise = mix(0.12 * beside, 1.0, smooth(beside) * beside);
            self.sea + (h - self.sea).max(0.0) * rise
        };
        let cut = (h - to).max(0.0);
        (
            h - cut,
            mix(wear, n * 0.6 * smooth(beside * 2.0), smooth(cut * 0.5)),
        )
    }

    fn crater(&self, h: f32, wear: f32, own: [f32; 2], near: Near, out: f32) -> (f32, f32) {
        let n = self.shape.weathered;
        let deep = self.shape.height.abs();
        let ragged = if n > 0.0 {
            1.0 + 0.9 * n * (self.spurs.crests(own) - 0.4)
        } else {
            1.0
        };
        let rim = deep * 0.3 * ragged;
        let r = near.distance / self.half.max(0.01);
        if r < 1.0 {
            // The bowl's floor is level with the ground it fell on, whatever
            // the slope; toward the rim the land's own slope comes back.
            let floor = Self::along(&self.level, &near) - deep;
            let bowl = floor + (rim + deep) * r * r;
            let k = smooth((1.0 - r) * 3.0);
            (mix(h + rim, bowl, k), mix(wear, n * r, 1.0))
        } else {
            let fall = 1.0 - smooth(out);
            (h + rim * fall / (r * r), mix(wear, n, fall))
        }
    }
}

/// The height of `land` at a place of its own coordinates.
#[inline]
fn under_all(land: &HeightMap, p: [f32; 2]) -> f32 {
    land.get_height_at(p[0], p[1])
}

/// Reads the heights of `shape`, which is bounded already, off `land` with the
/// shapes `before` it on it.
pub(super) fn place(land: &HeightMap, before: &[Placed], shape: Shape, sea: f32) -> Placed {
    let sea = if shape.kind == ShapeKind::Bay {
        sea
    } else {
        0.0
    };
    let half = shape.width * 0.5;
    let n = shape.weathered;
    let cell = land.scale();
    let pin = shape.pin.unwrap_or(shape.points[0]);

    // How long the outline's waves are, and the spurs between them.
    let size = (shape.sides * 1.6 + half * 0.7).max(8.0);
    let stray = (shape.sides * 0.42 + half * 0.16).min(shape.sides * 0.8) * n;
    let wander = [
        Noise::new(size, cell, 3, shape.seed),
        Noise::new(size, cell, 3, shape.seed ^ 0x55AA_55AA),
    ];
    let share = if shape.kind == ShapeKind::Crater {
        3.0
    } else {
        1.6
    };
    let spurs = Noise::new(size / share, cell, 5, shape.seed ^ 0x3131_3131);

    let under = |p: [f32; 2]| {
        before
            .iter()
            .fold((under_all(land, p), 0.0), |at, shape| {
                shape.lay(at, p, 0.0, 0..shape.stretches())
            })
            .0
    };
    // The ground under a place is its middle and eight round it, so that one
    // pit says nothing.
    let ground = |p: [f32; 2], round: f32| {
        let k = round * 0.7;
        let ring = [
            [round, 0.0],
            [-round, 0.0],
            [0.0, round],
            [0.0, -round],
            [k, k],
            [-k, k],
            [k, -k],
            [-k, -k],
        ];
        let sum: f32 = ring.iter().map(|o| under([p[0] + o[0], p[1] + o[1]])).sum();
        (under(p) + sum) / 9.0
    };

    let mut line = curve(&shape);
    if shape.kind == ShapeKind::River && n > 0.0 {
        // A river is never quite straight, but it keeps to where it was led:
        // the points stay in its water.
        for p in &mut line {
            let own = [p[0] - pin[0], p[1] - pin[1]];
            let by = 0.8 * n * half;
            let off = [wander[0].swells(own), wander[1].swells(own)];
            *p = [p[0] + by * off[0], p[1] + by * off[1]];
        }
    }
    let mut run = vec![0.0f32];
    for w in line.windows(2) {
        run.push(run[run.len() - 1] + apart(w[0], w[1]));
    }
    let mut sides = vec![shape.sides; line.len()];
    let level = match shape.kind {
        ShapeKind::Hill | ShapeKind::Bay => vec![0.0; line.len()],
        ShapeKind::Level => {
            let sum: f32 = line.iter().map(|&p| ground(p, half * 0.6)).sum();
            vec![sum / line.len() as f32 + shape.height; line.len()]
        }
        ShapeKind::Crater => line.iter().map(|&p| ground(p, half * 0.6)).collect(),
        ShapeKind::Ramp => {
            let (from, to) = (under(line[0]), under(line[line.len() - 1]));
            let long = run[run.len() - 1].max(0.01);
            run.iter()
                .map(|along| mix(from, to, along / long))
                .collect()
        }
        ShapeKind::River => {
            // The sea stands over its floor: a river ends in it, not under it.
            let mut bed: Vec<f32> = line.iter().map(|&p| ground(p, half.max(cell))).collect();
            if bed[0] < bed[bed.len() - 1] {
                line.reverse();
                bed.reverse();
                let long = run[run.len() - 1];
                run = run.iter().rev().map(|along| long - along).collect();
            }
            downhill(&mut bed, &run);
            let deep = shape.height.abs();
            // A deep cut opens wide, about three across for one down, evened
            // out along the river.
            for (i, side) in sides.iter_mut().enumerate() {
                let cut = under(line[i]) - (bed[i] - 0.75 * deep);
                *side = side.max(3.0 * cut).min(MAX_SHAPE_SIDES);
            }
            for _ in 0..4 {
                let was = sides.clone();
                for i in 1..sides.len() - 1 {
                    sides[i] = (was[i - 1] + was[i] + was[i + 1]) / 3.0;
                }
            }
            bed.iter().map(|b| b - 0.75 * deep).collect()
        }
    };
    let mut placed = Placed {
        half,
        line,
        run,
        level,
        sides,
        sea,
        pin,
        wander,
        spurs,
        stray,
        shape,
        lo: [f32::MAX; 2],
        hi: [f32::MIN; 2],
    };
    // A river without a width still looks a cell to either side.
    let reach = placed.reach().max(cell) + 0.01;
    for p in &placed.line {
        placed.lo = [0, 1].map(|j: usize| placed.lo[j].min(p[j] - reach));
        placed.hi = [0, 1].map(|j: usize| placed.hi[j].max(p[j] + reach));
    }
    placed
}

/// Makes `bed` fall all the way along `run`: never above what it was, and
/// without steps.
fn downhill(bed: &mut [f32], run: &[f32]) {
    for i in 1..bed.len() {
        bed[i] = bed[i].min(bed[i - 1] - 0.002 * (run[i] - run[i - 1]));
    }
    // Each point between its neighbours' middle and itself still falls.
    for _ in 0..6 {
        for i in 1..bed.len().max(1) - 1 {
            bed[i] = bed[i].min((bed[i - 1] + bed[i + 1]) * 0.5);
        }
    }
    for i in 1..bed.len() {
        bed[i] = bed[i].min(bed[i - 1]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bed_only_falls_whatever_the_land_does() {
        let run: Vec<f32> = (0..40).map(|i| i as f32 * 5.0).collect();
        let mut bed: Vec<f32> = run
            .iter()
            .enumerate()
            .map(|(i, r)| 40.0 - r * 0.1 + if i % 7 == 3 { 12.0 } else { (i % 3) as f32 })
            .collect();
        let was = bed.clone();
        downhill(&mut bed, &run);
        assert!(bed.windows(2).all(|w| w[1] <= w[0]));
        assert!(bed.iter().zip(&was).all(|(b, w)| b <= w));
    }

    /// The short list of stretches a block of cells is worked out with gives
    /// what the whole line gives.
    #[test]
    fn a_few_stretches_are_as_good_as_all_of_them() {
        let land = HeightMap::new(65, 65, 2.0);
        let points: Vec<[f32; 2]> = (0..20)
            .map(|i| [20.0 + (i % 5) as f32 * 22.0, 10.0 + i as f32 * 5.0])
            .collect();
        for kind in [ShapeKind::Hill, ShapeKind::River, ShapeKind::Ramp] {
            let shape = Shape::new(kind, points.clone());
            let placed = place(&land, &[], shape.bounded().unwrap(), 0.0);
            for block in 0..256 {
                let middle = [
                    (block % 16) as f32 * 8.0 + 4.0,
                    (block / 16) as f32 * 8.0 + 4.0,
                ];
                let mut some = Vec::new();
                let met = placed.stretches_near(middle, 6.0, &mut some);
                for i in 0..16 {
                    let p = [
                        middle[0] - 4.0 + (i % 4) as f32 * 2.0,
                        middle[1] - 4.0 + (i / 4) as f32 * 2.0,
                    ];
                    let all = placed.lay((3.0, 0.0), p, 0.0, 0..placed.stretches());
                    let few = if met {
                        placed.lay((3.0, 0.0), p, 0.0, some.iter().copied())
                    } else {
                        (3.0, 0.0)
                    };
                    assert_eq!(all, few, "{kind:?} at {p:?}");
                }
            }
        }
    }
}
