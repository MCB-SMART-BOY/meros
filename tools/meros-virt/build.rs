fn main() {
    println!("cargo:rerun-if-changed=virt.x");
    println!("cargo:rerun-if-env-changed=MEROS_HEAP_BYTES");
    let bytes = if std::env::var_os("CARGO_FEATURE_STRESS").is_some()
        || std::env::var_os("CARGO_FEATURE_ADMISSION").is_some()
    {
        std::env::var("MEROS_HEAP_BYTES").unwrap_or_else(|_| "65536".into())
    } else {
        "65536".into()
    };
    let bytes: usize = bytes.parse().expect("heap limit in bytes");
    assert!((1024..=65536).contains(&bytes) && bytes.is_multiple_of(1024));
    let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(path.join("heap_bytes.rs"), bytes.to_string()).unwrap();
    println!(
        "cargo:rustc-link-arg-bin=meros-virt=-T{}/virt.x",
        env!("CARGO_MANIFEST_DIR")
    );
}
