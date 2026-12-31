{
  pkgs,
  admin,
  inventory,
}:
let
  fixture = pkgs.callPackage ../packages/lifecycle/package.nix { fixture = true; };
  plans = pkgs.writeText "lab-inventory.json" (builtins.toJSON inventory);
in
pkgs.runCommand "publication-contract"
  {
    nativeBuildInputs = [
      pkgs.gitMinimal
      pkgs.openssh
      pkgs.python3
    ];
  }
  ''
    python3 ${./publication.py} ${admin}/bin/infra ${fixture}/bin/infra-host ${plans}
    touch "$out"
  ''
