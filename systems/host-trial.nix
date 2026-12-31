# Only the disposable candidate closure runs this boot trial.
{
  systemd.services.host-trial = {
    description = "Confirm an isolated host update or reboot to the previous default";
    wantedBy = [ "multi-user.target" ];
    after = [
      "provision-identity.service"
      "host-swap.service"
    ];
    unitConfig = {
      ConditionPathExists = "/var/lib/infrastructure-lifecycle/trial.json";
      FailureAction = "reboot";
    };
    serviceConfig = {
      Type = "oneshot";
      RemainAfterExit = true;
      TimeoutStartSec = 90;
      ExecStart = "/var/lib/infrastructure-lifecycle/trial-runner host-confirm";
    };
  };
}
