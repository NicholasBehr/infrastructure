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
      (admin.overrideAttrs (_: {
        SFTP = pkgs.writeShellScript "test-sftp" ''
          set -eu
          test "''${@: -1}" = u123456@u123456.your-storagebox.de
          test -s key.pub && test ! -e key || exit 1
          test "$SSH_AUTH_SOCK" = /mock/agent
          read -r command
          test "$command" = "ls -l .ssh/authorized_keys"
          [[ "$(<known)" = "[u123456.your-storagebox.de]:23 ssh-ed25519 "* ]]
        '';
      }))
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
