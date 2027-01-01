"""Offline regression tests for repository rules and the actual merge job."""
from itertools import product
import json
import os
from pathlib import Path
import re
import subprocess
import sys

import yaml

base = Path(sys.argv[1])
assert __debug__


def policy(name, ref, target="branch"):
    doc = json.loads((base/"rulesets"/(name+".json")).read_bytes())
    assert doc["target"] == target and doc["enforcement"] == "active"
    assert doc["conditions"] == {"ref_name": {"include": ref.split(), "exclude": []}}
    rules = {r["type"]: r.get("parameters", {}) for r in doc["rules"]}
    assert len(rules) == len(doc["rules"])
    return rules, doc["bypass_actors"]


main, bypass = policy("main", "refs/heads/main")
assert not bypass and {"deletion", "non_fast_forward", "required_linear_history"} <= main.keys()
pr = main["pull_request"]
assert pr["allowed_merge_methods"] == ["squash"] and pr["required_review_thread_resolution"]
assert pr["required_approving_review_count"] == 0 and not pr["require_last_push_approval"]
checks = main["required_status_checks"]
assert checks["strict_required_status_checks_policy"]
assert checks["required_status_checks"] == [{"context":"infrastructure-merge","integration_id":15368}]
provisioning, owner = policy("provisioning", "refs/heads/provisioning")
state, bypass = policy("state", "refs/tags/state/* refs/tags/state/**/*", "tag")
assert not bypass and set(state) == set(provisioning) == {"creation","update","deletion"}
assert owner == [{"actor_type":"User","actor_id":73878105,"bypass_mode":"always"}]

workflows = {}
for path in (base/"workflows").glob("*.y*ml"):
    doc = yaml.load(path.read_bytes(), Loader=yaml.BaseLoader)
    workflows[path.name] = doc
    assert doc["permissions"] == {"contents":"read"}
    for job in doc["jobs"].values():
        assert not job.get("permissions") and "uses" not in job
        for step in job["steps"]:
            if "uses" in step:
                assert re.fullmatch(r"[^@]+@[0-9a-f]{40}", step["uses"])
                if step["uses"].startswith("actions/checkout@"):
                    assert step["with"]["persist-credentials"] == "false"

fleet = workflows["fleet-test.yml"]
assert set(fleet["on"]) == {"push"} and fleet["on"]["push"]["branches"] == ["decentralized-backups"]
assert fleet["jobs"]["publish"]["environment"] == "fleet-test"
assert "environment" not in fleet["jobs"]["verify"]
ci = workflows["ci.yml"]
assert ci["on"]["pull_request"] == "" and "pull_request_target" not in ci["on"]
jobs = ci["jobs"]
assert jobs["publish-reference"]["environment"] == "cachix-test"
assert jobs["publish-reference"]["if"] == "github.event_name == 'push' && github.ref == 'refs/heads/cachix-test'"
for key in ("validate", "artifact", "infrastructure-merge"):
    assert "environment" not in jobs[key] and "secrets." not in json.dumps(jobs[key])
assert jobs["artifact"]["strategy"]["matrix"]["target"] == "${{ fromJSON(needs.validate.outputs.targets) }}"
assert jobs["artifact"]["needs"] == "validate"
for key in ("validate","artifact","infrastructure-merge"):
    assert "continue-on-error" not in jobs[key]
    assert all("continue-on-error" not in step for step in jobs[key]["steps"])
gate = jobs["infrastructure-merge"]
assert gate["permissions"] == {} and gate["needs"] == ["validate", "artifact"]
assert gate["if"] == "always() && (github.event_name == 'pull_request' || github.ref == 'refs/heads/main')"
step, = gate["steps"]
assert step["env"] == {"VALIDATION":"${{ needs.validate.result }}",
                       "TARGETS":"${{ needs.validate.outputs.targets }}",
                       "ARTIFACTS":"${{ needs.artifact.result }}"}
results = ("success", "failure", "skipped", "cancelled")
for validation, artifacts, targets in product(results, results, ("[]", '["incus","reference"]', "", "null", "{}", "[1]")):
    expected = validation == "success" and (targets,artifacts) in {
        ("[]","skipped"), ('["incus","reference"]',"success")}
    result = subprocess.run(["bash","-eo","pipefail","-c",step["run"]], capture_output=True,
                            env=dict(PATH=os.environ["PATH"],VALIDATION=validation,ARTIFACTS=artifacts,TARGETS=targets))
    assert (result.returncode == 0) == expected, (validation, artifacts, targets)
print("GitHub trust policy and 96 merge outcomes passed", flush=True)
