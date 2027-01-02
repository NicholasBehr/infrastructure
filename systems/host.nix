{ pkgs, lib, ... }:
let
  storage =
    pkgs.runCommand "host-storage"
      {
        nativeBuildInputs = [
          pkgs.stdenv.cc
          pkgs.rustc
          pkgs.makeWrapper
        ];
      }
      ''
        mkdir -p "$out/bin"
        rustc --edition 2021 ${../packages/host-install/storage.rs} -o "$out/bin/host-storage"
        cp ${../packages/host-install/network.rs} network.rs
        cp ${../packages/host-install/ipv6.rs} ipv6.rs
        rustc --edition 2021 network.rs -o "$out/bin/host-network"
        wrapProgram "$out/bin/host-storage" --prefix PATH : ${
          lib.makeBinPath [
            pkgs.coreutils
            pkgs.util-linux
            pkgs.rsync
            pkgs.mdadm
            pkgs.cryptsetup
          ]
        }
      '';
in
{
  imports = [
    ./platform.nix
    ./bootstrap.nix
    ./provision.nix
  ];
  # Render only for this boot. An older generation ignores the setting.
  systemd.services.host-network = {
    wantedBy = [ "systemd-networkd.service" ];
    before = [ "systemd-networkd.service" ];
    unitConfig.DefaultDependencies = false;
    serviceConfig = {
      Type = "oneshot";
      RemainAfterExit = true;
      ExecStart = "${storage}/bin/host-network";
    };
  };
  boot.loader.systemd-boot = {
    enable = true;
    configurationLimit = 2;
    extraInstallCommands = "${storage}/bin/host-storage sync";
  };
  fileSystems."/boot" = {
    device = "/dev/disk/by-label/ESP";
    fsType = "vfat";
    options = [
      "umask=0077"
      "nofail"
      "x-systemd.device-timeout=5s"
    ];
  };
  boot.kernelModules = [
    "raid1"
    "dm_crypt"
  ];
  zramSwap = {
    enable = true;
    algorithm = "zstd";
    memoryPercent = 50;
    memoryMax = 8 * 1024 * 1024 * 1024;
    priority = 100;
  };
  environment.systemPackages = [
    storage
    pkgs.cryptsetup
    pkgs.mdadm
  ];
  systemd.services.host-swap = {
    wantedBy = [ "multi-user.target" ];
    after = [
      "systemd-modules-load.service"
      "systemd-udev-settle.service"
    ];
    wants = [ "systemd-udev-settle.service" ];
    serviceConfig = {
      Type = "oneshot";
      RemainAfterExit = true;
      ExecStart = "${storage}/bin/host-storage start";
      ExecStopPost = "${storage}/bin/host-storage stop";
    };
  };
  # Unprivileged Tailscale SSH destination. No password, keys or sudo grant.
  users.users.admin = {
    isNormalUser = true;
    hashedPassword = "!";
  };
  # Test hosts accept direct WireGuard traffic. SSH remains tailnet-only.
  services.tailscale = {
    enable = true;
    port = 41641;
    openFirewall = true;
  };
}
