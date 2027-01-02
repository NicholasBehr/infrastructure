{
  rustPlatform,
  lib,
  openssh,
  gitMinimal,
  age,
  borgbackup,
  curl,
  glibc,
  launcher ? false,
  fixture ? false,
  nativeTest ? false,
  referenceTest ? false,
}:
assert
  lib.count lib.id [
    launcher
    fixture
    nativeTest
    referenceTest
  ] <= 1;
rustPlatform.buildRustPackage (
  (import ../workspace.nix {
    inherit lib;
    name = "lifecycle";
  })
  // {
    pname = "lifecycle";
    version = "0.1.0";
    CURL = if nativeTest then "${curl}/bin/curl" else null;
    BORG = borgbackup + "/bin/borg";
    SSH = openssh + "/bin/ssh";
    postInstall = ''
      ln -s lifecycle $out/bin/backup-guests
      ln -s lifecycle $out/bin/infra-host
    '';
    AGE = "${age}/bin/age";
    AGE_KEYGEN = "${age}/bin/age-keygen";
    SFTP = "${openssh}/bin/sftp";
    SSH_KEYGEN = openssh + "/bin/ssh-keygen";
    FLEET_GIT = "${gitMinimal}/bin/git";
    buildFeatures =
      if referenceTest then
        [ "reference-test" ]
      else if nativeTest then
        [ "native-test" ]
      else if fixture then
        [ "fixture" ]
      else
        [ ];
    meta.mainProgram = "infra-host";
  }
  // lib.optionalAttrs launcher {
    pname = "infra-install";
    cargoBuildFlags = [
      "-p"
      "lifecycle"
      "--bin"
      "release-assets"
    ];
    cargoTestFlags = [
      "-p"
      "lifecycle"
      "--bin"
      "release-assets"
    ];
    CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS = "-C target-feature=+crt-static -L native=${glibc.static}/lib";
    postInstall = ''
      mv "$out/bin/release-assets" "$out/bin/infra-install"
      if readelf -l "$out/bin/infra-install" | grep -q INTERP; then exit 1; fi
    '';
    meta.mainProgram = "infra-install";
  }
)
