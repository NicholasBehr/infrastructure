use std::{
    env,
    error::Error,
    fs,
    io::{IsTerminal, Write},
    path::Path,
    process::{Command, Stdio},
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;
const DIR: &str = "/etc/infrastructure";
const NODE: &str = "/var/lib/host-bootstrap/node";

fn output(tool: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(tool).args(args).output()?;
    if !out.status.success() {
        return Err(format!("{tool} {} failed ({})", args[0], out.status).into());
    }
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}
fn json(input: &str, filter: &str) -> Result<String> {
    let mut cmd = Command::new("jq")
        .args(["-er", filter])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    cmd.stdin.take().unwrap().write_all(input.as_bytes())?;
    let out = cmd.wait_with_output()?;
    if !out.status.success() {
        return Err("unexpected daemon response".into());
    }
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}
fn file(name: &str) -> Result<String> {
    Ok(fs::read_to_string(format!("{DIR}/{name}"))?
        .trim()
        .to_owned())
}
fn incus(args: &[&str]) -> Result<String> {
    let out = Command::new("incus")
        .env("INCUS_CONF", "/run/host-bootstrap/client")
        .env_remove("INCUS_REMOTE")
        .env_remove("INCUS_PROJECT")
        .args(args)
        .output()?;
    if !out.status.success() {
        return Err(format!(
            "local Incus {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        )
        .into());
    }
    Ok(String::from_utf8(out.stdout)?)
}

fn registered(pools: &str, name: &str, dataset: &str) -> Result<bool> {
    let state = json(
        pools,
        &format!(
            r#"
        if type != "array" then error("bad pool list") else map(select(.name=="{name}")) end |
        if length==0 then "missing"
        elif length==1 and (.[0] | .driver=="zfs" and .status=="Created"
             and .config.source=="{dataset}" and .config["zfs.pool_name"]=="{dataset}")
        then "ready" else "drift" end"#
        ),
    )?;
    match state.as_str() {
        "ready" => Ok(true),
        "missing" => Ok(false),
        _ => Err(format!("refusing to change conflicting Incus pool {name}").into()),
    }
}
fn storage() -> Result<()> {
    let bulk = if Path::new("/etc/infrastructure/dedicated").try_exists()? {
        "bulk/incus/bulk"
    } else {
        "system/incus/bulk"
    };
    let fast = "system/incus/fast";
    if file("pools")? != format!("fast={fast}\nbulk={bulk}") {
        return Err("unexpected storage layout".into());
    }
    let guids = file("pool-guids")?;
    let ids: Vec<_> = guids.split_whitespace().collect();
    if ids.len() != 2 || ids[0] == ids[1] {
        return Err("invalid dataset identities".into());
    }
    let list = || incus(&["storage", "list", "local:", "--format", "json"]);
    let current = list()?;
    let mut missing = vec![];
    for ((name, dataset), id) in [("fast", fast), ("bulk", bulk)].into_iter().zip(ids) {
        if output("zfs", &["get", "-Hp", "-o", "value", "guid", dataset])? != id {
            return Err(format!("wrong ZFS dataset identity for {name}").into());
        }
        if !registered(&current, name, dataset)? {
            // A database loss with data on disk requires explicit recovery.
            if output(
                "zfs",
                &["list", "-H", "-t", "all", "-r", "-o", "name", dataset],
            )? != dataset
                || output("zfs", &["get", "-Hp", "-o", "value", "mountpoint", dataset])? != "none"
            {
                return Err(format!("refusing to adopt non-pristine {dataset}").into());
            }
            missing.push((name, dataset));
        }
    }
    for (name, dataset) in missing {
        incus(&[
            "storage",
            "create",
            &format!("local:{name}"),
            "zfs",
            &format!("source={dataset}"),
        ])?;
    }
    let after = list()?;
    for (name, dataset) in [("fast", fast), ("bulk", bulk)] {
        if !registered(&after, name, dataset)? {
            return Err("pool registration incomplete".into());
        }
    }
    let exists = || -> Result<bool> {
        Ok(json(
            &incus(&["project", "list", "local:", "--format", "json"])?,
            r#"map(select(.name=="test")) | length"#,
        )? == "1")
    };
    if !exists()? {
        incus(&["project", "create", "local:test"])?;
    }
    if !exists()? {
        return Err("test project missing".into());
    }
    println!("Verified local Incus test project and fast/bulk pools");
    Ok(())
}

fn status() -> Result<String> {
    json(
        &output("tailscale", &["status", "--json"])?,
        ".BackendState",
    )
}
fn verify_node(host: &str, server: &str) -> Result<String> {
    if json(&output("tailscale", &["debug", "prefs"])?, ".ControlURL")?.trim_end_matches('/')
        != server
    {
        return Err("control server mismatch".into());
    }
    let node = output("tailscale", &["status", "--json"])?;
    if json(&node, ".BackendState")? != "Running" || json(&node, ".Self.HostName")? != host {
        return Err("node is not running under the installed hostname".into());
    }
    let id = json(&node, ".Self.ID | select(type==\"string\" and length>0)")?;
    if Path::new(NODE).try_exists()? && fs::read_to_string(NODE)?.trim() != id {
        return Err("Tailscale node identity changed".into());
    }
    Ok(id)
}
#[derive(Clone, Copy, PartialEq)]
enum Access {
    Status,
    PipedKey,
    ConsoleSsh,
}

fn test_tag(node: &str) -> Result<()> {
    json(node, r#".Self.Tags == ["tag:infra-test-host"]"#)
        .map_err(|_| "expected only tag:infra-test-host")?;
    Ok(())
}

fn console_access(host: &str, server: &str) -> Result<String> {
    let id = verify_node(host, server)?;
    test_tag(&output("tailscale", &["status", "--json"])?)?;
    output("tailscale", &["set", "--ssh"])?;
    if json(&output("tailscale", &["debug", "prefs"])?, ".RunSSH")? != "true" {
        return Err("Tailscale SSH is not enabled".into());
    }
    Ok(id)
}

fn enrollment(host: &str, server: &str, access: Access) -> Result<()> {
    if server == "-" {
        return Err("no control server configured".into());
    }
    let apply = access != Access::Status;
    if access == Access::ConsoleSsh
        && (!std::io::stdin().is_terminal()
            || !std::io::stderr().is_terminal()
            || !server.starts_with("https://"))
    {
        return Err(
            "interactive SSH enrollment requires a terminal and HTTPS test controller".into(),
        );
    }
    match status()?.as_str() {
        "NeedsLogin" if access == Access::ConsoleSsh && !Path::new(NODE).try_exists()? => {
            // Interactive approval URL goes only to the attached console.
            if !Command::new("tailscale")
                .args([
                    "up",
                    "--qr",
                    "--qr-format=small",
                    "--advertise-tags=tag:infra-test-host",
                    "--timeout=5m",
                    "--accept-dns=false",
                    "--accept-routes=false",
                    &format!("--login-server={server}"),
                    &format!("--hostname={host}"),
                ])
                .stdout(Stdio::inherit())
                .stderr(Stdio::inherit())
                .status()?
                .success()
            {
                return Err("interactive Tailscale enrollment failed".into());
            }
        }
        "Running" => {}
        "NeedsLogin" if apply && !Path::new(NODE).try_exists()? => {
            if std::io::stdin().is_terminal() {
                return Err("pipe a one-use test auth key on stdin".into());
            }
            // The CLI reads the pipe itself. Never log the key or the CLI response.
            let success = Command::new("tailscale")
                .args([
                    "up",
                    "--auth-key=file:/dev/stdin",
                    "--timeout=45s",
                    "--accept-dns=false",
                    "--accept-routes=false",
                    &format!("--login-server={server}"),
                    &format!("--hostname={host}"),
                ])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()?
                .success();
            if !success {
                return Err("Tailscale enrollment failed".into());
            }
        }
        _ => return Err("enrollment pending or existing node needs operator review".into()),
    }
    let id = if access == Access::ConsoleSsh {
        match console_access(host, server) {
            Ok(id) => id,
            Err(e) => {
                output("tailscale", &["down"]).map_err(|_| {
                    "SSH verification failed and disconnect failed, revoke test node immediately"
                })?;
                return Err(e);
            }
        }
    } else {
        let id = verify_node(host, server)?;
        if access == Access::Status
            && json(
                &output("tailscale", &["debug", "prefs"])?,
                ".RunSSH | tostring",
            )? == "true"
        {
            test_tag(&output("tailscale", &["status", "--json"])?)?;
        }
        id
    };
    if !Path::new(NODE).try_exists()? {
        if !apply {
            return Err("no recorded enrollment".into());
        }
        fs::File::create_new(NODE)?.write_all(id.as_bytes())?;
    }
    println!("Verified enrolled node {host} ({id})");
    Ok(())
}

// The console operator can enroll and compare a signer. No command input,
// root login, password, or automatic acceptance of an SSH user's key.
fn console(host: &str, server: &str) -> Result<()> {
    if !std::io::stdin().is_terminal()
        || file("unattended")? != "1"
        || server != "https://controlplane.tailscale.com"
    {
        return Err("unattended test console required".into());
    }
    output("systemctl", &["is-active", "host-bootstrap.service"])?;
    fn enter() -> Result<()> {
        let mut reply = String::new();
        if std::io::stdin().read_line(&mut reply)? == 0 || !reply.trim().is_empty() {
            return Err("expected Enter".into());
        }
        Ok(())
    }
    if !Path::new(NODE).try_exists()? {
        println!("Test host {host}. Root is locked. Press Enter for Tailscale enrollment.");
        enter()?;
        let lock = fs::File::open("/run/host-bootstrap")?;
        lock.try_lock()?;
        enrollment(host, server, Access::ConsoleSsh)?;
    }
    if !Path::new(DIR).join("backup-admin.pub").try_exists()? {
        println!("Copy the public signer to admin@{host}:signer.pub and press Enter to compare.");
        enter()?;
        let key = Command::new("runuser")
            .args([
                "-u",
                "admin",
                "--",
                "head",
                "-c",
                "1025",
                "/home/admin/signer.pub",
            ])
            .stdin(Stdio::null())
            .output()?;
        if !key.status.success() || key.stdout.len() > 1024 {
            return Err("missing or oversized public key".into());
        }
        let mut trust = Command::new("/run/current-system/sw/bin/provision")
            .arg("trust")
            .stdin(Stdio::piped())
            .spawn()?;
        trust.stdin.take().unwrap().write_all(&key.stdout)?;
        if !trust.wait()?.success() {
            return Err("pairing failed".into());
        }
    }
    println!("Test host {host} paired. Use Tailscale SSH as admin.");
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let identity = file("identity")?;
    let fields = identity.split_whitespace().collect::<Vec<_>>();
    let &["test", id, role, host, server] = fields.as_slice() else {
        return Err("invalid test host identity".into());
    };
    if !matches!(role, "gateway" | "incus")
        || role != file("role")?
        || id != file("deployment")?
        || fs::read_to_string("/proc/sys/kernel/hostname")?.trim() != host
    {
        return Err("installed identity mismatch".into());
    }
    if args == ["console"] {
        return console(host, server);
    }
    let lock = fs::File::open("/run/host-bootstrap")?;
    lock.try_lock()?;
    match args.as_slice() {
        [action] if action == "prepare" => {
            if role == "incus" {
                storage()?;
            }
            println!("Prepared test/{id} ({role}, {host})");
            Ok(())
        }
        [action] if action == "status" => enrollment(host, server, Access::Status),
        [action, expected] if action == "enroll" && expected == id => {
            output("systemctl", &["is-active", "host-bootstrap.service"])?;
            enrollment(host, server, Access::PipedKey)
        }
        [action, expected] if action == "login-ssh" && expected == id => {
            output("systemctl", &["is-active", "host-bootstrap.service"])?;
            enrollment(host, server, Access::ConsoleSsh)
        }
        _ => Err("expected prepare, status, enroll or login-ssh DEPLOYMENT_ID".into()),
    }
}
