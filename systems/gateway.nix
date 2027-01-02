{
  fileSystems."/" = {
    device = "/dev/disk/by-label/root";
    fsType = "ext4";
  };
  services.tailscale.useRoutingFeatures = "server";
}
