//! Build each heap size into an isolated ELF and run it on QEMU.
use std::{
    env,
    path::PathBuf,
    process::{Command, Output},
};

pub fn launch(bytes: usize, feature: &str, group: &str) -> Output {
    let root = PathBuf::from(
        env::var_os("CARGO_MANIFEST_DIR").unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into()),
    );
    // Do not replace the default release ELF with the pressure fixtures.
    let target = env::var_os("CARGO_TARGET_DIR")
        .map(|p| env::current_dir().expect("host working directory").join(p))
        .unwrap_or_else(|| root.join("target"))
        .join(group);
    Command::new(env!("CARGO"))
        .current_dir(&root)
        .env("CARGO_TARGET_DIR", &target)
        .env("MEROS_HEAP_BYTES", bytes.to_string())
        .args([
            "run",
            "--quiet",
            "--locked",
            "--release",
            "--target",
            "riscv64gc-unknown-none-elf",
            "--config",
            "qemu.toml",
            "--features",
            feature,
        ])
        .output()
        .expect("start Cargo")
}
