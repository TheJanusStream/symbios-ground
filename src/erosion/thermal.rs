use crate::HeightMap;

/// Thermal erosion (talus / slope-smoothing) simulation.
///
/// Iteratively redistributes material from steep slopes to their downhill
/// neighbours until no slope exceeds the configured talus angle, producing
/// the characteristic scree-smoothed hillsides of real-world terrain.
#[derive(Debug, Clone)]
pub struct ThermalErosion {
    /// Number of smoothing passes.
    pub iterations: u32,
    /// Maximum stable height difference between adjacent cells.
    /// Material above this threshold slides downhill.
    pub talus_angle: f32,
    /// Fraction of excess material moved per iteration.
    ///
    /// Must be in `(0.0, 0.25]`. With a 4-connected neighbourhood each cell
    /// can transfer to up to 4 neighbours simultaneously, so values above 0.25
    /// can remove more material than exists (`4 * fraction * excess > excess`),
    /// causing the simulation to oscillate and tear the heightmap. Values
    /// above 0.25 are clamped automatically in [`ThermalErosion::erode`].
    pub fraction: f32,
    /// Height threshold below which no erosion occurs, simulating a water level.
    pub water_level: f32,
    /// Talus angle for underwater regions.
    pub underwater_talus_angle: f32,
}

impl ThermalErosion {
    /// Create a `ThermalErosion` simulator with sensible defaults:
    /// 50 iterations, talus angle `0.05`, fraction `0.25`.
    pub fn new() -> Self {
        Self {
            iterations: 50,
            talus_angle: 0.05,
            fraction: 0.25,
            water_level: 0.0,
            underwater_talus_angle: 0.1,
        }
    }

    /// Set the number of erosion passes.
    ///
    /// More iterations produce smoother slopes at the cost of runtime.
    pub fn with_iterations(mut self, n: u32) -> Self {
        self.iterations = n;
        self
    }

    /// Set the maximum stable height difference between adjacent cells.
    ///
    /// Smaller values produce gentler, more smoothed terrain; larger values
    /// leave steeper cliffs intact.
    pub fn with_talus_angle(mut self, angle: f32) -> Self {
        self.talus_angle = angle;
        self
    }

    /// Same for underwater regions.
    pub fn with_underwater_talus_angle(mut self, angle: f32) -> Self {
        self.underwater_talus_angle = angle;
        self
    }

    /// Water level setter.
    pub fn with_water_level(mut self, level: f32) -> Self {
        self.water_level = level;
        self
    }

    /// Apply thermal erosion to `heightmap` in-place.
    pub fn erode(&self, heightmap: &mut HeightMap) {
        // A fraction above 0.25 removes more material per step than a cell
        // holds (4 neighbours × fraction × excess), causing oscillation.
        let fraction = self.fraction.clamp(f32::EPSILON, 0.25);

        let w = heightmap.width();
        let h = heightmap.height();

        // What slides over the edges between neighbours, and nought over the
        // rim: from a row's cell `x - 1` to `x` and back, ...
        let mut east = vec![0.0_f32; w + 1];
        let mut west = vec![0.0_f32; w + 1];
        // ... from this row to the one below and back, and from the row above
        // to this one and back.
        let mut south = vec![0.0_f32; w];
        let mut north = vec![0.0_f32; w];
        let mut above_south = vec![0.0_f32; w];
        let mut above_north = vec![0.0_f32; w];

        let data = heightmap.data_mut();
        for _ in 0..self.iterations {
            above_south.fill(0.0);
            above_north.fill(0.0);
            for z in 0..h {
                let (row, below) = data[z * w..].split_at_mut(w);
                self.slides(
                    (&row[..w - 1], &row[1..]),
                    fraction,
                    (&mut east[1..w], &mut west[1..w]),
                );
                if below.is_empty() {
                    south.fill(0.0);
                    north.fill(0.0);
                } else {
                    self.slides((row, &below[..w]), fraction, (&mut south, &mut north));
                }
                // By now nothing reads this row's old heights any more, so it
                // changes in place. The order of the sum is part of the
                // result: it is that of a walk over all cells in which each
                // hands its neighbours their shares.
                for (x, height) in row.iter_mut().enumerate() {
                    *height += above_south[x] + east[x]
                        - east[x + 1]
                        - west[x]
                        - south[x]
                        - above_north[x]
                        + west[x + 1]
                        + north[x];
                }
                std::mem::swap(&mut above_south, &mut south);
                std::mem::swap(&mut above_north, &mut north);
            }
        }
    }

    /// What slides from each of the first cells to the second beside it, and
    /// what slides back.
    fn slides(
        &self,
        (here, there): (&[f32], &[f32]),
        fraction: f32,
        (to, back): (&mut [f32], &mut [f32]),
    ) {
        let cells = here.iter().zip(there).zip(to.iter_mut().zip(back));
        for ((&here, &there), (to, back)) in cells {
            let talus = if here <= self.water_level && there <= self.water_level {
                self.underwater_talus_angle
            } else {
                self.talus_angle
            };
            let (down, up) = (here - there, there - here);
            *to = if down > talus {
                fraction * (down - talus)
            } else {
                0.0
            };
            *back = if up > talus {
                fraction * (up - talus)
            } else {
                0.0
            };
        }
    }
}

impl Default for ThermalErosion {
    fn default() -> Self {
        Self::new()
    }
}
