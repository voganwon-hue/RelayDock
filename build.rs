fn main() {
    println!("cargo:rerun-if-changed=packaging/windows/AppIcon.ico");

    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("packaging/windows/AppIcon.ico", "1");
        if let Err(err) = res.compile() {
            panic!("failed to compile Windows resource: {err}");
        }
    }
}
