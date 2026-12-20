//! Build each heap size into an isolated ELF and run it on QEMU.
use std::{env, path::PathBuf, process::Command};

pub fn cargo(bytes: usize, group: &str, action: &str, feature: &str) -> (Command, PathBuf) {
    let root = PathBuf::from(
        env::var_os("CARGO_MANIFEST_DIR").unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into()),
    );
    // Do not replace the default release ELF with the pressure fixtures.
    let target = env::var_os("CARGO_TARGET_DIR")
        .map(|p| env::current_dir().expect("host working directory").join(p))
        .unwrap_or_else(|| root.join("target"))
        .join(group);
    let mut command = Command::new(env!("CARGO"));
    command
        .current_dir(&root)
        .env("CARGO_TARGET_DIR", &target)
        .env("MEROS_HEAP_BYTES", bytes.to_string())
        .args([
            action,
            "--quiet",
            "--locked",
            "--release",
            "--target",
            "riscv64gc-unknown-none-elf",
            "--config",
            "qemu.toml",
            "--features",
            feature,
        ]);
    (
        command,
        target.join("riscv64gc-unknown-none-elf/release/meros-virt"),
    )
}
