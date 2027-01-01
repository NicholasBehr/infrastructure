use std::net::Ipv6Addr;

// The persisted setting has only two forms, "auto" or "CIDR gateway".
// Never interpolate unparsed installation input into networkd configuration.
pub fn render(setting: &str) -> Result<String, &'static str> {
    if setting == "auto" {
        return Ok(
            "[Network]\nIPv6AcceptRA=yes\n\n[IPv6AcceptRA]\nUseDNS=no\nUseDomains=no\n".into(),
        );
    }
    let (cidr, via) = setting.split_once(' ').ok_or("expected CIDR and gateway")?;
    let (ip, bits) = cidr.split_once('/').ok_or("missing prefix length")?;
    let parse = |s: &str| {
        s.parse::<Ipv6Addr>()
            .ok()
            .filter(|a| {
                !a.is_unspecified()
                    && !a.is_loopback()
                    && !a.is_multicast()
                    && a.to_ipv4().is_none()
            })
            .ok_or("invalid IPv6 unicast address")
    };
    let ip = parse(ip)?;
    let via = parse(via)?;
    let bits = bits
        .parse::<u8>()
        .ok()
        .filter(|b| (1..=128).contains(b))
        .ok_or("invalid IPv6 prefix length")?;
    if ip.is_unicast_link_local()
        || ip == via
        || (!via.is_unicast_link_local() && (u128::from(ip) ^ u128::from(via)) >> (128 - bits) != 0)
    {
        return Err("expected non-link-local address and on-link IPv6 gateway");
    }
    Ok(format!(
        "[Network]\nAddress={ip}/{bits}\n\n[Route]\nGateway={via}\nDestination=::/0\n"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modes() {
        assert!(render("auto").unwrap().contains("IPv6AcceptRA=yes"));
        assert!(render("2001:db8::1/64 fe80::1")
            .unwrap()
            .contains("Gateway=fe80::1"));
        assert!(render("2001:db8::1/64 2001:db8::2").is_ok());
        for bad in [
            "::/64 fe80::1",
            "ff00::1/64 fe80::1",
            "fe80::2/64 fe80::1",
            "2001:db8::1/129 fe80::1",
            "2001:db8::1/64 2001:db9::1",
            "2001:db8::1/64 fe80::1\nDNS=::1",
        ] {
            assert!(render(bad).is_err());
        }
    }
}
