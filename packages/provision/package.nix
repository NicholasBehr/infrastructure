{
  rustPlatform,
  lib,
  openssh,
  nss_wrapper,
  coreutils,
  bash,
  stdenv,
  age,
  referenceFingerprint ? null,
  original ? null,
  candidate ? null,
  borgbackup,
}:
rustPlatform.buildRustPackage {
  pname = "provision";
  version = "0.1.0";
  # The opt-in lab driver must not invalidate installed host closures.
  src = lib.cleanSourceWith {
    src = ./.;
    filter =
      path: _:
      referenceFingerprint != null
      || !(builtins.elem (builtins.baseNameOf path) [
        "executor.rs"
        "executor"
      ]);
  };
  cargoLock.lockFile = ./Cargo.lock;
  # A concurrent fork can briefly inherit a directory lock until exec,
  # racing tests that immediately reacquire it with try_lock.
  dontUseCargoParallelTests = true;
  preCheck = lib.optionalString stdenv.hostPlatform.isLinux ''
    export TEST_SSHD="${openssh}/bin/sshd"
    export TEST_NSS="${nss_wrapper}/lib/libnss_wrapper.so"
    export TEST_SHELL="${bash}/bin/bash"
    export TEST_ENV="${coreutils}/bin/env"
  '';
  SSH_KEYGEN = "${openssh}/bin/ssh-keygen";
  SFTP = "${openssh}/bin/sftp";
  SSH = "${openssh}/bin/ssh";
  AGE = "${age}/bin/age";
  AGE_KEYGEN = "${age}/bin/age-keygen";
  buildFeatures = if referenceFingerprint == null then [ ] else [ "lab" ];
  REFERENCE_FINGERPRINT = if referenceFingerprint == null then "" else referenceFingerprint;
  ORIGINAL = original;
  CANDIDATE = candidate;
  BORG = if candidate == null then null else "${borgbackup}/bin/borg";
  meta.mainProgram = "provision";
}
