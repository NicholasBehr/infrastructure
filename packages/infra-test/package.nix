{
  rustPlatform,
  lib,
  python3,
  nss_wrapper,
  openssh,
  age,
  borgbackup,
  makeWrapper,
}:
rustPlatform.buildRustPackage (
  (import ../workspace.nix {
    inherit lib;
    name = "infra-test";
  })
  // {
    pname = "infra-test";
    version = "0.1.0";
    nativeBuildInputs = [ makeWrapper ];
    PYTHON = "${python3}/bin/python3";
    NSS = "${nss_wrapper}/lib/libnss_wrapper.so";
    postInstall = ''
      wrapProgram "$out/bin/infra-test" --prefix PATH : "${
        lib.makeBinPath [
          python3
          openssh
          age
          borgbackup
        ]
      }"
    '';
    meta.mainProgram = "infra-test";
  }
)
