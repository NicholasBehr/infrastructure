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
          read -r command
          case "$command" in
            "ls -l .ssh/authorized_keys") test "$SSH_AUTH_SOCK" = /mock/agent ;;
            "get .ssh/authorized_keys current")
              [[ "$SSH_AUTH_SOCK" == */fixture-authorized ]]
              ${pkgs.coreutils}/bin/cp "$SSH_AUTH_SOCK" current ;;
            "put next .ssh/authorized_keys."*)
              [[ "$SSH_AUTH_SOCK" == */fixture-authorized ]]
              stage="''${command#put next }"
              read -r permissions
              read -r publish
              test "$permissions" = "chmod 600 $stage"
              test "$publish" = "rename $stage .ssh/authorized_keys"
              ${pkgs.coreutils}/bin/cp next "$SSH_AUTH_SOCK" ;;
            *) exit 1 ;;
          esac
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
