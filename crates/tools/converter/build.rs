fn main() {
    println!("cargo:rerun-if-changed=../../../logo/DontreeCrabConverter_LOGO.ico");

    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../../../logo/DontreeCrabConverter_LOGO.ico");
        if let Err(err) = resource.compile() {
            println!("cargo:warning=could not embed the converter icon: {err}");
        }
    }
}
