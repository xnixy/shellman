//! Gives the exe its icon, so the shell, Task Manager and the dock show it.
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icons/launcher.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/icons/launcher.ico");
    shellman_buildinfo::apply(&mut res);
    // GPUI's dialogs need the common controls 6 manifest, or the exe will not even load.
    shellman_buildinfo::apply_gpui_manifest(&mut res);
    res.compile().unwrap();
}
