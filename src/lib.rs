//! # symbios-ground
//!
//! An algorithmic terrain engine for procedural heightmap generation, erosion
//! simulation, and texture-weight (splat) mapping.
//!
//! ## Core types
//!
//! | Type | Description |
//! |------|-------------|
//! | [`HeightMap`] | 2-D grid of `f32` heights with world-space sampling helpers |
//! | [`Lake`] | Pooled water body detected during hydraulic erosion |
//! | [`TerrainGenerator`] | Trait implemented by all generators |
//! | [`SplatMapper`] / [`WeightMap`] | 4-channel RGBA texture-weight map from height + slope |
//!
//! ## Cross-target determinism
//!
//! Every consumer of this crate that derives terrain on more than one machine
//! depends on the same seed producing the same heightmap and the same splat
//! weights everywhere. Rust does **not** guarantee that for `f32::exp`,
//! `powf`, `sin`, `cos` and friends: their precision is unspecified and the
//! implementation is whatever libm the target links — glibc's on x86-64
//! Linux, `compiler-builtins`' on `wasm32-unknown-unknown`. A native host and
//! a browser guest therefore compute measurably different terrain from one
//! seed.
//!
//! So this crate routes every transcendental in the derivation path through
//! the pure-Rust [`libm`] crate, which is bit-identical on all targets. The
//! affected sites are the hydraulic-erosion deposition kernel, the
//! Diamond-Square per-octave amplitude, and [`SplatRule`] scoring. `sqrt` is
//! left alone deliberately: IEEE-754 requires it to be correctly rounded, so
//! it is already identical everywhere.
//!
//! The one place this MATTERS rather than merely tidies is a discrete
//! decision. A one-ULP difference in a height is invisible; a one-ULP
//! difference in a [`SplatRule`] weight can flip which of four channels wins
//! at a texel, and a consumer reading that channel as a biome then scatters
//! different vegetation there.
//!
//! ## Generators
//!
//! | Type | Algorithm |
//! |------|-----------|
//! | [`DiamondSquare`] | Classic fractal Diamond-Square; preserves caller dimensions via bilinear downsample |
//! | [`FbmNoise`] | Fractional Brownian Motion (multi-octave value noise) |
//! | [`VoronoiTerracing`] | Voronoi-based stepped plateaus |
//!
//! ## Erosion
//!
//! | Type | Description |
//! |------|-------------|
//! | [`HydraulicErosion`] | Droplet-based particle erosion (carves valleys, pools lakes, splays river deltas) |
//! | [`ThermalErosion`] | Talus/slope-smoothing erosion (with optional underwater rules) |
//!
//! ## Shaping by hand
//!
//! | Type | Description |
//! |------|-------------|
//! | [`Shape`] / [`ShapeKind`] | A hill, ridge, hollow, level place, river, ramp, bay or crater: a few numbers |
//! | [`ShapedLand`] | A generated land with shapes laid on it, redone only where one changes |
//! | [`shape_land`] | The same, once |
//!
//! ## Streaming / LOD
//!
//! | Type | Description |
//! |------|-------------|
//! | [`TiledHeightMap`] | Sparse, infinite-world heightmap generated tile-by-tile on demand |
//! | [`HeightMapTile`] | One generated tile owned by a [`TiledHeightMap`] |
//! | [`derive_tile_seed`] | Mixes a base seed with tile coordinates into a per-tile seed |
//!
//! ## World-space splat queries
//!
//! | Function | Description |
//! |----------|-------------|
//! | [`SplatMapper::sample_weights_at`] / [`sample_splat_weights_at`] | Normalised `[f32; 4]` splat weights at a world position |
//! | [`SplatMapper::sample_biome_at`] / [`sample_biome_at`] | Dominant RGBA channel index (`0..=3`) at a world position |
//!
//! ## Quick start
//!
//! ```rust
//! use symbios_ground::{DiamondSquare, HeightMap, HydraulicErosion,
//!                      SplatMapper, TerrainGenerator, ThermalErosion};
//!
//! // 1. Create a 129×129 heightmap with 1 world-unit per cell.
//! let mut heightmap = HeightMap::new(129, 129, 1.0);
//!
//! // 2. Generate fractal terrain.
//! DiamondSquare::new(42, 0.6).generate(&mut heightmap);
//!
//! // 3. Smooth with thermal erosion, then carve with hydraulic erosion.
//! ThermalErosion::new().erode(&mut heightmap);
//! HydraulicErosion::new(42).erode(&mut heightmap);
//!
//! // 4. Build a 4-channel texture weight map (grass / dirt / rock / snow).
//! let weight_map = SplatMapper::default().generate(&heightmap);
//!
//! // 5. Query world-space height and surface normal at any position.
//! let height = heightmap.get_height_at(64.5, 64.5);
//! let normal = heightmap.get_normal_at(64.5, 64.5);
//! # let _ = (height, normal, weight_map);
//! ```

pub mod erosion;
pub mod generator;
pub mod generators;
pub mod heightmap;
pub mod shapes;
pub mod splat;
pub mod tile;

pub use erosion::{HydraulicErosion, ThermalErosion};
pub use generator::TerrainGenerator;
pub use generators::{DiamondSquare, FbmNoise, VoronoiTerracing};
pub use heightmap::{HeightMap, Lake};
pub use shapes::{CellRect, Shape, ShapeKind, ShapedLand, shape_land};
pub use splat::{SplatMapper, SplatRule, WeightMap, sample_biome_at, sample_splat_weights_at};
pub use tile::{HeightMapTile, TiledHeightMap, derive_tile_seed};
