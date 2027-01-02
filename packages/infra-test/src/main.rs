// One entry point for CI and the isolated integration lab. This binary never
// invokes a live provider. Only native and acceptance can launch lab VMs.
mod acceptance;
use serde_json::Value;
use std::{
    env, fs,
    path::Path,
    process::{Command, Stdio},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const CHECKS: &[&str] = &[
    "versions",
    "inventory",
    "targets",
    "install",
    "bootstrap",
    "admin",
    "lifecycle",
    "fleet",
    "publication",
    "artifact-incus",
    "artifact-gateway",
    "artifact-reference",
];

fn output(cmd: &mut Command) -> Result<String> {
    let result = cmd.stderr(Stdio::inherit()).output()?;
    if !result.status.success() {
        return Err(format!("failed: {cmd:?}").into());
    }
    Ok(String::from_utf8(result.stdout)?.trim().to_owned())
}
fn build(target: &str, roots: Option<&Path>) -> Result<String> {
    // A private link is both the GC root and the per-invocation build cache.
    if let Some(link) = roots.map(|dir| dir.join(target)).filter(|l| l.is_symlink()) {
        return store_path(&link);
    }
    // Release the evaluator before realization on low-memory development hosts.
    let drv = output(Command::new("nix").args([
        "path-info",
        "--no-update-lock-file",
        "--derivation",
        &format!("path:.#{target}"),
    ]))?;
    if !drv.starts_with("/nix/store/") || !drv.ends_with(".drv") || drv.contains('\n') {
        return Err("expected one derivation".into());
    }
    let mut cmd = Command::new("nix-store");
    if let Some(dir) = roots {
        // One scenario or sequential acceptance run owns these links.
        // The nested VM needs canonical paths, not the builder's symlinks.
        let link = dir.join(target);
        cmd.arg("--add-root").arg(link).arg("--indirect");
    }
    let result = output(cmd.args([
        "--realise",
        "--option",
        "max-jobs",
        "1",
        "--option",
        "cores",
        "1",
        &drv,
    ]))?;
    store_path(Path::new(&result))
}
fn store_path(path: &Path) -> Result<String> {
    let output = fs::canonicalize(path)?;
    if output.parent() != Some(Path::new("/nix/store")) {
        return Err("unexpected build output".into());
    }
    Ok(output.to_str().ok_or("invalid output path")?.to_owned())
}
fn check(name: &str, roots: Option<&Path>) -> Result<String> {
    eprintln!("checking {name}");
    build(&format!("checks.x86_64-linux.{name}"), roots)
}
fn native(scenario: &str, roots: &Path) -> Result<()> {
    let build = |target: &str| build(target, Some(roots));
    let check = |name: &str| check(name, Some(roots));
    let mut cmd = Command::new(env!("PYTHON"));
    cmd.args(["-E", "-B"]);
    if matches!(scenario, "takeover" | "paired") {
        let takeover = scenario == "takeover";
        cmd.arg(if takeover {
            "tests/takeover.py"
        } else {
            "tests/provision-socket.py"
        })
        .arg(check("artifact-incus")?)
        .arg(check("install")?);
        if takeover {
            cmd.arg(build("incus-kexec")?).arg(build("infra-install")?);
        } else {
            cmd.arg(build("admin")?)
                .arg(build("reference-controller")?)
                .arg(check("artifact-reference")?)
                .arg(build("lab-candidate-check")?)
                .arg(env!("NSS"));
        }
        return run(&mut cmd);
    }
    let role = scenario.strip_prefix("host-");
    let attr = if scenario == "cross-host" {
        "path:.#lib.labCrossInventory".to_owned()
    } else if matches!(scenario, "multi" | "multi-recovery") {
        "path:.#lib.labMultiInventory".to_owned()
    } else if scenario == "canary" {
        "path:.#lib.labCanaryInventory".to_owned()
    } else {
        role.map(|r| format!("path:.#lib.labHostInventory.{r}"))
            .unwrap_or_else(|| "path:.#lib.labInventory".into())
    };
    let inventory =
        output(Command::new("nix").args(["eval", "--json", "--no-update-lock-file", &attr]))?;
    let plans: Value = serde_json::from_str(&inventory)?;
    if plans["vm"]["install"]["project"] != "test" || plans["vm"]["runtime"]["project"] != "test" {
        return Err("test inventory required".into());
    }
    let plan = roots.join("inventory.json");
    fs::write(&plan, inventory)?;
    cmd.args([
        if role.is_some() {
            "tests/native-host.py"
        } else {
            "tests/native.py"
        },
        scenario,
    ])
    .arg(&plan)
    .arg(check(&format!("artifact-{}", role.unwrap_or("incus")))?);
    if scenario == "canary" {
        cmd.arg(build("admin")?)
            .arg(build("lab-backup")?)
            .arg(build("lab-prowlarr-check")?)
            .arg(env!("NSS"))
            .arg(build("lab-upgraded-check")?);
    } else if scenario != "install" {
        for package in ["admin", "lab-backup"] {
            cmd.arg(build(package)?);
        }
        if let Some(role) = role {
            cmd.arg(build(&format!("lab-{role}-check"))?);
            if role == "gateway" {
                for number in [2, 3] {
                    cmd.arg(build(&format!("lab-gateway-{number}"))?);
                }
            }
        } else {
            cmd.arg(check("artifact-reference")?).arg(env!("NSS"));
        }
        if matches!(scenario, "selection" | "rotation" | "occupied" | "multi") {
            cmd.arg(build("lab-candidate-check")?);
            if scenario == "selection" {
                cmd.arg(build("lifecycle")?);
            }
            if matches!(scenario, "occupied" | "multi") {
                cmd.arg(build("lab-incus-check")?);
                if scenario == "multi" {
                    cmd.arg(build("lab-next-check")?);
                }
            }
        }
    }
    run(&mut cmd)
}

fn run(cmd: &mut Command) -> Result<()> {
    if !cmd.status()?.success() {
        return Err("qualification failed".into());
    }
    Ok(())
}
fn main() -> Result<()> {
    if !Path::new("tests/lifecycle.py").is_file() || !Path::new("inventory/lab.nix").is_file() {
        return Err("run from the infrastructure checkout".into());
    }
    let args: Vec<_> = env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["local", names @ ..] if names.iter().all(|n| CHECKS.contains(n)) => {
            for name in if names.is_empty() { CHECKS } else { names } {
                check(name, None)?;
            }
            Ok(())
        }
        ["native", scenario] if acceptance::is_native(scenario) => {
            native(scenario, tempfile::tempdir()?.path())
        }
        ["acceptance", args @ ..] => acceptance::run(args),
        _ => Err(
            "usage: infra-test local [CHECK ...] | native SCENARIO | acceptance [GATE ...] | acceptance --retry GATE (see HARNESS.md)".into(),
        ),
    }
}
