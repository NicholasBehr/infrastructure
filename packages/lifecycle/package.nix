{
  rustPlatform,
  lib,
  openssh,
  gitMinimal,
  age,
  borgbackup,
  curl,
  fixture ? false,
  nativeTest ? false,
  referenceTest ? false,
}:
assert
  lib.count lib.id [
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
)
