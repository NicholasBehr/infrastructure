#[cfg(not(feature = "identity"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    provision::cli()
}

// The host image exposes no legacy approval, delivery or renewal commands.
#[cfg(feature = "identity")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use provision::direct;
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["init"] => direct::init(),
        ["request"] => direct::request(),
        ["dispatch"] => direct::dispatch().map_err(|_| "provisioning refused".into()),
        ["trust"] => direct::trust(),
        _ => Err("expected init, request or trust".into()),
    }
}
