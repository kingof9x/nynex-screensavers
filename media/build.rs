//! Runs before the program is compiled. It puts a small "manifest" inside the
//! Windows program, which tells Windows which versions the program supports.
//! Windows 11 (24H2 and later) only shows the motion wallpaper behind the desktop
//! icons for programs that say they support Windows 8 or newer.

fn main() {
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        embed_manifest::embed_manifest(embed_manifest::new_manifest("RustyMedia")).expect("could not embed the Windows manifest");
    }
    println!("cargo:rerun-if-changed=build.rs");
}
