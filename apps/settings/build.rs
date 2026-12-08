//! Gives the exe its icon, so the shell, Task Manager and the dock show it.
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icons/settings.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/icons/settings.ico");
    shellman_buildinfo::apply(&mut res);
    shellman_buildinfo::apply_gpui_manifest(&mut res);
    res.compile().unwrap();
}
