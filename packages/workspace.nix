# Keep unrelated source changes out of the selected package's derivation.
{
  lib,
  name,
  lab ? false,
}:
let
  members = [
    "admin"
    "provision"
    "lifecycle"
    "infra-test"
  ];
  sources =
    if
      builtins.elem name [
        "admin"
        "lifecycle"
      ]
    then
      [
        name
        "provision"
      ]
    else
      [ name ];
in
{
  src = lib.cleanSourceWith {
    src = ./.;
    filter =
      path: _:
      let
        rel = lib.removePrefix (toString ./. + "/") path;
        member = builtins.head (lib.splitString "/" rel);
      in
      builtins.elem rel [
        "Cargo.lock"
        "Cargo.toml"
      ]
      || builtins.elem rel members
      || (builtins.elem member members && rel == "${member}/Cargo.toml")
      || (
        builtins.elem member sources
        && lib.hasPrefix "${member}/src" rel
        && (name != "provision" || !(lib.hasPrefix "provision/src/fleet" rel))
        && (lab || !(lib.hasPrefix "provision/src/reconcile/executor" rel))
      );
  };
  cargoLock.lockFile = ./Cargo.lock;
  cargoBuildFlags = [
    "-p"
    name
  ];
  cargoTestFlags = [
    "-p"
    name
  ];
}
