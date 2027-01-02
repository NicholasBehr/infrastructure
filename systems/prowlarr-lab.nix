# An offline application canary. No networking, upstream credentials or production bindings.
{ pkgs, ... }:
let
  state = "/persist/prowlarr";
  initial = pkgs.writeText "initial-config.xml" ''
    <Config>
      <BindAddress>127.0.0.1</BindAddress>
      <Port>9696</Port>
      <AnalyticsEnabled>False</AnalyticsEnabled>
      <UpdateAutomatically>False</UpdateAutomatically>
    </Config>
  '';
in
{
  users.groups.prowlarr.gid = 1903;
  users.users.prowlarr = {
    isSystemUser = true;
    uid = 1903;
    group = "prowlarr";
    home = state;
  };
  environment.systemPackages = [
    pkgs.curl
    pkgs.sqlite
  ];
  systemd.services.prowlarr = {
    wantedBy = [ "multi-user.target" ];
    unitConfig = {
      AssertPathIsMountPoint = "/persist";
      # The test bridge has no uplink. The application binds only loopback.
    };
    environment = {
      HOME = state;
      DOTNET_PROCESSOR_COUNT = "1";
    };
    serviceConfig = {
      User = "prowlarr";
      Group = "prowlarr";
      UMask = "0077";
      NoNewPrivileges = true;
      ExecStartPre = [
        "+${pkgs.coreutils}/bin/install -d -m 0700 -o prowlarr -g prowlarr ${state}"
        "${pkgs.coreutils}/bin/cp --no-clobber --no-preserve=mode ${initial} ${state}/config.xml"
      ];
      ExecStart = "${pkgs.prowlarr}/bin/Prowlarr -nobrowser -data=${state}";
    };
  };
}
