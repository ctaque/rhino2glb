//! In-memory model, ported from engine/model/*.js (only what the 3DS path needs).

use crate::geometry::{Matrix, Vec2, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

/// Converts a 0..1 float component to 0..255 (clamped).
pub fn color_component_from_float(c: f64) -> u8 {
    (c * 255.0).round().clamp(0.0, 255.0) as u8
}

pub fn srgb_to_linear(c: f64) -> f64 {
    if c < 0.04045 {
        c * 0.077_399_380_8
    } else {
        (c * 0.947_867_298_6 + 0.052_132_701_4).powf(2.4)
    }
}

#[derive(Clone, Debug)]
pub struct TextureMap {
    pub name: String,
    pub buffer: Option<Vec<u8>>,
    pub offset: Vec2,
    pub scale: Vec2,
    /// Radians.
    pub rotation: f64,
}

impl Default for TextureMap {
    fn default() -> Self {
        Self {
            name: String::new(),
            buffer: None,
            offset: Vec2::new(0.0, 0.0),
            scale: Vec2::new(1.0, 1.0),
            rotation: 0.0,
        }
    }
}

impl TextureMap {
    pub fn is_valid(&self) -> bool {
        !self.name.is_empty() && self.buffer.is_some()
    }

    pub fn has_transformation(&self) -> bool {
        !self.offset.approx_eq(&Vec2::new(0.0, 0.0))
            || !self.scale.approx_eq(&Vec2::new(1.0, 1.0))
            || !crate::geometry::is_equal(self.rotation, 0.0)
    }
}

/// Phong material as read from the 3DS file.
#[derive(Clone, Debug)]
pub struct Material {
    pub name: String,
    pub color: Rgb,
    pub ambient: Rgb,
    pub specular: Rgb,
    pub emissive: Rgb,
    /// 0..1
    pub shininess: f64,
    /// 0..1
    pub opacity: f64,
    pub transparent: bool,
    pub diffuse_map: Option<TextureMap>,
    pub is_default: bool,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            name: String::new(),
            color: Rgb::default(),
            ambient: Rgb::default(),
            specular: Rgb::default(),
            emissive: Rgb::default(),
            shininess: 0.0,
            opacity: 1.0,
            transparent: false,
            diffuse_map: None,
            is_default: false,
        }
    }
}

impl Material {
    pub fn update_transparency(&mut self) {
        self.transparent = crate::geometry::is_lower(self.opacity, 1.0);
    }
}

#[derive(Clone, Debug, Default)]
pub struct Triangle {
    pub v: [usize; 3],
    pub n: Option<[usize; 3]>,
    pub uv: Option<[usize; 3]>,
    pub mat: Option<usize>,
    /// Smoothing group (0 = flat).
    pub curve: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub name: String,
    pub vertices: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<Vec2>,
    pub triangles: Vec<Triangle>,
}

impl Mesh {
    pub fn add_normal(&mut self, n: Vec3) -> usize {
        self.normals.push(n);
        self.normals.len() - 1
    }
}

#[derive(Clone, Debug, Default)]
pub struct Node {
    pub name: String,
    /// Local transformation (row-vector convention, see geometry.rs).
    pub matrix: Matrix,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub meshes: Vec<usize>,
}

impl Node {
    pub fn is_empty(&self) -> bool {
        self.children.is_empty() && self.meshes.is_empty()
    }
}

/// Model with an arena of nodes; node 0 is the root.
#[derive(Clone, Debug)]
pub struct Model {
    pub materials: Vec<Material>,
    pub meshes: Vec<Mesh>,
    pub nodes: Vec<Node>,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            materials: Vec::new(),
            meshes: Vec::new(),
            nodes: vec![Node::default()],
        }
    }
}

impl Model {
    pub const ROOT: usize = 0;

    pub fn add_child_node(&mut self, parent: usize, mut node: Node) -> usize {
        node.parent = Some(parent);
        self.nodes.push(node);
        let idx = self.nodes.len() - 1;
        self.nodes[parent].children.push(idx);
        idx
    }

    pub fn remove_mesh(&mut self, index: usize) {
        self.meshes.remove(index);
        for node in &mut self.nodes {
            node.meshes.retain(|&m| m != index);
            for m in node.meshes.iter_mut() {
                if *m > index {
                    *m -= 1;
                }
            }
        }
    }

    pub fn triangle_count(&self) -> usize {
        self.meshes.iter().map(|m| m.triangles.len()).sum()
    }
}
