{
  rustPlatform,
  openssh,
  borgbackup,
  fixture ? false,
}:
rustPlatform.buildRustPackage {
  pname = "lifecycle";
  version = "0.1.0";
  src = ./.;
  cargoLock.lockFile = ./Cargo.lock;
  BORG = borgbackup + "/bin/borg";
  SSH = openssh + "/bin/ssh";
  postInstall = "ln -s lifecycle $out/bin/backup-guests";
  SSH_KEYGEN = openssh + "/bin/ssh-keygen";
  buildFeatures = if fixture then [ "fixture" ] else [ ];
  meta.mainProgram = "lifecycle";
}
