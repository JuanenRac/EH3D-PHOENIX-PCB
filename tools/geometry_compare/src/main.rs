// =============================================================================
// EH3D-PHOENIX-PCB - tools/geometry_compare/src/main.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs the same shapes through `eh3d-geometry` and two published libraries and prints a report
//! in Markdown (`docs/adr/0007-geometry-library-and-degenerate-cases.md`). Lengths are
//! millimetres. The shapes are made here with a fixed seed, so every run measures the same ones.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Instant;

use clipper2::{EndType, JoinType, Micro};
use eh3d_geometry::boolean::{self, BooleanOptions};
use eh3d_geometry::offset::{offset, OffsetOptions};
use eh3d_geometry::polygon::Region;
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;
use i_overlay::mesh::float::outline::offset::OutlineOffset;
use i_overlay::mesh::float::style::{LineJoin, OutlineStyle};

/// The rings of a shape: outer rings counterclockwise, holes clockwise.
type Rings = Vec<Vec<(f64, f64)>>;

/// The tolerance of the arcs of an offset, the same for the three.
const ARC_TOLERANCE: f64 = 0.001;
/// Two areas closer than this, in square millimetres, are taken as the same.
const SAME_AREA: f64 = 0.01;
/// The next size of board is not tried after one that took longer than this, in seconds.
const STOP_AFTER_SECONDS: f64 = 60.0;

#[derive(Clone, Copy, PartialEq)]
enum Library {
    Own,
    IOverlay,
    Clipper2,
}

const LIBRARIES: [Library; 3] = [Library::Own, Library::IOverlay, Library::Clipper2];

impl Library {
    fn name(self) -> &'static str {
        match self {
            Library::Own => "eh3d-geometry",
            Library::IOverlay => "i_overlay 9.5.0",
            Library::Clipper2 => "clipper2 0.6.1",
        }
    }
}

#[derive(Clone, Copy)]
enum Op {
    Union,
    Intersection,
    Difference,
}

fn region(rings: &Rings) -> Region {
    Region {
        rings: rings.clone(),
    }
}

fn pairs(rings: &Rings) -> Vec<Vec<[f64; 2]>> {
    rings
        .iter()
        .map(|r| r.iter().map(|p| [p.0, p.1]).collect())
        .collect()
}

fn from_pairs(rings: impl Iterator<Item = Vec<[f64; 2]>>) -> Rings {
    rings
        .map(|r| r.into_iter().map(|p| (p[0], p[1])).collect())
        .collect()
}

fn own_options() -> BooleanOptions {
    BooleanOptions {
        max_edges: 10_000_000,
        ..BooleanOptions::default()
    }
}

fn boolean_op(library: Library, op: Op, a: &Rings, b: &Rings) -> Result<Rings, String> {
    let run = || -> Result<Rings, String> {
        match library {
            Library::Own => {
                let (a, b, o) = (region(a), region(b), own_options());
                let done = match op {
                    Op::Union => boolean::union(&a, &b, &o),
                    Op::Intersection => boolean::intersection(&a, &b, &o),
                    Op::Difference => boolean::difference(&a, &b, &o),
                };
                done.map(|r| r.rings).map_err(|e| e.to_string())
            }
            Library::IOverlay => {
                let rule = match op {
                    Op::Union => OverlayRule::Union,
                    Op::Intersection => OverlayRule::Intersect,
                    Op::Difference => OverlayRule::Difference,
                };
                let shapes = pairs(a).overlay(&pairs(b), rule, FillRule::EvenOdd);
                Ok(from_pairs(shapes.into_iter().flatten()))
            }
            Library::Clipper2 => {
                let rule = clipper2::FillRule::EvenOdd;
                let done = match op {
                    Op::Union => clipper2::union::<Micro>(a.clone(), b.clone(), rule),
                    Op::Intersection => clipper2::intersect::<Micro>(a.clone(), b.clone(), rule),
                    Op::Difference => clipper2::difference::<Micro>(a.clone(), b.clone(), rule),
                };
                done.map(Into::into).map_err(|e| format!("{e:?}"))
            }
        }
    };
    catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| Err("panic".to_owned()))
}

/// The union of many rings, each library in the way it is meant to be used.
fn union_many(library: Library, shapes: &[Vec<(f64, f64)>]) -> Result<Rings, String> {
    match library {
        Library::Own => {
            let regions: Vec<Region> = shapes
                .iter()
                .map(|r| Region::from_ring(r.clone()))
                .collect();
            boolean::union_all(&regions, &own_options())
                .map(|r| r.rings)
                .map_err(|e| e.to_string())
        }
        Library::IOverlay => {
            let all: Vec<Vec<[f64; 2]>> = pairs(&shapes.to_vec());
            let none: Vec<Vec<[f64; 2]>> = Vec::new();
            let done = all.overlay(&none, OverlayRule::Subject, FillRule::NonZero);
            Ok(from_pairs(done.into_iter().flatten()))
        }
        Library::Clipper2 => clipper2::union::<Micro>(
            shapes.to_vec(),
            Vec::<Vec<(f64, f64)>>::new(),
            clipper2::FillRule::NonZero,
        )
        .map(Into::into)
        .map_err(|e| format!("{e:?}")),
    }
}

fn offset_op(library: Library, a: &Rings, distance: f64) -> Result<Rings, String> {
    // every library is given the shape as its own union leaves it
    let clean = boolean_op(library, Op::Union, a, &Vec::new())?;
    if distance == 0.0 {
        return Ok(clean);
    }
    let run = || -> Result<Rings, String> {
        match library {
            Library::Own => {
                let options = OffsetOptions {
                    tolerance: ARC_TOLERANCE,
                    boolean: own_options(),
                };
                offset(&region(&clean), distance, &options)
                    .map(|r| r.rings)
                    .map_err(|e| e.to_string())
            }
            Library::IOverlay => {
                let ratio = (8.0 * ARC_TOLERANCE / distance.abs()).sqrt();
                let style = OutlineStyle::new(distance).line_join(LineJoin::Round(ratio));
                let shapes = pairs(&clean).outline(&style);
                Ok(from_pairs(shapes.into_iter().flatten()))
            }
            Library::Clipper2 => Ok(clipper2::inflate_with_arc_tolerance::<Micro>(
                clean.clone(),
                distance,
                JoinType::Round,
                EndType::Polygon,
                2.0,
                ARC_TOLERANCE,
            )
            .into()),
        }
    };
    catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| Err("panic".to_owned()))
}

/// The area filled: the sum of the signed areas, the holes running the other way.
fn area(rings: &Rings) -> f64 {
    let mut total = 0.0;
    for ring in rings {
        let Some(&(ox, oy)) = ring.first() else {
            continue;
        };
        for pair in ring.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            total += (a.0 - ox) * (b.1 - oy) - (b.0 - ox) * (a.1 - oy);
        }
    }
    (total / 2.0).abs()
}

fn square(x: f64, y: f64, w: f64, h: f64) -> Vec<(f64, f64)> {
    vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
}

fn circle(x: f64, y: f64, r: f64, sides: usize) -> Vec<(f64, f64)> {
    (0..sides)
        .map(|i| {
            let t = std::f64::consts::TAU * i as f64 / sides as f64;
            (x + r * t.cos(), y + r * t.sin())
        })
        .collect()
}

/// A track with round ends: the outline of a thick segment.
fn capsule(a: (f64, f64), b: (f64, f64), width: f64) -> Vec<(f64, f64)> {
    let r = width / 2.0;
    let along = (b.1 - a.1).atan2(b.0 - a.0);
    let mut out = Vec::new();
    for (centre, from) in [(b, -0.5), (a, 0.5)] {
        for i in 0..=8 {
            let t = along + std::f64::consts::PI * (from + f64::from(i) / 8.0);
            out.push((centre.0 + r * t.cos(), centre.1 + r * t.sin()));
        }
    }
    out
}

struct Fixture {
    name: &'static str,
    a: Rings,
    b: Rings,
}

fn fixtures() -> Vec<Fixture> {
    let f = |name, a, b| Fixture { name, a, b };
    let unit = || vec![square(0.0, 0.0, 10.0, 10.0)];
    let mut hole = square(3.0, 3.0, 4.0, 4.0);
    hole.reverse();
    let far = 1.5e6;
    let comb: Rings = (0..50)
        .map(|i| square(f64::from(i) * 0.2, 0.0, 0.1, 10.0))
        .collect();
    let bars: Rings = (0..50)
        .map(|i| square(0.0, f64::from(i) * 0.2, 10.0, 0.1))
        .collect();
    vec![
        f("overlap", unit(), vec![square(5.0, 5.0, 10.0, 10.0)]),
        f("shared edge", unit(), vec![square(10.0, 0.0, 10.0, 10.0)]),
        f("shared corner", unit(), vec![square(10.0, 10.0, 5.0, 5.0)]),
        f("identical", unit(), unit()),
        f(
            "contained, edge on edge",
            unit(),
            vec![square(0.0, 2.0, 5.0, 5.0)],
        ),
        f(
            "hole and a square inside it",
            vec![square(0.0, 0.0, 10.0, 10.0), hole],
            vec![square(3.0, 3.0, 4.0, 4.0)],
        ),
        f(
            "ring of no area",
            unit(),
            vec![vec![(2.0, 2.0), (8.0, 8.0), (5.0, 5.0)]],
        ),
        f(
            "edges 1e-9 apart",
            unit(),
            vec![square(10.000_000_001, 0.0, 10.0, 10.0)],
        ),
        f(
            "sliver of 1e-5",
            unit(),
            vec![square(9.999_99, 0.0, 10.0, 10.0)],
        ),
        f(
            "collinear and repeated points",
            vec![vec![
                (0.0, 0.0),
                (2.0, 0.0),
                (2.0, 0.0),
                (5.0, 0.0),
                (10.0, 0.0),
                (10.0, 10.0),
                (10.0, 10.0),
                (0.0, 10.0),
                (0.0, 0.0),
            ]],
            vec![square(5.0, -5.0, 10.0, 10.0)],
        ),
        f(
            "tiny arcs",
            vec![circle(0.0, 0.0, 0.000_1, 64)],
            vec![circle(0.000_1, 0.0, 0.000_1, 64)],
        ),
        f(
            "two circles of 2000 sides",
            vec![circle(0.0, 0.0, 5.0, 2000)],
            vec![circle(0.001, 0.0, 5.0, 2000)],
        ),
        f(
            "crossing ring (not valid input)",
            vec![vec![(0.0, 0.0), (10.0, 10.0), (10.0, 0.0), (0.0, 10.0)]],
            vec![square(2.0, 2.0, 6.0, 6.0)],
        ),
        f(
            "spike",
            vec![vec![
                (0.0, 0.0),
                (10.0, 0.0),
                (10.0, 5.0),
                (20.0, 5.0),
                (10.0, 5.0),
                (10.0, 10.0),
                (0.0, 10.0),
            ]],
            vec![square(5.0, 5.0, 10.0, 10.0)],
        ),
        f(
            "far from the origin",
            vec![square(far, far, 10.0, 10.0)],
            vec![square(far + 5.0, far + 5.0, 10.0, 10.0)],
        ),
        f(
            "one shape 1e6 from the other",
            unit(),
            vec![square(1.0e6, 1.0e6, 10.0, 10.0)],
        ),
        f("comb over bars", comb, bars),
    ]
}

/// The area of an operation as text, or why there is none.
fn cell(result: &Result<Rings, String>) -> String {
    match result {
        Ok(rings) => format!("{:.6}", area(rings)),
        Err(why) => format!("refused: {why}"),
    }
}

/// The properties a result has to hold, whatever the library.
fn properties(library: Library, fixture: &Fixture) -> Vec<String> {
    let none = Vec::new();
    let done = [
        boolean_op(library, Op::Union, &fixture.a, &none),
        boolean_op(library, Op::Union, &fixture.b, &none),
        boolean_op(library, Op::Union, &fixture.a, &fixture.b),
        boolean_op(library, Op::Intersection, &fixture.a, &fixture.b),
        boolean_op(library, Op::Difference, &fixture.a, &fixture.b),
    ];
    let [Ok(a), Ok(b), Ok(u), Ok(i), Ok(d)] = &done else {
        return vec!["an operation was refused".to_owned()];
    };
    let (a, b, u, i, d) = (area(a), area(b), area(u), area(i), area(d));
    let mut broken = Vec::new();
    if u + SAME_AREA < a.max(b) {
        broken.push("union smaller than a part".to_owned());
    }
    if i > a.min(b) + SAME_AREA {
        broken.push("intersection larger than a part".to_owned());
    }
    if (u + i - a - b).abs() > SAME_AREA {
        broken.push("union + intersection differs from A + B".to_owned());
    }
    if (d + i - a).abs() > SAME_AREA {
        broken.push("difference + intersection differs from A".to_owned());
    }
    match offset_op(library, &fixture.a, 0.0) {
        Ok(same) if (area(&same) - a).abs() <= SAME_AREA => {}
        Ok(_) => broken.push("offset by zero changes it".to_owned()),
        Err(why) => broken.push(format!("offset by zero refused: {why}")),
    }
    broken
}

fn next(seed: &mut u64) -> f64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    (*seed % 1_000_000) as f64 / 1_000_000.0
}

/// The copper of a made-up board: round and square pads and tracks, about one shape for each
/// 4 square millimetres.
fn board(count: usize) -> Vec<Vec<(f64, f64)>> {
    let side = (count as f64 * 4.0).sqrt();
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    (0..count)
        .map(|n| {
            let (x, y) = (next(&mut seed) * side, next(&mut seed) * side);
            match n % 3 {
                0 => circle(x, y, 0.4 + next(&mut seed) * 0.4, 16),
                1 => square(x, y, 0.5 + next(&mut seed), 0.5 + next(&mut seed)),
                _ => capsule(
                    (x, y),
                    (
                        x + next(&mut seed) * 4.0 - 2.0,
                        y + next(&mut seed) * 4.0 - 2.0,
                    ),
                    0.25,
                ),
            }
        })
        .collect()
}

fn main() {
    println!("# Geometry comparison\n");
    println!("Areas in mm2. Fill rule even-odd; arc tolerance {ARC_TOLERANCE} mm.\n");

    for (title, what) in [
        ("Union", 0),
        ("Intersection", 1),
        ("Difference", 2),
        ("Offset +0.5 mm of A", 3),
        ("Offset -0.2 mm of A", 4),
    ] {
        println!("## {title}\n");
        println!("| Fixture | eh3d-geometry | i_overlay | clipper2 |");
        println!("| --- | --- | --- | --- |");
        for fixture in fixtures() {
            let cells: Vec<String> = LIBRARIES
                .iter()
                .map(|&l| {
                    cell(&match what {
                        0 => boolean_op(l, Op::Union, &fixture.a, &fixture.b),
                        1 => boolean_op(l, Op::Intersection, &fixture.a, &fixture.b),
                        2 => boolean_op(l, Op::Difference, &fixture.a, &fixture.b),
                        3 => offset_op(l, &fixture.a, 0.5),
                        _ => offset_op(l, &fixture.a, -0.2),
                    })
                })
                .collect();
            println!("| {} | {} |", fixture.name, cells.join(" | "));
        }
        println!();
    }

    println!("## Properties that did not hold\n");
    println!("| Fixture | Library | What |");
    println!("| --- | --- | --- |");
    for fixture in fixtures() {
        for library in LIBRARIES {
            let broken = properties(library, &fixture);
            if !broken.is_empty() {
                println!(
                    "| {} | {} | {} |",
                    fixture.name,
                    library.name(),
                    broken.join("; ")
                );
            }
        }
    }

    println!("\n## Time\n");
    println!("Union of the copper of a made-up board, then that union grown by 0.2 mm; one run, seconds.\n");
    println!("| Shapes | Library | Union | Area | Offset | Area |");
    println!("| --- | --- | --- | --- | --- | --- |");
    let mut too_slow: Vec<&'static str> = Vec::new();
    for count in [100, 1000, 4000] {
        let shapes = board(count);
        for library in LIBRARIES {
            if too_slow.contains(&library.name()) {
                println!("| {count} | {} | not run | - | - | - |", library.name());
                continue;
            }
            let started = Instant::now();
            let union = union_many(library, &shapes);
            let union_time = started.elapsed().as_secs_f64();
            let started = Instant::now();
            let grown = union
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|u| offset_op(library, u, 0.2));
            let offset_time = started.elapsed().as_secs_f64();
            println!(
                "| {count} | {} | {union_time:.4} | {} | {offset_time:.4} | {} |",
                library.name(),
                cell(&union),
                cell(&grown)
            );
            if union_time + offset_time > STOP_AFTER_SECONDS {
                too_slow.push(library.name());
            }
        }
    }
}
