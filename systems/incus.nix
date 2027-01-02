{ lib, config, ... }:
{
  imports = [ ./remote.nix ];
  # The operator installs this controller only on disposable test hosts.
  systemd.timers.infra-reconcile = {
    wantedBy = [ "timers.target" ];
    unitConfig.ConditionFileIsExecutable = "/var/lib/infrastructure-lifecycle/controller";
    timerConfig = {
      OnBootSec = "15s";
      OnUnitInactiveSec = "30s";
      AccuracySec = "1s";
    };
  };
  systemd.services.infra-reconcile = {
    # Identity preparation itself requires and follows host-bootstrap.
    requires = [ "provision-identity.service" ];
    after = [
      "provision-identity.service"
      "host-trial.service"
      "incus.service"
    ];
    serviceConfig = {
      Type = "oneshot";
      ExecStart = "/var/lib/infrastructure-lifecycle/controller reconcile";
      TimeoutStartSec = "infinity";
    };
  };
  networking.nftables.enable = true;
  virtualisation.incus.enable = true;
  # NixOS requires the option for ZFS. Suppress both generated files so only
  # the installation's binary ID reaches userspace and the boot initrd.
  networking.hostId = "00000000";
  environment.etc.hostid.enable = false;
  boot.initrd.systemd.contents."/etc/hostid".enable = false;
  boot.initrd.secrets."/etc/hostid" = "/etc/hostid";
  assertions = [
    {
      assertion = config.boot.loader.supportsInitrdSecrets;
      message = "Install-time hostid requires initrd appending";
    }
  ];
  boot.initrd.systemd.services.zfs-import-system = {
    requires = [ "initrd-nixos-copy-secrets.service" ];
    after = [ "initrd-nixos-copy-secrets.service" ];
    unitConfig.AssertFileNotEmpty = "/etc/hostid";
  };
  systemd.services.zfs-import-bulk.unitConfig.ConditionPathExists = "/etc/infrastructure/dedicated";
  systemd.services.zfs-sync-bulk.unitConfig.ConditionPathExists = "/etc/infrastructure/dedicated";
  boot.zfs = {
    # All boot datasets are unencrypted at the ZFS layer. In particular,
    # never attempt to unlock disposable staging with a previous boot's key.
    requestEncryptionCredentials = [ ];
    forceImportRoot = false;
    forceImportAll = false;
    extraPools = [ "bulk" ];
  };
  fileSystems = lib.genAttrs [ "/" "/nix" "/persist" ] (mount: {
    device = "system/host/" + (if mount == "/" then "root" else lib.removePrefix "/" mount);
    fsType = "zfs";
    neededForBoot = true;
  });
}
