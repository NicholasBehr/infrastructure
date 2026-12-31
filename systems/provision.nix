{ pkgs, ... }:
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
}
