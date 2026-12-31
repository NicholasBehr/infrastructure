{
  rustPlatform,
  lib,
  openssh,
  gitMinimal,
  age,
  borgbackup,
  legacyFixture ? false,
}:
rustPlatform.buildRustPackage (
  (import ../workspace.nix {
    inherit lib;
    name = "admin";
  })
  // {
    buildFeatures = lib.optional legacyFixture "legacy-fixture";
    pname = "admin";
    version = "0.1.0";
    SSH_KEYGEN = "${openssh}/bin/ssh-keygen";
    FLEET_GIT = "${gitMinimal}/bin/git";
    AGE = "${age}/bin/age";
    AGE_KEYGEN = "${age}/bin/age-keygen";
    BORG = "${borgbackup}/bin/borg";
    SSH = "${openssh}/bin/ssh";
    SFTP = "${openssh}/bin/sftp";
    postInstall = "ln -s admin $out/bin/infra";
    meta.mainProgram = "infra";
  }
)
