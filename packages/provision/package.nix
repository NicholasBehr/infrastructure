{
  rustPlatform,
  openssh,
  age,
}:
rustPlatform.buildRustPackage {
  pname = "provision";
  version = "0.1.0";
  src = ./.;
  cargoLock.lockFile = ./Cargo.lock;
  SSH_KEYGEN = "${openssh}/bin/ssh-keygen";
  SFTP = "${openssh}/bin/sftp";
  SSH = "${openssh}/bin/ssh";
  AGE = "${age}/bin/age";
  AGE_KEYGEN = "${age}/bin/age-keygen";
  meta.mainProgram = "provision";
}
