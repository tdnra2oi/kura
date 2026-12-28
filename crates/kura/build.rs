fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=build.rs");

    #[cfg(windows)]
    embed_windows_icon()?;

    Ok(())
}

#[cfg(windows)]
fn embed_windows_icon() -> Result<(), Box<dyn std::error::Error>> {
    use std::path::PathBuf;

    if std::env::var_os("CARGO_CFG_TARGET_OS").is_none_or(|os| os != "windows") {
        return Ok(());
    }

    let manifest_dir = PathBuf::from(
        std::env::var_os("CARGO_MANIFEST_DIR").ok_or("CARGO_MANIFEST_DIR is not set")?,
    );
    let icon_path = manifest_dir.join("../../assets/kura.ico");
    println!("cargo:rerun-if-changed={}", icon_path.display());

    if !icon_path.is_file() {
        return Err(format!(
            "missing Windows application icon at {}",
            icon_path.display()
        )
        .into());
    }

    let icon_path_str = icon_path
        .to_str()
        .ok_or("icon path must be valid UTF-8 for winresource")?;

    let mut res = winresource::WindowsResource::new();
    // GPUI's Windows platform backend loads icon resource ID 1 (`PCWSTR(1 as _)`)
    // via `LoadImageW` for `WNDCLASSW.hIcon`.
    res.set_icon_with_id(icon_path_str, "1");
    res.set("ProductName", "Kura");
    res.set("FileDescription", "Kura");
    res.compile()?;
    Ok(())
}
