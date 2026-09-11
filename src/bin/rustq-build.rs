use std::fs;
use std::io;
use std::process::Command;

fn main() -> io::Result<()> {
    let status = Command::new("cargo")
        .args(["test", "--all-targets"])
        .status()?;
    if !status.success() {
        return Err(io::Error::other("tests failed"));
    }

    let status = Command::new("cargo")
        .args(["build", "--release", "--bins"])
        .status()?;
    if !status.success() {
        return Err(io::Error::other("release build failed"));
    }

    copy_root_binaries("target/release")?;
    println!("compiled rustq-server and rustq-cli and copied to root");
    Ok(())
}

fn copy_root_binaries(release_dir: &str) -> io::Result<()> {
    for binary in ["rustq-server", "rustq-cli"] {
        fs::copy(format!("{release_dir}/{binary}"), binary)?;
    }
    Ok(())
}
