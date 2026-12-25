//! A land with shapes on it, kept up to date piece by piece.

use super::placed::{self, Placed};
use super::weather::{self, Tile};
use super::{MAX_SHAPES, Shape};
use crate::HeightMap;

/// A piece of a heightmap: the cells from `x0` up to but not including `x1`,
/// and `z0` to `z1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellRect {
    pub x0: usize,
    pub z0: usize,
    pub x1: usize,
    pub z1: usize,
}

impl CellRect {
    /// How many cells it holds.
    pub fn cells(self) -> usize {
        (self.x1 - self.x0) * (self.z1 - self.z0)
    }

    /// Whether the cell `(x, z)` is one of them.
    pub fn contains(self, x: usize, z: usize) -> bool {
        (self.x0..self.x1).contains(&x) && (self.z0..self.z1).contains(&z)
    }

    /// The smallest piece that holds both.
    pub fn join(self, other: Self) -> Self {
        Self {
            x0: self.x0.min(other.x0),
            z0: self.z0.min(other.z0),
            x1: self.x1.max(other.x1),
            z1: self.z1.max(other.z1),
        }
    }

    /// `by` cells more on every side, within a map of `width` by `height`.
    pub(super) fn grow(self, by: usize, width: usize, height: usize) -> Self {
        Self {
            x0: self.x0.saturating_sub(by),
            z0: self.z0.saturating_sub(by),
            x1: (self.x1 + by).min(width),
            z1: (self.z1 + by).min(height),
        }
    }

    pub(super) fn meets(self, other: Self) -> bool {
        self.x0 < other.x1 && other.x0 < self.x1 && self.z0 < other.z1 && other.z0 < self.z1
    }
}

/// How far round a cell its fine relief is measured (cells).
const GRAIN: usize = 6;
/// Shapes are worked out in blocks this wide (cells): a block no shape comes
/// near is the land's own, and one that a long line comes near looks at the
/// few stretches of it that count.
const BLOCK: usize = 8;

/// How much all the shapes on a map of `cells` may be to work out, in cells,
/// one shape counted after the other: twelve times over all of it, or thirty
/// ridges from one end of it to the other. No hand comes near it. It is there
/// for a list written to keep a machine busy, each shape as wide as the world,
/// which ends where it runs out.
fn most_work(cells: usize) -> usize {
    cells.saturating_mul(12).max(4_000_000)
}

/// A generated land with [`Shape`]s laid on it: see the [module docs](super).
///
/// It keeps the generated land, so laying another list never builds that
/// again, and what it laid last, so only the difference is worked out.
#[derive(Clone, Debug)]
pub struct ShapedLand {
    generated: HeightMap,
    /// Its fine relief, which the slopes of a level place keep.
    grain: Vec<f32>,
    placed: Vec<Placed>,
    /// The shapes laid, before any weather, and how much of it each cell takes.
    pub(super) formed: Vec<f32>,
    pub(super) wear: Vec<f32>,
    /// What the rain of each tile moved, where it rained.
    tiles: Vec<Option<Tile>>,
    /// What was laid without its weather since it last rained.
    dry: Option<CellRect>,
    land: HeightMap,
}

impl ShapedLand {
    /// `generated` with nothing laid on it yet.
    pub fn new(generated: HeightMap) -> Self {
        let cells = generated.data().len();
        let tiles =
            weather::tiles_across(generated.width()) * weather::tiles_across(generated.height());
        Self {
            grain: grain(&generated),
            placed: Vec::new(),
            formed: generated.data().to_vec(),
            wear: vec![0.0; cells],
            tiles: vec![None; tiles],
            dry: None,
            land: generated.clone(),
            generated,
        }
    }

    /// The land with its shapes.
    pub fn land(&self) -> &HeightMap {
        &self.land
    }

    /// The land as it was generated.
    pub fn generated(&self) -> &HeightMap {
        &self.generated
    }

    /// The land with its shapes, for whoever will not lay any more.
    pub fn into_land(self) -> HeightMap {
        self.land
    }

    /// Lay `shapes`, all of them, in this order, in place of what was laid
    /// before. `sea` is the height of the water a [`Bay`](super::ShapeKind::Bay)
    /// is sunk under, in the heightmap's own heights.
    ///
    /// Says which piece of [`Self::land`] was worked out again, `None` where
    /// nothing was: outside it every height is what it was.
    pub fn lay(&mut self, shapes: &[Shape], sea: f32) -> Option<CellRect> {
        let touched = self.form_changes(shapes, sea);
        let dry = self.dry.take();
        let touched = match (touched, dry) {
            (Some(a), Some(b)) => a.join(b),
            (a, b) => a.or(b)?,
        };
        Some(self.weather(touched))
    }

    /// [`Self::lay`] as the shapes are drawn, without the rain and the sliding:
    /// a few times faster, for a shape that follows somebody's hand. The next
    /// [`Self::lay`] makes up for it, and gives what it would have given.
    pub fn lay_dry(&mut self, shapes: &[Shape], sea: f32) -> Option<CellRect> {
        let touched = self.form_changes(shapes, sea)?;
        let width = self.generated.width();
        let land = self.land.data_mut();
        for z in touched.z0..touched.z1 {
            let row = z * width + touched.x0..z * width + touched.x1;
            land[row.clone()].copy_from_slice(&self.formed[row]);
        }
        self.dry = Some(self.dry.map_or(touched, |dry| dry.join(touched)));
        Some(touched)
    }

    /// Reads the shapes off the land and forms what differs from the last
    /// time. What it touched, before any weather.
    fn form_changes(&mut self, shapes: &[Shape], sea: f32) -> Option<CellRect> {
        let sea = if sea.is_finite() { sea } else { 0.0 };
        let mut next: Vec<Placed> = Vec::with_capacity(shapes.len().min(MAX_SHAPES));
        let mut left = most_work(self.formed.len());
        // Reading a shape's heights off the land is half the work of moving
        // another one far away, so what stands where nothing before it changed
        // keeps what it read: `changed` is where the two lists differ so far.
        let mut changed: Vec<([f32; 2], [f32; 2])> = Vec::new();
        for shape in shapes.iter().take(MAX_SHAPES) {
            let Some(shape) = shape.bounded() else {
                continue;
            };
            let was = self.placed.get(next.len());
            let kept = was.filter(|was| was.is_still(&shape, sea, &changed));
            let placed = match kept {
                Some(was) => was.clone(),
                None => placed::place(&self.generated, &next, shape, sea),
            };
            if was != Some(&placed) {
                changed.push(placed.bounds());
                changed.extend(was.map(Placed::bounds));
            }
            // Off the map it does nothing, and nothing is read off it.
            let Some(cells) = self.cells(&placed) else {
                continue;
            };
            let work = placed.work(self.generated.scale(), cells.cells(), &next);
            let Some(rest) = left.checked_sub(work) else {
                break;
            };
            left = rest;
            next.push(placed);
        }
        // What is the same at both ends of the two lists is laid as it was;
        // what lies between was taken off or is laid new.
        let was = std::mem::replace(&mut self.placed, next);
        let now = &self.placed;
        let head = was.iter().zip(now).take_while(|(a, b)| a == b).count();
        let tail = was[head..]
            .iter()
            .rev()
            .zip(now[head..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let touched = was[head..was.len() - tail]
            .iter()
            .chain(&now[head..now.len() - tail])
            .filter_map(|placed| self.cells(placed))
            .reduce(CellRect::join)?;
        self.form(touched);
        Some(touched)
    }

    /// The cells a shape can touch, `None` where it lies off the map.
    fn cells(&self, placed: &Placed) -> Option<CellRect> {
        let scale = self.generated.scale();
        let (lo, hi) = placed.bounds();
        let span = |lo: f32, hi: f32, cells: usize| {
            let last = (cells - 1) as f32;
            let (from, to) = ((lo / scale).floor(), (hi / scale).ceil());
            (to >= 0.0 && from <= last).then(|| (from.max(0.0) as usize, to.min(last) as usize + 1))
        };
        let (x0, x1) = span(lo[0], hi[0], self.generated.width())?;
        let (z0, z1) = span(lo[1], hi[1], self.generated.height())?;
        Some(CellRect { x0, z0, x1, z1 })
    }

    /// Works `rect` of the formed land out, from the generated land up.
    fn form(&mut self, rect: CellRect) {
        let width = self.generated.width();
        let scale = self.generated.scale();
        let here: Vec<(CellRect, &Placed)> = self
            .placed
            .iter()
            .filter_map(|placed| Some((self.cells(placed)?, placed)))
            .filter(|(cells, _)| cells.meets(rect))
            .collect();
        // From a block's middle to its furthest cell (m).
        let round = scale * BLOCK as f32 * 0.75;
        // The shapes that come near the block, and which stretches of each.
        let mut near: Vec<(&Placed, std::ops::Range<usize>)> = Vec::new();
        let mut stretches: Vec<usize> = Vec::new();
        for z0 in (rect.z0..rect.z1).step_by(BLOCK) {
            for x0 in (rect.x0..rect.x1).step_by(BLOCK) {
                let block = CellRect {
                    x0,
                    z0,
                    x1: (x0 + BLOCK).min(rect.x1),
                    z1: (z0 + BLOCK).min(rect.z1),
                };
                let middle = [
                    (x0 as f32 + BLOCK as f32 * 0.5) * scale,
                    (z0 as f32 + BLOCK as f32 * 0.5) * scale,
                ];
                near.clear();
                stretches.clear();
                for (cells, placed) in &here {
                    let from = stretches.len();
                    if cells.meets(block) && placed.stretches_near(middle, round, &mut stretches) {
                        near.push((placed, from..stretches.len()));
                    }
                }
                for z in block.z0..block.z1 {
                    for x in block.x0..block.x1 {
                        let cell = z * width + x;
                        let p = [x as f32 * scale, z as f32 * scale];
                        let mut at = (self.generated.data()[cell], 0.0);
                        for (placed, some) in &near {
                            let some = stretches[some.clone()].iter().copied();
                            at = placed.lay(at, p, self.grain[cell], some);
                        }
                        (self.formed[cell], self.wear[cell]) = at;
                    }
                }
            }
        }
    }

    /// Lets the weather over what `touched` can have changed.
    fn weather(&mut self, touched: CellRect) -> CellRect {
        let (width, height) = (self.generated.width(), self.generated.height());
        let sky = weather::Sky {
            formed: &self.formed,
            wear: &self.wear,
            width,
            height,
            scale: self.generated.scale(),
        };
        let out = sky.rain_on(touched, &mut self.tiles);
        let worn = sky.worn(out, &self.tiles);
        let land = self.land.data_mut();
        for (z, row) in (out.z0..out.z1).zip(worn.chunks_exact(out.x1 - out.x0)) {
            land[z * width + out.x0..z * width + out.x1].copy_from_slice(row);
        }
        out
    }
}

/// `generated` with `shapes` laid on it, for whoever does it once: see
/// [`ShapedLand::lay`].
pub fn shape_land(generated: HeightMap, shapes: &[Shape], sea: f32) -> HeightMap {
    if shapes.iter().all(|shape| shape.bounded().is_none()) {
        return generated;
    }
    let mut shaped = ShapedLand::new(generated);
    shaped.lay(shapes, sea);
    shaped.into_land()
}

/// The land's fine relief: itself less a blur of itself.
fn grain(land: &HeightMap) -> Vec<f32> {
    let (width, height) = (land.width(), land.height());
    let mut blurred = land.data().to_vec();
    let mut line = Vec::new();
    // Two boxes one after the other are near enough a round blur.
    for _ in 0..2 {
        for z in 0..height {
            blur_line(&mut blurred, z * width, 1, width, &mut line);
        }
        for x in 0..width {
            blur_line(&mut blurred, x, width, height, &mut line);
        }
    }
    land.data()
        .iter()
        .zip(&blurred)
        .map(|(height, blur)| height - blur)
        .collect()
}

/// Each of `count` values from `start`, `step` apart, becomes the mean of
/// those within [`GRAIN`] of it. `line` is only room to work in.
fn blur_line(values: &mut [f32], start: usize, step: usize, count: usize, line: &mut Vec<f32>) {
    line.clear();
    line.extend((0..count).map(|i| values[start + i * step]));
    let mut sum: f64 = line[..=GRAIN.min(count - 1)]
        .iter()
        .map(|&v| v as f64)
        .sum();
    for i in 0..count {
        let (lo, hi) = (i.saturating_sub(GRAIN), (i + GRAIN).min(count - 1));
        values[start + i * step] = (sum / (hi - lo + 1) as f64) as f32;
        if i + GRAIN + 1 < count {
            sum += line[i + GRAIN + 1] as f64;
        }
        if i >= GRAIN {
            sum -= line[i - GRAIN] as f64;
        }
    }
}
