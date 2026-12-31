//! Compiles the renderer's shaders for Direct3D 11, with the compiler of the Windows that builds it.
use std::{env, fs, path::Path};

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let out = Path::new(&env::var_os("OUT_DIR").unwrap()).join("shaders.dxbc");
    fs::write(out, shaders()).unwrap();
}

#[cfg(target_os = "windows")]
fn shaders() -> Vec<u8> {
    use exact_uniform::{PAGE_WGSL, POSE_WGSL, vertex_layout};
    let layout = [vertex_layout()];
    let bake = |text, layouts: &[&[_]]| {
        exact_gpu_bake::bake_dxbc(text, layouts, exact_gpu_d3d11::compile).unwrap()
    };
    let mut shaders = [bake(PAGE_WGSL, &[&layout]), bake(POSE_WGSL, &[&[]])];
    shaders.sort_by_key(|shader| shader.reflection.key);
    exact_gpu_manifest::encode_dxil_manifest(&shaders).unwrap()
}

/// Only Windows compiles it. A build elsewhere checks the types.
#[cfg(not(target_os = "windows"))]
fn shaders() -> Vec<u8> {
    vec![]
}
