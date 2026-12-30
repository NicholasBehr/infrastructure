{
  pkgs,
  lifecycle,
  admin,
}:
let
  fixture = pkgs.callPackage ../packages/lifecycle/package.nix { fixture = true; };
  native = pkgs.callPackage ../packages/lifecycle/package.nix { nativeTest = true; };
  script = pkgs.writeScript "lifecycle.py" (
    "#!" + pkgs.python3 + "/bin/python3\n" + builtins.readFile ./lifecycle.py
  );
in
pkgs.runCommand "lifecycle-contract"
  {
    nativeBuildInputs = [
      admin
      pkgs.age
      pkgs.openssh
      pkgs.borgbackup
    ];
  }
  ''
    test -x ${lifecycle}/bin/lifecycle
    test -x ${native}/bin/backup-guests
    if ${native}/bin/backup-guests capture-all 2>rejection; then exit 1; fi
    grep -Eq "host administrator required|native test runner requires" rejection
    ${script} ${fixture}/bin/lifecycle
    touch "$out"
  ''
