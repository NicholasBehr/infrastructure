{
  system.stateVersion = "26.11";
  documentation.enable = false;
  services.openssh.enable = false;
  networking.useDHCP = false;
  boot.kernelParams = [
    "console=tty0"
    "console=ttyS0,115200n8"
  ];
  boot.initrd.availableKernelModules = [
    "virtio_pci"
    "virtio_blk"
    "virtio_scsi"
    "sd_mod"
    "sr_mod"
    "ahci"
    "nvme"
  ];
  virtualisation.incus.agent.enable = true;
  systemd.services.incus-agent.unitConfig.ConditionPathExists =
    "/dev/virtio-ports/org.linuxcontainers.incus";
}
