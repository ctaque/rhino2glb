//! 3DS importer, ported from engine/import/importer3ds.js.

use std::collections::HashMap;

use crate::geometry::{is_negative, Matrix, Vec2, Vec3};
use crate::model::{color_component_from_float, Material, Mesh, Model, Node, Rgb, TextureMap, Triangle};
use crate::reader::Reader;
use crate::Error;

mod chunk {
    pub const MAIN3DS: u16 = 0x4D4D;
    pub const EDIT3DS: u16 = 0x3D3D;
    pub const EDIT_MATERIAL: u16 = 0xAFFF;
    pub const MAT_NAME: u16 = 0xA000;
    pub const MAT_AMBIENT: u16 = 0xA010;
    pub const MAT_DIFFUSE: u16 = 0xA020;
    pub const MAT_SPECULAR: u16 = 0xA030;
    pub const MAT_SHININESS: u16 = 0xA040;
    pub const MAT_SHININESS_STRENGTH: u16 = 0xA041;
    pub const MAT_TRANSPARENCY: u16 = 0xA050;
    pub const MAT_COLOR_F: u16 = 0x0010;
    pub const MAT_COLOR: u16 = 0x0011;
    pub const MAT_LIN_COLOR: u16 = 0x0012;
    pub const MAT_LIN_COLOR_F: u16 = 0x0013;
    pub const MAT_TEXMAP: u16 = 0xA200;
    pub const MAT_TEXMAP_NAME: u16 = 0xA300;
    pub const MAT_TEXMAP_UOFFSET: u16 = 0xA358;
    pub const MAT_TEXMAP_VOFFSET: u16 = 0xA35A;
    pub const MAT_TEXMAP_USCALE: u16 = 0xA354;
    pub const MAT_TEXMAP_VSCALE: u16 = 0xA356;
    pub const MAT_TEXMAP_ROTATION: u16 = 0xA35C;
    pub const PERCENTAGE: u16 = 0x0030;
    pub const PERCENTAGE_F: u16 = 0x0031;
    pub const EDIT_OBJECT: u16 = 0x4000;
    pub const OBJ_TRIMESH: u16 = 0x4100;
    pub const TRI_VERTEX: u16 = 0x4110;
    pub const TRI_TEXVERTEX: u16 = 0x4140;
    pub const TRI_FACE: u16 = 0x4120;
    pub const TRI_TRANSFORMATION: u16 = 0x4160;
    pub const TRI_MATERIAL: u16 = 0x4130;
    pub const TRI_SMOOTH: u16 = 0x4150;
    pub const KF3DS: u16 = 0xB000;
    pub const OBJECT_NODE: u16 = 0xB002;
    pub const OBJECT_HIERARCHY: u16 = 0xB010;
    pub const OBJECT_INSTANCE_NAME: u16 = 0xB011;
    pub const OBJECT_PIVOT: u16 = 0xB013;
    pub const OBJECT_POSITION: u16 = 0xB020;
    pub const OBJECT_ROTATION: u16 = 0xB021;
    pub const OBJECT_SCALE: u16 = 0xB022;
    pub const OBJECT_ID: u16 = 0xB030;
}

/// Keyframer node (only the first key of each track is used, like the original).
#[derive(Debug)]
struct Node3ds {
    id: i32,
    name: String,
    parent_id: i32,
    instance_name: String,
    pivot: [f64; 3],
    positions: Vec<[f64; 4]>,
    rotations: Vec<[f64; 4]>,
    scales: Vec<[f64; 4]>,
}

impl Default for Node3ds {
    fn default() -> Self {
        Self {
            id: -1,
            name: String::new(),
            parent_id: -1,
            instance_name: String::new(),
            pivot: [0.0; 3],
            positions: Vec::new(),
            rotations: Vec::new(),
            scales: Vec::new(),
        }
    }
}

/// Returns the bytes of a texture file referenced by the model, if found.
pub type TextureLoader<'a> = dyn FnMut(&str) -> Option<Vec<u8>> + 'a;

pub struct Importer3ds<'l> {
    model: Model,
    material_name_to_index: HashMap<String, usize>,
    mesh_name_to_index: HashMap<String, usize>,
    nodes: Vec<Node3ds>,
    texture_loader: &'l mut TextureLoader<'l>,
}

impl<'l> Importer3ds<'l> {
    pub fn new(texture_loader: &'l mut TextureLoader<'l>) -> Self {
        Self {
            model: Model::default(),
            material_name_to_index: HashMap::new(),
            mesh_name_to_index: HashMap::new(),
            nodes: Vec::new(),
            texture_loader,
        }
    }

    pub fn import(mut self, data: &[u8]) -> Result<Model, Error> {
        let mut reader = Reader::new(data);
        let end = reader.len() as i64;
        self.read_chunks(&mut reader, end, |s, r, id, len| {
            if id == chunk::MAIN3DS {
                s.read_main_chunk(r, len)
            } else {
                skip_chunk(r, len)
            }
        })?;
        Ok(self.model)
    }

    // ----- chunk plumbing -----

    fn read_chunks<'r, F>(&mut self, r: &mut Reader<'r>, end: i64, mut f: F) -> Result<(), Error>
    where
        F: FnMut(&mut Self, &mut Reader<'r>, u16, u32) -> Result<(), Error>,
    {
        while (r.pos() as i64) <= end - 6 {
            let id = r.u16()?;
            let len = r.u32()?;
            if len < 6 {
                return Err(Error::Parse(format!(
                    "invalid chunk 0x{id:04X} of length {len} at byte {}",
                    r.pos() - 6
                )));
            }
            f(self, r, id, len)?;
        }
        Ok(())
    }

    // ----- main / editor -----

    fn read_main_chunk(&mut self, r: &mut Reader, len: u32) -> Result<(), Error> {
        let end = chunk_end(r, len);
        self.read_chunks(r, end, |s, r, id, len| match id {
            chunk::EDIT3DS => s.read_editor_chunk(r, len),
            chunk::KF3DS => s.read_keyframe_chunk(r, len),
            _ => skip_chunk(r, len),
        })?;
        self.build_node_hierarchy();
        Ok(())
    }

    fn read_editor_chunk(&mut self, r: &mut Reader, len: u32) -> Result<(), Error> {
        let end = chunk_end(r, len);
        self.read_chunks(r, end, |s, r, id, len| match id {
            chunk::EDIT_MATERIAL => s.read_material_chunk(r, len),
            chunk::EDIT_OBJECT => s.read_object_chunk(r, len),
            _ => skip_chunk(r, len),
        })
    }

    // ----- materials -----

    fn read_material_chunk(&mut self, r: &mut Reader, len: u32) -> Result<(), Error> {
        let mut material = Material::default();
        let mut shininess: Option<f64> = None;
        let mut shininess_strength: Option<f64> = None;
        let end = chunk_end(r, len);
        self.read_chunks(r, end, |s, r, id, len| {
            match id {
                chunk::MAT_NAME => material.name = read_name(r)?,
                chunk::MAT_AMBIENT => material.ambient = s.read_color_chunk(r, len)?,
                chunk::MAT_DIFFUSE => material.color = s.read_color_chunk(r, len)?,
                chunk::MAT_SPECULAR => material.specular = s.read_color_chunk(r, len)?,
                chunk::MAT_SHININESS => shininess = Some(s.read_percentage_chunk(r, len)?),
                chunk::MAT_SHININESS_STRENGTH => shininess_strength = Some(s.read_percentage_chunk(r, len)?),
                chunk::MAT_TRANSPARENCY => {
                    material.opacity = 1.0 - s.read_percentage_chunk(r, len)?;
                    material.update_transparency();
                }
                chunk::MAT_TEXMAP => {
                    material.diffuse_map = Some(s.read_texture_map_chunk(r, len)?);
                    material.update_transparency();
                }
                _ => skip_chunk(r, len)?,
            }
            Ok(())
        })?;

        if let (Some(sh), Some(st)) = (shininess, shininess_strength) {
            material.shininess = sh * st / 10.0;
        }
        let name = material.name.clone();
        self.model.materials.push(material);
        self.material_name_to_index.insert(name, self.model.materials.len() - 1);
        Ok(())
    }

    fn read_texture_map_chunk(&mut self, r: &mut Reader, len: u32) -> Result<TextureMap, Error> {
        let mut texture = TextureMap::default();
        let end = chunk_end(r, len);
        self.read_chunks(r, end, |s, r, id, len| {
            match id {
                chunk::MAT_TEXMAP_NAME => {
                    let name = read_name(r)?;
                    texture.buffer = (s.texture_loader)(&name);
                    texture.name = name;
                }
                chunk::MAT_TEXMAP_UOFFSET => texture.offset.x = r.f32()?,
                chunk::MAT_TEXMAP_VOFFSET => texture.offset.y = r.f32()?,
                chunk::MAT_TEXMAP_USCALE => texture.scale.x = r.f32()?,
                chunk::MAT_TEXMAP_VSCALE => texture.scale.y = r.f32()?,
                chunk::MAT_TEXMAP_ROTATION => texture.rotation = r.f32()?.to_radians(),
                _ => skip_chunk(r, len)?,
            }
            Ok(())
        })?;
        Ok(texture)
    }

    fn read_color_chunk(&mut self, r: &mut Reader, len: u32) -> Result<Rgb, Error> {
        let mut color = Rgb::default();
        let mut has_lin_color = false;
        let end = chunk_end(r, len);
        self.read_chunks(r, end, |_, r, id, len| {
            match id {
                chunk::MAT_COLOR | chunk::MAT_LIN_COLOR => {
                    let c = Rgb::new(r.u8()?, r.u8()?, r.u8()?);
                    if id == chunk::MAT_LIN_COLOR || !has_lin_color {
                        color = c;
                    }
                    has_lin_color |= id == chunk::MAT_LIN_COLOR;
                }
                chunk::MAT_COLOR_F | chunk::MAT_LIN_COLOR_F => {
                    let c = Rgb::new(
                        color_component_from_float(r.f32()?),
                        color_component_from_float(r.f32()?),
                        color_component_from_float(r.f32()?),
                    );
                    if id == chunk::MAT_LIN_COLOR_F || !has_lin_color {
                        color = c;
                    }
                    has_lin_color |= id == chunk::MAT_LIN_COLOR_F;
                }
                _ => skip_chunk(r, len)?,
            }
            Ok(())
        })?;
        Ok(color)
    }

    fn read_percentage_chunk(&mut self, r: &mut Reader, len: u32) -> Result<f64, Error> {
        let mut percentage = 0.0;
        let end = chunk_end(r, len);
        self.read_chunks(r, end, |_, r, id, len| {
            match id {
                chunk::PERCENTAGE => percentage = r.u16()? as f64 / 100.0,
                chunk::PERCENTAGE_F => percentage = r.f32()?,
                _ => skip_chunk(r, len)?,
            }
            Ok(())
        })?;
        Ok(percentage)
    }

    // ----- objects / meshes -----

    fn read_object_chunk(&mut self, r: &mut Reader, len: u32) -> Result<(), Error> {
        let end = chunk_end(r, len);
        let name = read_name(r)?;
        self.read_chunks(r, end, |s, r, id, len| {
            if id == chunk::OBJ_TRIMESH {
                s.read_mesh_chunk(r, len, &name)
            } else {
                skip_chunk(r, len)
            }
        })
    }

    fn read_mesh_chunk(&mut self, r: &mut Reader, len: u32, name: &str) -> Result<(), Error> {
        let mut mesh = Mesh {
            name: name.to_string(),
            ..Default::default()
        };
        let mut matrix: Option<Matrix> = None;
        let end = chunk_end(r, len);
        self.read_chunks(r, end, |s, r, id, len| {
            match id {
                chunk::TRI_VERTEX => {
                    let count = r.u16()?;
                    for _ in 0..count {
                        mesh.vertices.push(Vec3::new(r.f32()?, r.f32()?, r.f32()?));
                    }
                }
                chunk::TRI_TEXVERTEX => {
                    let count = r.u16()?;
                    for _ in 0..count {
                        mesh.uvs.push(Vec2::new(r.f32()?, r.f32()?));
                    }
                }
                chunk::TRI_FACE => s.read_faces_chunk(&mut mesh, r, len)?,
                chunk::TRI_TRANSFORMATION => matrix = Some(read_transformation_chunk(r)?),
                _ => skip_chunk(r, len)?,
            }
            Ok(())
        })?;

        let vertex_count = mesh.vertices.len();
        for (i, t) in mesh.triangles.iter().enumerate() {
            if t.v.iter().any(|&v| v >= vertex_count) {
                return Err(Error::Parse(format!(
                    "mesh \"{}\": triangle {i} references a missing vertex",
                    mesh.name
                )));
            }
        }

        if mesh.vertices.len() == mesh.uvs.len() {
            for t in mesh.triangles.iter_mut() {
                t.uv = Some(t.v);
            }
        }

        if let Some(m) = matrix {
            apply_mesh_transformation(&mut mesh, m);
        }

        let mesh_name = mesh.name.clone();
        self.model.meshes.push(mesh);
        self.mesh_name_to_index.insert(mesh_name, self.model.meshes.len() - 1);
        Ok(())
    }

    fn read_faces_chunk(&mut self, mesh: &mut Mesh, r: &mut Reader, len: u32) -> Result<(), Error> {
        let end = chunk_end(r, len);
        let face_count = r.u16()?;
        for _ in 0..face_count {
            let v0 = r.u16()? as usize;
            let v1 = r.u16()? as usize;
            let v2 = r.u16()? as usize;
            r.u16()?; // flags
            mesh.triangles.push(Triangle {
                v: [v0, v1, v2],
                ..Default::default()
            });
        }

        self.read_chunks(r, end, |s, r, id, len| {
            match id {
                chunk::TRI_MATERIAL => {
                    let mat_name = read_name(r)?;
                    let mat_index = s.material_name_to_index.get(&mat_name).copied();
                    let count = r.u16()?;
                    for _ in 0..count {
                        let face = r.u16()? as usize;
                        if let (Some(t), Some(mi)) = (mesh.triangles.get_mut(face), mat_index) {
                            t.mat = Some(mi);
                        }
                    }
                }
                chunk::TRI_SMOOTH => {
                    for i in 0..face_count as usize {
                        let group = r.u32()?;
                        if let Some(t) = mesh.triangles.get_mut(i) {
                            t.curve = Some(group);
                        }
                    }
                }
                _ => skip_chunk(r, len)?,
            }
            Ok(())
        })
    }

    // ----- keyframer -----

    fn read_keyframe_chunk(&mut self, r: &mut Reader, len: u32) -> Result<(), Error> {
        let end = chunk_end(r, len);
        self.read_chunks(r, end, |s, r, id, len| {
            if id == chunk::OBJECT_NODE {
                s.read_object_node_chunk(r, len)
            } else {
                skip_chunk(r, len)
            }
        })
    }

    fn read_object_node_chunk(&mut self, r: &mut Reader, len: u32) -> Result<(), Error> {
        let mut node = Node3ds::default();
        let end = chunk_end(r, len);
        self.read_chunks(r, end, |_, r, id, len| {
            match id {
                chunk::OBJECT_HIERARCHY => {
                    node.name = read_name(r)?;
                    r.u32()?; // flags
                    node.parent_id = r.u16()? as i32;
                }
                chunk::OBJECT_INSTANCE_NAME => node.instance_name = read_name(r)?,
                chunk::OBJECT_PIVOT => node.pivot = read_vector(r)?,
                chunk::OBJECT_POSITION => node.positions = read_track(r, false)?,
                chunk::OBJECT_ROTATION => node.rotations = read_track(r, true)?,
                chunk::OBJECT_SCALE => node.scales = read_track(r, false)?,
                chunk::OBJECT_ID => node.id = r.u16()? as i32,
                _ => skip_chunk(r, len)?,
            }
            Ok(())
        })?;
        self.nodes.push(node);
        Ok(())
    }

    fn build_node_hierarchy(&mut self) {
        let model = &mut self.model;
        if self.nodes.is_empty() {
            for i in 0..model.meshes.len() {
                model.nodes[Model::ROOT].meshes.push(i);
            }
            return;
        }

        let mut id_to_node: HashMap<i32, usize> = HashMap::new();
        for n3 in &self.nodes {
            let mut node = Node::default();
            if !n3.name.is_empty() && n3.name != "$$$DUMMY" {
                node.name = n3.name.clone();
                if !n3.instance_name.is_empty() {
                    node.name = format!("{} {}", node.name, n3.instance_name);
                }
            }
            let mesh_index = self.mesh_name_to_index.get(&n3.name).copied();
            node.matrix = node_transformation(n3, mesh_index.is_some());
            if let Some(mi) = mesh_index {
                node.meshes.push(mi);
            }

            let parent = match id_to_node.get(&n3.parent_id) {
                Some(&p) if n3.parent_id != 65535 => p,
                _ => Model::ROOT,
            };
            let idx = model.add_child_node(parent, node);
            id_to_node.insert(n3.id, idx);
        }
    }
}

fn chunk_end(r: &Reader, len: u32) -> i64 {
    r.pos() as i64 + len as i64 - 6
}

fn skip_chunk(r: &mut Reader, len: u32) -> Result<(), Error> {
    r.skip(len as usize - 6);
    Ok(())
}

/// Null-terminated name, at most 64 characters (Latin-1).
fn read_name(r: &mut Reader) -> Result<String, Error> {
    let mut name = String::new();
    for _ in 0..64 {
        let c = r.u8()?;
        if c == 0 {
            break;
        }
        name.push(c as char);
    }
    Ok(name)
}

fn read_vector(r: &mut Reader) -> Result<[f64; 3], Error> {
    Ok([r.f32()?, r.f32()?, r.f32()?])
}

/// Keyframe track. Rotation keys are returned as [axis.x, axis.y, axis.z, angle].
fn read_track(r: &mut Reader, rotation: bool) -> Result<Vec<[f64; 4]>, Error> {
    r.skip(10);
    let key_count = r.i32()?;
    let mut result = Vec::new();
    for _ in 0..key_count.max(0) {
        r.i32()?; // frame
        let flags = r.u16()?;
        if flags != 0 {
            r.f32()?;
        }
        if rotation {
            let angle = r.f32()?;
            let [x, y, z] = read_vector(r)?;
            result.push([x, y, z, angle]);
        } else {
            let [x, y, z] = read_vector(r)?;
            result.push([x, y, z, 0.0]);
        }
    }
    Ok(result)
}

fn read_transformation_chunk(r: &mut Reader) -> Result<Matrix, Error> {
    let mut m = [0.0; 16];
    for i in 0..4 {
        for j in 0..3 {
            m[i * 4 + j] = r.f32()?;
        }
        m[i * 4 + 3] = if i < 3 { 0.0 } else { 1.0 };
    }
    Ok(Matrix(m))
}

/// 3DS stores vertices in world space; bring them back to object space.
fn apply_mesh_transformation(mesh: &mut Mesh, mut matrix: Matrix) {
    let mirror_x = is_negative(matrix.determinant());
    if mirror_x {
        matrix = Matrix::scaling(-1.0, 1.0, 1.0).multiply(&matrix);
    }
    let Some(inv) = matrix.invert() else { return };
    if !inv.is_identity() {
        for v in mesh.vertices.iter_mut() {
            *v = inv.transform_point(v);
        }
    }
    if mirror_x {
        for t in mesh.triangles.iter_mut() {
            t.v.swap(1, 2);
        }
    }
}

fn node_transformation(n3: &Node3ds, is_mesh_node: bool) -> Matrix {
    let position = n3.positions.first().map(|p| [p[0], p[1], p[2]]).unwrap_or([0.0; 3]);
    let scale = n3.scales.first().map(|s| [s[0], s[1], s[2]]).unwrap_or([1.0; 3]);
    let rotation = n3
        .rotations
        .first()
        .map(|a| {
            let len = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
            if len > 0.0 {
                let omega = a[3] * -0.5;
                let si = omega.sin() / len;
                [si * a[0], si * a[1], si * a[2], omega.cos()]
            } else {
                [0.0, 0.0, 0.0, 1.0]
            }
        })
        .unwrap_or([0.0, 0.0, 0.0, 1.0]);

    let mut matrix = Matrix::compose_trs(Vec3::from_array(position), rotation, Vec3::from_array(scale));
    if is_mesh_node {
        let p = n3.pivot;
        matrix = Matrix::translation(-p[0], -p[1], -p[2]).multiply(&matrix);
    }
    matrix
}
