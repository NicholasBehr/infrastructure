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
      pkgs.borgbackup
      pkgs.age
    ];
  }
  ''
    cp ${./writers.py} writers.py
    cp ${./recovery.py} recovery.py
    cp ${./mock_vault.py} mock_vault.py
    cp ${./admin.py} admin.py
    python3 admin.py ${inventory} ${pkgs.bash}/bin/bash ${pkgs.nss_wrapper}/lib/libnss_wrapper.so
    touch "$out"
  ''
