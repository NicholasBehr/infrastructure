include!(env!("HOST_BOOTSTRAP"));

#[test]
fn absent_pool_is_distinct_from_drift() {
    let check = |s: &str| registered(s, "fast", "system/incus/fast");
    let ok = r#"[{"name":"fast","driver":"zfs","status":"Created","config":{"source":"system/incus/fast","zfs.pool_name":"system/incus/fast"}}]"#;
    assert!(check(ok).unwrap());
    assert!(!check("[]").unwrap());
    assert!(!check(&ok.replace("\"fast\"", "\"bulk\"")).unwrap());
    for invalid in [
        ok.replace("Created", "Unavailable"),
        ok.replace("\"zfs\"", "\"dir\""),
        ok.replacen("system/incus/fast", "bulk/incus/bulk", 1),
        ok.replace("zfs.pool_name", "unknown"),
        format!("[{0},{0}]", &ok[1..ok.len() - 1]),
        "{}".to_owned(),
    ] {
        assert!(check(&invalid).is_err());
    }
}

#[test]
fn console_login_rejects_unconfigured_or_insecure_controller() {
    for server in ["-", "http://127.0.0.1:8080"] {
        assert!(enrollment("lab", server, Access::ConsoleSsh).is_err());
    }
}

#[test]
fn ssh_needs_exact_test_identity() {
    assert!(test_tag(r#"{"Self":{"Tags":["tag:infra-test-host"]}}"#).is_ok());
    for node in [
        r#"{"Self":{}}"#,
        r#"{"Self":{"Tags":[]}}"#,
        r#"{"Self":{"Tags":["tag:incus-host"]}}"#,
        r#"{"Self":{"Tags":["tag:infra-test-host","tag:incus-host"]}}"#,
    ] {
        assert!(test_tag(node).is_err());
    }
}
