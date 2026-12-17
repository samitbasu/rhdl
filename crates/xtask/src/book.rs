use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use clap::Subcommand;
use duct::cmd;

const BOOK_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../doc/book");

#[derive(Subcommand)]
pub enum Book {
    /// Build the book
    Build,
    /// Serve the book locally, rebuilding it when a file changes
    Serve,
    /// Delete the cached command output
    ///
    /// The next build then reruns every command in the book, including the
    /// ones that flash an FPGA.
    Clean,
}

impl Book {
    pub fn run(self) -> Result<()> {
        match self {
            Book::Build => {
                cmd!("mdbook", "build")
                    .dir(BOOK_DIR)
                    .env("PATH", path_with_preprocessor()?)
                    .run()
                    .context("mdbook build failed")?;
            }
            Book::Serve => {
                cmd!("mdbook", "serve", "--watcher", "native")
                    .dir(BOOK_DIR)
                    .env("PATH", path_with_preprocessor()?)
                    .env("RUST_LOG", "info")
                    .run()
                    .context("mdbook serve failed")?;
            }
            Book::Clean => remove_cached_output(&Path::new(BOOK_DIR).join("db"))?,
        }
        Ok(())
    }
}

/// Builds `mdbook-rhdl` and returns a `PATH` on which `mdbook` finds it.
fn path_with_preprocessor() -> Result<OsString> {
    cmd!("cargo", "build", "--package", "mdbook-rhdl")
        .dir(BOOK_DIR)
        .run()
        .context("could not build mdbook-rhdl")?;
    // Both are dev builds in one workspace, so cargo puts them side by side.
    let xtask = std::env::current_exe()?;
    let bin_dir = xtask.parent().context("xtask has no parent directory")?;
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs = std::iter::once(PathBuf::from(bin_dir)).chain(std::env::split_paths(&path));
    Ok(std::env::join_paths(dirs)?)
}

fn remove_cached_output(dir: &Path) -> Result<()> {
    for entry in fs::read_dir(dir).with_context(|| format!("could not read {}", dir.display()))? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "json") {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}
