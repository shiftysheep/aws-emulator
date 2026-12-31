Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__rds.blue-green-green-instance-copies-blue-tags-and-tag-scoped-role-reads-it iam__rds.blue-green-switchover-blue-tags-replace-green-tags-for-tag-scoped-role
Issue-Key: iam__rds.blue-green-green-instance-copies-blue-tags-and-tag-scoped-role-reads-it|_poll#37|AssertionError|raise AssertionError(f"{what} not observed within {budget:.0f}s; last {got!r}")
Issue-Key: iam__rds.blue-green-switchover-blue-tags-replace-green-tags-for-tag-scoped-role|_poll#38|AssertionError|raise AssertionError(f"{what} not observed within {budget:.0f}s; last {got!r}")
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 7197d3599b993392dc842562de9dc00f7972aa4e

# iam__rds: 2 causes — a blue/green green DB instance carries no aws:rds:BlueGreenDeploymentId service tag, and a tag added to blue after the deployment exists leaks onto green before switchover

> _Note: this issue was identified against the code base at commit `7197d3599b993392dc842562de9dc00f7972aa4e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBlueGreenDeployment

## Description
Two net-new root causes in the RDS blue/green deployment tag surface, both observed through ListTagsForResource on the green DB instance's ARN. Neither is marked ALREADY FILED nor OWNED by the replay report, and no open issue names the blue/green deployment service tag (searched: 'blue-green', 'BlueGreenDeploymentId', 'iam__rds' — the only neighbouring open issue, 20261221T125233Z-ec2-rds-blue-green-switchover-cannot-be-verified.md, is about the demoted blue instance's published Endpoint.Address host, not about tags, so it does not cover either cause here).

Cause 1 of 2: the green DB instance that CreateBlueGreenDeployment provisions does not carry the service tag that names the deployment that made it.
AWS: recorded behavior only — the Smithy model (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) documents CreateBlueGreenDeployment.Tags only as "Tags to assign to the blue/green deployment" and models no tag-propagation rule, and ListTagsForResource is modeled only as ResourceName -> TagList. The recording shows that the green instance paired to the blue source in BlueGreenDeployment.SwitchoverDetails[].TargetMember answers ListTagsForResource with EVERY user tag of the blue instance PLUS one AWS-managed tag whose key is the fixed text `aws:rds:BlueGreenDeploymentId` and whose value is the deployment identifier returned by CreateBlueGreenDeployment (the `bgd-<lowercase alphanumerics>` string — the value is per-run, the key and the fact that the value equals that identifier are the requirement).
Emulator: the green instance's tag list contains the copied blue user tags and nothing else — `aws:rds:BlueGreenDeploymentId` is absent on every read until the check's 300 s (capped to the run budget) poll gives up. In the first check the last green tag map read was the two blue user tags only; in the second it was the blue tag plus the green-only tag, again with no `aws:rds:...` key.
Why: a client cannot tell a blue/green green replica apart from an ordinary DB instance by its tags. Anything that keys off the service tag — cost allocation per deployment, inventory that excludes green replicas, a resource-group or tag-filter query that selects a deployment's members, or an IAM policy conditioned on aws:ResourceTag/aws:rds:BlueGreenDeploymentId — silently matches nothing or matches the wrong set.
Fix: the CreateBlueGreenDeployment handler in the rds crate, where it provisions the green instance and seeds its tag set (and whatever the tag read for a DB instance ARN serves), must add the `aws:rds:BlueGreenDeploymentId` tag set to the deployment identifier it minted.
Traces: iam__rds.blue-green-green-instance-copies-blue-tags-and-tag-scoped-role-reads-it, iam__rds.blue-green-switchover-blue-tags-replace-green-tags-for-tag-scoped-role.

Cause 2 of 2: a tag added to the BLUE instance after the deployment already exists also appears on the GREEN instance, before any switchover.
AWS: recorded behavior only — tag inheritance happens once, when the green instance is created. After that the two instances have independent tag sets: AddTagsToResource against the blue instance's ARN changes only blue, and the green instance keeps the tag set it was created with plus whatever is added to green directly. Blue's tags only replace green's at switchover, when the green instance takes over blue's identifier. The recording therefore has green, between CreateBlueGreenDeployment and SwitchoverBlueGreenDeployment, NOT carrying a tag key that was added to blue in that interval; a role whose rds:ListTagsForResource grant is conditioned on StringEquals aws:ResourceTag/<that key> is consequently refused on the green ARN with Code `AccessDenied` and Message "User: <assumed-role session ARN> is not authorized to perform: rds:ListTagsForResource on resource: <green instance ARN> because no identity-based policy allows the rds:ListTagsForResource action" — the fixed text being "User: ", " is not authorized to perform: rds:ListTagsForResource on resource: " and " because no identity-based policy allows the rds:ListTagsForResource action", with the session ARN taken from the AssumeRole result and the resource ARN from the request.
Emulator: after AddTagsToResource added the release tag to the BLUE instance only (the blue instance correctly read back exactly {its creation tag, the release tag}), the green instance's tag list came back as {the creation tag, THE RELEASE TAG, the green-only tag} — the key added to blue is present on green too. The converse does not happen: the green-only tag added directly to green did not appear on blue. So the emulator serves green's tags as a live view of blue's current tags unioned with green's own, rather than as the independent set green was created with.
Why: tag-scoped (ABAC) authorization leaks across the deployment. A role granted rds:ListTagsForResource only where aws:ResourceTag/<release key> equals a value reaches the green instance before switchover, where AWS refuses it with AccessDenied; cost allocation and tag-filter inventory likewise double-count the still-staged green replica under blue's new tags.
Fix: the rds crate's DB instance tag state and the AddTagsToResource handler — a green instance's tags must be a snapshot copied at CreateBlueGreenDeployment time, not a view onto the blue instance's tag collection, so a later write against the blue ARN does not reach the green ARN (and only SwitchoverBlueGreenDeployment replaces green's tags with blue's).
Traces: iam__rds.blue-green-switchover-blue-tags-replace-green-tags-for-tag-scoped-role.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 784/887 passed (88.4%), 83 mismatched, 20 errored. iam__rds scored 4/6 with these 2 failures; the replay marked neither ALREADY FILED nor OWNED.

[mismatch] iam__rds.blue-green-green-instance-copies-blue-tags-and-tag-scoped-role-reads-it
  AssertionError: the blue tags on the green instance not observed within 5s; last {'sim2real': 'blue-green-green-instance-copies-blue-tags-and-tag-scoped-role-reads-it', 'sim2real-tier': 'tier-5405caaccb03'}
  Expected (AWS): the blue instance's user tags PLUS {'aws:rds:BlueGreenDeploymentId': '<the bgd- identifier CreateBlueGreenDeployment returned>'}.
  Actual (emulator): only the two copied blue user tags; the aws:rds:BlueGreenDeploymentId key never appears. (The tag VALUES above are per-run names; the requirement is the key and that its value is the deployment identifier.)

[mismatch] iam__rds.blue-green-switchover-blue-tags-replace-green-tags-for-tag-scoped-role
  AssertionError: the green-only tag on the green instance not observed within 5s; last {'sim2real': 'blue-green-switchover-blue-tags-replace-green-tags-for-tag-scoped-role', 'sim2real-release': 'release-66ba6455fbc2', 'sim2real-green-note': 'staged'}
  Sequence: CreateDBInstance(blue, Tags=[{sim2real}]) -> CreateBlueGreenDeployment(Source=blue ARN) -> green ARN from SwitchoverDetails[].TargetMember -> AddTagsToResource(blue ARN, [{sim2real-release: <release>}]) and AddTagsToResource(green ARN, [{sim2real-green-note: staged}]).
  Expected (AWS) blue:  {sim2real, sim2real-release}            -- observed, matches.
  Expected (AWS) green: {sim2real, sim2real-green-note, aws:rds:BlueGreenDeploymentId: <bgd id>}  -- i.e. WITHOUT sim2real-release, which was added to blue after green existed.
  Actual (emulator) green: {sim2real, sim2real-release, sim2real-green-note}  -- the blue-only later tag is present (cause 2) and the service tag is absent (cause 1).
  Consequence the check then asserts and cannot reach: rds:ListTagsForResource by a role conditioned on aws:ResourceTag/sim2real-release must be refused on the green ARN with Code AccessDenied and Message "User: <session ARN> is not authorized to perform: rds:ListTagsForResource on resource: <green ARN> because no identity-based policy allows the rds:ListTagsForResource action"; with the leaked tag present the emulator would admit it.

Smithy consulted: CreateBlueGreenDeployment (input Tags -> TagList, documented only as "Tags to assign to the blue/green deployment"; output BlueGreenDeployment), SwitchoverBlueGreenDeployment, ListTagsForResource (ResourceName -> TagList, errors include DBInstanceNotFoundFault 404 / DBInstanceNotFound). The model states no tag-propagation rule, so the inheritance and the service tag are recorded behavior only.

## Steps to Reproduce
1. git_clone this repo, build and boot the emulator, and replay the two check ids in trace_ids.
2. By hand (cause 1): CreateDBSubnetGroup over two subnets in zones offering db.t4g.micro; CreateDBInstance(Engine=mysql, DBInstanceClass=db.t4g.micro, AllocatedStorage=20, StorageType=gp3, BackupRetentionPeriod=1, PubliclyAccessible=false, Tags=[{Key=sim2real,Value=<x>},{Key=sim2real-tier,Value=<t>}]) and wait for DBInstanceStatus 'available'.
3. CreateBlueGreenDeployment(BlueGreenDeploymentName=<name>, Source=<blue DBInstanceArn>) and note the returned BlueGreenDeploymentIdentifier (bgd-...); poll DescribeBlueGreenDeployments until Status AVAILABLE and take the green ARN from SwitchoverDetails[].TargetMember.
4. ListTagsForResource(ResourceName=<green ARN>) — AWS returns both blue user tags plus {aws:rds:BlueGreenDeploymentId: <the bgd- identifier from step 3>}. The emulator omits that key entirely.
5. By hand (cause 2): with the deployment AVAILABLE and the green instance 'available', call AddTagsToResource(ResourceName=<blue ARN>, Tags=[{Key=sim2real-release,Value=<r>}]) and AddTagsToResource(ResourceName=<green ARN>, Tags=[{Key=sim2real-green-note,Value=staged}]).
6. ListTagsForResource on each ARN. AWS: blue = {sim2real, sim2real-release}; green = {sim2real, sim2real-green-note, aws:rds:BlueGreenDeploymentId}. The emulator reports sim2real-release on GREEN as well.
7. Create an IAM role trusted by the account root with an inline policy allowing rds:ListTagsForResource on Resource "*" conditioned on StringEquals aws:ResourceTag/sim2real-release = <r>, AssumeRole it, and call ListTagsForResource(ResourceName=<green ARN>) as that session — AWS refuses with AccessDenied and the message quoted in the evidence; the emulator admits the read because of the leaked tag.
8. Only after SwitchoverBlueGreenDeployment completes does AWS give the promoted instance exactly blue's tags (sim2real-green-note dropped).
