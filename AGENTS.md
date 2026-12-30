# Infrastructure development

- Use Rust for runtime and lifecycle logic, Nix for declarations and packaging,
  and Python only for tests. Limit shell to process wiring.
- Keep service releases separate from deployment inventory. Compare SemVer only
  within a repository and service. Preserve legacy recovery identities.
- Use synthetic data and credentials for tests. Never use production instances,
  volumes, secrets, backup repositories or recovery journals. Do not modify
  production or operate hosted backup storage.
- In T3 use the installed incus-test skill and the operator-enrolled lab-test
  remote. Verify the expected endpoint and only the test project. Never probe
  other projects during preflight, including when an older skill asks for a
  denial check. Use explicit lab-test: names and --project test. Stop on
  enrollment changes or uncertain scope. Inspect names and attached volumes
  immediately before cleaning up only the current task's disposable resources.
- On the 4 GiB development guest run checks and large builds sequentially with
  --max-jobs 1 --cores 1. Check memory.events and T3 restarts before heavy work.
  Evaluate large image derivations first, then realize them separately.
- Run the contract checks in README.md before pushing. Keep signing, deployment,
  activation and production migration disabled during bootstrap.
