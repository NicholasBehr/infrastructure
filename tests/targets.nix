{
  pkgs,
  contracts,
  catalog,
}:
let
  inherit (pkgs) lib;
  plans = import ./deployment-contract { inherit lib; };
  select = plan: contracts.${plan.install.system};
in
assert (select plans.physical).kind == "host";
assert (select plans.vm).kind == "host";
assert (select plans.physical).artifacts == (select plans.vm).artifacts;
assert (select plans.exit).kind == "host";
assert (select plans.exit).artifacts != (select plans.vm).artifacts;
assert contracts.reference.kind == "container";
assert !(catalog ? reference);
pkgs.writeText "targets.json" (builtins.toJSON (lib.mapAttrs (_: p: p.install.system) plans))
