Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ssm.deploy-ssm-parameter-tag-only-updates-keep-the-version
Issue-Key: cloudformation__ssm.deploy-ssm-parameter-tag-only-updates-keep-the-version|run#14|AssertionError|assert (param["Value"], param["Version"]) == (value, version), (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ssm#AmazonSSM
Issue-Commit: 42996883405deea271f613af3a6e5c912608e738

# cloudformation__ssm: a tag-only UpdateStack on AWS::SSM::Parameter rewrites the parameter value, bumping its Version from 1 to 2

> _Note: this issue was identified against the code base at commit `42996883405deea271f613af3a6e5c912608e738`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Cause 1 of 1: a CloudFormation stack update that changes only the Tags of an AWS::SSM::Parameter resource creates a new parameter version in Parameter Store, so GetParameter reports Version 2 while the Value is unchanged. Failing check: cloudformation__ssm.deploy-ssm-parameter-tag-only-updates-keep-the-version.

AWS: an AWS::SSM::Parameter whose only changed property is Tags is updated in place by the resource provider through SSM's tagging API, not by rewriting the value — Smithy (ssm): AddTagsToResource(ResourceType=Parameter, ResourceId=<name>, Tags) returns an empty output and carries no version concept at all, while PutParameter is the only SSM operation whose output declares `Version` (PSParameterValue/Version, output member `Version`: long). Even if the provider did re-send the value, PutParameter with Overwrite and a Value identical to the current one does not mint a new version: Parameter Store only increments Version when the stored value actually changes. So after a Tags-only UpdateStack, GetParameter must still answer Version 1 with the original Value, and the Version only advances to 2 on the update that actually changes Value. The tag list itself must match the template's Tags exactly (plus stack-propagated tags) after each update. Recorded behavior confirms the version sequence 1, 1, 1, 2 across the four steps (create; Owner=v1->v2; add Team=t1; Value=two with Tags {Team: t2}).

Emulator: the first tag-only update (Owner=v1 -> Owner=v2, Value left at 'one') already advances the version. GetParameter answers ('one', 2) where AWS answers ('one', 1) — the value is right, the version is not. The emulator therefore treats any UpdateStack touching the resource as a value write (an unconditional PutParameter/Overwrite, or a Version increment on every update) instead of distinguishing a tag-only change, and it does not suppress the version bump for an unchanged value.

Why: parameter versions are a client-visible contract. Consumers pin a specific version ('/path/param:1'), resolve `{{ssm:/path/param:1}}` in documents and templates, and gate on version equality to detect real configuration changes. An emulator that increments the version on every stack update makes every pinned reference look stale, fires change detection on no-op tag edits, and lets a stack walk toward the per-parameter version limit (ParameterMaxVersionLimitExceeded) after cosmetic updates that AWS charges nothing for.

Fix: the AWS::SSM::Parameter resource provider's update path in the CloudFormation handler — it must diff the changed properties and route a Tags-only delta to AddTagsToResource/RemoveTagsFromResource without calling PutParameter; and SSM's PutParameter state transition must leave Version unchanged when the submitted Value equals the stored one. No other check in this run exercises the SSM parameter version counter, so the two components are reported together as one cause.

Traces: cloudformation__ssm.deploy-ssm-parameter-tag-only-updates-keep-the-version. Not covered by the open issues on neighbouring AWS::SSM::Parameter behavior (20261211T155149Z-cloudformation-iam-ssm-the-aws-ssm-parameter-handler.md covers only the AccessDenied ResourceStatusReason wording; 20261216T215252Z-cloudformation-ssm-2-net-new-divergences-patchbaseline-create.md covers PatchBaseline), neither of which touches the version counter.

## Evidence
Check cloudformation__ssm.deploy-ssm-parameter-tag-only-updates-keep-the-version, step 'Owner=v2' (UpdateStack with the same Value 'one' and Tags {Owner: v2}):

  AssertionError: after Owner=v2 GetParameter is ('one', 2), expected ('one', 1)

Expected (AWS), per step of the check: (Value, Version) = ('one', 1) after create; ('one', 1) after Tags Owner=v1->v2; ('one', 1) after adding Team=t1; ('two', 2) only after the update that changes Value to 'two'.
Actual (emulator): ('one', 2) at the first tag-only update — the version counter advanced although the value did not change.

The tag assertion at the same step passed, so SSM does list the template's tags; only the version is wrong. Stack status is UPDATE_COMPLETE, i.e. the divergence is in the resource provider's update path, not in a stack failure. Smithy grounding: ssm AddTagsToResource output is empty (no Version), PutParameter output declares Version (long); nothing in the model permits a tag change to mint a version.

## Steps to Reproduce
1. CreateStack with a template containing one AWS::SSM::Parameter: {Name: /<stack>/setting, Type: String, Value: 'one', Tags: {Owner: v1}} and an Output Ref'ing it; wait for CREATE_COMPLETE.
2. ssm GetParameter(Name=/<stack>/setting) -> expect Value 'one', Version 1.
3. UpdateStack with the SAME template except Tags: {Owner: v2} (Value still 'one'); wait for UPDATE_COMPLETE.
4. ssm ListTagsForResource(ResourceType=Parameter, ResourceId=/<stack>/setting) -> the template's tags plus the stack tag (passes today).
5. ssm GetParameter(Name=/<stack>/setting) -> AWS answers Value 'one', Version 1; the emulator answers Value 'one', Version 2.
6. Repeat with Tags {Owner: v2, Team: t1} (still Value 'one') -> Version must still be 1.
7. UpdateStack changing Value to 'two' with Tags {Team: t2} -> only now is Version 2.
