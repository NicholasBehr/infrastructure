{ pkgs, ... }:
{
  systemd.services.reference = {
    wantedBy = [ "multi-user.target" ];
    unitConfig.AssertPathIsMountPoint = "/persist";
    serviceConfig = {
      Type = "oneshot";
      ExecStart = "${pkgs.coreutils}/bin/touch /persist/reference-ready";
      RemainAfterExit = true;
    };
  };
}
