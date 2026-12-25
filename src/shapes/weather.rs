//! A little rain and a little sliding, over the slopes the shapes made and
//! nowhere else.
//!
//! The generator's own erosion runs over the whole land, one droplet after the
//! other, so a hill anywhere changes everything everywhere. This runs in
//! tiles: every tile rains on its own copy of the formed land and says what it
//! moved, so no tile knows of another and a piece of land redone by itself is
//! the land built anew.

use super::land::CellRect;
use super::placed::mix;

/// Droplets are let go from a tile this wide (cells) ...
const TILE: usize = 32;
/// ... and run no further than this beyond it.
const RUN: usize = 40;
/// How often the slopes slide; no cell looks further than this for it.
const SLIDES: usize = 6;
/// Below this a cell sheds no droplet.
const DRY: f32 = 0.05;
/// The slope scree holds at.
const SCREE: f32 = 0.85;

/// How many tiles a map of `cells` takes.
pub(super) fn tiles_across(cells: usize) -> usize {
    cells.div_ceil(TILE)
}

/// What the rain of one tile moved (m), over the piece it can reach.
#[derive(Clone, Debug)]
pub(super) struct Tile {
    rect: CellRect,
    moved: Vec<f32>,
}

/// The formed land and where it wears, as the weather sees them.
pub(super) struct Sky<'a> {
    pub formed: &'a [f32],
    pub wear: &'a [f32],
    pub width: usize,
    pub height: usize,
    pub scale: f32,
}

impl Sky<'_> {
    /// Rains anew on every tile that `touched` can have changed, and says
    /// which cells may now be different.
    pub(super) fn rain_on(&self, touched: CellRect, tiles: &mut [Option<Tile>]) -> CellRect {
        let across = tiles_across(self.width);
        let near = touched.grow(RUN, self.width, self.height);
        for z in near.z0 / TILE..tiles_across(near.z1) {
            for x in near.x0 / TILE..tiles_across(near.x1) {
                tiles[z * across + x] = self.rain(x, z);
            }
        }
        // As far as a droplet and the sliding after it get - but where nothing
        // wears they move nothing, so past `touched` only the worn cells count.
        let far = near.grow(TILE + RUN + SLIDES, self.width, self.height);
        let mut out = touched;
        for z in far.z0..far.z1 {
            let row = &self.wear[z * self.width + far.x0..z * self.width + far.x1];
            let Some(first) = row.iter().position(|&w| w > 0.0) else {
                continue;
            };
            let last = row.iter().rposition(|&w| w > 0.0).unwrap_or(first);
            out = out.join(CellRect {
                x0: far.x0 + first,
                z0: z,
                x1: far.x0 + last + 1,
                z1: z + 1,
            });
        }
        out
    }

    /// The land of `out` after all the rain that reaches it and the sliding,
    /// row by row.
    pub(super) fn worn(&self, out: CellRect, tiles: &[Option<Tile>]) -> Vec<f32> {
        // Sliding looks at the cells round it, so it needs a border that is
        // given up afterwards.
        let all = out.grow(SLIDES, self.width, self.height);
        let across = all.x1 - all.x0;
        let mut land = self.copy(all);
        for tile in tiles.iter().flatten().filter(|t| t.rect.meets(all)) {
            let (from, wide) = (tile.rect, tile.rect.x1 - tile.rect.x0);
            for z in from.z0.max(all.z0)..from.z1.min(all.z1) {
                for x in from.x0.max(all.x0)..from.x1.min(all.x1) {
                    // Where nothing wears not even a nought is added.
                    let wear = self.wear[z * self.width + x];
                    if wear > 0.0 {
                        let moved = tile.moved[(z - from.z0) * wide + x - from.x0];
                        land[(z - all.z0) * across + x - all.x0] += moved * wear;
                    }
                }
            }
        }
        self.slide(&mut land, all);
        let mut inner = Vec::with_capacity(out.cells());
        for z in out.z0..out.z1 {
            let row = (z - all.z0) * across;
            inner.extend_from_slice(&land[row + out.x0 - all.x0..row + out.x1 - all.x0]);
        }
        inner
    }

    fn copy(&self, rect: CellRect) -> Vec<f32> {
        let mut land = Vec::with_capacity(rect.cells());
        for z in rect.z0..rect.z1 {
            land.extend_from_slice(
                &self.formed[z * self.width + rect.x0..z * self.width + rect.x1],
            );
        }
        land
    }

    /// Droplets let go from one tile over the formed land: what they carried
    /// off and laid down. `None` where nothing there wears.
    fn rain(&self, tile_x: usize, tile_z: usize) -> Option<Tile> {
        let own = CellRect {
            x0: tile_x * TILE,
            z0: tile_z * TILE,
            x1: ((tile_x + 1) * TILE).min(self.width),
            z1: ((tile_z + 1) * TILE).min(self.height),
        };
        let wears = |z: usize| {
            let row = z * self.width;
            self.wear[row + own.x0..row + own.x1]
                .iter()
                .any(|&w| w >= DRY)
        };
        if !(own.z0..own.z1).any(wears) {
            return None;
        }
        let rect = own.grow(RUN, self.width, self.height);
        let across = rect.x1 - rect.x0;
        let mut land = self.copy(rect);
        // Its own dice, thrown by its place: the same whatever the map's size.
        let mut dice = (tile_x as u32).wrapping_mul(0x9E37_79B1)
            ^ (tile_z as u32).wrapping_mul(0x85EB_CA77)
            ^ 0x5EED_1A2D;
        let mut roll = || {
            dice = dice.wrapping_add(0x9E37_79B9);
            let mut h = dice;
            h = (h ^ (h >> 16)).wrapping_mul(0x21F0_AAAD);
            h = (h ^ (h >> 15)).wrapping_mul(0x735A_2D97);
            ((h ^ (h >> 15)) >> 8) as f32 / 16_777_216.0
        };
        for _ in 0..own.cells() * 2 / 3 {
            let x = roll() * (own.x1 - own.x0) as f32;
            let z = roll() * (own.z1 - own.z0) as f32;
            let cell = (
                (own.x0 + x as usize).min(own.x1 - 1),
                (own.z0 + z as usize).min(own.z1 - 1),
            );
            if self.wear[cell.1 * self.width + cell.0] >= DRY {
                let start = [(own.x0 - rect.x0) as f32 + x, (own.z0 - rect.z0) as f32 + z];
                self.droplet(&mut land, across, start);
            }
        }
        for (z, row) in (rect.z0..rect.z1).zip(land.chunks_exact_mut(across)) {
            let was = &self.formed[z * self.width + rect.x0..z * self.width + rect.x1];
            for (now, was) in row.iter_mut().zip(was) {
                *now -= was;
            }
        }
        Some(Tile { rect, moved: land })
    }

    /// One droplet from `start`, in cells of `land`, which is `across` wide.
    fn droplet(&self, land: &mut [f32], across: usize, [mut x, mut z]: [f32; 2]) {
        let down = land.len() / across;
        let (mut dx, mut dz) = (0.0f32, 0.0f32);
        let (mut speed, mut water, mut load) = (1.0f32, 1.0f32, 0.0f32);
        for _ in 0..RUN - 3 {
            let (ix, iz) = (x as usize, z as usize);
            if ix < 1 || iz < 1 || ix + 2 >= across || iz + 2 >= down {
                return;
            }
            let (fx, fz) = (x - ix as f32, z - iz as f32);
            let k = iz * across + ix;
            let corners = |k: usize| (land[k], land[k + 1], land[k + across], land[k + across + 1]);
            let (a, b, c, d) = corners(k);
            let here = mix(mix(a, b, fx), mix(c, d, fx), fz);
            dx = dx * 0.3 - mix(b - a, d - c, fz) * 0.7;
            dz = dz * 0.3 - mix(c - a, d - b, fx) * 0.7;
            let long = (dx * dx + dz * dz).sqrt();
            // Also what no comparison is true of: a land with a hole in it.
            if !(long > 1e-4 && long < f32::MAX) {
                return;
            }
            dx /= long;
            dz /= long;
            let (nx, nz) = (x + dx, z + dz);
            let (jx, jz) = (nx as usize, nz as usize);
            if nx < 0.0 || nz < 0.0 || jx + 1 >= across || jz + 1 >= down {
                return;
            }
            let (gx, gz) = (nx - jx as f32, nz - jz as f32);
            let (a, b, c, d) = corners(jz * across + jx);
            let there = mix(mix(a, b, gx), mix(c, d, gx), gz);
            let fall = here - there;
            let slope = fall / self.scale;
            let room = slope.max(0.01) * speed * water * self.scale * 1.1;
            let give = if fall < 0.0 {
                (-fall).min(load)
            } else if load > room {
                (load - room) * 0.25
            } else {
                -((room - load) * 0.22).min(fall * 0.5)
            };
            load -= give;
            if give > 0.0 {
                land[k] += give * (1.0 - fx) * (1.0 - fz);
                land[k + 1] += give * fx * (1.0 - fz);
                land[k + across] += give * (1.0 - fx) * fz;
                land[k + across + 1] += give * fx * fz;
            } else {
                // Digs a dish three cells wide, so no droplet drills a pit.
                const DISH: [f32; 3] = [0.06, 0.12, 0.06];
                for (i, share) in DISH.iter().enumerate() {
                    land[k - across - 1 + i] += give * share;
                    land[k + across - 1 + i] += give * share;
                    land[k - 1 + i] += give * if i == 1 { 0.28 } else { 0.12 };
                }
            }
            speed = (speed * speed + slope * 2.0).max(0.05).sqrt().min(4.0);
            water *= 0.975;
            (x, z) = (nx, nz);
        }
    }

    /// What is steeper than scree slides, where the shapes wear.
    fn slide(&self, land: &mut [f32], rect: CellRect) {
        let across = rect.x1 - rect.x0;
        let down = rect.z1 - rect.z0;
        if across < 3 || down < 3 {
            return;
        }
        let hold = SCREE * self.scale;
        let mut next = land.to_vec();
        for _ in 0..SLIDES {
            for z in 1..down - 1 {
                let wear = &self.wear[(z + rect.z0) * self.width + rect.x0..][..across];
                for (x, &wear) in wear.iter().enumerate().take(across - 1).skip(1) {
                    if wear <= 0.0 {
                        continue;
                    }
                    let k = z * across + x;
                    let mut sum = 0.0;
                    for beside in [k - 1, k + 1, k - across, k + across] {
                        let step = land[beside] - land[k];
                        sum += (step - hold).max(0.0) + (step + hold).min(0.0);
                    }
                    if sum != 0.0 {
                        next[k] = land[k] + sum * 0.2 * wear;
                    }
                }
            }
            land.copy_from_slice(&next);
        }
    }
}
