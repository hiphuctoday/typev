//! Puts the icon and version details into the program file.

fn main() {
    println!("cargo:rerun-if-changed=assets/typev.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/typev.ico");
        // Task Manager and the startup apps list show this.
        resource.set("FileDescription", "typev");
        resource.set("LegalCopyright", "Copyright (c) 2026 Phuc To. MIT License.");
        resource.compile().expect("cannot embed the icon");
    }
}
