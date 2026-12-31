#[cfg(not(feature = "identity"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    provision::cli()
}

// The host image exposes no legacy approval, delivery or renewal commands.
#[cfg(feature = "identity")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    if !std::env::args().skip(1).eq(["init"]) {
        return Err("expected init".into());
    }
    provision::identity()
}
