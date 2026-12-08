//! The examples are GPUI programs, and a GPUI exe does not start without an application manifest
//! asking for Common Controls v6 (GPUI imports `TaskDialogIndirect`). The apps embed theirs with
//! `shellman_buildinfo::apply_gpui_manifest`; the examples of this crate get the same manifest
//! from the linker. Nothing here touches the library itself.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let path = out.join("examples.manifest");
    std::fs::write(&path, MANIFEST).expect("write the examples' manifest");
    println!("cargo::rustc-link-arg-examples=/MANIFEST:EMBED");
    println!("cargo::rustc-link-arg-examples=/MANIFESTINPUT:{}", path.display());
}

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity
        type="win32"
        name="Microsoft.Windows.Common-Controls"
        version="6.0.0.0"
        processorArchitecture="*"
        publicKeyToken="6595b64144ccf1df"
        language="*"
      />
    </dependentAssembly>
  </dependency>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>
"#;
