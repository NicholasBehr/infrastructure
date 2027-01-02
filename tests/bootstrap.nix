{ pkgs }:
pkgs.runCommand "bootstrap-check"
  {
    nativeBuildInputs = [
      pkgs.stdenv.cc
      pkgs.rustc
      pkgs.jq
    ];
    HOST_BOOTSTRAP = ../packages/host-bootstrap/main.rs;
  }
  ''
    rustc --edition 2021 --test --crate-name bootstrap ${./bootstrap.rs} -o check
    ./check
    touch "$out"
  ''
