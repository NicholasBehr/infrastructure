{
  pkgs,
  admin,
  inventory,
  crossInventory,
}:
let
  fixture = pkgs.callPackage ../packages/lifecycle/package.nix { fixture = true; };
  cross = pkgs.writeText "cross-inventory.json" (builtins.toJSON crossInventory);
  plans = pkgs.writeText "lab-inventory.json" (builtins.toJSON inventory);
in
pkgs.runCommand "publication-contract"
  {
    nativeBuildInputs = [
      pkgs.gitMinimal
      pkgs.openssh
      pkgs.jq
      (pkgs.python3.withPackages (ps: [ ps.pyyaml ]))
    ];
  }
  ''
    python3 ${./github-trust.py} ${../.github}
    python3 ${./publication.py} ${admin}/bin/infra ${fixture}/bin/infra-host ${plans} ${cross}
    touch "$out"
  ''
