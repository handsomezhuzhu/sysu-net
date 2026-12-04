//! Builds the vendored GPL-3 `sysu-auth` C core and embeds its path.
//!
//! The core is a separate process on purpose: it needs `CAP_NET_RAW`, while
//! the daemon itself can run with a much smaller attack surface.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let src = manifest.join("../../vendor/sysu-auth/src");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let dest = out.join("sysu-auth");

    println!("cargo:rerun-if-changed={}", src.display());
    println!("cargo:rerun-if-env-changed=SYSU_AUTH_BIN");

    if env::var_os("SYSU_NET_SKIP_CORE_BUILD").is_some() {
        if !dest.exists() {
            std::fs::write(&dest, b"#!/bin/sh\nexit 1\n").unwrap();
        }
    } else {
        let jobs = std::thread::available_parallelism()
            .map(|n| n.get().to_string())
            .unwrap_or_else(|_| "2".to_string());
        let status = Command::new("make")
            .arg("-C")
            .arg(&src)
            .arg("-j")
            .arg(&jobs)
            .status()
            .expect("failed to run make for vendor/sysu-auth");
        assert!(status.success(), "vendor/sysu-auth failed to build");
        std::fs::copy(src.join("sysu-auth"), &dest)
            .expect("failed to copy the sysu-auth binary into OUT_DIR");
    }

    println!("cargo:rustc-env=SYSU_AUTH_BIN={}", dest.display());

    // Rebuild when the C sources change (directory-level rerun-if-changed is
    // coarse but reliable on both ext4 and NTFS).
    for entry in walk(&src) {
        println!("cargo:rerun-if-changed={}", entry.display());
    }
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(read) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in read.flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path);
        }
    }
    out
}
