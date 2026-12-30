{ pkgs }:
pkgs.runCommand "host-install"
  {
    nativeBuildInputs = [
      pkgs.stdenv.cc
      pkgs.rustc
    ];
  }
  ''
    mkdir -p "$out/bin"
    rustc --edition 2021 ${./.}/main.rs -o "$out/bin/host-install"
  ''
