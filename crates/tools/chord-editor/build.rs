fn main() {
    println!("cargo:rerun-if-changed=../../../logo/CHORD_LOGO.ico");

    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../../../logo/CHORD_LOGO.ico");
        if let Err(err) = resource.compile() {
            println!("cargo:warning=could not embed the Chord Editor icon: {err}");
        }
    }
}
