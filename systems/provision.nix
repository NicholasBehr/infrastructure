{
  config,
  pkgs,
  lib,
  ...
}:
let
  provision = pkgs.callPackage ../packages/provision/package.nix { identityOnly = true; };
  base = {
    Type = "oneshot";
    StateDirectory = "host-provision";
    StateDirectoryMode = "0700";
    UMask = "0077";
    NoNewPrivileges = true;
    PrivateTmp = true;
    ProtectSystem = "strict";
    ProtectHome = true;
    TimeoutStartSec = 90;
    LimitFSIZE = 2097152;
  };
in
{
  environment.systemPackages = [ provision ];
  systemd.services.provision-identity = {
    wantedBy = [ "multi-user.target" ];
    requires = [ "host-bootstrap.service" ];
    after = [ "host-bootstrap.service" ];
    serviceConfig = base // {
      ExecStart = "${provision}/bin/provision init";
      RemainAfterExit = true;
    };
  };
  systemd.sockets.infra-provision = lib.mkIf config.virtualisation.incus.enable {
    wantedBy = [ "sockets.target" ];
    socketConfig = {
      ListenStream = "/run/infra-provision.sock";
      SocketUser = "admin";
      SocketMode = "0600";
      Accept = true;
      MaxConnections = 4;
    };
  };
  systemd.services."infra-provision@" = lib.mkIf config.virtualisation.incus.enable {
    requires = [ "provision-identity.service" ];
    after = [ "provision-identity.service" ];
    serviceConfig = {
      ExecStart = "${provision}/bin/provision dispatch";
      StandardInput = "socket";
      StandardOutput = "socket";
      StandardError = "journal";
      UMask = "0077";
      ProtectSystem = "strict";
      ReadWritePaths = [ "/var/lib/host-provision/writers" ];
      ProtectHome = true;
      PrivateTmp = true;
      PrivateNetwork = true;
      PrivateDevices = true;
      NoNewPrivileges = true;
      CapabilityBoundingSet = "";
      RestrictAddressFamilies = [ "AF_UNIX" ];
      RuntimeMaxSec = 30;
      MemoryMax = "64M";
      TasksMax = 12;
      LimitCORE = 0;
    };
  };
}
