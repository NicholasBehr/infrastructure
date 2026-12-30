let
  stable = v: builtins.match "(0|[1-9][0-9]*)[.](0|[1-9][0-9]*)[.](0|[1-9][0-9]*)" v != null;
in
{
  service =
    name: version:
    assert builtins.match "[a-z][a-z0-9-]*" name != null;
    assert stable version;
    {
      repository = "NicholasBehr/infrastructure";
      inherit name version;
    };

  # Ordering only. Artifact verification and migration approval are separate.
  compare =
    from: to:
    assert stable from.version && stable to.version;
    if from.repository != to.repository || from.name != to.name then
      throw "Versions from different repositories or services are incomparable"
    else
      builtins.compareVersions from.version to.version;
}
