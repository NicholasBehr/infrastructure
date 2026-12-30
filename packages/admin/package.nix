{
  rustPlatform,
  openssh,
  age,
  borgbackup,
  provision,
}:
rustPlatform.buildRustPackage {
  pname = "admin";
  version = "0.1.0";
  src = ./.;
  cargoLock.lockFile = ./Cargo.lock;
  SSH_KEYGEN = "${openssh}/bin/ssh-keygen";
  AGE = "${age}/bin/age";
  AGE_KEYGEN = "${age}/bin/age-keygen";
  BORG = "${borgbackup}/bin/borg";
  PROVISION = "${provision}/bin/provision";
  meta.mainProgram = "admin";
}
