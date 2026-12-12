fn main() {
    println!("cargo:rerun-if-changed=../../logo/DontreeCrab_icon.ico");
    // Debug builds create several large UI/song structures on the main
    // thread. Windows' default 1 MB main stack is too small for that; give it
    // room without changing release behaviour.
    #[cfg(windows)]
    println!("cargo:rustc-link-arg=/STACK:8388608");

    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../../logo/DontreeCrab_icon.ico");
        if let Err(err) = resource.compile() {
            println!("cargo:warning=could not embed the DontreeCrab icon: {err}");
        }
    }
}
