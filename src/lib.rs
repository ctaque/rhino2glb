//! Convert Autodesk 3D Studio (.3ds) files to binary glTF (.glb).
//!
//! Rust port of the 3DS -> GLB path of <https://github.com/xslasd/step2glb>
//! (which embeds the Online3DViewer engine): `importer3ds.js`,
//! `modelfinalization.js`, `meshbuffer.js` and `exportergltf.js`.
//!
//! ```no_run
//! let data = std::fs::read("model.3ds").unwrap();
//! let result = tds2glb::convert_3ds_to_glb(&data, &tds2glb::Options::default(), |_name| None).unwrap();
//! std::fs::write("model.glb", result.glb).unwrap();
//! ```

pub mod finalize;
pub mod geometry;
pub mod gltf;
pub mod importer3ds;
pub mod model;
pub mod reader;

use std::fmt;

pub use gltf::ExportOptions;
use model::Rgb;

#[derive(Debug)]
pub enum Error {
    Parse(String),
    EmptyModel,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Parse(msg) => write!(f, "invalid 3DS file: {msg}"),
            Error::EmptyModel => write!(f, "the model doesn't contain any meshes"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Clone, Debug)]
pub struct Options {
    /// Color of the material given to faces that have none (default 200, 200, 200).
    pub default_color: Rgb,
    pub export: ExportOptions,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            default_color: Rgb::new(200, 200, 200),
            export: ExportOptions::default(),
        }
    }
}

#[derive(Debug)]
pub struct Conversion {
    pub glb: Vec<u8>,
    /// Non fatal problems (missing or unsupported textures...).
    pub warnings: Vec<String>,
}

/// Parses a .3ds file and returns it as a .glb file.
///
/// `load_texture` receives each texture name found in the file and returns its
/// bytes, or `None` if it can't be found (the material then keeps its color).
pub fn convert_3ds_to_glb<F>(data: &[u8], options: &Options, mut load_texture: F) -> Result<Conversion, Error>
where
    F: FnMut(&str) -> Option<Vec<u8>>,
{
    let mut missing: Vec<String> = Vec::new();
    let mut model = {
        let mut loader = |name: &str| {
            let found = load_texture(name);
            if found.is_none() && !missing.iter().any(|m| m == name) {
                missing.push(name.to_string());
            }
            found
        };
        importer3ds::Importer3ds::new(&mut loader).import(data)?
    };

    if model.triangle_count() == 0 {
        return Err(Error::EmptyModel);
    }
    finalize::finalize_model(&mut model, options.default_color);

    let (glb, mut warnings) = gltf::export_glb(&model, &options.export);
    for name in missing.into_iter().rev() {
        warnings.insert(0, format!("texture \"{name}\" not found"));
    }
    Ok(Conversion { glb, warnings })
}
