//! Gives the exe its icon, so Task Manager shows it.
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icons/updater.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/icons/updater.ico");
    shellman_buildinfo::apply(&mut res);
    res.compile().unwrap();
}
