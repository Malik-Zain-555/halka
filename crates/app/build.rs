fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{dir}\\app.manifest");

    // The picture and the details Windows shows for the program. The window loads the picture as number 1.
    let icon = format!("{dir}\\..\\..\\packaging\\icon.ico");
    println!("cargo:rerun-if-changed={icon}");
    winresource::WindowsResource::new()
        .set_icon_with_id(&icon, "1")
        .set("ProductName", "Halka")
        .set("FileDescription", "Halka")
        .set("OriginalFilename", "Halka.exe")
        .compile()
        .expect("the Windows SDK's resource compiler is needed");
}
