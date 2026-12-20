use std::fs;

use tds2glb::{convert_3ds_to_glb, Error, Options};

fn fixture(name: &str) -> Vec<u8> {
    fs::read(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// Returns the JSON chunk of a GLB, after checking the container layout.
fn glb_json(glb: &[u8]) -> serde_json::Value {
    assert_eq!(&glb[0..4], b"glTF");
    assert_eq!(u32::from_le_bytes(glb[4..8].try_into().unwrap()), 2);
    assert_eq!(u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize, glb.len());
    let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    assert_eq!(json_len % 4, 0);
    assert_eq!(&glb[16..20], b"JSON");
    let bin_len = u32::from_le_bytes(glb[20 + json_len..24 + json_len].try_into().unwrap()) as usize;
    assert_eq!(bin_len % 4, 0);
    assert_eq!(&glb[24 + json_len..28 + json_len], b"BIN\0");
    assert_eq!(28 + json_len + bin_len, glb.len());
    serde_json::from_slice(&glb[20..20 + json_len]).unwrap()
}

fn convert(name: &str) -> serde_json::Value {
    let result = convert_3ds_to_glb(&fixture(name), &Options::default(), |_| None).unwrap();
    glb_json(&result.glb)
}

#[test]
fn single_cube_with_materials() {
    let json = convert("cube_with_materials.3ds");
    assert_eq!(json["meshes"].as_array().unwrap().len(), 1);
    // one primitive per used material
    assert!(json["meshes"][0]["primitives"].as_array().unwrap().len() > 1);
    let names: Vec<_> = json["materials"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["tex", "red", "green", "blue", "white"]);
}

#[test]
fn instances_share_one_mesh() {
    let json = convert("cube_four_instances.3ds");
    assert_eq!(json["meshes"].as_array().unwrap().len(), 1);
    let nodes = json["nodes"].as_array().unwrap();
    assert_eq!(nodes.iter().filter(|n| n["mesh"] == 0).count(), 4);
}

#[test]
fn hierarchy_is_kept() {
    let json = convert("cube_hierarchy.3ds");
    let roots = json["scenes"][0]["nodes"].as_array().unwrap();
    for r in roots {
        let node = &json["nodes"][r.as_u64().unwrap() as usize];
        assert_eq!(node["children"].as_array().unwrap().len(), 4);
    }
}

#[test]
fn texture_is_embedded_with_transform() {
    let png = b"\x89PNG\r\n\x1a\nfake".to_vec();
    let result = convert_3ds_to_glb(&fixture("cube_with_texture_transformations.3ds"), &Options::default(), |name| {
        assert!(name.eq_ignore_ascii_case("texture.png"));
        Some(png.clone())
    })
    .unwrap();
    assert!(result.warnings.is_empty());
    let json = glb_json(&result.glb);
    assert_eq!(json["images"][0]["mimeType"], "image/png");
    assert_eq!(json["extensionsUsed"][0], "KHR_texture_transform");
    assert!(json["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"]["extensions"]["KHR_texture_transform"].is_object());
}

#[test]
fn missing_texture_is_a_warning() {
    let result = convert_3ds_to_glb(&fixture("cube_with_materials.3ds"), &Options::default(), |_| None).unwrap();
    assert_eq!(result.warnings.len(), 1);
}

#[test]
fn wrong_file_is_rejected() {
    let err = convert_3ds_to_glb(&fixture("wrong.3ds"), &Options::default(), |_| None).unwrap_err();
    assert!(matches!(err, Error::EmptyModel | Error::Parse(_)));
    assert!(convert_3ds_to_glb(&[], &Options::default(), |_| None).is_err());
}

#[test]
fn truncated_files_never_panic() {
    let data = fixture("cube_hierarchy.3ds");
    for len in 0..data.len() {
        let _ = convert_3ds_to_glb(&data[..len], &Options::default(), |_| None);
    }
}

#[test]
fn y_up_wraps_scene() {
    let mut options = Options::default();
    options.export.y_up = true;
    let result = convert_3ds_to_glb(&fixture("cube_two_instances.3ds"), &options, |_| None).unwrap();
    let json = glb_json(&result.glb);
    assert_eq!(json["scenes"][0]["nodes"].as_array().unwrap().len(), 1);
    assert_eq!(json["nodes"][0]["name"], "Z_UP_TO_Y_UP");
}
