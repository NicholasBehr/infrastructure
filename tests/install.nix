{ pkgs }:
let
  inherit (pkgs) lib;
  inherit (import ./deployment-contract/fixtures.nix) declaration services;
  compile = import ../lib/deployment-inventory.nix { inherit lib services; };
  disk = name: "/dev/disk/by-id/scsi-0QEMU_QEMU_HARDDISK_incus_${name}";
  plans = compile (
    lib.recursiveUpdate declaration {
      hosts.exit.install.storage.disk = "/dev/sda";
      hosts.vm.install.storage = {
        swapSize = "1G";
        fast = map disk [
          "root"
          "d1"
          "d2"
          "d3"
        ];
        bulk = map disk [
          "d4"
          "d5"
          "d6"
        ];
      };
    }
  );
  singlePlan =
    capacity:
    compile (
      lib.recursiveUpdate (declaration // { guests = { }; }) {
        hosts.vm.budget.diskMiB = {
          fast = 512;
          bulk = 512;
        };
        hosts.vm.install.storage = {
          layout = "single";
          fast = [ ];
          bulk = [ ];
          disk = "/dev/sda";
          swapSize = "1G";
          sharedMiB = capacity;
        };
      }
    );
  single = pkgs.writeText "single.json" (builtins.toJSON (singlePlan 1024).vm.install);
  gateway = pkgs.writeText "gateway.json" (builtins.toJSON plans.exit.install);
  incus = pkgs.writeText "incus.json" (builtins.toJSON plans.vm.install);
in
assert !(builtins.tryEval (builtins.deepSeq (singlePlan 1023) true)).success;
pkgs.runCommand "test-install-plans"
  {
    nativeBuildInputs = [
      pkgs.jq
      pkgs.rustc
      pkgs.stdenv.cc
    ];
  }
  ''
    set -eo pipefail
    rustc --edition 2021 --test ${../packages/host-install}/resolve.rs -o discovery-test
    ./discovery-test
    ${
      pkgs.python3.withPackages (ps: [ ps.pyyaml ])
    }/bin/python3 ${./cloud-init.py} ${../examples/incus-test.cloud-init.yaml}
    mkdir "$out"
    jq '.uplinkMac="02:00:00:00:00:01" | .ipv6={address:"2001:db8::1/64",gateway:"fe80::1"}' ${single} > ipv6.json
    jq -serf ${../packages/host-install/plan.jq} ipv6.json | grep -Fx "2001:db8::1/64 fe80::1"
    jq '.ipv6="auto"' ipv6.json | jq -serf ${../packages/host-install/plan.jq} | grep -Fx auto
    for change in '.uplinkMac=null' '.ipv6.extra=true' '.ipv6.gateway="fe80::1\nDNS=::1"'; do
      if jq "$change" ipv6.json | jq -serf ${../packages/host-install/plan.jq}; then exit 1; fi
    done
    cp ${gateway} "$out/gateway.json"
    cp ${incus} "$out/incus.json"
    cp ${single} "$out/single.json"
    for change in '.storage.fast[1]=.storage.fast[0]' '.storage.layout="single"' '.storage.swapSize="0M"' '.storage.sharedMiB=1'; do
      if jq "$change" ${incus} | jq -serf ${../packages/host-install/plan.jq}; then exit 1; fi
    done
    for plan in "$out"/*.json; do
      jq -serf ${../packages/host-install/plan.jq} "$plan"
      for change in '.project="prod"' '.schema=2' '.system="other"' '.id="bad\nname"' '.unknown=true' '.hostname="bad\nname"' '.controlServer="http://example.invalid"' '.uplinkMac="ff:ff:ff:ff:ff:ff"'; do
        if jq "$change" "$plan" | jq -serf ${../packages/host-install/plan.jq}; then exit 1; fi
      done
    done
    if jq '.storage.bulk[0]="/dev/sda"' ${incus} | jq -serf ${../packages/host-install/plan.jq}; then exit 1; fi
    if jq '.storage.disk="/dev/sda1"' ${gateway} | jq -serf ${../packages/host-install/plan.jq}; then exit 1; fi
  ''
