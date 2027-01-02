// Paired test host only. No paths, programs or archive extraction from the wire.
use super::*;
use std::io::{self, BufRead};
use std::os::unix::net::UnixStream;
const ADMIN: &str = "/etc/infrastructure/backup-admin.pub";
const NS: &str = "infrastructure-test-reconstruct-v1";
const IMAGE: &str = "ca5a345baf72dab77a95e76e808548fc5e75f2c5d10a2f0ee7ca7c6be5bb8551";
const FILES: [(&str, u64); 3] = [
    ("image", 1 << 20),
    ("image.root", 512 << 20),
    ("persist.zfs", 64 << 20),
];
const BASE: &str = "/var/lib/infrastructure-remote";
record!(Grant {
    host: String,
    installation: String,
    repository: String,
    writer: String,
    manifest: String,
    probe: String
});
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Request {
    Restore { grant: Signed, proof: Signed },
    Adopt(Signed),
    Capture(Signed),
    Install(String),
}

fn copy(input: &mut impl Read, output: &mut impl Write, n: u64, max: u64) -> Result<()> {
    check!(n > 0 && n <= max, "invalid transfer length");
    check!(
        io::copy(&mut input.take(n), output)? == n,
        "short recovery stream"
    );
    Ok(())
}
fn end(input: &mut impl Read) -> Result<()> {
    check!(input.read(&mut [0])? == 0, "unexpected trailing input");
    Ok(())
}
pub fn send(grant: Signed, proof: Signed, source: &Path) -> Result<()> {
    use std::io::IsTerminal;
    check!(
        !io::stdout().is_terminal(),
        "pipe recovery directly to the paired host"
    );
    let mut output = io::stdout().lock();
    serde_json::to_writer(&mut output, &Request::Restore { grant, proof })?;
    output.write_all(b"\n")?;
    for (name, max) in FILES {
        let path = source.join(name);
        check!(path.symlink_metadata()?.is_file(), "invalid recovery file");
        let mut file = File::open(path)?;
        let n = file.metadata()?.len();
        output.write_all(&n.to_be_bytes())?;
        copy(&mut file, &mut output, n, max)?;
        end(&mut file)?;
    }
    Ok(())
}
pub fn authorize(
    cfg: &Config,
    host: &str,
    installation: &str,
    repository: &str,
    writer: &str,
    manifest: &str,
    probe: &str,
) -> Result<Signed> {
    agent::sign(
        agent::SELECTOR,
        &cfg.signer,
        NS,
        &Grant {
            host: host.into(),
            installation: installation.into(),
            repository: repository.into(),
            writer: writer.into(),
            manifest: manifest.into(),
            probe: probe.into(),
        },
    )
}
pub fn request(action: &str) -> Result<()> {
    let mut sock = UnixStream::connect("/run/infra-remote.sock")?;
    match action {
        "restore" => {
            io::copy(&mut io::stdin(), &mut sock)?;
        }
        "adopt" | "install" | "capture" => {
            let raw = bytes(io::stdin())?;
            let req = if action == "capture" {
                Request::Capture(decode(&raw)?)
            } else if action == "adopt" {
                Request::Adopt(decode(&raw)?)
            } else {
                Request::Install(String::from_utf8(raw)?)
            };
            serde_json::to_writer(&mut sock, &req)?;
            sock.write_all(b"\n")?;
        }
        _ => return Err("unknown remote operation".into()),
    }
    sock.shutdown(std::net::Shutdown::Write)?;
    let reply = bytes(sock)?;
    check!(
        reply.ends_with(b"remote-ok\n"),
        "remote action incomplete, inspect before retry"
    );
    io::stdout().write_all(&reply)?;
    Ok(())
}
fn tool(bin: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(Path::new("/run/current-system/sw/bin").join(bin))
        .env_clear()
        .env("HOME", "/root")
        .env("PATH", "/run/current-system/sw/bin")
        .args(args)
        .stdin(Stdio::null())
        .output()?;
    check!(out.status.success(), "recovery tool failed");
    Ok(String::from_utf8(out.stdout)?.trim().into())
}
fn restore(input: &mut impl Read, grant: Signed, proof: Signed) -> Result<()> {
    let admin = fs::read_to_string(ADMIN)?;
    let g: Grant = verify(&grant, NS, &admin)?;
    let m: Value = verify(&proof, "infrastructure-test-recovery-v1", &admin)?;
    let source = m["scope"]["host"].as_str().ok_or("missing capture host")?;
    let binding: provision::Delivery = decode(&read(
        "/var/lib/host-provision/writers/reference-01/binding",
    )?)?;
    check!(
        g.installation == digest(&read("/var/lib/host-provision/keys/reader.pub")?)
            && g.host == binding.peer.host
            && binding.peer.admin == admin.trim()
            && binding.peer.deployment == "reference-01"
            && binding.assignment.service == "reference"
            && binding.assignment.protected == ["persist"]
            && g.writer == digest(binding.peer.writer.as_bytes())
            && g.repository == binding.repository
            && g.manifest == digest(proof.body.as_bytes())
            && m["release"]["image"] == IMAGE
            && m["scope"]["repository_id"] == g.repository
            && m["scope"]["deployment"] == "reference-01"
            && m["binding"]["writer_sha256"] != g.writer
            && source != g.host
            && name(source)
            && g.probe.len() == 64
            && g.probe.bytes().all(|b| b.is_ascii_hexdigit()),
        "wrong recovery binding"
    );
    let tmp = tempfile::tempdir_in(".")?;
    let dir = tmp.path().join("recovered");
    fs::create_dir(&dir)?;
    for (name, max) in FILES {
        let mut buf = [0; 8];
        input.read_exact(&mut buf)?;
        copy(
            input,
            &mut File::create_new(dir.join(name))?,
            u64::from_be_bytes(buf),
            max,
        )?;
    }
    end(input)?;
    fs::write(dir.join("VERIFIED"), &g.manifest)?;
    fs::write(dir.join("recovery.json"), proof.body.as_bytes())?;
    fs::write(tmp.path().join("point"), encode(&proof)?)?;
    let point = tmp.path().join("point");
    let check = |args: &[&str]| {
        borg::restore_reference(
            ADMIN,
            point.to_str().unwrap(),
            &g.manifest,
            &g.repository,
            args,
        )
    };
    let path = dir.to_str().unwrap();
    check(&["verify", path])?;
    check!(
        tool(
            "incus",
            &["list", "local:", "--project", "test", "--format", "json"]
        )? == "[]",
        "test project occupied"
    );
    let parent = "system/host/recovery";
    if !tool("zfs", &["list", "-Hr", "-o", "name", "system/host"])?
        .lines()
        .any(|s| s == parent)
    {
        tool(
            "zfs",
            &[
                "create",
                "-o",
                "canmount=off",
                "-o",
                "mountpoint=none",
                parent,
            ],
        )?;
    }
    check(&[
        "reconstruct-reference",
        path,
        &g.host,
        IMAGE,
        "--from-host",
        source,
    ])?;
    fs::create_dir("recovered")?;
    fs::rename(dir.join("recovery.json"), "recovered/recovery.json")?;
    tool(
        "incus",
        &["start", "local:reference-01", "--project", "test"],
    )?;
    let guest = |cmd: &[&str]| {
        tool(
            "incus",
            &[
                &[
                    "exec",
                    "local:reference-01",
                    "--project",
                    "test",
                    "-T",
                    "--",
                ][..],
                cmd,
            ]
            .concat(),
        )
    };
    for _ in 0..60 {
        if guest(&[
            "/run/current-system/sw/bin/systemctl",
            "is-active",
            "reference.service",
        ])
        .is_ok()
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    guest(&[
        "/run/current-system/sw/bin/systemctl",
        "is-active",
        "reference.service",
    ])?;
    let probe = guest(&["/run/current-system/sw/bin/cat", "/persist/reference-token"])?;
    check!(
        digest(probe.as_bytes()) == g.probe,
        "unexpected restored probe"
    );
    fs::write("probe", probe)?;
    let uuid = tool(
        "incus",
        &[
            "config",
            "get",
            "local:reference-01",
            "volatile.uuid",
            "--project",
            "test",
        ],
    )?;
    let guid = tool(
        "zfs",
        &[
            "get",
            "-Hp",
            "-o",
            "value",
            "guid",
            "system/incus/fast/custom/test_reference-01-persist",
        ],
    )?
    .parse::<u64>()?;
    println!(
        "{}",
        json!({"uuid":uuid,"persist_guid":guid,"manifest":g.manifest,"probe":g.probe})
    );
    Ok(())
}
pub fn worker(controller: &str) -> Result<()> {
    env::set_current_dir(BASE)?;
    let lock = File::open(".")?;
    lock.try_lock()?;
    let mut input = io::stdin().lock();
    let mut line = vec![];
    (&mut input).take(65537).read_until(b'\n', &mut line)?;
    check!(
        line.len() <= 65536 && line.last() == Some(&b'\n'),
        "invalid header"
    );
    match decode(&line)? {
        Request::Restore { grant, proof } => {
            check!(
                !Path::new("recovered").try_exists()?
                    && !Path::new("/var/lib/infrastructure-lifecycle/controller").try_exists()?,
                "existing recovery or controller"
            );
            restore(&mut input, grant, proof)?;
        }
        req => {
            end(&mut input)?;
            let (action, data) = match req {
                Request::Install(s) => {
                    check!(!Path::new("recovered").try_exists()?, "pending adoption");
                    ("install", s.into_bytes())
                }
                Request::Adopt(s) => ("adopt", encode(&s)?),
                Request::Capture(s) => {
                    let _: Value = verify(
                        &s,
                        "infrastructure-test-reference-backup-v1",
                        &fs::read_to_string(ADMIN)?,
                    )?;
                    ("capture-stdin", encode(&s)?)
                }
                _ => unreachable!(),
            };
            let result = invoke(Command::new(controller).arg(action), &data)?;
            print!("{result}");
        }
    }
    println!("remote-ok");
    Ok(())
}
