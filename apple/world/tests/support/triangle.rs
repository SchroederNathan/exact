use exact_game_glb::{convert, Budget};

// A second instance exceeds the reservation of one triangle.
pub fn bundle(twice: bool) -> Vec<u8> {
    convert(&glb(twice), "triangle.glb", 60, &Budget::default())
        .unwrap()
        .bundle()
        .unwrap()
}

pub fn glb(twice: bool) -> Vec<u8> {
    const RED_PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2,
        0, 0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 0, 0,
        3, 1, 1, 0, 201, 254, 146, 239, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    let nodes = if twice { "0,1" } else { "0" };
    let json = format!(
        r#"{{
        "asset":{{"version":"2.0"}},
        "buffers":[{{"byteLength":{}}}],
        "bufferViews":[{{"buffer":0,"byteLength":36}},
                       {{"buffer":0,"byteOffset":36,"byteLength":24}},
                       {{"buffer":0,"byteOffset":60,"byteLength":{}}}],
        "accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}},
                     {{"bufferView":1,"componentType":5126,"count":3,"type":"VEC2"}}],
        "images":[{{"bufferView":2,"mimeType":"image/png"}}],
        "textures":[{{"source":0}}],
        "materials":[{{"pbrMetallicRoughness":{{"metallicFactor":0,"baseColorTexture":{{"index":0}}}}}}],
        "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"TEXCOORD_0":1}},"material":0}}]}}],
        "nodes":[{{"mesh":0}},{{"mesh":0}}],"scenes":[{{"nodes":[{nodes}]}}]
    }}"#,
        60 + RED_PNG.len(),
        RED_PNG.len()
    );
    let json = format!("{json:<width$}", width = json.len().next_multiple_of(4));
    let bin = (60 + RED_PNG.len()).next_multiple_of(4) as u32;
    let len = json.len() as u32;
    let header = [0x46546C67, 2, 28 + len + bin, len, 0x4E4F534A];
    let mut bytes: Vec<u8> = header.into_iter().flat_map(u32::to_le_bytes).collect();
    bytes.extend(json.bytes());
    bytes.extend([bin, 0x004E4942].into_iter().flat_map(u32::to_le_bytes));
    let corners = [0., 0., 0., 1., 0., 0., 0., 1., 0.];
    let uv = [0., 0., 1., 0., 0., 1.];
    bytes.extend(corners.into_iter().chain(uv).flat_map(f32::to_le_bytes));
    bytes.extend(RED_PNG);
    bytes.resize(header[2] as usize, 0);
    bytes
}
