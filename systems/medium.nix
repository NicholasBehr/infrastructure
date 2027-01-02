{
  name,
  closure,
  ram ? false,
}:
{
  lib,
  config,
  modulesPath,
  pkgs,
  ...
}:
{
  imports = [
    ./platform.nix
    (
      modulesPath + (if ram then "/installer/netboot/netboot.nix" else "/installer/cd-dvd/iso-image.nix")
    )
  ];
  networking.hostName = "${name}-installer";
  boot.loader.timeout = lib.mkForce 3;
  # The optional trailing cpio carries only the inventory's public install projection.
  boot.initrd.systemd.services.install-plan = lib.mkIf ram {
    wantedBy = [ "initrd.target" ];
    before = [ "initrd.target" ];
    unitConfig.ConditionPathExists = "/plan.json";
    serviceConfig = {
      Type = "oneshot";
      ExecStart = "/bin/cp /plan.json /run/plan.json";
    };
  };
  ${if ram then "netboot" else "isoImage"} = {
    squashfsCompression = "zstd -Xcompression-level 3";
  }
  // lib.optionalAttrs (!ram) { makeEfiBootable = true; };

  image.baseName = lib.mkForce "${name}-installer";
  systemd.services.host-unattended = lib.mkIf ram {
    description = "Apply a plan-bound single-disk takeover once";
    wantedBy = [ "multi-user.target" ];
    after = [
      "systemd-udev-settle.service"
      "local-fs.target"
    ];
    wants = [ "systemd-udev-settle.service" ];
    unitConfig.ConditionKernelCommandLine = "infrastructure.erase";
    serviceConfig = {
      Type = "oneshot";
      ExecStart = "/run/current-system/sw/bin/host-install";
      StandardOutput = "journal+console";
      TimeoutStartSec = "infinity";
    };
    environment.PATH = lib.mkForce "/run/current-system/sw/bin";
  };
  environment.loginShellInit = lib.mkIf ram ''
    if [ "$(tty)" = /dev/tty1 ] && [ -f /run/plan.json ] && [ ! -e /run/host-install.started ] && ! grep -q 'infrastructure.erase=' /proc/cmdline; then
      host-install || echo 'Installation paused. Inspect the failure before continuing.'
    fi
  '';
  services.getty.autologinUser = "root";
  boot.extraModulePackages = lib.optional (
    name == "incus"
  ) config.boot.kernelPackages.${pkgs.zfs.kernelModuleAttribute};
  environment.systemPackages = [
    (import ../packages/host-install { inherit pkgs; })
    pkgs.nixos-install-tools
    pkgs.gptfdisk
    pkgs.dosfstools
    pkgs.e2fsprogs
    pkgs.jq
  ]
  ++ lib.optional (name == "incus") pkgs.zfs;
  environment.etc."infrastructure/role".text = name;
  environment.etc."infrastructure/system".source = closure;
}
