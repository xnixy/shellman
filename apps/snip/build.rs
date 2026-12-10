//! Gives the exe its icon, so the shell and the dock show it.
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icons/snip.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/icons/snip.ico");
    shellman_buildinfo::apply(&mut res);
    res.compile().unwrap();
}
