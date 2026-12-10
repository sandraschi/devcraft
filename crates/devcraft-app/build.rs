fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=windows/app.rc");
    println!("cargo:rerun-if-changed=windows/app.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() == "windows" {
        let compiled = embed_resource::compile("windows/app.rc", embed_resource::NONE);
        if let Err(err) = compiled.manifest_required() {
            eprintln!("devcraft-app: failed to embed Windows resources: {err}");
            std::process::exit(1);
        }
    }
}
