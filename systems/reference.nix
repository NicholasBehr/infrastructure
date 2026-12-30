{ pkgs, ... }:
{
  environment.systemPackages = [
    (pkgs.runCommand "reference-check"
      {
        nativeBuildInputs = [
          pkgs.rustc
          pkgs.stdenv.cc
        ];
      }
      ''
        mkdir -p "$out/bin"
        rustc --edition 2021 ${../packages/reference/main.rs} -o "$out/bin/reference-check"
      ''
    )
  ];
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
