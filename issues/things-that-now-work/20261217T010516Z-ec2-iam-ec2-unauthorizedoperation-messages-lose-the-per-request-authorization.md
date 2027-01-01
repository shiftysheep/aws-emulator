Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__iam.copy-image-denied-on-the-new-snapshot-resource-rejected ec2__iam.describe-instances-policy-scoped-to-the-instance-arn-rejected ec2__iam.describe-vpcs-dry-run-follows-the-grant-and-skips-filter-validation ec2__iam.describe-vpcs-missing-permission-outranks-an-invalid-filter ec2__iam.modify-launch-template-default-version-grant-scoped-to-one-template-rejected-on-another ec2__iam.replace-with-unknown-iam-profile-name-rejected-and-association-kept ec2__iam.run-instances-with-profile-without-pass-role-rejected ec2__iam.spot-request-tag-condition-denies-a-mismatched-tag-but-not-an-untagged-request-rejected ec2__iam.terminate-instances-scoped-by-resource-tag-and-requested-region ec2__iam.terminated-instance-drops-its-iam-profile-association
Issue-Key: ec2__iam.copy-image-denied-on-the-new-snapshot-resource-rejected|run#33|AssertionError|assert code == _DENIED, f"CopyImage with snapshots denied answered {code!r}"
Issue-Key: ec2__iam.describe-instances-policy-scoped-to-the-instance-arn-rejected|run#34|AssertionError|assert re.fullmatch(r"[a-z0-9]{8,64}", auth_id), f"authorization id {auth_id!r} in {message!r}"
Issue-Key: ec2__iam.describe-vpcs-dry-run-follows-the-grant-and-skips-filter-validation|run#13|AssertionError|assert parts is not None, f"the ungranted dry run answered {before!r}"
Issue-Key: ec2__iam.describe-vpcs-missing-permission-outranks-an-invalid-filter|run#16|AssertionError|assert tail is not None, f"the denied request answered {code!r} with {message!r}"
Issue-Key: ec2__iam.modify-launch-template-default-version-grant-scoped-to-one-template-rejected-on-another|run#32|AssertionError|assert shape and shape.group(2) in shape.group(1), f"refusal message tail {message!r}"
Issue-Key: ec2__iam.replace-with-unknown-iam-profile-name-rejected-and-association-kept|_refusal#21|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded with {result!r}")
Issue-Key: ec2__iam.run-instances-with-profile-without-pass-role-rejected|run#35|AssertionError|raise AssertionError(f"RunInstances without iam:PassRole launched {wrongly!r}")
Issue-Key: ec2__iam.spot-request-tag-condition-denies-a-mismatched-tag-but-not-an-untagged-request-rejected|run#26|AssertionError|assert code == _DENIED, f"a Spot dry run tagging team=red answered {code!r} ({message!r})"
Issue-Key: ec2__iam.terminate-instances-scoped-by-resource-tag-and-requested-region|_denial_parts#43|AssertionError|assert found, f"no per-request authorization details end {message!r}"
Issue-Key: ec2__iam.terminated-instance-drops-its-iam-profile-association|_until#22|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# EC2: UnauthorizedOperation messages lose the per-request authorization details, DryRun skips authorization, and RunInstances/ReplaceIamInstanceProfileAssociation skip their role checks

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstances

## Description
Five net-new root causes in EC2's authorization and instance-profile paths.

Cause 1 of 5: every EC2 UnauthorizedOperation message is truncated — the per-request authorization-details tail is missing.
AWS: an EC2 denial's message is `You are not authorized to perform this operation. User: <caller-arn> is not authorized to perform: <ec2:Action>[ on resource: <resource-arn>] because no identity-based policy allows the <ec2:Action> action. Go to <console-url>/<authorization-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>` — the sentence up to `action.` is fixed text, and <caller-arn>, <ec2:Action>, <resource-arn> and the <authorization-id> (a per-request value matching `[a-z0-9]{8,64}`) come from the request. The tail after `action.` is part of the message, not optional. Smithy (ec2): UnauthorizedOperation is a service-common error with no modeled message — recorded behavior only for the template.
Emulator: the message stops at `... because no identity-based policy allows the <ec2:Action> action` (with or without a trailing period) and emits neither the `Go to .../<authorization-id>` clause nor the `GetRequestAuthorizationDetails ... authorization id: <id>` clause. Affected across DescribeInstances, DescribeVpcs, ModifyLaunchTemplate and TerminateInstances, i.e. it is the shared denial renderer, not one operation.
Why: clients and operators that decode the authorization id to call GetRequestAuthorizationDetails (or paste the console link) have nothing to work with, and message assertions diverge.
Fix: the EC2 shared UnauthorizedOperation message renderer used by the per-operation authorization step.
Traces: ec2__iam.describe-instances-policy-scoped-to-the-instance-arn-rejected, ec2__iam.describe-vpcs-dry-run-follows-the-grant-and-skips-filter-validation, ec2__iam.describe-vpcs-missing-permission-outranks-an-invalid-filter, ec2__iam.modify-launch-template-default-version-grant-scoped-to-one-template-rejected-on-another, ec2__iam.terminate-instances-scoped-by-resource-tag-and-requested-region.

Cause 2 of 5: a DryRun request is answered `DryRunOperation` without evaluating authorization.
AWS: DryRun runs the authorization check first: when the caller's policy denies the request, the answer is HTTP 403 `UnauthorizedOperation` (with the message of cause 1), and only an authorized request gets `DryRunOperation` / `Request would have succeeded, but DryRun flag is set.`
Emulator: a denied CopyImage dry run (snapshot resource denied) and a denied RequestSpotInstances dry run (request-tag condition mismatched) both answer error code `DryRunOperation` with `Request would have succeeded, but DryRun flag is set.`
Why: DryRun is the documented way to pre-flight an EC2 permission; on the emulator it always reports success, so a caller is told it may perform an operation IAM forbids.
Fix: the DryRun short-circuit in the ec2 CopyImage and RequestSpotInstances handlers (and the shared DryRun handling they use) — authorize before returning DryRunOperation.
Traces: ec2__iam.copy-image-denied-on-the-new-snapshot-resource-rejected, ec2__iam.spot-request-tag-condition-denies-a-mismatched-tag-but-not-an-untagged-request-rejected.

Cause 3 of 5: ReplaceIamInstanceProfileAssociation accepts an instance profile name that does not exist.
AWS: the call is refused with HTTP 400 and error code `InvalidParameterValue`, message of the form `Invalid IAM Instance Profile name` for the name in the request, and the instance keeps its existing association.
Emulator: the call is served — HTTP 200 with an IamInstanceProfileAssociation in state `associating` whose IamInstanceProfile.Arn names the nonexistent profile.
Why: the instance is left pointing at a profile that cannot exist, and the association AWS would have preserved is replaced.
Fix: the request validation of the ec2 ReplaceIamInstanceProfileAssociation handler (resolve the profile in IAM first).
Traces: ec2__iam.replace-with-unknown-iam-profile-name-rejected-and-association-kept.

Cause 4 of 5: RunInstances with an IamInstanceProfile does not require iam:PassRole.
AWS: launching with an instance profile requires iam:PassRole on the role behind it; without it the request is refused HTTP 403 `UnauthorizedOperation`/AccessDenied naming iam:PassRole and the role ARN, and no instance is created.
Emulator: the instance launches (the check reports the instance id it was given) with no PassRole evaluation.
Why: this is the canonical EC2 privilege escalation — any caller that may RunInstances can attach any role in the account.
Fix: the authorization step of the ec2 RunInstances handler.
Traces: ec2__iam.run-instances-with-profile-without-pass-role-rejected.

Cause 5 of 5: a terminated instance does not drop its IAM instance profile association.
AWS: once an instance reaches `terminated`, DescribeIamInstanceProfileAssociations no longer reports an association for it.
Emulator: the association is never observed to disappear and the check is killed by its budget (`Error: Check timed out after 60.0s`).
Why: callers that poll for the association to clear after terminating an instance (and reuse of the profile afterwards) block indefinitely.
Fix: the termination path in the ec2 instance state machine / the IAM instance-profile association state it owns.
Traces: ec2__iam.terminated-instance-drops-its-iam-profile-association.

## Evidence
Cause 1 — expected message tail `... action. Go to <console-url>/<authorization-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>`; actual e.g. `'You are not authorized to perform this operation. User: arn:aws:sts::000000000000:assumed-role/<role>/<session> is not authorized to perform: ec2:DescribeInstances because no identity-based policy allows the ec2:DescribeInstances action'` and `'... ec2:TerminateInstances on resource: arn:aws:ec2:us-west-2:000000000000:instance/<id> because no identity-based policy allows the ec2:TerminateInstances action.'` The checks report `authorization id 'action' in ...` and `no per-request authorization details end ...`.
Cause 2 — expected `('UnauthorizedOperation', <message of cause 1>)`; actual `('DryRunOperation', 'Request would have succeeded, but DryRun flag is set.')`.
Cause 3 — expected HTTP 400 `InvalidParameterValue`; actual HTTP 200 with `{'IamInstanceProfileAssociation': {'AssociationId': 'iip-assoc-...', 'IamInstanceProfile': {'Arn': 'arn:aws:iam::000000000000:instance-profile/<name>-never'}, 'State': 'associating'}}`.
Cause 4 — expected a 403 naming iam:PassRole; actual `AssertionError: RunInstances without iam:PassRole launched 'i-0209e86aaf2e79a34'`.
Cause 5 — expected the association to vanish after termination; actual `Error: Check timed out after 60.0s`.
Account ids, instance ids, association ids, role/session names and timestamps above are this run's values only.

## Steps to Reproduce
Cause 1: assume a role whose policy does not allow ec2:DescribeInstances and call DescribeInstances; read the UnauthorizedOperation message — it ends at `...action` with no authorization-id tail.
Cause 2: call CopyImage (or RequestSpotInstances with a tag outside the policy condition) with DryRun=true as a denied caller; observe `DryRunOperation` instead of `UnauthorizedOperation`.
Cause 3: call ReplaceIamInstanceProfileAssociation with IamInstanceProfile.Name set to a profile that does not exist; observe HTTP 200.
Cause 4: as a role with ec2:RunInstances but no iam:PassRole, call RunInstances with IamInstanceProfile; observe the instance launching.
Cause 5: associate an instance profile, terminate the instance, poll DescribeIamInstanceProfileAssociations; the association never clears.
