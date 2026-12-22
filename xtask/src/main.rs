//! `cargo release [patch|minor|major|X.Y.Z]`: test, raise the version, build and package Audis.
//!
//! Packages land in `dist/`. Nothing is committed, tagged or uploaded. If any step fails, the
//! version goes back to what it was.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

type Version = [u32; 3];

const USAGE: &str = "usage: cargo release [patch|minor|major|X.Y.Z]   (default: patch)";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        ["release"] => release("patch"),
        ["release", "-h" | "--help"] => {
            println!("{USAGE}");
            Ok(())
        }
        ["release", bump] => release(bump),
        _ => Err(USAGE.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("release failed: {e}");
            ExitCode::FAILURE
        }
    }
}

fn release(bump: &str) -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().ok_or("no project folder")?;
    let (manifest, lock) = (root.join("Cargo.toml"), root.join("Cargo.lock"));
    let read = |p: &Path| std::fs::read_to_string(p).map_err(|e| format!("could not read {}: {e}", p.display()));
    let (old_manifest, old_lock) = (read(&manifest)?, read(&lock)?);

    let current = find_version(&old_manifest).ok_or("Cargo.toml has no version = \"X.Y.Z\" line")?;
    let new = next(current, bump)?;
    let package = package_path(root, new);
    if package.exists() {
        return Err(format!("{} already exists", package.display()));
    }

    println!("Audis {} -> {}\n\nTesting", show(current), show(new));
    run(Command::new(cargo()).args(["test", "--quiet", "--workspace"]).current_dir(root))?;

    println!("Building");
    std::fs::write(&manifest, set_version(&old_manifest, current, new)).map_err(|e| e.to_string())?;
    if let Err(e) = build(root, &package) {
        let restored = std::fs::write(&manifest, old_manifest).and_then(|()| std::fs::write(&lock, old_lock));
        let _ = std::fs::remove_file(&package);
        return Err(match restored {
            Ok(()) => format!("{e} (version is back to {})", show(current)),
            Err(r) => format!("{e} (and could not restore the version: {r})"),
        });
    }
    println!("\nReleased Audis {}: {}", show(new), package.display());
    Ok(())
}

fn build(root: &Path, package: &Path) -> Result<(), String> {
    std::fs::create_dir_all(root.join("dist")).map_err(|e| e.to_string())?;
    if cfg!(target_os = "macos") {
        run(Command::new("sh").arg("scripts/bundle-macos.sh").current_dir(root))?;
        // ditto keeps the signature and permissions that plain zip can lose.
        return run(Command::new("ditto")
            .args(["-c", "-k", "--keepParent", "dist/Audis.app"])
            .arg(package)
            .current_dir(root));
    }
    run(Command::new(cargo()).args(["build", "--release", "--package", "audis"]).current_dir(root))?;
    // Windows 10 and later ship a tar that writes .zip; -a picks the format from the file name.
    let program = if cfg!(windows) { "audis.exe" } else { "audis" };
    run(Command::new("tar").arg("-acf").arg(package).args(["-C", "target/release", program]).current_dir(root))
}

fn package_path(root: &Path, v: Version) -> PathBuf {
    let ext = if cfg!(target_os = "linux") { "tar.gz" } else { "zip" };
    let name = format!("Audis-{}-{}-{}.{ext}", show(v), std::env::consts::OS, std::env::consts::ARCH);
    root.join("dist").join(name)
}

fn cargo() -> String {
    std::env::var("CARGO").unwrap_or_else(|_| "cargo".into())
}

fn run(cmd: &mut Command) -> Result<(), String> {
    let name = cmd.get_program().to_string_lossy().into_owned();
    match cmd.status() {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("{name} stopped with {s}")),
        Err(e) => Err(format!("could not run {name}: {e}")),
    }
}

fn show(v: Version) -> String {
    format!("{}.{}.{}", v[0], v[1], v[2])
}

fn parse(s: &str) -> Option<Version> {
    let parts: Vec<u32> = s.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
}

fn next(v: Version, bump: &str) -> Result<Version, String> {
    let new = match bump {
        "patch" => [v[0], v[1], v[2] + 1],
        "minor" => [v[0], v[1] + 1, 0],
        "major" => [v[0] + 1, 0, 0],
        exact => parse(exact).ok_or_else(|| format!("\"{exact}\" is not a version\n{USAGE}"))?,
    };
    if new <= v {
        return Err(format!("{} is not newer than {}", show(new), show(v)));
    }
    Ok(new)
}

/// The package version: the first line of the manifest that starts with `version = `.
fn find_version(manifest: &str) -> Option<Version> {
    let line = manifest.lines().find(|l| l.starts_with("version = "))?;
    parse(line.split('"').nth(1)?)
}

fn set_version(manifest: &str, old: Version, new: Version) -> String {
    manifest.replacen(&format!("version = \"{}\"", show(old)), &format!("version = \"{}\"", show(new)), 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bumps() {
        assert_eq!(next([0, 1, 14], "patch"), Ok([0, 1, 15]));
        assert_eq!(next([0, 1, 15], "minor"), Ok([0, 2, 0]));
        assert_eq!(next([0, 1, 15], "major"), Ok([1, 0, 0]));
        assert_eq!(next([0, 1, 15], "0.3.2"), Ok([0, 3, 2]));
        assert!(next([0, 1, 15], "0.1.15").is_err(), "same version");
        assert!(next([0, 1, 15], "0.1.9").is_err(), "older version");
        assert!(next([0, 1, 15], "soon").is_err());
    }

    #[test]
    fn only_the_package_version_changes() {
        let m = "[package]\nversion = \"0.1.14\"\n[dependencies]\nx = { version = \"0.1.14\" }\n";
        assert_eq!(find_version(m), Some([0, 1, 14]));
        let want = "[package]\nversion = \"0.1.15\"\n[dependencies]\nx = { version = \"0.1.14\" }\n";
        assert_eq!(set_version(m, [0, 1, 14], [0, 1, 15]), want);
    }
}
