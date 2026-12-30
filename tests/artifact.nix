{
  pkgs,
  name,
  contract,
  packages,
  labExecutor,
}:
let
  inherit (contract) artifacts;
  host = contract.kind == "host";
  closure = packages.${artifacts.closure.package};
  medium = packages.${(if host then artifacts.iso else artifacts.image).package};
in
assert
  builtins.attrNames artifacts == [
    "closure"
    (if host then "iso" else "image")
  ];
pkgs.runCommand "check-${name}"
  {
    nativeBuildInputs =
      if host then
        [
          pkgs.libisoburn
          pkgs.squashfsTools
        ]
      else
        [
          pkgs.xz
          pkgs.gnutar
        ];
  }
  (
    (
      if host then
        ''
          xorriso -osirrox on -indev ${medium}/iso/*.iso -extract /nix-store.squashfs store.squashfs
          unsquashfs -ls store.squashfs > contents
          grep -Fx "squashfs-root/${builtins.baseNameOf closure}/init" contents
        ''
      else
        ''
          tar -tJf ${medium}/metadata.tar.xz | grep -Ex '(\./)?metadata.yaml'
          tar -tvJf ${medium}/rootfs.tar.xz > contents
          grep -F " ./sbin/init -> ${closure}/init" contents
          grep -F " ${pkgs.lib.removePrefix "/" closure.outPath}/init" contents
        ''
    )
    + pkgs.lib.optionalString (name == "reference") ''
      test -x ${labExecutor}/bin/provision
      test -x ${closure}/sw/bin/reference-check
    ''
    + ''
      test -x ${closure}/init
      echo ${closure} > "$out"
    ''
  )
