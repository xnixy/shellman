//! Gives the exe its icon and the build stamp.
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icons/installer.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/icons/installer.ico");
    shellman_buildinfo::apply(&mut res);
    shellman_buildinfo::apply_gpui_manifest(&mut res);
    res.compile().unwrap();
}
