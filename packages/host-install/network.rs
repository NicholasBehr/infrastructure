mod ipv6;
use std::{fs, path::Path};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let source = Path::new("/etc/infrastructure/ipv6");
    let dir = Path::new("/run/systemd/network/10-uplink.network.d");
    let file = dir.join("60-ipv6.conf");
    if !source.try_exists()? {
        if file.try_exists()? {
            fs::remove_file(file)?;
        }
        return Ok(());
    }
    let setting = fs::read_to_string(source)?;
    let config = ipv6::render(setting.trim_end())?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(".ipv6.tmp");
    fs::write(&tmp, config)?;
    fs::rename(tmp, file)?;
    Ok(())
}
