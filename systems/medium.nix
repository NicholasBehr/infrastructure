{ name, closure }:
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
    (modulesPath + "/installer/cd-dvd/iso-image.nix")
  ];
  networking.hostName = "${name}-installer";
  boot.loader.timeout = lib.mkForce 3;
  isoImage.makeEfiBootable = true;
  isoImage.squashfsCompression = "zstd -Xcompression-level 3";
  image.baseName = lib.mkForce "${name}-installer";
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
