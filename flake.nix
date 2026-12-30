{
  description = "Infrastructure deployment contracts and proposed service releases";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs =
    { nixpkgs, ... }:
    let
      inherit (nixpkgs) lib;
      pkgs = nixpkgs.legacyPackages.x86_64-linux;
      release = import ./lib/release.nix;
      catalog = lib.mapAttrs (
        name: kind:
        assert kind == "directory";
        release.service name (lib.removeSuffix "\n" (builtins.readFile (./services + "/${name}/VERSION")))
      ) (builtins.readDir ./services);
    in
    {
      lib = {
        inherit catalog;
        compileInventory = services: import ./lib/deployment-inventory.nix { inherit lib services; };
      };
      formatter.x86_64-linux = pkgs.nixfmt;
      checks.x86_64-linux = {
        inventory = import ./tests/deployment-contract/ci.nix { inherit pkgs; };
        versions = import ./tests/versions.nix { inherit pkgs catalog release; };
      };
    };
}
