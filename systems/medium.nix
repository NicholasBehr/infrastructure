{ name, closure }:
{
  lib,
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
  environment.systemPackages = [ pkgs.nixos-install-tools ];
  environment.etc."infrastructure/system".source = closure;
}
