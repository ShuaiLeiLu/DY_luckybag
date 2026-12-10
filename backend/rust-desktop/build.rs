use std::{env, fs, path::PathBuf, process::Command};

fn build_ui() {
    let source = "../../frontend/rust-ui/src/lib.rs";
    println!("cargo:rerun-if-changed=../../frontend/rust-ui/src");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let module = out.join("workbench.wasm");
    let compiled = Command::new(env::var_os("RUSTC").unwrap())
        .args([
            "--edition=2024",
            "--target=wasm32-unknown-unknown",
            "--crate-type=cdylib",
            "-Copt-level=z",
            "-Cpanic=abort",
            "-Cstrip=symbols",
            "-Clto",
            source,
            "-o",
        ])
        .arg(&module)
        .status()
        .expect("compile Rust UI");
    assert!(
        compiled.success(),
        "Rust UI requires rustup target add wasm32-unknown-unknown"
    );
    let bytes = fs::read(&module).expect("read compiled Rust UI");
    fs::write(
        out.join("workbench.deflate"),
        miniz_oxide::deflate::compress_to_vec(&bytes, 9),
    )
    .expect("pack Rust UI");
    fs::write(out.join("workbench-size.rs"), bytes.len().to_string()).expect("write Rust UI size");
}

fn main() {
    build_ui();
    println!("cargo:rerun-if-changed=../../desktop.json");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let metadata: serde_json::Value =
        serde_json::from_str(include_str!("../../desktop.json")).expect("read release metadata");
    let identifier = metadata["identifier"].as_str().expect("release identifier");
    let name = metadata["name"].as_str().expect("executable name");
    let display_name = metadata["windows"]["displayName"]
        .as_str()
        .expect("Windows display name");
    let version = metadata["version"].as_str().expect("release version");
    let executable = format!("{name}.exe");
    let mut parts = [0_u16; 4];
    for (number, part) in parts
        .iter_mut()
        .zip(version.split('-').next().unwrap().splitn(4, '.'))
    {
        *number = part.parse().expect("Windows version component");
    }
    let [major, minor, patch, revision] = parts;
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    let manifest = out.join("workbench.manifest");
    fs::write(
        &manifest,
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="{identifier}" version="{major}.{minor}.{patch}.{revision}" processorArchitecture="*"/>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage>
    </windowsSettings>
  </application>
</assembly>
"#
        ),
    )
    .expect("write Windows manifest");

    let manifest = manifest.to_str().expect("manifest path").replace('\\', "/");
    let script = out.join("workbench.rc");
    fs::write(
        &script,
        format!(
            r#"#pragma code_page(65001)
LANGUAGE 0x09, 0x01
1 24 "{manifest}"
1 VERSIONINFO
FILEVERSION {major},{minor},{patch},{revision}
PRODUCTVERSION {major},{minor},{patch},{revision}
FILEFLAGSMASK 0x3f
FILEFLAGS 0
FILEOS 0x00040004
FILETYPE 1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "FileDescription", "{display_name}"
            VALUE "FileVersion", "{version}"
            VALUE "InternalName", "{executable}"
            VALUE "OriginalFilename", "{executable}"
            VALUE "ProductName", "{display_name}"
            VALUE "ProductVersion", "{version}"
            VALUE "MyGoIdentifier", "{identifier}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
        ),
    )
    .expect("write Windows version resource");

    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bin=zhisuan-desktop=/MANIFEST:NO");
    }
    embed_resource::compile_for(script, ["zhisuan-desktop"], embed_resource::NONE)
        .manifest_required()
        .expect("embed Windows manifest and version resource");
}
