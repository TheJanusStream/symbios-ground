//! Shapes laid over a land by hand: a hill, a ridge, a river, a level place.
//!
//! A generated land is a seed and a few numbers, and nobody can say "a hill
//! *here*" with a seed. This module adds that. A [`Shape`] is a few numbers of
//! its own - what it is, where, how wide, how high - and a list of them is laid
//! over a finished [`HeightMap`], in the list's order, whatever made that land.
//! The shapes stay numbers: move one, take one away, change the seed under
//! them, and the land is worked out again.
//!
//! ```
//! use symbios_ground::{FbmNoise, HeightMap, Shape, ShapeKind, ShapedLand, TerrainGenerator};
//!
//! let mut land = HeightMap::new(129, 129, 2.0);
//! FbmNoise::new(7).generate(&mut land);
//!
//! // A hill: one point, 30 m high, its slopes running out over 60 m.
//! let mut hill = Shape::new(ShapeKind::Hill, vec![[90.0, 90.0]]);
//! hill.height = 30.0;
//! hill.sides = 60.0;
//! // A level place on its shoulder, for a house.
//! let place = Shape::new(ShapeKind::Level, vec![[120.0, 110.0]]);
//!
//! let mut shaped = ShapedLand::new(land);
//! let changed = shaped.lay(&[hill.clone(), place.clone()], 0.0);
//! assert!(changed.is_some());
//!
//! // Move the hill: only the piece of land it touched is worked out again.
//! hill.move_by([10.0, 0.0]);
//! let changed = shaped.lay(&[hill, place], 0.0).unwrap();
//! assert!(changed.cells() < 129 * 129);
//! let height = shaped.land().get_height_at(100.0, 90.0);
//! # let _ = height;
//! ```
//!
//! # What holds
//!
//! * **Heights are said relative to the land beneath** - the generated land
//!   with the shapes before this one on it. A hill of 20 m is 20 m higher than
//!   whatever is there, so a new seed carries it along.
//! * **Ground no shape reaches is the generated land's, to the last bit**, and
//!   an empty list is no change at all.
//! * **A change costs what it touches.** [`ShapedLand::lay`] works out the
//!   difference to what it laid last, redoes that piece and says which
//!   ([`CellRect`]); the result is bit for bit what laying everything on a
//!   fresh [`ShapedLand`] gives.
//! * **The same bits on every machine**, like the rest of this crate: integer
//!   hashing, `+ - * /` and `sqrt`, nothing a platform's own `libm` decides.
//! * **Nothing here panics or runs away on silly numbers.** Every shape is
//!   bounded before it is used ([`Shape::bounded`]), no more than
//!   [`MAX_SHAPES`] are laid, and a list whose shapes together cover the whole
//!   land more than about twelve times over ends there.
//!
//! # Weathered
//!
//! A shape plainly added to a land looks like a thumb pressed into clay.
//! [`Shape::weathered`] says how much nature may do to it, from 0 (as drawn) to
//! 1: its outline wanders, steep slopes break into spurs, and at the end a
//! short rain and a little sliding run over the slopes the shapes made - there
//! and nowhere else. A low hill stays soft; a level place stays level.

mod land;
mod noise;
mod placed;
mod weather;

pub use land::{CellRect, ShapedLand, shape_land};

#[cfg(doc)]
use crate::HeightMap;
use serde::{Deserialize, Serialize};

/// The most shapes one land takes; any after these are not laid.
pub const MAX_SHAPES: usize = 256;
/// The most points one shape takes; any after these are not read.
pub const MAX_SHAPE_POINTS: usize = 64;
/// The widest a shape's middle may be, side to side (m).
pub const MAX_SHAPE_WIDTH: f32 = 1_000.0;
/// The furthest a shape's sides may run out (m).
pub const MAX_SHAPE_SIDES: f32 = 500.0;
/// The most a shape may raise or cut the land (m).
pub const MAX_SHAPE_HEIGHT: f32 = 500.0;

/// What a [`Shape`] makes of the land.
///
/// Open for more: match with a `_` arm.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ShapeKind {
    /// Raises the land by [`Shape::height`]. One point makes a hill, several a
    /// **ridge** along the line through them, and a height below nought pulls
    /// the land down: a **hollow**, or a valley.
    Hill,
    /// A level place: flat, as high as the ground under it is on average, plus
    /// [`Shape::height`]. Its top is truly flat, at least [`Shape::width`]
    /// across, whatever the weather does to its slopes.
    Level,
    /// A river bed along the line, [`Shape::height`] deep. It finds downhill by
    /// itself: it runs from the line's higher end to its lower and never
    /// uphill in between, cutting through what stands in the way. A deep cut
    /// opens into a wide valley.
    River,
    /// An even way between the ground at the line's first point and the ground
    /// at its last, [`Shape::width`] across. It reads no height.
    Ramp,
    /// Land sunk under the sea, [`Shape::height`] deep in the middle, with a
    /// beach where it meets the land.
    Bay,
    /// A bowl [`Shape::height`] deep with a rim about a third as high, as
    /// something falling from the sky leaves it.
    Crater,
}

/// One shape on the land: see the [module docs](self).
///
/// Made with [`Shape::new`], which picks sizes that suit the kind; every field
/// can then be set.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Shape {
    pub kind: ShapeKind,
    /// Where it lies, in the heightmap's own world coordinates (m), `[x, z]`:
    /// the ones [`HeightMap::get_height_at`] takes. One point is a round shape,
    /// several are a line, which runs as a smooth curve through all of them.
    pub points: Vec<[f32; 2]>,
    /// How wide its middle is, from side to side (m): a hill's rounded top, a
    /// river's bed, a level place's flat.
    pub width: f32,
    /// How far its sides run out beyond that before the land is its own
    /// again (m).
    pub sides: f32,
    /// How high or how deep (m). For a river, a bay and a crater the sign says
    /// nothing: 3 and -3 are both three metres deep.
    pub height: f32,
    /// 0 as drawn, 1 as weather would have it.
    #[serde(default = "fully")]
    pub weathered: f32,
    /// What its crags and spurs are drawn from. Its own, so that changing
    /// anything else - the list, its place, its size - leaves them be.
    #[serde(default)]
    pub seed: u32,
    /// The place its crags are tied to, where that is not its first point.
    ///
    /// [`Shape::move_by`] takes it along. Whoever moves the first point of a
    /// line *alone* sets it to where that point was, and the crags along the
    /// rest of the line stay as they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<[f32; 2]>,
}

fn fully() -> f32 {
    1.0
}

/// `value` within `lo..=hi`, and `other` where it is not a number at all.
fn within(value: f32, lo: f32, hi: f32, other: f32) -> f32 {
    if value.is_nan() {
        other
    } else {
        value.clamp(lo, hi)
    }
}

impl Shape {
    /// A shape of `kind` at `points`, fully weathered, in a size that suits it.
    pub fn new(kind: ShapeKind, points: Vec<[f32; 2]>) -> Self {
        let (width, sides, height) = match kind {
            ShapeKind::Hill => (12.0, 50.0, 18.0),
            ShapeKind::Level => (30.0, 18.0, 0.0),
            ShapeKind::River => (8.0, 14.0, 2.0),
            ShapeKind::Ramp => (5.0, 10.0, 0.0),
            ShapeKind::Bay => (80.0, 50.0, 6.0),
            ShapeKind::Crater => (50.0, 35.0, 12.0),
        };
        Self {
            kind,
            points,
            width,
            sides,
            height,
            weathered: 1.0,
            seed: 0,
            pin: None,
        }
    }

    /// Moves all of it by `by` (m), crags included.
    pub fn move_by(&mut self, by: [f32; 2]) {
        for point in self.points.iter_mut().chain(&mut self.pin) {
            point[0] += by[0];
            point[1] += by[1];
        }
    }

    /// This shape as it is laid: its numbers within their limits, points that
    /// are no place left out. `None` where no point is left, or where it
    /// would change nothing.
    ///
    /// [`ShapedLand::lay`] does this itself; it is here for whoever keeps
    /// shapes and wants to keep only what will be drawn.
    pub fn bounded(&self) -> Option<Self> {
        const FAR: f32 = 100_000.0;
        let mut points: Vec<[f32; 2]> = Vec::with_capacity(self.points.len().min(MAX_SHAPE_POINTS));
        for point in self.points.iter().take(MAX_SHAPE_POINTS) {
            if point.iter().any(|v| !v.is_finite()) {
                continue;
            }
            let point = point.map(|v| v.clamp(-FAR, FAR));
            // Two clicks on one spot are one point.
            let apart = |last: &[f32; 2]| {
                (last[0] - point[0]).abs() > 0.05 || (last[1] - point[1]).abs() > 0.05
            };
            if points.last().is_none_or(apart) {
                points.push(point);
            }
        }
        let height = within(self.height, -MAX_SHAPE_HEIGHT, MAX_SHAPE_HEIGHT, 0.0);
        let nothing = match self.kind {
            ShapeKind::Hill | ShapeKind::Crater => height == 0.0,
            // A way from one place to the same place.
            ShapeKind::Ramp => points.len() < 2,
            ShapeKind::Level | ShapeKind::River | ShapeKind::Bay => false,
        };
        if points.is_empty() || nothing {
            return None;
        }
        Some(Self {
            kind: self.kind,
            points,
            width: within(self.width, 0.0, MAX_SHAPE_WIDTH, 0.0),
            // Slopes a little steeper than any heap stands are the least.
            sides: within(self.sides, 1.0, MAX_SHAPE_SIDES, 1.0),
            height,
            weathered: within(self.weathered, 0.0, 1.0, 0.0),
            seed: self.seed,
            pin: self.pin.filter(|pin| pin.iter().all(|v| v.is_finite())),
        })
    }

    /// The line it runs along: the smooth curve through its points, or its one
    /// point. What a tool draws before the land is worked out.
    pub fn line(&self) -> Vec<[f32; 2]> {
        self.bounded()
            .map(|shape| placed::curve(&shape))
            .unwrap_or_default()
    }
}
