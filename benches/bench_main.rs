use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use symbios_ground::{
    DiamondSquare, FbmNoise, HeightMap, HydraulicErosion, Shape, ShapeKind, ShapedLand,
    SplatMapper, TerrainGenerator, ThermalErosion,
};

fn bench_heightmap_query(c: &mut Criterion) {
    let mut hm = HeightMap::new(129, 129, 1.0);
    DiamondSquare::new(42, 0.6).generate(&mut hm);

    c.bench_function("get_height_at", |b| b.iter(|| hm.get_height_at(64.5, 64.5)));

    c.bench_function("get_normal_at", |b| b.iter(|| hm.get_normal_at(64.5, 64.5)));
}

fn bench_generators(c: &mut Criterion) {
    let sizes = [65usize, 129];
    let mut group = c.benchmark_group("generators");

    for &size in &sizes {
        group.bench_with_input(BenchmarkId::new("DiamondSquare", size), &size, |b, &s| {
            b.iter(|| {
                let mut hm = HeightMap::new(s, s, 1.0);
                DiamondSquare::new(42, 0.6).generate(&mut hm);
            })
        });

        group.bench_with_input(BenchmarkId::new("FbmNoise", size), &size, |b, &s| {
            b.iter(|| {
                let mut hm = HeightMap::new(s, s, 1.0);
                FbmNoise::new(42).generate(&mut hm);
            })
        });
    }

    group.finish();
}

/// The rain and the landslides of a land of the size a world has.
fn bench_erosion(c: &mut Criterion) {
    let mut land = HeightMap::new(512, 512, 2.0);
    FbmNoise::new(42).generate(&mut land);
    for v in land.data_mut() {
        *v *= 60.0;
    }
    let mut group = c.benchmark_group("erosion");
    group.sample_size(20);
    group.bench_function("rain", |b| {
        b.iter(|| HydraulicErosion::new(42).erode(&mut land.clone()))
    });
    group.bench_function("slides", |b| {
        let slides = ThermalErosion::new().with_talus_angle(0.5);
        b.iter(|| slides.erode(&mut land.clone()))
    });
    group.finish();
}

fn bench_splat(c: &mut Criterion) {
    let sizes = [129usize, 257, 513];
    let mut group = c.benchmark_group("splat");

    for &size in &sizes {
        group.bench_with_input(BenchmarkId::new("regenerate", size), &size, |b, &s| {
            let mut hm = HeightMap::new(s, s, 1.0);
            DiamondSquare::new(42, 0.6).generate(&mut hm);
            // Prime the normal cache so we benchmark steady-state regeneration.
            let _ = hm.normals_grid();
            let mapper = SplatMapper::default();
            b.iter(|| mapper.generate(&hm));
        });
    }

    group.finish();
}

/// A shape that follows a hand, and the weather once it is let go, on a land of
/// the size a world has; and a whole list laid on a land for the first time.
fn bench_shapes(c: &mut Criterion) {
    let mut land = HeightMap::new(512, 512, 2.0);
    DiamondSquare::new(42, 0.4).generate(&mut land);
    land.normalize();
    for v in land.data_mut() {
        *v *= 50.0;
    }
    let shape = |kind, points: &[[f32; 2]]| Shape::new(kind, points.to_vec());
    let bent = [
        [200.0, 300.0],
        [420.0, 380.0],
        [560.0, 620.0],
        [800.0, 700.0],
    ];
    let list = [
        ("hill", shape(ShapeKind::Hill, &[[300.0, 700.0]])),
        ("ridge", shape(ShapeKind::Hill, &bent.map(|p| [p[1], p[0]]))),
        ("level", shape(ShapeKind::Level, &[[700.0, 300.0]])),
        ("river", shape(ShapeKind::River, &bent)),
    ];
    let mut group = c.benchmark_group("shapes");
    group.sample_size(20);
    group.bench_function("new", |b| b.iter(|| ShapedLand::new(land.clone())));
    let mut all: Vec<Shape> = list.iter().map(|(_, shape)| shape.clone()).collect();
    group.bench_function("lay four", |b| {
        b.iter(|| ShapedLand::new(land.clone()).lay(&all, 10.0))
    });
    let mut shaped = ShapedLand::new(land);
    shaped.lay(&all, 10.0);
    for (i, (name, _)) in list.iter().enumerate() {
        group.bench_function(BenchmarkId::new("drag", name), |b| {
            let mut by = 1.0;
            b.iter(|| {
                all[i].move_by([by, 0.0]);
                by = -by;
                shaped.lay_dry(&all, 10.0)
            })
        });
        group.bench_function(BenchmarkId::new("let go", name), |b| {
            let mut by = 1.0;
            b.iter(|| {
                all[i].move_by([by, 0.0]);
                by = -by;
                shaped.lay(&all, 10.0)
            })
        });
    }
    group.finish();
}

criterion_group!(
    benches,
    bench_heightmap_query,
    bench_generators,
    bench_erosion,
    bench_splat,
    bench_shapes
);
criterion_main!(benches);
