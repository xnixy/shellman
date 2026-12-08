//! Gives the exe its icon, so the shell, Task Manager and the dock show it, and the manifest GPUI
//! needs (common controls 6).
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icons/shellman.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/icons/shellman.ico");
    shellman_buildinfo::apply(&mut res);
    shellman_buildinfo::apply_gpui_manifest(&mut res);
    res.compile().unwrap();
}
