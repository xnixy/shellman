//! Gives the exe its icon, so the shell, Task Manager and the dock show it. GPUI embeds the
//! application manifest it needs itself.
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icons/control.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/icons/control.ico");
    shellman_buildinfo::apply(&mut res);
    res.compile().unwrap();
}
