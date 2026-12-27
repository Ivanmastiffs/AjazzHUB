//! Windows resources of the executables: the Cygnus icon (shown by the
//! shortcuts, Explorer and Settings > App), version details and a manifest
//! that runs them as the current user (no administrator prompt).

fn main() {
    println!("cargo:rerun-if-changed=assets/cygnus.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/cygnus.ico")
        .set("ProductName", "Cygnus")
        .set("FileDescription", "Cygnus")
        .set("CompanyName", "Cygnus")
        .set("LegalCopyright", "Cygnus contributors")
        .set_manifest(
            r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false" />
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}" />
    </application>
  </compatibility>
</assembly>
"#,
        );
    if let Err(e) = res.compile() {
        panic!("Windows resources: {e}");
    }
}
