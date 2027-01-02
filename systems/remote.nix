{ pkgs, ... }:
let
  client = pkgs.callPackage ../packages/admin/package.nix { };
  controller = pkgs.callPackage ../packages/lifecycle/package.nix { referenceTest = true; };
in
{
  environment.systemPackages = [ client ];
  systemd.sockets.infra-remote = {
    wantedBy = [ "sockets.target" ];
    socketConfig = {
      ListenStream = "/run/infra-remote.sock";
      SocketUser = "admin";
      SocketMode = "0600";
      Accept = true;
      MaxConnections = 1;
    };
  };
  systemd.services."infra-remote@" = {
    requires = [
      "provision-identity.service"
      "incus.service"
    ];
    after = [
      "provision-identity.service"
      "incus.service"
    ];
    unitConfig.ConditionPathExists = "/etc/infrastructure/backup-admin.pub";
    serviceConfig = {
      StateDirectory = "infrastructure-remote";
      StateDirectoryMode = "0700";
      ExecStart = "${client}/bin/infra remote-worker ${controller}/bin/lifecycle";
      StandardInput = "socket";
      StandardOutput = "socket";
      StandardError = "journal";
      UMask = "0077";
      RuntimeMaxSec = 900;
      LimitCORE = 0;
      PrivateTmp = true;
    };
  };
}
