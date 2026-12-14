//! Compile the first-party effect once on the Windows build host. A cold
//! operator view never reads shader paths or loads a compiler at runtime.
use std::{fs, path::Path};
use windows::{
    Win32::Graphics::Direct3D::{Fxc::*, ID3DBlob},
    core::s,
};

fn bytes(blob: &ID3DBlob) -> &[u8] {
    // D3D owns the full buffer for the lifetime of this reference.
    unsafe { std::slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize()) }
}

pub fn compile(out: &Path) {
    const PATH: &str = "src/command_core/terracotta.hlsl";
    println!("cargo:rerun-if-changed={PATH}");
    let source = fs::read(PATH).expect("command block material");
    for (entry, model, file) in [
        (s!("vs_main"), s!("vs_5_0"), "core.vs"),
        (s!("ps_main"), s!("ps_5_0"), "core.ps"),
    ] {
        let (mut shader, mut diagnostic) = (None, None);
        let result = unsafe {
            D3DCompile(
                source.as_ptr().cast(),
                source.len(),
                s!("terracotta.hlsl"),
                None,
                None,
                entry,
                model,
                D3DCOMPILE_OPTIMIZATION_LEVEL3
                    | D3DCOMPILE_ENABLE_STRICTNESS
                    | D3DCOMPILE_WARNINGS_ARE_ERRORS,
                0,
                &mut shader,
                Some(&mut diagnostic),
            )
        };
        if let Err(error) = result {
            let message = diagnostic.as_ref().map(bytes).unwrap_or_default();
            panic!("{file}: {error}: {}", String::from_utf8_lossy(message));
        }
        fs::write(out.join(file), bytes(&shader.expect("compiled core"))).expect("write core");
    }
}
