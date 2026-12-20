//! Compile and boot the firmware with Cargo's QEMU runner.
mod build;
use std::process::Output;

pub fn launch(bytes: usize, feature: &str, group: &str) -> Output {
    build::cargo(bytes, group, "run", feature)
        .0
        .output()
        .expect("start Cargo")
}
