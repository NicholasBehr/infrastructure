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
  receipt = builtins.toJSON {
    schema = 1;
    target = name;
    inherit (contract) kind system;
    closure = closure.outPath;
    artifact = medium.outPath;
  };
in
assert
  builtins.attrNames artifacts == [
    "closure"
    (if host then "iso" else "image")
  ];
pkgs.runCommand "check-${name}"
  {
    nativeBuildInputs = [
      pkgs.jq
    ]
    ++ (
      if host then
        [
          pkgs.libisoburn
          pkgs.squashfsTools
        ]
      else
        [
          pkgs.xz
          pkgs.gnutar
        ]
    );
  }
  (
    (
      if host then
        ''
          set -- ${medium}/iso/*.iso
          test "$#" -eq 1
          test -f "$1"
          xorriso -osirrox on -indev "$1" -extract /nix-store.squashfs store.squashfs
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
      set -o pipefail
      sha() { sha256sum | cut -d' ' -f1; }
    ''
    + (
      if host then
        ''
          digest=$(sha < "$1")
          jq -n --argjson receipt ${pkgs.lib.escapeShellArg receipt} --arg iso "$digest" \
            '$receipt + {isoSha256: $iso}' > "$out"
        ''
      else
        ''
          metadata=$(sha < ${medium}/metadata.tar.xz)
          rootfs=$(sha < ${medium}/rootfs.tar.xz)
          fingerprint=$(cat ${medium}/metadata.tar.xz ${medium}/rootfs.tar.xz | sha)
          jq -n --argjson receipt ${pkgs.lib.escapeShellArg receipt} \
            --arg metadata "$metadata" --arg rootfs "$rootfs" --arg fingerprint "$fingerprint" \
            '$receipt + {metadataSha256: $metadata, rootfsSha256: $rootfs, incusFingerprint: $fingerprint}' > "$out"
        ''
    )
  )
