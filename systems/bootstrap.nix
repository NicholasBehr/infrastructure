{
  config,
  pkgs,
  lib,
  ...
}:
let
  incus = config.virtualisation.incus.enable;
  role = if incus then "incus" else "gateway";
  bootstrap =
    pkgs.runCommand "host-bootstrap"
      {
        nativeBuildInputs = [
          pkgs.stdenv.cc
          pkgs.rustc
          pkgs.makeWrapper
        ];
      }
      ''
        mkdir -p "$out/bin"
        rustc --edition 2021 ${../packages/host-bootstrap/main.rs} -o "$out/bin/host-bootstrap"
        wrapProgram "$out/bin/host-bootstrap" --prefix PATH : ${
          lib.makeBinPath (
            [
              pkgs.jq
              pkgs.systemd
              config.services.tailscale.package
            ]
            ++ lib.optionals incus [
              config.virtualisation.incus.package
              config.boot.zfs.package
            ]
          )
        }
      '';
in
{
  environment.etc."infrastructure/role".text = role;
  environment.systemPackages = [ bootstrap ];
  networking.useNetworkd = true;
  systemd.network.wait-online.enable = false;
  systemd.services.host-bootstrap = {
    description = "Verify installed test host identity and prepare local storage";
    wantedBy = [ "multi-user.target" ];
    after = lib.optionals incus [
      "incus.service"
      "zfs-import-bulk.service"
    ];
    requires = lib.optional incus "incus.service";
    serviceConfig = {
      Type = "oneshot";
      RemainAfterExit = true;
      RuntimeDirectory = "host-bootstrap";
      StateDirectory = "host-bootstrap";
      UMask = "0077";
      ExecStart = "${bootstrap}/bin/host-bootstrap prepare";
    };
  };
}
