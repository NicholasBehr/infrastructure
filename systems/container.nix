{ modulesPath, ... }:
{
  imports = [
    (modulesPath + "/virtualisation/lxc-container.nix")
    (modulesPath + "/virtualisation/lxc-image-metadata.nix")
  ];
  system.stateVersion = "26.11";
  documentation.enable = false;
  system.installer.channel.enable = false;
  networking.useDHCP = false;
  services.openssh.enable = false;
}
