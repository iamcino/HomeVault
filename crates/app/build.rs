fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_library_paths(cino_ui::library_paths())
        .with_edition((1, 19))
        // The tests look elements up by what a screen reader would say.
        .with_debug_info(cfg!(debug_assertions));
    slint_build::compile_with_config("ui/app.slint", config).expect("the interface is valid");

    println!("cargo:rerun-if-changed=icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // Slint builds the window on the stack, and Windows gives only 1 MB.
        println!(
            "cargo:rustc-link-arg-bins={}",
            match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
                Ok("msvc") => "/STACK:8388608",
                _ => "-Wl,--stack,8388608",
            }
        );
        winresource::WindowsResource::new()
            .set_icon("icon.ico")
            // What Windows calls the program, such as in the Task Manager.
            .set("FileDescription", "Home Vault")
            .set("ProductName", "Home Vault")
            .compile()
            .expect("the icon is valid");
    }
}
