fn main() {
    let style = slint_build::CompilerConfiguration::new().with_style("fluent".into());
    slint_build::compile_with_config("ui/flyout.slint", style).expect("ui/flyout.slint");

    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=assets/tokenlens.ico");
    winresource::WindowsResource::new()
        .set("ProductName", "Token Lens")
        .set("FileDescription", "Token Lens")
        .set_icon_with_id("assets/tokenlens.ico", "1")
        .set_manifest_file("app.manifest")
        .compile()
        .expect("icon and manifest");
}
