//! What shapes laid by hand promise ([`symbios_ground::shapes`]), over a whole
//! land: a piece redone is the land built anew, ground no shape reaches is
//! untouched, water runs downhill, a level place is level, and nothing
//! somebody can write into a shape breaks any of it.

use symbios_ground::shapes::{
    MAX_SHAPE_HEIGHT, MAX_SHAPE_POINTS, MAX_SHAPE_SIDES, MAX_SHAPE_WIDTH, MAX_SHAPES,
};
use symbios_ground::{
    CellRect, FbmNoise, HeightMap, Shape, ShapeKind, ShapedLand, TerrainGenerator, shape_land,
};

const GRID: usize = 193;
const CELL: f32 = 2.0;
const SEA: f32 = 6.0;

fn land(seed: u64) -> HeightMap {
    let mut hm = HeightMap::new(GRID, GRID, CELL);
    FbmNoise::new(seed).generate(&mut hm);
    hm.normalize();
    for v in hm.data_mut() {
        *v *= 40.0;
    }
    hm
}

fn shape(kind: ShapeKind, points: &[[f32; 2]], height: f32) -> Shape {
    let mut shape = Shape::new(kind, points.to_vec());
    shape.height = height;
    shape.seed = points[0][0].to_bits() ^ kind as u32;
    shape
}

/// One of everything, some on top of another.
fn everything() -> Vec<Shape> {
    vec![
        shape(ShapeKind::Bay, &[[360.0, 60.0]], 7.0),
        shape(
            ShapeKind::Hill,
            &[[60.0, 60.0], [130.0, 100.0], [210.0, 80.0]],
            32.0,
        ),
        shape(ShapeKind::Hill, &[[300.0, 300.0]], -15.0),
        shape(ShapeKind::Level, &[[150.0, 120.0]], 4.0),
        shape(
            ShapeKind::River,
            &[[70.0, 200.0], [160.0, 230.0], [260.0, 180.0], [350.0, 90.0]],
            3.0,
        ),
        shape(ShapeKind::Ramp, &[[150.0, 135.0], [170.0, 190.0]], 0.0),
        shape(ShapeKind::Crater, &[[90.0, 310.0]], 12.0),
    ]
}

fn bits(hm: &HeightMap) -> Vec<u32> {
    hm.data().iter().map(|v| v.to_bits()).collect()
}

fn assert_same(a: &HeightMap, b: &HeightMap, what: &str) {
    let off = bits(a).iter().zip(bits(b)).filter(|(a, b)| *a != b).count();
    assert_eq!(off, 0, "{off} cells differ: {what}");
}

fn anew(list: &[Shape]) -> HeightMap {
    shape_land(land(5), list, SEA)
}

/// Every edit a person can make, one after the other on one land: each time it
/// is the land built anew, and nothing outside the piece it names moved.
#[test]
fn a_touched_piece_is_the_land_built_anew() {
    let mut list = everything();
    let mut shaped = ShapedLand::new(land(5));
    shaped.lay(&list, SEA);
    assert_same(shaped.land(), &anew(&list), "all of them at once");

    type Edit = (&'static str, fn(&mut Vec<Shape>));
    let edits: [Edit; 9] = [
        ("a hill moved", |list| list[1].move_by([13.7, -4.2])),
        ("a hollow widened", |list| list[2].width += 9.0),
        ("the ridge under the level place raised", |list| {
            list[1].height += 6.0
        }),
        ("a point of the river moved", |list| {
            list[4].points[1][1] += 30.0
        }),
        ("the first taken away", |list| {
            list.remove(0);
        }),
        ("one put in between", |list| {
            let mut hill = Shape::new(ShapeKind::Hill, vec![[200.0, 200.0]]);
            hill.height = 25.0;
            list.insert(2, hill);
        }),
        ("two of them in the other order", |list| list.swap(1, 2)),
        ("the crater less weathered", |list| {
            list.last_mut().unwrap().weathered = 0.3
        }),
        ("the last taken away", |list| {
            list.pop();
        }),
    ];
    for (what, edit) in edits {
        let before = shaped.land().clone();
        edit(&mut list);
        let touched = shaped.lay(&list, SEA).expect(what);
        assert_same(shaped.land(), &anew(&list), what);
        for z in 0..GRID {
            for x in 0..GRID {
                assert!(
                    touched.contains(x, z) || before.get(x, z) == shaped.land().get(x, z),
                    "{what}: ({x}, {z}) lies outside {touched:?} and moved"
                );
            }
        }
    }
    assert_eq!(shaped.lay(&list, SEA), None, "nothing changed");
    // The first is a hill by now and the bay is gone: higher water moves nothing.
    assert_eq!(shaped.lay(&list, SEA + 1.0), None, "no bay");
    list.insert(0, everything().remove(0));
    shaped.lay(&list, SEA);
    assert!(
        shaped.lay(&list, SEA + 1.0).is_some(),
        "the bay is under it"
    );
    assert_same(
        shaped.land(),
        &shape_land(land(5), &list, SEA + 1.0),
        "higher water",
    );
    shaped.lay(&[], SEA);
    assert_same(shaped.land(), &land(5), "all taken away");
}

/// A shape that follows a hand is laid without its weather, over and over; what
/// is left when the hand lets go is what would have been there without that.
#[test]
fn a_shape_dragged_dry_ends_as_if_it_had_been_put_there() {
    let mut list = everything();
    let mut shaped = ShapedLand::new(land(5));
    shaped.lay(&list, SEA);
    for _ in 0..5 {
        list[1].move_by([7.0, 5.0]);
        assert!(shaped.lay_dry(&list, SEA).is_some());
    }
    assert!(shaped.lay(&list, SEA).is_some());
    assert_same(shaped.land(), &anew(&list), "after a drag");
    // Dragged away and back again: nothing differs from the last time, and the
    // weather is still owed.
    let was = list[1].clone();
    list[1].move_by([7.0, 5.0]);
    shaped.lay_dry(&list, SEA);
    list[1] = was;
    shaped.lay_dry(&list, SEA);
    assert!(shaped.lay(&list, SEA).is_some());
    assert_same(shaped.land(), &anew(&list), "after a drag there and back");
}

/// Moving a small shape on a large land costs a small piece of it.
#[test]
fn a_small_change_is_a_small_piece() {
    let mut hill = Shape::new(ShapeKind::Hill, vec![[500.0, 500.0]]);
    let mut shaped = ShapedLand::new(HeightMap::new(513, 513, CELL));
    shaped.lay(std::slice::from_ref(&hill), SEA);
    hill.move_by([2.0, 0.0]);
    let piece: CellRect = shaped.lay_dry(std::slice::from_ref(&hill), SEA).unwrap();
    assert!(piece.cells() < 513 * 513 / 20, "{piece:?}");
    let piece = shaped.lay(&[hill], SEA).unwrap();
    assert!(piece.cells() < 513 * 513 / 20, "{piece:?}");
}

#[test]
fn no_shapes_no_change() {
    // Also for a height a careless `+ 0.0` would change.
    let mut generated = land(5);
    generated.set(3, 3, -0.0);
    let mut nothing = shape(ShapeKind::Hill, &[[50.0, 50.0]], 0.0);
    assert_same(&shape_land(generated.clone(), &[], SEA), &generated, "none");
    let list = [nothing.clone()];
    assert_same(
        &shape_land(generated.clone(), &list, SEA),
        &generated,
        "flat",
    );
    nothing.height = 20.0;
    nothing.points = vec![[9_000.0, 9_000.0]];
    let mut shaped = ShapedLand::new(generated.clone());
    assert_eq!(shaped.lay(&[nothing], SEA), None, "off the map");
    assert_same(shaped.land(), &generated, "off the map");
}

/// Far from every shape the land is the generated one, to the last bit, however
/// hard it rains on the shapes.
#[test]
fn ground_no_shape_reaches_is_untouched() {
    let mut generated = land(5);
    generated.set(190, 190, -0.0);
    let list = [shape(ShapeKind::Hill, &[[100.0, 100.0]], 40.0)];
    let shaped = shape_land(generated.clone(), &list, SEA);
    // Its middle, its sides and how far its outline may wander.
    let reach = 6.0 + 50.0 + 1.5 * (50.0 * 0.42 + 6.0 * 0.16);
    let mut raised = 0;
    for z in 0..GRID {
        for x in 0..GRID {
            let (dx, dz) = (x as f32 * CELL - 100.0, z as f32 * CELL - 100.0);
            let (was, is) = (generated.get(x, z), shaped.get(x, z));
            if (dx * dx + dz * dz).sqrt() > reach + 0.1 {
                assert_eq!(was.to_bits(), is.to_bits(), "({x}, {z})");
            }
            raised += usize::from(is > was + 1.0);
        }
    }
    assert!(raised > 500, "there is a hill at all: {raised}");
}

/// How high the bed is along the river, read off the finished land across its
/// width.
fn bed_along(shaped: &HeightMap, river: &Shape) -> Vec<f32> {
    let line = river.line();
    let mut bed = Vec::new();
    for w in line.windows(2) {
        for k in 0..4 {
            let t = k as f32 / 4.0;
            let at = [0, 1].map(|j: usize| w[0][j] + (w[1][j] - w[0][j]) * t);
            let low = (-3..=3)
                .flat_map(|x| (-3..=3).map(move |z| [x, z]))
                .map(|o| shaped.get_height_at(at[0] + o[0] as f32 * 2.0, at[1] + o[1] as f32 * 2.0))
                .fold(f32::MAX, f32::min);
            bed.push(low);
        }
    }
    bed
}

/// A river led over hill and dale, whichever end was clicked first, runs down
/// all the way: at no place does the bed lie higher than somewhere upstream.
#[test]
fn a_river_never_runs_uphill() {
    for seed in [1, 2, 3, 5, 8, 13, 21, 34] {
        for weathered in [0.0, 1.0] {
            let generated = land(seed);
            let mut river = shape(
                ShapeKind::River,
                &[[60.0, 70.0], [150.0, 190.0], [240.0, 160.0], [320.0, 310.0]],
                4.0,
            );
            river.width = 14.0;
            river.weathered = weathered;
            // And a ridge across it.
            let ridge = shape(ShapeKind::Hill, &[[120.0, 260.0], [260.0, 100.0]], 25.0);
            let shaped = shape_land(generated, &[ridge, river.clone()], SEA);
            let mut bed = bed_along(&shaped, &river);
            if bed[0] < bed[bed.len() - 1] {
                bed.reverse();
            }
            let mut lowest = f32::MAX;
            for (i, &at) in bed.iter().enumerate() {
                // The grid draws a curved bed a hand's width off, no more.
                assert!(
                    at <= lowest + 0.15,
                    "seed {seed}, weathered {weathered}: up from {lowest} to {at} at {i}"
                );
                lowest = lowest.min(at);
            }
            assert!(
                bed[0] - bed[bed.len() - 1] > 0.1,
                "seed {seed}: it falls at all"
            );
        }
    }
}

/// Somebody puts a house on it: over all of the width asked for it is one
/// height, to the last bit, at any weather, on a slope, over a ridge.
#[test]
fn a_level_place_is_level() {
    for weathered in [0.0, 0.5, 1.0] {
        let mut place = shape(ShapeKind::Level, &[[180.0, 170.0]], 3.0);
        place.width = 44.0;
        place.weathered = weathered;
        let ridge = shape(ShapeKind::Hill, &[[120.0, 150.0], [260.0, 190.0]], 30.0);
        let shaped = shape_land(land(5), &[ridge, place], SEA);
        let flat = shaped.get(90, 85);
        let mut cells = 0;
        for z in 0..GRID {
            for x in 0..GRID {
                let (dx, dz) = (x as f32 * CELL - 180.0, z as f32 * CELL - 170.0);
                if (dx * dx + dz * dz).sqrt() <= 22.0 {
                    assert_eq!(shaped.get(x, z), flat, "weathered {weathered}: ({x}, {z})");
                    cells += 1;
                }
            }
        }
        assert!(cells > 300);
    }
}

/// Moved over level ground a shape is the same shape somewhere else, and its
/// crags stay where they are while it is widened.
#[test]
fn crags_do_not_swim() {
    let flat = || HeightMap::new(GRID, GRID, CELL);
    let formed = |list: &[Shape]| {
        let mut shaped = ShapedLand::new(flat());
        shaped.lay_dry(list, SEA);
        shaped.into_land()
    };
    for kind in [ShapeKind::Hill, ShapeKind::Crater] {
        let mut shape = shape(kind, &[[128.0, 128.0]], 30.0);
        let here = formed(std::slice::from_ref(&shape));
        shape.move_by([64.0, 32.0]);
        let there = formed(std::slice::from_ref(&shape));
        for z in 0..140 {
            for x in 0..140 {
                let off = here.get(x, z) - there.get(x + 32, z + 16);
                assert!(off.abs() < 1e-3, "{kind:?}: {off} m at ({x}, {z})");
            }
        }
    }

    // What stands out on the slope, as a hill is and a little wider: the same
    // crags in the same places.
    let crags = |sides: f32| -> Vec<f32> {
        let mut hill = shape(ShapeKind::Hill, &[[192.0, 192.0]], 60.0);
        hill.sides = sides;
        let land = formed(&[hill]);
        // The curve of the ground, which a smooth cone has next to none of.
        let mut out = Vec::new();
        for z in 80..112 {
            for x in 70..88 {
                out.push(
                    land.get(x, z) * 4.0
                        - land.get(x - 1, z)
                        - land.get(x + 1, z)
                        - land.get(x, z - 1)
                        - land.get(x, z + 1),
                );
            }
        }
        out
    };
    let alike = |a: &[f32], b: &[f32]| {
        let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
        let (ma, mb) = (mean(a), mean(b));
        let sum = |f: &dyn Fn(f32, f32) -> f32| {
            a.iter().zip(b).map(|(a, b)| f(a - ma, b - mb)).sum::<f32>()
        };
        sum(&|a, b| a * b) / (sum(&|a, _| a * a) * sum(&|_, b| b * b)).sqrt()
    };
    let was = crags(60.0);
    for (sides, least) in [(62.0, 0.97), (66.0, 0.85), (75.0, 0.6)] {
        let now = alike(&was, &crags(sides));
        assert!(now > least, "{sides} m: {now}");
    }
}

/// The far end of a ridge stays as it is when its first point is moved alone
/// and the pin says where that point was.
#[test]
fn a_pinned_ridge_keeps_its_far_end() {
    let mut ridge = shape(
        ShapeKind::Hill,
        &[[60.0, 60.0], [130.0, 100.0], [210.0, 160.0], [300.0, 300.0]],
        30.0,
    );
    let mut shaped = ShapedLand::new(land(5));
    shaped.lay_dry(std::slice::from_ref(&ridge), SEA);
    let was = shaped.land().clone();
    ridge.pin = Some(ridge.points[0]);
    ridge.points[0] = [50.0, 75.0];
    shaped.lay_dry(&[ridge], SEA);
    let (a, b) = (
        was.get_height_at(290.0, 285.0),
        shaped.land().get_height_at(290.0, 285.0),
    );
    assert!((a - b).abs() < 0.5, "{a} and {b}");
}

/// What a broken program, or somebody unkind, can write into a shape.
#[test]
fn silly_numbers_cost_nothing_and_break_nothing() {
    let nan = f32::NAN;
    let inf = f32::INFINITY;
    let many: Vec<[f32; 2]> = (0..10_000)
        .map(|i| [(i * 37 % 383) as f32, (i * 91 % 379) as f32])
        .collect();
    let far = [[1e30, -1e30], [0.0, 0.0], [-inf, 5.0], [nan, nan]];
    let kinds = [
        ShapeKind::Hill,
        ShapeKind::Level,
        ShapeKind::River,
        ShapeKind::Ramp,
        ShapeKind::Bay,
        ShapeKind::Crater,
    ];
    let generated = land(5);
    let started = std::time::Instant::now();
    for kind in kinds {
        for points in [
            vec![],
            vec![[100.0, 100.0]],
            vec![[100.0, 100.0]; 3],
            vec![[nan, 1.0]],
            far.to_vec(),
            many.clone(),
        ] {
            for number in [nan, inf, -inf, 0.0, -1.0, 1e30, 1e-30] {
                let mut shape = Shape::new(kind, points.clone());
                shape.width = number;
                shape.sides = number;
                shape.height = number;
                shape.weathered = number;
                shape.pin = Some([number, number]);
                let shaped = shape_land(generated.clone(), &[shape.clone()], number);
                assert!(
                    shaped.data().iter().all(|v| v.is_finite()),
                    "{kind:?} with {number} at {} points",
                    points.len()
                );
                if let Some(kept) = shape.bounded() {
                    assert!(kept.points.len() <= MAX_SHAPE_POINTS);
                    assert!((0.0..=MAX_SHAPE_WIDTH).contains(&kept.width));
                    assert!((1.0..=MAX_SHAPE_SIDES).contains(&kept.sides));
                    assert!(kept.height.abs() <= MAX_SHAPE_HEIGHT);
                    assert!((0.0..=1.0).contains(&kept.weathered));
                    assert_eq!(kept.bounded(), Some(kept.clone()), "bounded twice");
                }
            }
        }
    }
    // 252 lands of it; a day's work it is not.
    assert!(started.elapsed().as_secs() < 120, "{:?}", started.elapsed());

    // Two hundred of the widest there are, over the whole land and each other.
    let started = std::time::Instant::now();
    let mut wide = Shape::new(ShapeKind::River, many);
    wide.width = MAX_SHAPE_WIDTH;
    wide.sides = MAX_SHAPE_SIDES;
    let shaped = shape_land(HeightMap::new(65, 65, 16.0), &vec![wide; 200], SEA);
    assert!(shaped.data().iter().all(|v| v.is_finite()));
    assert!(started.elapsed().as_secs() < 60, "{:?}", started.elapsed());

    // A list longer than anybody's is cut off, not refused.
    let hill = |i: usize| shape(ShapeKind::Hill, &[[(i % 380) as f32, 100.0]], 1.0);
    let long: Vec<Shape> = (0..MAX_SHAPES + 50).map(hill).collect();
    assert_same(&anew(&long), &anew(&long[..MAX_SHAPES]), "too many");
}

/// The smallest maps there are, and a map with a hole in it.
#[test]
fn any_map_will_do() {
    for (width, height) in [(1, 1), (2, 2), (3, 1), (1, 40), (33, 7)] {
        let shaped = shape_land(HeightMap::new(width, height, 0.5), &everything(), SEA);
        assert_eq!((shaped.width(), shaped.height()), (width, height));
        let near = [shape(ShapeKind::Hill, &[[0.5, 0.5]], 20.0)];
        let shaped = shape_land(HeightMap::new(width, height, 0.5), &near, SEA);
        assert!(shaped.get(0, 0) > 5.0);
    }
    let mut holed = land(5);
    holed.set(60, 60, f32::NAN);
    holed.set(61, 60, f32::INFINITY);
    let shaped = shape_land(holed, &everything(), SEA);
    assert_eq!(shaped.width(), GRID);
}

/// Shapes are kept and sent: they read back as they were written, and what may
/// be left out may be.
#[test]
fn a_shape_is_kept_and_read_back() {
    let mut ridge = everything().remove(1);
    ridge.pin = Some([1.5, 2.5]);
    let text = serde_json::to_string(&ridge).unwrap();
    assert_eq!(serde_json::from_str::<Shape>(&text).unwrap(), ridge);
    let short =
        r#"{"kind":"river","points":[[1.0,2.0],[30.0,40.0]],"width":4.0,"sides":9.0,"height":2.0}"#;
    let river: Shape = serde_json::from_str(short).unwrap();
    assert_eq!((river.weathered, river.seed, river.pin), (1.0, 0, None));
}
