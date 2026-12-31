{
  rustPlatform,
  lib,
  openssh,
  nss_wrapper,
  coreutils,
  bash,
  stdenv,
  age,
  identityOnly ? false,
  referenceFingerprint ? null,
  original ? null,
  candidate ? null,
  borgbackup,
}:
rustPlatform.buildRustPackage (
  (import ../workspace.nix {
    inherit lib;
    name = "provision";
    lab = referenceFingerprint != null;
  })
  // {
    pname = "provision";
    version = "0.1.0";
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
    buildFeatures =
      lib.optional identityOnly "identity" ++ lib.optional (referenceFingerprint != null) "lab";
    REFERENCE_FINGERPRINT = if referenceFingerprint == null then "" else referenceFingerprint;
    ORIGINAL = original;
    CANDIDATE = candidate;
    BORG = if candidate == null then null else "${borgbackup}/bin/borg";
    meta.mainProgram = "provision";
  }
)
