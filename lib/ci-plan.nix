# Compare serialized per-target evaluations so each NixOS evaluator can exit
# before loading the next closure or the other revision.
let
  release = import ./release.nix;
  snapshot =
    flake: target:
    let
      contract = flake.lib.contracts.${target} or null;
    in
    if contract == null then
      null
    else
      {
        inherit (contract) kind;
        takeover = flake.packages.x86_64-linux."${target}-kexec".drvPath or null;
        inspection =
          if target == "reference" then flake.packages.x86_64-linux.lab-inspection.drvPath or null else null;
        check = flake.checks.x86_64-linux."artifact-${target}".drvPath;
        artifacts = builtins.mapAttrs (_: artifact: artifact.drvPath) contract.artifacts;
      };
  plan =
    old: new:
    let
      names = builtins.attrNames new.targets;
      changed =
        name:
        let
          before = old.targets.${name} or null;
          after = new.targets.${name};
          production = after.kind == "container" && name != "reference";
          version = new.catalog.${name} or (throw "Missing release version for ${name}");
          previous = old.catalog.${name} or null;
          bumped = previous == null || release.compare previous version < 0;
        in
        if builtins.match "[a-z][a-z0-9-]*" name == null || after == null then
          throw "Invalid build target ${name}"
        else if production && version.name != name then
          throw "Wrong release identity for ${name}"
        else if production && before != null && before.artifacts != after.artifacts && !bumped then
          throw "Increase services/${name}/VERSION for the changed container"
        else
          before != after;
      ordered =
        name:
        if
          !(builtins.hasAttr name new.catalog) || release.compare old.catalog.${name} new.catalog.${name} > 0
        then
          throw "Removed or decreased service version for ${name}"
        else
          true;
    in
    assert builtins.all ordered (builtins.attrNames old.catalog);
    builtins.filter changed names;
in
{
  inherit snapshot plan;
}
