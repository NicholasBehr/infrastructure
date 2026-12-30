{
  pkgs,
  catalog,
  release,
}:
let
  legacy = builtins.fromJSON (builtins.readFile ../migration/incus-lab.json);
  fails = value: !(builtins.tryEval value).success;
  sample = release.service "example" "1.0.0";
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
pkgs.writeText "proposed-versions.json" (builtins.toJSON catalog)
