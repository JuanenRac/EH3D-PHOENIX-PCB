// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-assembly3d/tests/shapes.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The shapes of model files on a board: VRML and STEP written for these tests, placed by the
//! table and the footprint, with their colours in the exports and the findings of what is not read.

use eh3d_phoenix_assembly3d::codes::{
    LIMIT_EXCEEDED, MODEL_INVALID, MODEL_PARTIAL, MODEL_UNVERIFIED, STEP_REPLACED,
};
use eh3d_phoenix_assembly3d::{
    build_scene, export_note, load_model, scene_glb, scene_obj, scene_step, AssemblySettings,
    ModelTable, PartSource, Scene3d, SolidKind,
};
use eh3d_phoenix_board::{Board, Component, Footprint, Id, Side};
use eh3d_phoenix_model::{ObjectId, Point, Udeg};

const MM: i64 = 1_000_000;

fn id(n: u32) -> Id {
    ObjectId::from_parts(1_700_000_000_000, (n & 0xfff) as u16, u64::from(n)).unwrap()
}

fn pt(x: i64, y: i64) -> Point {
    Point::from_nm(x, y).unwrap()
}

/// A board of 40 mm by 40 mm with one component of the footprint `PART` at (10, 20) mm.
fn board(degrees: i64, side: Side) -> Board {
    let mut b = Board {
        name: "shapes".to_owned(),
        outline: vec![
            pt(0, 0),
            pt(40 * MM, 0),
            pt(40 * MM, 40 * MM),
            pt(0, 40 * MM),
        ],
        ..Board::default()
    };
    b.footprints.insert(
        id(10),
        Footprint {
            name: "PART".to_owned(),
            pads: Default::default(),
        },
    );
    b.components.insert(
        id(100),
        Component {
            refdes: "U1".to_owned(),
            value: String::new(),
            symbol: None,
            footprint: id(10),
            at: pt(10 * MM, 20 * MM),
            rotation: Udeg::new(degrees * 1_000_000).unwrap(),
            side,
        },
    );
    b
}

/// A wedge: a triangle 2 units along x, 1 along y, with its top corner 1 up, in gold, and a node
/// that the reader does not take. One unit of VRML is 2.54 mm.
const WEDGE: &str = "#VRML V2.0 utf8\n\
Shape { appearance Appearance { material Material { diffuseColor 1 0.8 0 } }\n\
  geometry IndexedFaceSet { coordIndex [0 2 1 -1 0 1 3 -1 1 2 3 -1 2 0 3 -1]\n\
  coord Coordinate { point [0 0 0, 2 0 0, 0 1 0, 0 0 1] } } }\n\
Text { string [\"U\"] }\n";

fn scene_with(
    row: &str,
    model: &str,
    degrees: i64,
    side: Side,
    settings: &AssemblySettings,
) -> Scene3d {
    let table = ModelTable::parse(
        &format!("footprint,model,dx_mm,dy_mm,dz_mm,rot_x_deg,rot_y_deg,rot_z_deg,scale\n{row}\n"),
        10,
    )
    .unwrap();
    let mut resolve = |name: &str| load_model(name, model.as_bytes(), settings);
    build_scene(
        &board(degrees, side),
        Some(1_600_000),
        &table,
        settings,
        &mut resolve,
    )
    .unwrap()
}

fn scene(row: &str, degrees: i64, side: Side) -> Scene3d {
    scene_with(row, WEDGE, degrees, side, &AssemblySettings::default())
}

fn codes(scene: &Scene3d) -> Vec<&str> {
    scene.findings.iter().map(|f| f.code).collect()
}

#[test]
fn a_vrml_model_stands_on_the_board_with_its_shape() {
    let scene = scene("PART,wedge.wrl,,,,,,,", 0, Side::Top);
    let part = &scene.parts[0];
    assert_eq!(part.source, PartSource::VrmlShape);
    assert_eq!(
        part.plane_bounds(),
        ((10 * MM, 20 * MM), (15_080_000, 22_540_000))
    );
    assert_eq!((part.z_min, part.z_max), (1_600_000, 4_140_000));
    let shape = part.shape.as_ref().unwrap();
    let parts: Vec<_> = shape.parts().collect();
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].0, Some([255, 204, 0]));
    assert_eq!(parts[0].1.len(), 4);
    // the node that is not read is told
    assert_eq!(codes(&scene), vec![MODEL_PARTIAL]);
    assert!(scene.findings[0].detail.contains("Text"));
}

#[test]
fn the_scale_the_turns_and_the_shift_of_the_table_are_applied_in_that_order() {
    // scaled by 2: 10.16 x 5.08 x 5.08 mm; turned a quarter around x: y becomes the height and
    // the height goes to -y; then moved 1 mm along x
    let scene = scene("PART,wedge.wrl,1,,,90,,,2", 0, Side::Top);
    let part = &scene.parts[0];
    assert_eq!(
        part.plane_bounds(),
        ((11 * MM, 14_920_000), (21_160_000, 20 * MM))
    );
    assert_eq!((part.z_min, part.z_max), (1_600_000, 6_680_000));
}

#[test]
fn the_component_turns_the_shape_and_the_bottom_side_hangs_it_below() {
    let scene = scene("PART,wedge.wrl,,,,,,,", 90, Side::Bottom);
    let part = &scene.parts[0];
    // mirrored along x, then a quarter turn of the component
    assert_eq!(
        part.plane_bounds(),
        ((7_460_000, 14_920_000), (10 * MM, 20 * MM))
    );
    assert_eq!((part.z_min, part.z_max), (-2_540_000, 0));
    let shape = part.shape.as_ref().unwrap();
    for (_, triangles) in shape.parts() {
        for v in triangles.iter().flatten() {
            assert!((7_460_000..=10 * MM).contains(&v[0]), "{v:?}");
            assert!((14_920_000..=20 * MM).contains(&v[1]), "{v:?}");
            assert!((-2_540_000..=0).contains(&v[2]), "{v:?}");
        }
    }
}

#[test]
fn a_turn_that_is_not_a_quarter_keeps_a_tight_box() {
    let scene = scene("PART,wedge.wrl,,,,,,45,", 0, Side::Top);
    let (low, high) = scene.parts[0].plane_bounds();
    // the corners (0,0), (5.08,0), (0,2.54) turned by 45 degrees
    assert_eq!(low, (10 * MM - 1_796_051, 20 * MM));
    assert_eq!(high, (10 * MM + 3_592_102, 20 * MM + 3_592_102));
}

#[test]
fn the_exports_carry_the_shape_and_its_colour() {
    let scene = scene("PART,wedge.wrl,,,,,,,", 0, Side::Top);
    let obj = scene_obj(&scene);
    assert!(obj.contains("o board\n") && obj.contains("o U1\n"));
    // the 8 corners of the board and 3 for each of the 4 triangles
    assert_eq!(obj.lines().filter(|l| l.starts_with("v ")).count(), 8 + 12);
    assert!(obj.contains("f 18 19 20\n"), "{obj}");
    let glb = scene_glb(&scene).unwrap();
    let text = String::from_utf8_lossy(&glb);
    assert!(text.contains("colour_ffcc00"));
    assert!(text.contains("phoenix:U1"));
    // STEP keeps the box and the note says so
    assert!(scene_step(&scene).contains("U1"));
    let note = export_note(&scene);
    assert!(note.detail.contains("STEP has every component as a box"));
}

#[test]
fn a_damaged_model_is_a_finding_and_the_component_is_left_out() {
    for text in ["#VRML V2.0 utf8\nShape {", "#VRML V2.0 utf8\n"] {
        let scene = scene_with(
            "PART,bad.wrl,,,,,,,",
            text,
            0,
            Side::Top,
            &AssemblySettings::default(),
        );
        assert!(scene.parts.is_empty());
        assert_eq!(codes(&scene), vec![MODEL_INVALID], "{text}");
    }
    let small = AssemblySettings {
        max_model_triangles: 2,
        ..AssemblySettings::default()
    };
    let scene = scene_with("PART,wedge.wrl,,,,,,,", WEDGE, 0, Side::Top, &small);
    assert_eq!(codes(&scene), vec![LIMIT_EXCEEDED]);
}

#[test]
fn past_the_triangles_of_the_scene_a_component_is_a_box_and_it_is_said() {
    let none = AssemblySettings {
        max_scene_triangles: 0,
        ..AssemblySettings::default()
    };
    let scene = scene_with("PART,wedge.wrl,,,,,,,", WEDGE, 0, Side::Top, &none);
    assert!(scene.parts[0].shape.is_none());
    assert!(codes(&scene).contains(&LIMIT_EXCEEDED));
}

/// A STEP assembly of one tetrahedron of 10 mm placed twice, 20 mm apart.
fn step_assembly() -> String {
    let mut s = String::from("ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n");
    s.push_str("#9000=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));\n");
    for (i, p) in ["0.,0.,0.", "10.,0.,0.", "0.,10.,0.", "0.,0.,10."]
        .iter()
        .enumerate()
    {
        s.push_str(&format!("#{}=CARTESIAN_POINT('',({p}));\n", 10 + i));
    }
    for (k, face) in ["#10,#12,#11", "#10,#11,#13", "#10,#13,#12", "#11,#12,#13"]
        .iter()
        .enumerate()
    {
        s.push_str(&format!("#{}=POLY_LOOP('',({face}));\n", 20 + k));
        s.push_str(&format!(
            "#{}=FACE_OUTER_BOUND('',#{},.T.);\n",
            30 + k,
            20 + k
        ));
        s.push_str(&format!("#{}=FACE('',(#{}));\n", 40 + k, 30 + k));
    }
    s.push_str("#50=CLOSED_SHELL('',(#40,#41,#42,#43));\n#51=FACETED_BREP('pin',#50);\n");
    for (base, name, items) in [(100, "Pin", "#51"), (200, "Comb", "")] {
        s.push_str(&format!("#{base}=PRODUCT('{name}','{name}','',());\n"));
        s.push_str(&format!(
            "#{}=PRODUCT_DEFINITION_FORMATION('','',#{base});\n",
            base + 1
        ));
        s.push_str(&format!(
            "#{}=PRODUCT_DEFINITION('design','',#{},$);\n",
            base + 2,
            base + 1
        ));
        s.push_str(&format!(
            "#{}=PRODUCT_DEFINITION_SHAPE('','',#{});\n",
            base + 3,
            base + 2
        ));
        s.push_str(&format!(
            "#{}=ADVANCED_BREP_SHAPE_REPRESENTATION('{name}',({items}),$);\n",
            base + 4
        ));
        s.push_str(&format!(
            "#{}=SHAPE_DEFINITION_REPRESENTATION(#{},#{});\n",
            base + 5,
            base + 3,
            base + 4
        ));
    }
    for (base, x) in [(300, "0."), (400, "20.")] {
        s.push_str(&format!(
            "#{base}=NEXT_ASSEMBLY_USAGE_OCCURRENCE('{base}','p','',#202,#102,$);\n"
        ));
        s.push_str(&format!(
            "#{}=PRODUCT_DEFINITION_SHAPE('','',#{base});\n",
            base + 1
        ));
        s.push_str(&format!("#{}=CARTESIAN_POINT('',(0.,0.,0.));\n", base + 2));
        s.push_str(&format!(
            "#{}=AXIS2_PLACEMENT_3D('',#{},$,$);\n",
            base + 3,
            base + 2
        ));
        s.push_str(&format!("#{}=CARTESIAN_POINT('',({x},0.,0.));\n", base + 4));
        s.push_str(&format!(
            "#{}=AXIS2_PLACEMENT_3D('',#{},$,$);\n",
            base + 5,
            base + 4
        ));
        s.push_str(&format!(
            "#{}=ITEM_DEFINED_TRANSFORMATION('','',#{},#{});\n",
            base + 6,
            base + 3,
            base + 5
        ));
        s.push_str(&format!(
            "#{}=(REPRESENTATION_RELATIONSHIP('','',#104,#204) \
             REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{}) \
             SHAPE_REPRESENTATION_RELATIONSHIP());\n",
            base + 7,
            base + 6
        ));
        s.push_str(&format!(
            "#{}=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#{},#{});\n",
            base + 8,
            base + 7,
            base + 1
        ));
    }
    s.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    s
}

#[test]
fn a_step_assembly_is_shown_with_each_part_in_its_place() {
    let settings = AssemblySettings::default();
    let solid = load_model("comb.step", step_assembly().as_bytes(), &settings).unwrap();
    assert_eq!(solid.kind, SolidKind::Mesh);
    assert_eq!(
        (solid.min, solid.max),
        ([0; 3], [30 * MM, 10 * MM, 10 * MM])
    );
    let scene = scene_with(
        "PART,comb.step,,,,,,,",
        &step_assembly(),
        0,
        Side::Top,
        &settings,
    );
    let part = &scene.parts[0];
    assert_eq!(part.source, PartSource::StepShape);
    assert_eq!(part.shape.as_ref().unwrap().model.triangle_count(), 8);
    assert_eq!(
        part.plane_bounds(),
        ((10 * MM, 20 * MM), (40 * MM, 30 * MM))
    );
    assert_eq!(codes(&scene), vec![MODEL_UNVERIFIED]);
}

#[test]
fn a_step_shape_that_cannot_be_read_is_a_box_with_the_reason() {
    // an open shell is not a solid, but its corners still give a box
    let text = step_assembly()
        .replace("CLOSED_SHELL", "OPEN_SHELL")
        .replace(
        "#9000=",
        "#60=VERTEX_POINT('',#10);\n#61=VERTEX_POINT('',#11);\n#62=VERTEX_POINT('',#12);\n#9000=",
    );
    let scene = scene_with(
        "PART,open.step,,,,,,,",
        &text,
        0,
        Side::Top,
        &AssemblySettings::default(),
    );
    assert!(scene.parts[0].shape.is_none());
    assert_eq!(codes(&scene), vec![STEP_REPLACED]);
    assert!(
        scene.findings[0].detail.contains("open shell"),
        "{}",
        scene.findings[0].detail
    );
}
