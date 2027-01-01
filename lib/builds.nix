{
  nixpkgs,
  pkgs,
  hosts,
  guests,
}:
let
  inherit (nixpkgs) lib;
  system = pkgs.stdenv.hostPlatform.system;
  configure = modules: lib.nixosSystem { inherit system modules; };
  build =
    kind: name: module:
    let
      host = kind == "host";
      target = configure [
        (if host then ../systems/host.nix else ../systems/container.nix)
        module
        { networking.hostName = if host then "" else name; }
      ];
      closure = target.config.system.build.toplevel;
      medium = configure [ (import ../systems/medium.nix { inherit name closure; }) ];
      ram = configure [
        (import ../systems/medium.nix {
          inherit name closure;
          ram = true;
        })
      ];
      root = import ./container-image.nix {
        inherit pkgs;
        system = closure;
        name = "${name}-rootfs";
      };
      image = pkgs.runCommand "${name}-image" { } ''
        mkdir "$out"
        ln -s ${root}/tarball/rootfs.tar.xz "$out/rootfs.tar.xz"
        ln -s ${target.config.system.build.metadata}/tarball/*.tar.xz "$out/metadata.tar.xz"
      '';
      outputs = {
        inherit closure;
      }
      // (if host then { iso = medium.config.system.build.isoImage; } else { inherit image; });
    in
    assert target.config.boot.isContainer == (!host);
    {
      inherit target;
      packages =
        lib.mapAttrs' (key: value: lib.nameValuePair "${name}-${key}" value) outputs
        // lib.optionalAttrs host {
          "${name}-kexec" = import ./takeover.nix {
            inherit pkgs;
            inherit (ram) config;
          };
        };
      contract = {
        inherit kind system;
        artifacts = lib.mapAttrs (key: value: {
          package = "${name}-${key}";
          inherit (value) drvPath;
          storePath = value.outPath;
        }) outputs;
      };
    };
  all = lib.mapAttrs (build "host") hosts // lib.mapAttrs (build "container") guests;
in
assert lib.intersectLists (builtins.attrNames hosts) (builtins.attrNames guests) == [ ];
{
  nixosConfigurations = lib.mapAttrs (_: b: b.target) all;
  packages = lib.concatMapAttrs (_: b: b.packages) all;
  contracts = lib.mapAttrs (_: b: b.contract) all;
}
