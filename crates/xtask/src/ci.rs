use std::ffi::OsString;

use anyhow::{Context, Result};
use duct::cmd;

const WORKSPACE_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

// The surfer plugin is a wasm cdylib, so its tests cannot link natively.
const CHECKS: &[(&str, &[&str])] = &[
    ("rustfmt", &["fmt", "--all", "--check"]),
    (
        "clippy",
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    ),
    (
        "tests",
        &[
            "nextest",
            "run",
            "--workspace",
            "--exclude",
            "rhdl-surfer-plugin",
            "--no-fail-fast",
        ],
    ),
    (
        "doctests",
        &[
            "test",
            "--doc",
            "--workspace",
            "--exclude",
            "rhdl-surfer-plugin",
            "--no-fail-fast",
        ],
    ),
];

pub fn run() -> Result<()> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    for (name, args) in CHECKS {
        eprintln!("==> {name}");
        cmd(&cargo, *args)
            .dir(WORKSPACE_DIR)
            .run()
            .with_context(|| format!("{name} failed"))?;
    }
    Ok(())
}
