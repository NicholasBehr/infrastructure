# Separate empty hosts for boot trials, never the installations with guest data.
role:
let
  base = (import ./lab.nix).hosts.vm;
in
{
  schema = 1;
  project = "test";
  guests = { };
  hosts.vm = {
    system = role;
    hostname = if role == "incus" then "lab-virtual" else "lab-exit";
    upgrade = "patch";
    budget = if role == "incus" then base.budget else null;
    install = base.install // {
      storage = builtins.removeAttrs base.install.storage (
        if role == "gateway" then [ "sharedMiB" ] else [ ]
      );
    };
  };
}
