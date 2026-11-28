use std::{env, ffi::OsString, fs, path::PathBuf, process::Command};

// A normal PowerShell session (including CI) need not have rc.exe on PATH.
fn sdk_rc() -> OsString {
    if let Some(rc) = env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .map(|dir| dir.join("rc.exe"))
        .find(|rc| rc.is_file())
    {
        return rc.into();
    }
    let arch = match env::consts::ARCH {
        "aarch64" => "arm64",
        "x86" => "x86",
        _ => "x64",
    };
    let kit = env::var_os("WindowsSdkDir").map(PathBuf::from).or_else(|| {
        env::var_os("ProgramFiles(x86)").map(|p| PathBuf::from(p).join("Windows Kits/10"))
    });
    if let Some(bin) = kit.map(|kit| kit.join("bin"))
        && let Ok(entries) = fs::read_dir(bin)
    {
        let newest = entries
            .flatten()
            .filter_map(|entry| {
                let version = entry
                    .file_name()
                    .to_str()?
                    .split('.')
                    .map(str::parse::<u32>)
                    .collect::<Result<Vec<_>, _>>()
                    .ok()?;
                let rc = entry.path().join(arch).join("rc.exe");
                rc.is_file().then_some((version, rc))
            })
            .max();
        if let Some((_, rc)) = newest {
            return rc.into();
        }
    }
    "rc.exe".into()
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    for file in ["assets/floe.rc", "assets/floe.ico"] {
        println!("cargo::rerun-if-changed={file}");
    }
    for var in ["RC", "WindowsSdkDir", "PATH", "ProgramFiles(x86)"] {
        println!("cargo::rerun-if-env-changed={var}");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let resource = out.join(if msvc { "floe.res" } else { "floe-icon.o" });
    let compiler =
        env::var_os("RC").unwrap_or_else(|| if msvc { sdk_rc() } else { "windres".into() });
    let mut cmd = Command::new(&compiler);
    cmd.current_dir("assets");
    if msvc {
        cmd.arg("/fo").arg(&resource).arg("floe.rc");
    } else {
        cmd.args(["-i", "floe.rc", "-O", "coff", "-o"])
            .arg(&resource);
    }
    let status = cmd.status().unwrap_or_else(|err| {
        panic!("cannot start {compiler:?}: {err}; set RC to the target resource compiler")
    });
    assert!(
        status.success(),
        "{compiler:?} failed to compile the Floe icon: {status}"
    );
    println!("cargo::rustc-link-arg-bin=floe={}", resource.display());
}
