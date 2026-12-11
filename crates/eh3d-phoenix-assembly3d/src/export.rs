// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-assembly3d/src/export.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The scene as a simplified model: the board as a prism of its outline and its thickness, and
//! each component as a box or, in OBJ and glTF, with the shape of its model file; written as OBJ,
//! glTF and STEP. The copper, the pads and the holes are not in it, the OBJ file has no colours and
//! the STEP file keeps the boxes; [`export_note`] says so as a finding.
use crate::codes::{Finding, Severity, EXPORT_SIMPLIFIED};
use crate::geom::P;
use crate::glb::ShapeNode;
use crate::prism::{prisms_obj, prisms_step, safe_name, Prism};
use crate::scene::{millimetres, Part3d, Scene3d};

/// The prisms of a scene: the board first (when its outline has at least three points), then the
/// components by reference.
pub fn scene_prisms(scene: &Scene3d) -> Vec<Prism> {
    prisms_of(scene, |_| true)
}

/// The board and the boxes of the components that `wanted` takes.
fn prisms_of(scene: &Scene3d, wanted: impl Fn(&Part3d) -> bool) -> Vec<Prism> {
    let mut out = Vec::with_capacity(scene.parts.len() + 1);
    if scene.outline.len() >= 3 {
        out.push(Prism {
            name: "board".to_owned(),
            base: scene.outline.clone(),
            z_low: 0,
            z_high: scene.thickness_nm,
        });
    }
    for part in scene.parts.iter().filter(|p| wanted(p)) {
        let base: Vec<P> = part.corners.to_vec();
        out.push(Prism {
            name: part.reference.clone(),
            base,
            z_low: part.z_min,
            z_high: part.z_max,
        });
    }
    out
}

/// The components that have a shape, with their triangles on the board.
fn shape_nodes(scene: &Scene3d) -> Vec<ShapeNode> {
    scene
        .parts
        .iter()
        .filter_map(|p| {
            let shape = p.shape.as_ref()?;
            Some(ShapeNode {
                name: p.reference.clone(),
                parts: shape.parts().collect(),
            })
        })
        .collect()
}

/// The scene as an OBJ file: the board and the boxes first, then each component with a shape.
pub fn scene_obj(scene: &Scene3d) -> String {
    let boxes = prisms_of(scene, |p| p.shape.is_none());
    let mut out = prisms_obj(&boxes);
    let mut written: usize = boxes
        .iter()
        .filter(|p| p.base.len() >= 3)
        .map(|p| 2 * p.base.len())
        .sum();
    for node in shape_nodes(scene) {
        out.push_str(&format!("o {}\n", safe_name(&node.name)));
        for (_, triangles) in &node.parts {
            for triangle in triangles {
                for v in triangle {
                    out.push_str(&format!(
                        "v {} {} {}\n",
                        millimetres(v[0]),
                        millimetres(v[1]),
                        millimetres(v[2])
                    ));
                }
                out.push_str(&format!(
                    "f {} {} {}\n",
                    written + 1,
                    written + 2,
                    written + 3
                ));
                written += 3;
            }
        }
    }
    out
}

/// The scene as a STEP file: the board and each component as a prism (the shapes are not in it).
pub fn scene_step(scene: &Scene3d) -> String {
    prisms_step(&scene_prisms(scene))
}

/// The scene as a binary glTF file (profile `phoenix-board-glb/1`, `docs/ASSEMBLY3D.md`): the board and
/// each component as a prism or with its shape and its colours, the other colours from
/// `config/glb_profile.cfg`.
pub fn scene_glb(scene: &Scene3d) -> Result<Vec<u8>, crate::glb::GlbError> {
    let profile = crate::glb::parse_profile(crate::glb::PROFILE_TEXT)?;
    crate::glb::prisms_and_shapes_glb(
        &prisms_of(scene, |p| p.shape.is_none()),
        &shape_nodes(scene),
        &profile,
        &std::collections::BTreeMap::new(),
    )
}

/// The finding that tells that the export is a simplified model.
pub fn export_note(scene: &Scene3d) -> Finding {
    let shaped = scene.parts.iter().filter(|p| p.shape.is_some()).count();
    let mut detail = format!(
        "{} components as boxes and the board as a prism of its outline; copper, pads, holes and the real shape of the parts are not in the file",
        scene.parts.len()
    );
    if shaped > 0 {
        detail = format!(
            "{shaped} components with the shape of their model in OBJ (no colours) and glTF, {} as boxes; STEP has every component as a box; copper, pads and holes are not in the file",
            scene.parts.len() - shaped
        );
    }
    Finding::new(EXPORT_SIMPLIFIED, Severity::Info, None, detail)
}
