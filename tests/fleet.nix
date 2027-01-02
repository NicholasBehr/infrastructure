{
  pkgs,
  admin,
  provision,
}:
let
  fixture = pkgs.callPackage ../packages/lifecycle/package.nix { fixture = true; };
  script = pkgs.writeScript "fleet-driver.py" (
    "#!" + pkgs.python3 + "/bin/python3\n" + builtins.readFile ./lifecycle.py
  );
in
pkgs.runCommand "fleet-contract"
  {
    nativeBuildInputs = [
      admin
      provision
      pkgs.age
      pkgs.openssh
      pkgs.borgbackup
    ];
  }
  ''
    ${script} ${fixture}/bin/lifecycle ${./fleet.py} ${pkgs.bash}/bin/bash ${pkgs.nss_wrapper}/lib/libnss_wrapper.so ${pkgs.coreutils}/bin/env
    touch "$out"
  ''
