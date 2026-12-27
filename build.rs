fn main() {
    println!("cargo:rerun-if-changed=packaging/icon.ico");
    println!("cargo:rerun-if-env-changed=HAJJAJ_RELEASE");
    #[cfg(windows)]
    {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("packaging/icon.ico").set("ProductName", "Hajjaj Sheets").set("FileDescription", "Hajjaj Sheets");
        r.compile().expect("the icon can be embedded");
    }
}
