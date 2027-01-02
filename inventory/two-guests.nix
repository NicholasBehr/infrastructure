split:
let
  base = import ./lab.nix;
  guest = base.guests.demo // {
    rootMiB = 2048;
  };
in
base
// {
  providerConnections = if split then 2 else 1;
  hosts =
    base.hosts
    // (
      if split then
        {
          peer = base.hosts.vm // {
            hostname = "lab-peer";
          };
        }
      else
        { }
    );
  guests = {
    demo = guest;
    second = guest // {
      name = "second";
      host = if split then "peer" else "vm";
    };
  };
}
