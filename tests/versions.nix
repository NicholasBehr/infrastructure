{
  pkgs,
  catalog,
  release,
}:
let
  legacy = builtins.fromJSON (builtins.readFile ../migration/incus-lab.json);
  fails = value: !(builtins.tryEval value).success;
  sample = release.service "example" "1.0.0";
  inherit (import ../lib/ci-plan.nix) plan;
  guest = {
    kind = "container";
    check = "inspect";
    artifacts = {
      closure = "system";
      image = "image";
    };
  };
  base = {
    catalog.example = sample;
    targets.example = guest;
  };
  modified = base // {
    targets.example = guest // {
      artifacts = guest.artifacts // {
        image = "new";
      };
    };
  };
  bumped = modified // {
    catalog.example = release.service "example" "1.0.1";
  };
  empty = {
    catalog = { };
    targets = { };
  };
in
assert builtins.all (id: builtins.hasAttr id catalog) (builtins.attrNames legacy.versions);
assert builtins.all (
  id:
  fails (
    release.compare (
      catalog.${id}
      // {
        inherit (legacy) repository;
        version = legacy.versions.${id};
      }
    ) catalog.${id}
  )
) (builtins.attrNames legacy.versions);
assert fails (release.compare sample (release.service "other" "1.0.0"));
assert fails (release.service "example" "01.0.0");
assert fails (release.service "example" "1.0.0-pre");
assert release.compare sample (release.service "example" "1.0.1") == -1;
assert release.compare sample sample == 0;
assert release.compare sample (release.service "example" "0.9.9") == 1;
assert plan empty base == [ "example" ];
assert plan base base == [ ];
assert fails (plan base modified);
assert plan base bumped == [ "example" ];
assert fails (plan bumped base);
assert fails (plan base empty);
assert fails (plan empty (base // { catalog = { }; }));
assert
  plan base (
    base
    // {
      targets.example = guest // {
        check = "new-test";
      };
    }
  ) == [ "example" ];
assert plan empty (empty // { targets.reference = guest; }) == [ "reference" ];
pkgs.writeText "proposed-versions.json" (builtins.toJSON catalog)
