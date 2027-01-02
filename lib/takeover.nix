{ pkgs, config }:
let
  build = config.system.build;
  cmdline = "init=${build.toplevel}/init ${toString config.boot.kernelParams}";
in
pkgs.runCommand "host-takeover"
  {
    nativeBuildInputs = [
      pkgs.rustc
      pkgs.stdenv.cc
    ];
  }
  ''
    mkdir "$out"
    rustc --edition 2021 -C target-feature=+crt-static -L native=${pkgs.glibc.static}/lib -C strip=symbols ${../packages/host-install}/resolve.rs -o "$out/resolve"
    cp ${build.kernel}/${config.system.boot.loader.kernelFile} "$out/kernel"
    cp ${build.netbootRamdisk}/initrd "$out/initrd"
    printf '%s\n' ${pkgs.lib.escapeShellArg cmdline} > "$out/cmdline"
    cp ${../packages/host-install/takeover.sh} "$out/takeover"
    chmod +x "$out/takeover"
    cd "$out"
    echo ${pkgs.lib.removeSuffix "-installer" config.networking.hostName} > role
    sha256sum kernel initrd cmdline takeover resolve > SHA256SUMS
  ''
