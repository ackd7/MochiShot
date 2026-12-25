fn main() {
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=res/app.rc");
    println!("cargo:rerun-if-changed=res/app.ico");
    println!("cargo:rerun-if-changed=res/app.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") { return; }
    let mut resource = winres::WindowsResource::new();
    resource.set_icon_with_id("res/app.ico", "1");
    resource.set_manifest_file("res/app.manifest");
    let package_version = env!("CARGO_PKG_VERSION");
    let numeric_version = package_version.split(['-', '+']).next().unwrap_or(package_version);
    let version = format!("{numeric_version}.0");
    resource.set("FileVersion", &version);
    resource.set("ProductVersion", &version);
    resource.set("ProductName", "MochiShot");
    resource.set("FileDescription", "MochiShot Lightweight Liquid Glass Screenshot Tool");
    resource.compile().expect("compile Windows resources");
}
