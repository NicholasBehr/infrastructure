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
    passthru.inspection = pkgs.writeShellApplication {
      name = "lab-inspection";
      runtimeInputs = [ pkgs.openssh ];
      text = ''
        test "$#" -eq 2
        exec ${script} ${fixture}/bin/lifecycle --inspection "$1" "$2"
      '';
    };
    nativeBuildInputs = [
      admin
      pkgs.gitMinimal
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
    PUBLICATION_TEST=${./publication.py} ${script} ${fixture}/bin/lifecycle
    touch "$out"
  ''
