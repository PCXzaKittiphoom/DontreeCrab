fn main() {
    println!("cargo:rerun-if-changed=../../../logo/MKG_LOGO.ico");

    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../../../logo/MKG_LOGO.ico");
        if let Err(err) = resource.compile() {
            println!("cargo:warning=could not embed the MKG icon: {err}");
        }
    }
}
