fn main() {
    println!("cargo:rerun-if-changed=../../../logo/MP4METADATA_LOGO.ico");

    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../../../logo/MP4METADATA_LOGO.ico");
        if let Err(err) = resource.compile() {
            println!("cargo:warning=could not embed the MP4 Metadata Editor icon: {err}");
        }
    }
}
