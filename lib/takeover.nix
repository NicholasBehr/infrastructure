{ pkgs, config }:
let
  build = config.system.build;
  cmdline = "init=${build.toplevel}/init ${toString config.boot.kernelParams}";
in
pkgs.runCommand "host-takeover" { } ''
  mkdir "$out"
  cp ${build.kernel}/${config.system.boot.loader.kernelFile} "$out/kernel"
  cp ${build.netbootRamdisk}/initrd "$out/initrd"
  printf '%s\n' ${pkgs.lib.escapeShellArg cmdline} > "$out/cmdline"
  cp ${../packages/host-install/takeover.sh} "$out/takeover"
  chmod +x "$out/takeover"
  cd "$out"
  sha256sum kernel initrd cmdline takeover > SHA256SUMS
''
