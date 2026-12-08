//! The build stamp. Every exe gets it in its Win32 version resource (`ProductVersion`), from its
//! own `build.rs` through [`apply`], so `shellman-setup status` can read it from a file without
//! running it. `shellman-setup --version` prints [`STAMP`].

/// `<crate version>+<git describe> <commit date>`; see `build.rs`.
pub const STAMP: &str = include_str!(concat!(env!("OUT_DIR"), "/stamp.txt"));

/// Put the stamp into an exe's version resource (call before `compile`).
pub fn apply(res: &mut winresource::WindowsResource) {
    res.set("ProductName", "shellman");
    res.set("ProductVersion", STAMP);
    res.set("FileVersion", STAMP);
}

/// Embeds the Win32 application manifest required by GPUI (`Microsoft.Windows.Common-Controls`
/// v6 for `TaskDialogIndirect` plus `PerMonitorV2` DPI awareness). Call before `compile`.
pub fn apply_gpui_manifest(res: &mut winresource::WindowsResource) {
    res.set_manifest(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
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
"#,
    );
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_stamp_starts_with_the_crate_version() {
        assert!(super::STAMP.starts_with(env!("CARGO_PKG_VERSION")) || std::env::var("SHELLMAN_BUILD_STAMP").is_ok());
    }
}
