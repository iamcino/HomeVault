fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_library_paths(cino_ui::library_paths())
        .with_edition((1, 19));
    slint_build::compile_with_config("ui/setup.slint", config).expect("the interface is valid");

    println!("cargo:rerun-if-changed=../app/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let bin = "cargo:rustc-link-arg-bin=home-vault-setup";
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("{bin}=/STACK:8388608");
        // It runs from the Downloads folder, where others can leave files too:
        // the DLLs of Windows come from System32 only.
        println!("{bin}=/DEPENDENTLOADFLAG:0x800");
    } else {
        println!("{bin}=-Wl,--stack,8388608");
    }
    winresource::WindowsResource::new()
        .set_icon("../app/icon.ico")
        .set("FileDescription", "Home Vault Setup")
        .set("ProductName", "Home Vault")
        // Without this Windows asks for an administrator, because of the name.
        .set_manifest(
            r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
<requestedExecutionLevel level="asInvoker" uiAccess="false"/>
</requestedPrivileges></security></trustInfo>
<compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
<supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
</application></compatibility>
</assembly>"#,
        )
        .compile()
        .expect("the icon is valid");
}
