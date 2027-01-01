{
  description = "Infrastructure deployment contracts and proposed service releases";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs =
    { self, nixpkgs, ... }:
    let
      inherit (nixpkgs) lib;
      pkgs = nixpkgs.legacyPackages.x86_64-linux;
      provision = pkgs.callPackage ./packages/provision/package.nix { };
      legacyAdmin = pkgs.callPackage ./packages/admin/package.nix { legacyFixture = true; };
      lifecycle = pkgs.callPackage ./packages/lifecycle/package.nix { };
      admin = pkgs.callPackage ./packages/admin/package.nix { };
      builds = import ./lib/builds.nix {
        inherit nixpkgs pkgs;
        hosts = {
          gateway = ./systems/gateway.nix;
          incus = ./systems/incus.nix;
        };
        guests.reference = ./systems/reference.nix;
      };
      candidateBuilds = import ./lib/builds.nix {
        inherit nixpkgs pkgs;
        hosts = lib.genAttrs [ "incus" "gateway" ] (name: {
          imports = [
            (./systems + "/${name}.nix")
            ./systems/host-trial.nix
          ];
        });
        guests.prowlarr = ./systems/prowlarr-lab.nix;
        guests.reference = {
          imports = [ ./systems/reference.nix ];
          environment.etc."reference-generation".text = "candidate";
        };
      };
      gatewayTrial =
        number:
        let
          trial = import ./lib/builds.nix {
            inherit nixpkgs pkgs;
            guests = { };
            hosts.gateway = {
              imports = [
                ./systems/gateway.nix
                ./systems/host-trial.nix
              ];
              environment.etc."trial-generation".text = toString number;
            };
          };
        in
        import ./tests/artifact.nix {
          inherit pkgs;
          name = "gateway";
          contract = trial.contracts.gateway;
          inherit (trial) packages;
        };
      upgradedApp = import ./lib/builds.nix {
        inherit nixpkgs pkgs;
        hosts = { };
        guests.prowlarr = {
          imports = [ ./systems/prowlarr-lab.nix ];
          environment.etc."service-release".text = "infrastructure/prowlarr/1.0.0";
          systemd.services.prowlarr.serviceConfig = {
            PrivateTmp = true;
            ProtectSystem = "strict";
            ReadWritePaths = [ "/persist" ];
          };
        };
      };
      trialCheck =
        name:
        import ./tests/artifact.nix {
          inherit pkgs name;
          contract = candidateBuilds.contracts.${name};
          inherit (candidateBuilds) packages;
        };
      lifecycleCheck = import ./tests/lifecycle.nix {
        inherit pkgs lifecycle;
        admin = legacyAdmin;
      };
      release = import ./lib/release.nix;
      catalog = lib.mapAttrs (
        name: kind:
        assert kind == "directory";
        release.service name (lib.removeSuffix "\n" (builtins.readFile (./services + "/${name}/VERSION")))
      ) (builtins.readDir ./services);
    in
    {
      inherit (builds) nixosConfigurations;
      packages.aarch64-darwin.admin =
        nixpkgs.legacyPackages.aarch64-darwin.callPackage ./packages/admin/package.nix
          { };
      packages.x86_64-linux = builds.packages // {
        provision = pkgs.callPackage ./packages/provision/package.nix { identityOnly = true; };
        inherit admin;
        inherit lifecycle;
        cachix-client = pkgs.cachix;
        infra-test = pkgs.callPackage ./packages/infra-test/package.nix { };
        # One trusted build graph. Receipts and tools stay rooted on this runner.
        lab-fleet-inputs = pkgs.linkFarm "lab-fleet-inputs" {
          inherit admin;
          inherit (self.checks.x86_64-linux) publication artifact-incus artifact-reference;
          inventory = pkgs.writeText "lab-inventory.json" (builtins.toJSON self.lib.labInventory);
        };
        lab-planner = pkgs.callPackage ./packages/lifecycle/package.nix { fixture = true; };
        lab-backup = pkgs.callPackage ./packages/lifecycle/package.nix { nativeTest = true; };
        lab-inspection = lifecycleCheck.inspection;
        lab-incus-check = trialCheck "incus";
        lab-gateway-check = trialCheck "gateway";
        lab-gateway-2 = gatewayTrial 2;
        lab-gateway-3 = gatewayTrial 3;
        lab-candidate-check = trialCheck "reference";
        lab-next-check =
          let
            next = import ./lib/builds.nix {
              inherit pkgs nixpkgs;
              hosts = { };
              guests.reference = {
                imports = [ ./systems/reference.nix ];
                environment.etc."reference-generation".text = "next";
              };
            };
          in
          import ./tests/artifact.nix {
            inherit pkgs;
            name = "reference";
            contract = next.contracts.reference;
            inherit (next) packages;
          };
        lab-upgraded-check = import ./tests/artifact.nix {
          inherit pkgs;
          name = "prowlarr";
          contract = upgradedApp.contracts.prowlarr;
          inherit (upgradedApp) packages;
        };
        lab-prowlarr-check = trialCheck "prowlarr";
      };
      lib = {
        labHostInventory = lib.genAttrs [ "incus" "gateway" ] (
          role: self.lib.compileInventory { } (import ./inventory/host-trial.nix role)
        );
        labInventory =
          (import ./lib/deployment-inventory.nix {
            inherit lib;
            services.reference = {
              memoryMiB = 256;
              rootMiB = 2048;
              persistMiB = 128;
              dataMiB = 128;
            };
          })
            (import ./inventory/lab.nix);
        labMultiInventory =
          let
            base = import ./inventory/lab.nix;
            guest = base.guests.demo // {
              rootMiB = 2048;
            };
          in
          self.lib.compileInventory {
            reference = {
              memoryMiB = 256;
              rootMiB = 2048;
              persistMiB = 128;
              dataMiB = 128;
            };
          } (base // { guests = lib.genAttrs [ "demo" "second" ] (name: guest // { inherit name; }); });
        labCanaryInventory =
          let
            inventory = import ./inventory/lab.nix;
          in
          self.lib.compileInventory
            {
              prowlarr = {
                memoryMiB = 512;
                rootMiB = 2048;
                persistMiB = 128;
                dataMiB = 128;
              };
            }
            (
              inventory
              // {
                guests.demo = inventory.guests.demo // {
                  service = "prowlarr";
                };
              }
            );
        testPlans = import ./tests/deployment-contract { inherit lib; };
        lifecyclePlans = import ./tests/deployment-contract/lifecycle.nix { inherit lib; };
        inherit catalog;
        inherit (builds) contracts;
        compileInventory = services: import ./lib/deployment-inventory.nix { inherit lib services; };
      };
      formatter.x86_64-linux = pkgs.nixfmt;
      checks.x86_64-linux =
        lib.mapAttrs' (
          name: contract:
          lib.nameValuePair "artifact-${name}" (
            import ./tests/artifact.nix {
              inherit
                pkgs
                name
                contract
                ;
              inherit (builds) packages;
            }
          )
        ) builds.contracts
        // {
          fleet = import ./tests/fleet.nix {
            inherit pkgs provision;
            admin = legacyAdmin;
          };
          publication = import ./tests/publication.nix {
            inherit pkgs admin;
            inventory = self.lib.labInventory;
          };
          lifecycle = lifecycleCheck;
          admin = import ./tests/admin.nix {
            inherit pkgs provision;
            admin = legacyAdmin;
          };
          bootstrap = import ./tests/bootstrap.nix { inherit pkgs; };
          install = import ./tests/install.nix { inherit pkgs; };
          targets = import ./tests/targets.nix {
            inherit pkgs catalog;
            inherit (builds) contracts;
          };
          inventory = import ./tests/deployment-contract/ci.nix { inherit pkgs; };
          versions = import ./tests/versions.nix { inherit pkgs catalog release; };
        };
    };
}
