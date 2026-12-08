//! Gives the exe its icon, so the shell, Task Manager and the dock show it, and the manifest GPUI
//! needs (Common Controls 6, per-monitor DPI).
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icons/control.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/icons/control.ico");
    shellman_buildinfo::apply(&mut res);
    shellman_buildinfo::apply_gpui_manifest(&mut res);
    res.compile().unwrap();
}
