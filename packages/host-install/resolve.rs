// Standalone source-side discovery. Only the public projection crosses kexec.
mod ipv6;
use std::{error::Error, fs, path::Path, process::Command};
type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn read(tool: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(tool).args(args).output()?;
    if !out.status.success() {
        return Err(format!("{tool} discovery failed").into());
    }
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}

fn disk() -> Result<String> {
    let list = read("lsblk", &["-dnrpo", "NAME,TYPE,RO,RM"])?;
    let mut devices = list.lines().filter_map(|line| {
        match line.split_whitespace().collect::<Vec<_>>().as_slice() {
            [path, "disk", "0", "0"] => Some(*path),
            _ => None,
        }
    });
    let target = devices.next().ok_or("no fixed disk")?;
    if devices.next().is_some() {
        return Err("multiple disks, specify a by-id path".into());
    }
    let mut ids = Vec::new();
    for entry in fs::read_dir("/dev/disk/by-id")? {
        let p = entry?.path();
        if p.canonicalize()? == Path::new(target) {
            ids.push(p);
        }
    }
    ids.sort();
    Ok(ids
        .first()
        .ok_or("missing stable disk ID")?
        .to_str()
        .ok_or("invalid disk ID")?
        .into())
}

fn uplink(mac: &str) -> Result<(String, String)> {
    let mut found = vec![];
    for entry in fs::read_dir("/sys/class/net")? {
        let p = entry?.path();
        if !p.join("device").exists() {
            continue;
        }
        let address = fs::read_to_string(p.join("address"))?.trim().to_owned();
        if mac == "auto" || mac == address {
            found.push((
                p.file_name()
                    .unwrap()
                    .to_str()
                    .ok_or("invalid interface")?
                    .to_owned(),
                address,
            ));
        }
    }
    if found.len() != 1 {
        return Err("select exactly one physical uplink by MAC".into());
    }
    Ok(found.pop().unwrap())
}

fn network(addresses: &str, routes: &str) -> Result<(&'static str, String, String)> {
    let routes = routes.lines().collect::<Vec<_>>();
    let addresses = addresses.lines().collect::<Vec<_>>();
    if routes.is_empty() && addresses.is_empty() {
        return Ok(("auto", String::new(), String::new()));
    }
    if let [route] = routes.as_slice() {
        let words = route.split_whitespace().collect::<Vec<_>>();
        if words.windows(2).any(|p| p == ["proto", "ra"]) {
            return Ok(("auto", String::new(), String::new()));
        }
        if let (["default", "via", via, ..], [line]) = (words.as_slice(), addresses.as_slice()) {
            let parts = line.split_whitespace().collect::<Vec<_>>();
            if let [_, _, "inet6", cidr, ..] = parts.as_slice() {
                if !parts.iter().any(|s| {
                    matches!(
                        *s,
                        "temporary" | "dynamic" | "deprecated" | "tentative" | "dadfailed"
                    )
                }) {
                    ipv6::render(&format!("{cidr} {via}"))?;
                    return Ok(("static", cidr.to_string(), via.to_string()));
                }
            }
        }
    }
    Err("ambiguous IPv6 configuration, supply an explicit setting".into())
}

fn main() -> Result<()> {
    let dest = std::env::args()
        .nth(1)
        .ok_or("missing private staging path")?;
    let source = read(
        "jq",
        &[
            "-cse",
            "if length==1 then .[0] else error(\"expected one plan\") end",
            "plan.json",
        ],
    )?;
    let get = |key: &str| {
        read(
            "jq",
            &[
                "-nr",
                "--argjson",
                "p",
                &source,
                &format!("$p.{key} // \"\""),
            ],
        )
    };
    let mut path = get("storage.disk")?;
    if path == "auto" {
        path = disk()?;
    }
    if !path.starts_with("/dev/disk/by-id/") {
        return Err("takeover requires one stable by-id disk".into());
    }
    let mut mac = get("uplinkMac")?;
    let mut net = ("", String::new(), String::new());
    if !mac.is_empty() {
        let (dev, resolved) = uplink(&mac)?;
        mac = resolved;
        if get("ipv6")? == "discover" {
            net = network(
                &read(
                    "ip",
                    &["-6", "-o", "addr", "show", "dev", &dev, "scope", "global"],
                )?,
                &read("ip", &["-6", "route", "show", "default", "dev", &dev])?,
            )?;
        }
    }
    let plan = read(
        "jq",
        &[
            "-cn",
            "--argjson",
            "p",
            &source,
            "--arg",
            "disk",
            &path,
            "--arg",
            "mac",
            &mac,
            "--arg",
            "mode",
            net.0,
            "--arg",
            "address",
            &net.1,
            "--arg",
            "gateway",
            &net.2,
            r#"$p | .storage.disk=$disk | if .uplinkMac=="auto" then .uplinkMac=$mac else . end |
        if $mode=="auto" then .ipv6="auto" elif $mode=="static" then .ipv6={address:$address,gateway:$gateway} else . end"#,
        ],
    )?;
    if plan.len() > 16384 {
        return Err("oversized plan".into());
    }
    fs::write(&dest, plan)?;
    let validated = read("jq", &["-ser", include_str!("plan.jq"), &dest])?;
    let fields = validated.lines().collect::<Vec<_>>();
    if fields.len() != 10 || fields[9] != path {
        return Err("expected single disk plan".into());
    }
    if fields[8] != "-" {
        ipv6::render(fields[8])?;
    }
    let info = read("lsblk", &["-dnrbo", "TYPE,RO,RM,SIZE", &path])?;
    let cols = info.split_whitespace().collect::<Vec<_>>();
    let ["disk", "0", "0", size] = cols.as_slice() else {
        return Err("expected a writable fixed disk".into());
    };
    println!("{}", size.parse::<u64>()?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discovery() {
        let a = "2: eth0 inet6 2001:db8::1/64 scope global";
        let r = "default via fe80::1 dev eth0 proto static";
        assert_eq!(network(a, r).unwrap().0, "static");
        assert_eq!(network("", "").unwrap().0, "auto");
        assert_eq!(
            network(a, "default via fe80::1 proto ra").unwrap().0,
            "auto"
        );
        assert!(network(&format!("{a}\n{a}"), r).is_err());
        assert!(network(a, "").is_err());
        assert!(network(&format!("{a} temporary"), r).is_err());
        assert!(network(a, &format!("{r}\n{r}")).is_err());
    }
}
