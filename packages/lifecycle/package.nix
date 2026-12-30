{
  rustPlatform,
  openssh,
  fixture ? false,
}:
rustPlatform.buildRustPackage {
  pname = "lifecycle";
  version = "0.1.0";
  src = ./.;
  cargoLock.lockFile = ./Cargo.lock;
  SSH_KEYGEN = openssh + "/bin/ssh-keygen";
  buildFeatures = if fixture then [ "fixture" ] else [ ];
  meta.mainProgram = "lifecycle";
}
