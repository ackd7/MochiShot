fn main() {
    println!("cargo:rerun-if-changed=res/app.rc");
    println!("cargo:rerun-if-changed=res/app.ico");
    println!("cargo:rerun-if-changed=res/app.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") { return; }
    let mut resource = winres::WindowsResource::new();
    resource.set_icon_with_id("res/app.ico", "1");
    resource.set_manifest_file("res/app.manifest");
    resource.set("FileVersion", "2.0.0.0");
    resource.set("ProductVersion", "2.0.0.0");
    resource.set("ProductName", "MochiShot");
    resource.set("FileDescription", "MochiShot Lightweight Liquid Glass Screenshot Tool");
    resource.compile().expect("compile Windows resources");
}
