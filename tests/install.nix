{ pkgs }:
let
  inherit (pkgs) lib;
  inherit (import ./deployment-contract/fixtures.nix) declaration services;
  compile = import ../lib/deployment-inventory.nix { inherit lib services; };
  disk = name: "/dev/disk/by-id/scsi-0QEMU_QEMU_HARDDISK_incus_${name}";
  plans = compile (
    lib.recursiveUpdate declaration {
      hosts.exit.install.gatewayDisk = "/dev/sda";
      hosts.vm.install.zfs = {
        nvmeIds = map disk [
          "root"
          "d1"
          "d2"
          "d3"
        ];
        hddIds = map disk [
          "d4"
          "d5"
          "d6"
        ];
      };
    }
  );
  gateway = pkgs.writeText "gateway.json" (builtins.toJSON plans.exit.install);
  incus = pkgs.writeText "incus.json" (builtins.toJSON plans.vm.install);
in
pkgs.runCommand "test-install-plans" { nativeBuildInputs = [ pkgs.jq ]; } ''
  set -eo pipefail
  mkdir "$out"
  cp ${gateway} "$out/gateway.json"
  cp ${incus} "$out/incus.json"
  for plan in "$out"/*.json; do
    jq -serf ${../packages/host-install/plan.jq} "$plan"
    for change in '.project="prod"' '.schema=2' '.system="other"' '.id="bad\nname"' '.unknown=true'; do
      if jq "$change" "$plan" | jq -serf ${../packages/host-install/plan.jq}; then exit 1; fi
    done
  done
  if jq '.zfs.hddIds[0]="/dev/sda"' ${incus} | jq -serf ${../packages/host-install/plan.jq}; then exit 1; fi
  if jq '.gatewayDisk="/dev/sda1"' ${gateway} | jq -serf ${../packages/host-install/plan.jq}; then exit 1; fi
''
