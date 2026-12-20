fn main() {
    println!("cargo:rerun-if-changed=virt.x");
    println!(
        "cargo:rustc-link-arg=-T{}/virt.x",
        env!("CARGO_MANIFEST_DIR")
    );
}
