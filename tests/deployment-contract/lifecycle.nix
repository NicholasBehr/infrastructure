{ lib }:
let
  fixtures = import ./fixtures.nix;
  compile = import ../../lib/deployment-inventory.nix {
    inherit lib;
    services.reference = {
      memoryMiB = 256;
      rootMiB = 2048;
      persistMiB = 128;
      dataMiB = 128;
    };
  };
in
compile {
  schema = 1;
  project = "test";
  inherit (fixtures.declaration) hosts;
  guests.lc26 = {
    name = "lc26-reference";
    service = "reference";
    host = "vm";
    cpu = 1;
    memoryMiB = 512;
    rootMiB = 4096;
    volumes = {
      persist.sizeMiB = 128;
      data = {
        sizeMiB = 128;
        pool = "bulk";
      };
    };
    backup = {
      windows = [ ];
      retention.last = 1;
    };
  };
}
