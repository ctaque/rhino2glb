//! Binary glTF (.glb) exporter, ported from engine/export/exportergltf.js.
//!
//! Differences from the original fork, on purpose:
//! - the node hierarchy is written with node matrices and each mesh is stored
//!   once (3DS instances share their mesh) instead of being baked per instance;
//! - `--y-up` can wrap the scene in a Z-up -> Y-up root node;
//! - Phong materials get `metallicFactor: 0` (the glTF default of 1 makes them
//!   look dark and metallic);
//! - only PNG/JPEG textures are embedded (the only formats glTF allows).

use std::collections::HashMap;

use serde_json::{json, Map, Value};

use crate::geometry::{Vec2, Vec3};
use crate::model::{srgb_to_linear, Material, Mesh, Model, Rgb, TextureMap};

const COMPONENT_UINT32: u32 = 5125;
const COMPONENT_FLOAT: u32 = 5126;

#[derive(Clone, Debug, Default)]
pub struct ExportOptions {
    /// Rotate the scene so that the 3DS Z-up axis becomes the glTF Y-up axis.
    pub y_up: bool,
}

#[derive(Default)]
struct Primitive {
    material: usize,
    indices: Vec<u32>,
    positions: Vec<f32>,
    normals: Vec<f32>,
    uvs: Vec<f32>,
}

struct PrimitiveVertex {
    index: u32,
    normal: Vec3,
    uv: Option<Vec2>,
}

/// Splits a mesh in one primitive per material, deduplicating identical
/// vertex/normal/uv combinations (engine/model/meshbuffer.js).
fn mesh_to_primitives(mesh: &Mesh) -> Vec<Primitive> {
    let mut order: Vec<usize> = (0..mesh.triangles.len()).collect();
    order.sort_by_key(|&i| mesh.triangles[i].mat.unwrap_or(0)); // stable, like JS

    let force_uvs = !mesh.uvs.is_empty();
    let mut prims: Vec<Primitive> = Vec::new();
    let mut lookup: HashMap<usize, Vec<PrimitiveVertex>> = HashMap::new();

    for ti in order {
        let t = &mesh.triangles[ti];
        let mat = t.mat.unwrap_or(0);
        if prims.last().map(|p| p.material) != Some(mat) {
            prims.push(Primitive {
                material: mat,
                ..Default::default()
            });
            lookup.clear();
        }
        let prim = prims.last_mut().unwrap();
        let normals = t.n.expect("normals are computed during finalization");
        for k in 0..3 {
            let vi = t.v[k];
            let normal = mesh.normals[normals[k]];
            let uv = match t.uv {
                Some(uvi) => Some(mesh.uvs[uvi[k]]),
                None if force_uvs => Some(Vec2::new(0.0, 0.0)),
                None => None,
            };
            let candidates = lookup.entry(vi).or_default();
            let existing = candidates.iter().find(|pv| {
                pv.normal.approx_eq(&normal)
                    && match (pv.uv, uv) {
                        (None, None) => true,
                        (Some(a), Some(b)) => a.approx_eq(&b),
                        _ => false,
                    }
            });
            if let Some(pv) = existing {
                prim.indices.push(pv.index);
                continue;
            }
            let index = (prim.positions.len() / 3) as u32;
            let p = mesh.vertices[vi];
            prim.indices.push(index);
            prim.positions.extend([p.x as f32, p.y as f32, p.z as f32]);
            prim.normals.extend([normal.x as f32, normal.y as f32, normal.z as f32]);
            if let Some(uv) = uv {
                // glTF has its V axis pointing down.
                prim.uvs.extend([uv.x as f32, -uv.y as f32]);
            }
            candidates.push(PrimitiveVertex { index, normal, uv });
        }
    }
    prims
}

fn push_f32s(buf: &mut Vec<u8>, data: &[f32]) {
    for v in data {
        buf.extend_from_slice(&v.to_le_bytes());
    }
}

fn add_buffer_view(json: &mut Value, offset: usize, length: usize) -> usize {
    let views = json["bufferViews"].as_array_mut().unwrap();
    views.push(json!({ "buffer": 0, "byteOffset": offset, "byteLength": length }));
    views.len() - 1
}

fn add_accessor(json: &mut Value, accessor: Value) -> usize {
    let accessors = json["accessors"].as_array_mut().unwrap();
    accessors.push(accessor);
    accessors.len() - 1
}

fn exported_name(name: &str, default: &str) -> String {
    if name.is_empty() {
        default.to_string()
    } else {
        name.to_string()
    }
}

fn color_to_linear(c: Rgb) -> [f64; 3] {
    [
        srgb_to_linear(c.r as f64 / 255.0),
        srgb_to_linear(c.g as f64 / 255.0),
        srgb_to_linear(c.b as f64 / 255.0),
    ]
}

fn image_mime_type(texture: &TextureMap) -> Option<&'static str> {
    let data = texture.buffer.as_deref()?;
    if data.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("image/png")
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else {
        None
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

struct TextureWriter<'a> {
    /// Image bytes appended after the geometry, in order.
    images: Vec<&'a [u8]>,
    offset: usize,
    by_name: HashMap<String, usize>,
    pub warnings: Vec<String>,
}

impl<'a> TextureWriter<'a> {
    fn texture_info(&mut self, json: &mut Value, texture: &'a TextureMap) -> Option<Value> {
        if !texture.is_valid() {
            return None;
        }
        let name = file_name(&texture.name).to_string();
        let index = match self.by_name.get(&name) {
            Some(&i) => i,
            None => {
                let Some(mime) = image_mime_type(texture) else {
                    self.warnings.push(format!(
                        "texture \"{}\" is not PNG or JPEG, it was not embedded",
                        texture.name
                    ));
                    return None;
                };
                let data = texture.buffer.as_deref().unwrap();
                let view = add_buffer_view(json, self.offset, data.len());
                self.offset += data.len();
                self.images.push(data);
                let obj = json.as_object_mut().unwrap();
                let images = obj.entry("images").or_insert_with(|| json!([]));
                let image_index = images.as_array().unwrap().len();
                images
                    .as_array_mut()
                    .unwrap()
                    .push(json!({ "bufferView": view, "mimeType": mime }));
                let textures = obj.entry("textures").or_insert_with(|| json!([]));
                let textures = textures.as_array_mut().unwrap();
                textures.push(json!({ "source": image_index }));
                let index = textures.len() - 1;
                self.by_name.insert(name, index);
                index
            }
        };

        let mut info = json!({ "index": index });
        if texture.has_transformation() {
            let used = json
                .as_object_mut()
                .unwrap()
                .entry("extensionsUsed")
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .unwrap();
            if !used.iter().any(|e| e == "KHR_texture_transform") {
                used.push(json!("KHR_texture_transform"));
            }
            info["extensions"] = json!({
                "KHR_texture_transform": {
                    "offset": [texture.offset.x, -texture.offset.y],
                    "scale": [texture.scale.x, texture.scale.y],
                    "rotation": -texture.rotation,
                }
            });
        }
        Some(info)
    }
}

fn export_material<'a>(json: &mut Value, material: &'a Material, textures: &mut TextureWriter<'a>) -> Value {
    let [r, g, b] = color_to_linear(material.color);
    let mut pbr = Map::new();
    pbr.insert("baseColorFactor".into(), json!([r, g, b, material.opacity]));
    pbr.insert("metallicFactor".into(), json!(0.0));
    pbr.insert("roughnessFactor".into(), json!(1.0));

    if let Some(info) = material.diffuse_map.as_ref().and_then(|t| textures.texture_info(json, t)) {
        // 3DS diffuse maps replace the diffuse color (multiplyDiffuseMap = false).
        pbr.insert("baseColorFactor".into(), json!([1.0, 1.0, 1.0, material.opacity]));
        pbr.insert("baseColorTexture".into(), info);
    }

    json!({
        "name": exported_name(&material.name, "Material"),
        "pbrMetallicRoughness": pbr,
        "emissiveFactor": color_to_linear(material.emissive),
        "doubleSided": true,
        "alphaMode": if material.transparent { "BLEND" } else { "OPAQUE" },
    })
}

/// Writes the model as a binary glTF 2.0 file. Returns the file bytes and warnings.
pub fn export_glb(model: &Model, options: &ExportOptions) -> (Vec<u8>, Vec<String>) {
    let mut json = json!({
        "asset": { "generator": "tds2glb (port of xslasd/step2glb)", "version": "2.0" },
        "scene": 0,
        "scenes": [{ "nodes": [] }],
        "nodes": [],
        "materials": [],
        "meshes": [],
        "buffers": [],
        "bufferViews": [],
        "accessors": [],
    });

    // ----- geometry -----
    let mut bin: Vec<u8> = Vec::new();
    for mesh in &model.meshes {
        let mut prims_json = Vec::new();
        for prim in mesh_to_primitives(mesh) {
            let mut attributes = Map::new();

            let off = bin.len();
            for i in &prim.indices {
                bin.extend_from_slice(&i.to_le_bytes());
            }
            let view = add_buffer_view(&mut json, off, bin.len() - off);
            let indices = add_accessor(
                &mut json,
                json!({ "bufferView": view, "byteOffset": 0, "componentType": COMPONENT_UINT32,
                        "count": prim.indices.len(), "type": "SCALAR" }),
            );

            let (mut min, mut max) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
            for p in prim.positions.chunks_exact(3) {
                for k in 0..3 {
                    min[k] = min[k].min(p[k]);
                    max[k] = max[k].max(p[k]);
                }
            }
            let off = bin.len();
            push_f32s(&mut bin, &prim.positions);
            let view = add_buffer_view(&mut json, off, bin.len() - off);
            let acc = add_accessor(
                &mut json,
                json!({ "bufferView": view, "byteOffset": 0, "componentType": COMPONENT_FLOAT,
                        "count": prim.positions.len() / 3, "min": min, "max": max, "type": "VEC3" }),
            );
            attributes.insert("POSITION".into(), json!(acc));

            let off = bin.len();
            push_f32s(&mut bin, &prim.normals);
            let view = add_buffer_view(&mut json, off, bin.len() - off);
            let acc = add_accessor(
                &mut json,
                json!({ "bufferView": view, "byteOffset": 0, "componentType": COMPONENT_FLOAT,
                        "count": prim.normals.len() / 3, "type": "VEC3" }),
            );
            attributes.insert("NORMAL".into(), json!(acc));

            if !prim.uvs.is_empty() {
                let off = bin.len();
                push_f32s(&mut bin, &prim.uvs);
                let view = add_buffer_view(&mut json, off, bin.len() - off);
                let acc = add_accessor(
                    &mut json,
                    json!({ "bufferView": view, "byteOffset": 0, "componentType": COMPONENT_FLOAT,
                            "count": prim.uvs.len() / 2, "type": "VEC2" }),
                );
                attributes.insert("TEXCOORD_0".into(), json!(acc));
            }

            prims_json.push(json!({
                "attributes": attributes,
                "indices": indices,
                "mode": 4,
                "material": prim.material,
            }));
        }
        json["meshes"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "name": exported_name(&mesh.name, "Mesh"), "primitives": prims_json }));
    }

    // ----- nodes -----
    let mut nodes: Vec<Value> = Vec::new();
    fn export_node(model: &Model, index: usize, nodes: &mut Vec<Value>) -> Option<usize> {
        let node = &model.nodes[index];
        let mut obj = Map::new();
        if !node.name.is_empty() {
            obj.insert("name".into(), json!(node.name));
        }
        if !node.matrix.is_identity() {
            obj.insert("matrix".into(), json!(node.matrix.0));
        }
        let me = nodes.len();
        nodes.push(Value::Null);

        let mut children = Vec::new();
        if node.meshes.len() == 1 {
            obj.insert("mesh".into(), json!(node.meshes[0]));
        } else {
            for &m in &node.meshes {
                children.push(nodes.len());
                nodes.push(json!({ "name": exported_name(&model.meshes[m].name, "Mesh"), "mesh": m }));
            }
        }
        for &c in &node.children {
            if let Some(ci) = export_node(model, c, nodes) {
                children.push(ci);
            }
        }
        if !children.is_empty() {
            obj.insert("children".into(), json!(children));
        }
        nodes[me] = Value::Object(obj);
        Some(me)
    }

    let root = &model.nodes[Model::ROOT];
    let mut top: Vec<usize> = Vec::new();
    let wrapper = if options.y_up {
        nodes.push(json!({
            "name": "Z_UP_TO_Y_UP",
            // Column-major: x -> x, y -> -z, z -> y
            "matrix": [1.0, 0.0, 0.0, 0.0,  0.0, 0.0, -1.0, 0.0,  0.0, 1.0, 0.0, 0.0,  0.0, 0.0, 0.0, 1.0],
        }));
        Some(0)
    } else {
        None
    };
    for &m in &root.meshes {
        top.push(nodes.len());
        nodes.push(json!({ "name": exported_name(&model.meshes[m].name, "Mesh"), "mesh": m }));
    }
    for &c in &root.children {
        if let Some(ci) = export_node(model, c, &mut nodes) {
            top.push(ci);
        }
    }
    let scene_nodes = match wrapper {
        Some(w) => {
            if !top.is_empty() {
                nodes[w]["children"] = json!(top);
            }
            vec![w]
        }
        None => top,
    };
    json["nodes"] = json!(nodes);
    json["scenes"][0]["nodes"] = json!(scene_nodes);

    // ----- materials & textures -----
    let mut textures = TextureWriter {
        images: Vec::new(),
        offset: bin.len(),
        by_name: HashMap::new(),
        warnings: Vec::new(),
    };
    for material in &model.materials {
        let m = export_material(&mut json, material, &mut textures);
        json["materials"].as_array_mut().unwrap().push(m);
    }
    for img in &textures.images {
        bin.extend_from_slice(img);
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    json["buffers"].as_array_mut().unwrap().push(json!({ "byteLength": bin.len() }));

    // ----- GLB container -----
    let mut json_bytes = serde_json::to_vec(&json).expect("JSON serialization");
    while json_bytes.len() % 4 != 0 {
        json_bytes.push(b' ');
    }
    let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total);
    glb.extend_from_slice(&0x4654_6C67u32.to_le_bytes()); // "glTF"
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total as u32).to_le_bytes());
    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x4E4F_534Au32.to_le_bytes()); // "JSON"
    glb.extend_from_slice(&json_bytes);
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x004E_4942u32.to_le_bytes()); // "BIN\0"
    glb.extend_from_slice(&bin);

    (glb, textures.warnings)
}
