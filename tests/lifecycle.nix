{
  pkgs,
  lifecycle,
  admin,
}:
let
  fixture = pkgs.callPackage ../packages/lifecycle/package.nix { fixture = true; };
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
    ${script} ${fixture}/bin/lifecycle
    touch "$out"
  ''
