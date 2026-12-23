use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=tools/generate_sized_icons.py");
    for name in ["hud_auto", "hud_semi", "hud_burst", "wheel_auto", "wheel_semi", "wheel_burst"] {
        println!("cargo:rerun-if-changed=assets/{name}.png");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR must be set"));
    let status = Command::new("python3")
        .arg("tools/generate_sized_icons.py").arg("assets").arg(out)
        .status().expect("Building Select Fire requires Python 3 and Pillow (python3-pil)");
    assert!(status.success(), "Icon generation failed; install Python 3 and Pillow (python3-pil)");
}
