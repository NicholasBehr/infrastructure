{ pkgs, ... }:
let
  provision = pkgs.callPackage ../packages/provision/package.nix { };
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
  systemd.services.provision-pull = {
    wants = [ "network-online.target" ];
    requires = [ "provision-identity.service" ];
    after = [
      "provision-identity.service"
      "network-online.target"
    ];
    unitConfig.ConditionPathExists = [
      "/var/lib/host-provision/checkpoint"
      "/etc/infrastructure/reader"
      "/etc/infrastructure/known_hosts"
    ];
    serviceConfig = base // {
      ExecStart = "${provision}/bin/provision pull";
    };
  };
  systemd.timers.provision-pull = {
    wantedBy = [ "timers.target" ];
    timerConfig = {
      OnBootSec = "90s";
      OnCalendar = "*:0/5";
      RandomizedDelaySec = "30s";
    };
  };
}
