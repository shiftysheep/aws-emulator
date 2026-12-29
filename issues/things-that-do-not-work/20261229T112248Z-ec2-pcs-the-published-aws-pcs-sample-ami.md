Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__pcs.login-node-group-security-group-update-replaces-its-running-instance ec2__pcs.node-group-update-naming-a-deleted-security-group-rejected
Issue-Key: ec2__pcs.login-node-group-security-group-update-replaces-its-running-instance|<genexpr>#7|ValueError|return newest["ImageId"], max(versions, key=lambda v: tuple(int(p) for p in v.split(".")))
Issue-Key: ec2__pcs.node-group-update-naming-a-deleted-security-group-rejected|<genexpr>#7|ValueError|return newest["ImageId"], max(versions, key=lambda v: tuple(int(p) for p in v.split(".")))
Issue-Finder-Service: com.amazonaws.pcs#AWSParallelComputingService
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.pcs#AWSParallelComputingService
Issue-Commit: f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6

# ec2__pcs: the published AWS PCS sample AMI row carries a Description whose Slurm version list is buried in prose with no colon delimiter, so no Slurm version can be derived from the catalog

> _Note: this issue was identified against the code base at commit `f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeImages

## Description
Cause 1 of 1: the emulator's EC2 image catalog publishes the AWS PCS sample AMI (owner `amazon`, name `aws-pcs-sample_ami-al2023-x86_64*`, state `available`) with an `Image.Description` that does not have AWS's shape: the Slurm version list is run together with the prose prefix instead of being introduced by a colon, so the version list cannot be separated from the prose.

AWS: `Image.Description` is modelled only as "<p>The description of the AMI that was provided during image creation.</p>" (Smithy: ec2 `Image$Description`, no constraint or format trait), so the format is recorded behavior only. The recording shows that for the published AWS PCS sample AMIs the description introduces the supported Slurm versions after a colon, and that everything after that colon is a comma-separated list of dotted-numeric Slurm versions (`<major>.<minor>[.<patch>]`) and nothing else — that is what lets a client read the newest sample AMI's description and pick the highest Slurm version it supports, which is the documented way to choose the `scheduler.version` to pass to PCS `CreateCluster` for that AMI.

Emulator: the description it serves for that AMI has no colon at all and embeds the first version in the prose. Splitting the description on `:` and then on `,` yields a leading element of the form `AWS PCS sample AMI for Slurm <major>.<minor>` instead of a bare `<major>.<minor>`, so parsing it as a dotted-numeric version fails. Both checks die at exactly that point with `ValueError: invalid literal for int() with base 10: 'AWS PCS sample AMI for Slurm 24'` — the literal is the prose prefix plus the first version's major component, which is only reachable when no colon precedes the version list. The prose prefix is fixed text the emulator authored; the version numbers are the catalog row's values.

Why: a client that resolves the newest PCS sample AMI and derives the Slurm version from its description — the normal way to pair an AMI with a `scheduler.version` on PCS `CreateCluster`/`CreateComputeNodeGroup` — cannot parse any version out of the emulator's row. It either crashes on the unparseable token (as both checks do) or silently derives a wrong version string and then creates a cluster whose scheduler version does not match the AMI. Nothing downstream in either scenario is reached: no PCS cluster, node group, login node group or security-group update is ever exercised, so the whole cross-service flow is unobservable.

Fix: the EC2 DescribeImages published-AMI catalog data for the `aws-pcs-sample_ami-*` rows (the seeded image catalog that the DescribeImages handler serves), not the checks: the description must introduce its Slurm version list with a colon and list only dotted-numeric versions after it, as AWS's published sample-AMI rows do. The DescribeImages serializer and the name/state filters are correct — the AMI is found and returned; only the Description value diverges.

Traces: ec2__pcs.login-node-group-security-group-update-replaces-its-running-instance, ec2__pcs.node-group-update-naming-a-deleted-security-group-rejected — both fail in the same `_sample_ami` helper on the same `DescribeImages` row (check lines 68 and 66 respectively), with the identical ValueError text.

## Evidence
Expected (recorded AWS behavior): DescribeImages(Owners=["amazon"], Filters=[{name: aws-pcs-sample_ami-al2023-x86_64*}, {state: available}]) returns the PCS sample AMI whose Description introduces its supported Slurm versions after a colon, e.g. "<prose prefix>: <ver>[, <ver>...]" where each <ver> is dotted-numeric (major.minor[.patch]); everything after the colon parses as a version list and the highest one is usable as PCS scheduler.version.

Actual (emulator): the same call returns the AMI, but its Description has no colon and runs the version into the prose — the comma-split tail starts with "AWS PCS sample AMI for Slurm 24.11" rather than "24.11". Parsing it raises:
  ValueError: invalid literal for int() with base 10: 'AWS PCS sample AMI for Slurm 24'
raised at check_ec2__pcs_login_node_group_security_group_update_replaces_its_running_instance.py line 68 and check_ec2__pcs_node_group_update_naming_a_deleted_security_group_rejected.py line 66, both inside:
  return newest["ImageId"], max(versions, key=lambda v: tuple(int(p) for p in v.split(".")))
after:
  listed = newest.get("Description", "").split(":", 1)[-1]
  versions = [v.strip().rstrip(".") for v in listed.split(",") if v.strip().rstrip(".")]

The failure is pre-PCS: both checks abort before any PCS CreateCluster call, so the whole cross-service scenario (login node group security-group replacement; node-group update naming a deleted security group) is never exercised. Note the version numbers quoted above are this run's catalog values and are not themselves the requirement — the delimiter and the numeric-only version list are.

## Steps to Reproduce
1. Boot the emulator.
2. Call EC2 DescribeImages with Owners=["amazon"] and Filters=[{Name: "name", Values: ["aws-pcs-sample_ami-al2023-x86_64*"]}, {Name: "state", Values: ["available"]}].
3. Take the row with the greatest CreationDate and read its Description.
4. Split the Description once on ":" and take the tail, then split the tail on "," and strip each element.
5. Observe that the first element is not a dotted-numeric Slurm version but the whole prose prefix with the version appended ("AWS PCS sample AMI for Slurm <major>.<minor>"), so int() on its first dot-component raises ValueError — no Slurm version can be derived to pass as PCS CreateCluster scheduler.version.
