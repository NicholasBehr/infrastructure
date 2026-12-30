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
