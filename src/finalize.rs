//! Model finalization, ported from engine/model/modelfinalization.js:
//! removes empty meshes and nodes, computes normals (smoothing groups),
//! assigns a default material to faces without one.

use crate::geometry::{triangle_normal, Vec3};
use crate::model::{Material, Mesh, Model, Rgb};

pub fn finalize_model(model: &mut Model, default_color: Rgb) {
    // Meshes
    let mut i = 0;
    while i < model.meshes.len() {
        if model.meshes[i].triangles.is_empty() {
            model.remove_mesh(i);
            continue;
        }
        i += 1;
    }

    let mut default_material: Option<usize> = None;
    for mi in 0..model.meshes.len() {
        let needs_default = model.meshes[mi].triangles.iter().any(|t| t.mat.is_none());
        if needs_default && default_material.is_none() {
            model.materials.push(Material {
                color: default_color,
                is_default: true,
                ..Default::default()
            });
            default_material = Some(model.materials.len() - 1);
        }
        finalize_mesh(&mut model.meshes[mi], default_material);
    }

    finalize_nodes(model);
}

fn finalize_mesh(mesh: &mut Mesh, default_material: Option<usize>) {
    let mut needs_curve_normals = false;
    for ti in 0..mesh.triangles.len() {
        let t = &mesh.triangles[ti];
        if t.n.is_none() {
            if matches!(t.curve, None | Some(0)) {
                let [a, b, c] = t.v;
                let n = triangle_normal(&mesh.vertices[a], &mesh.vertices[b], &mesh.vertices[c]);
                let ni = mesh.add_normal(n);
                mesh.triangles[ti].n = Some([ni; 3]);
            } else {
                needs_curve_normals = true;
            }
        }
        let t = &mut mesh.triangles[ti];
        if t.curve.is_none() {
            t.curve = Some(0);
        }
        if t.mat.is_none() {
            t.mat = default_material;
        }
    }

    if needs_curve_normals {
        calculate_curve_normals(mesh);
    }
}

/// Smooth normals: average the (distinct) normals of the neighbouring faces
/// that share the same smoothing group.
fn calculate_curve_normals(mesh: &mut Mesh) {
    let mut tri_normals = Vec::with_capacity(mesh.triangles.len());
    let mut vertex_to_tris: Vec<Vec<usize>> = vec![Vec::new(); mesh.vertices.len()];
    for (ti, t) in mesh.triangles.iter().enumerate() {
        let [a, b, c] = t.v;
        tri_normals.push(triangle_normal(&mesh.vertices[a], &mesh.vertices[b], &mesh.vertices[c]));
        for &v in &t.v {
            vertex_to_tris[v].push(ti);
        }
    }

    for ti in 0..mesh.triangles.len() {
        if mesh.triangles[ti].n.is_some() {
            continue;
        }
        let curve = mesh.triangles[ti].curve;
        let verts = mesh.triangles[ti].v;
        let mut ns = [0usize; 3];
        for (k, &v) in verts.iter().enumerate() {
            let mut unique: Vec<Vec3> = Vec::new();
            for &nt in &vertex_to_tris[v] {
                if mesh.triangles[nt].curve == curve {
                    let n = tri_normals[nt];
                    if !unique.iter().any(|u| u.approx_eq(&n)) {
                        unique.push(n);
                    }
                }
            }
            let mut avg = Vec3::default();
            for u in &unique {
                avg = avg.add(u);
            }
            let avg = avg.scale(1.0 / unique.len() as f64).normalized();
            ns[k] = mesh.add_normal(avg);
        }
        mesh.triangles[ti].n = Some(ns);
    }
}

/// Removes nodes that have neither meshes nor (non-empty) children.
fn finalize_nodes(model: &mut Model) {
    fn collect(model: &Model, node: usize, out: &mut Vec<usize>) {
        for &c in &model.nodes[node].children {
            if model.nodes[c].is_empty() {
                out.push(c);
            }
            collect(model, c, out);
        }
    }

    let mut empty = Vec::new();
    collect(model, Model::ROOT, &mut empty);
    let mut i = 0;
    while i < empty.len() {
        let node = empty[i];
        i += 1;
        let Some(parent) = model.nodes[node].parent else { continue };
        model.nodes[parent].children.retain(|&c| c != node);
        model.nodes[node].parent = None;
        if model.nodes[parent].is_empty() {
            empty.push(parent);
        }
    }
}
