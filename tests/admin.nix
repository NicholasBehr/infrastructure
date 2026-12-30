{
  pkgs,
  admin,
  provision,
}:
let
  plans = import ./deployment-contract { inherit (pkgs) lib; };
  inventory = pkgs.writeText "inventory.json" (builtins.toJSON plans);
in
pkgs.runCommand "admin-escrow"
  {
    nativeBuildInputs = [
      admin
      provision
      pkgs.python3
      pkgs.openssh
      pkgs.age
    ];
  }
  ''
    python3 ${./admin.py} ${inventory}
    touch "$out"
  ''
