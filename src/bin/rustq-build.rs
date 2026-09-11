use std::fs;
use std::io;
use std::process::Command;

fn main() -> io::Result<()> {
    let status = Command::new("cargo")
        .args(["build", "--release", "--bins"])
        .status()?;
    if !status.success() {
        return Err(io::Error::other("release build failed"));
    }

    fs::copy("target/release/rustq-server", "rustq-server")?;
    fs::copy("target/release/rustq-cli", "rustq-cli")?;
    println!("compiled rustq-server and rustq-cli and copied to root");
    Ok(())
}
