//! Compiles the shaders, so the running bar never loads the HLSL compiler, and adds the icon and version details shown
//! by Explorer and Task Manager.

use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::core::{PCSTR, s};

const SHADER: &str = "src/render/glass.hlsl";

fn compile(entry: PCSTR, target: PCSTR, file: &str) {
    let src = std::fs::read(SHADER).unwrap();
    let (mut code, mut errors) = (None, None);
    unsafe {
        let done = D3DCompile(src.as_ptr() as _, src.len(), None, None, None, entry, target, 0, 0, &mut code, Some(&mut errors));
        if let (Err(_), Some(e)) = (&done, &errors) {
            panic!("{}", PCSTR(e.GetBufferPointer() as _).display());
        }
        done.unwrap();
        let code = code.unwrap();
        let bytes = std::slice::from_raw_parts(code.GetBufferPointer() as *const u8, code.GetBufferSize());
        std::fs::write(format!("{}/{file}", std::env::var("OUT_DIR").unwrap()), bytes).unwrap();
    }
}

fn main() {
    println!("cargo:rerun-if-changed={SHADER}");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-env-changed=UPDATE_API");
    compile(s!("vs"), s!("vs_4_0"), "vs.cso");
    compile(s!("ps"), s!("ps_4_0"), "ps.cso");
    compile(s!("genie"), s!("ps_4_0"), "genie.cso");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/icon.ico").set("ProductName", "My Taskbar").set("FileDescription", "My Taskbar");
    r.compile().expect("resource compiler");
}
