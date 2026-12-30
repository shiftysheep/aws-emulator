Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__iam.deploy-stack-role-creates-and-deletes-an-iam-policy-the-caller-cannot cloudformation__iam.deploy-via-aws-service-only-grant-admits-stacks-with-and-without-a-role-direct-call-denied cloudformation__iam.deploy-stackset-delete-instance-of-termination-protected-stack-rejected cloudformation__iam.deploy-stackset-update-custom-execution-role-carries-later-updates cloudformation__iam.deploy-import-stack-into-stackset-keeps-its-policy-and-updates-through-exec-role cloudformation__iam.drift-ignores-out-of-band-login-profile-password-change-but-reports-reset-flag
Issue-Key: cloudformation__iam.deploy-stack-role-creates-and-deletes-an-iam-policy-the-caller-cannot|run#24|AssertionError|assert got == want, f"the caller's own CreatePolicy: expected {want!r}, got {got!r}"
Issue-Key: cloudformation__iam.deploy-via-aws-service-only-grant-admits-stacks-with-and-without-a-role-direct-call-denied|run#25|AssertionError|assert got == want, f"direct CreatePolicy answered {got!r}, expected {want!r}"
Issue-Key: cloudformation__iam.deploy-stackset-delete-instance-of-termination-protected-stack-rejected|run#28|AssertionError|assert (refused["Action"], refused["Status"]) == ("DELETE", "FAILED"), (
Issue-Key: cloudformation__iam.deploy-stackset-update-custom-execution-role-carries-later-updates|_settled#34|AssertionError|raise AssertionError(f"read {got!r}, expected {want!r}")
Issue-Key: cloudformation__iam.deploy-import-stack-into-stackset-keeps-its-policy-and-updates-through-exec-role|run#41|AssertionError|assert (after_set_id, after_set_doc) == (original_id, original_doc), (
Issue-Key: cloudformation__iam.drift-ignores-out-of-band-login-profile-password-change-but-reports-reset-flag|run#21|AssertionError|assert views == (masked, masked), f"(expected, actual) login profile views {views!r}"
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# CloudFormation/IAM: 5 net-new causes — denial names a policy ARN, termination-protected instance deleted, stack-set role/parameter state, login-profile drift view

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack, DeleteStackInstances, UpdateStackSet, GetLoginProfile

## Description
Cause 1 of 5: an iam:CreatePolicy denial names the policy's ARN where AWS names the policy by name.
AWS: recorded behavior only for the message text. IAM's refusal for CreatePolicy reads 'User: <caller-arn> is not authorized to perform: iam:CreatePolicy on resource: policy <policy-name> because no identity-based policy allows the iam:CreatePolicy action' — the fixed text is 'on resource: policy ' followed by the NAME requested, not an ARN; the caller ARN and the name come from the request.
Emulator: the same denial is built with the full ARN: 'on resource: policy arn:aws:iam::<account>:policy/<policy-name>'.
Why: callers comparing the refusal with AWS's documented wording (and the stack-event text that embeds it) see a different resource rendering for the same denial.
Fix: the IAM denial-message builder for CreatePolicy (resource rendering), as reached from a stack's service role and from a direct call.
Traces: cloudformation__iam.deploy-stack-role-creates-and-deletes-an-iam-policy-the-caller-cannot, cloudformation__iam.deploy-via-aws-service-only-grant-admits-stacks-with-and-without-a-role-direct-call-denied.

Cause 2 of 5: DeleteStackInstances removes an instance whose stack has termination protection.
AWS: termination protection on the instance's stack makes the delete fail — the operation ends with status FAILED (and the instance survives), it does not succeed.
Emulator: the delete ends 'DELETE' 'SUCCEEDED'.
Why: a protected stack is destroyed, the exact loss the protection exists to prevent.
Fix: the DeleteStackInstances handler must consult the target stack's EnableTerminationProtection before deleting.
Traces: cloudformation__iam.deploy-stackset-delete-instance-of-termination-protected-stack-rejected.

Cause 3 of 5: a stack set updated to a custom execution role does not carry that role into later updates — the resource the later update should create is missing.
AWS: after UpdateStackSet sets ExecutionRoleName, subsequent updates run under that role and their resources exist; reading the group the update creates returns it.
Emulator: the read answers NoSuchEntity instead of the group ARN the later update should have created.
Why: stack-set updates silently do not apply, and the administrator cannot tell the later update never ran.
Fix: the UpdateStackSet/stack-instance update path's execution-role handling and the resource provisioning it drives.
Traces: cloudformation__iam.deploy-stackset-update-custom-execution-role-carries-later-updates.

Cause 4 of 5: an imported stack's policy/parameter state is lost across a stack-set parameter update.
AWS: after importing a stack into a stack set and updating the set's parameters, the imported resource's policy reflects the update and the instance reports its parameter overrides.
Emulator: the imported policy still serves the pre-update document and DescribeStackInstance reports no overrides (None).
Why: an operator reads a stack set as updated while the deployed resource is not.
Fix: the stack-set import/update path — parameter resolution for imported instances.
Traces: cloudformation__iam.deploy-import-stack-into-stackset-keeps-its-policy-and-updates-through-exec-role.

Cause 5 of 5: GetLoginProfile omits Password/PasswordResetRequired, so drift detection cannot report the reset flag.
AWS: GetLoginProfile reports the profile's PasswordResetRequired (and the console-password members the drift view compares), and an out-of-band password change does not show as drift while the reset flag does.
Emulator: the view reads as empty — ([], False, None) where ((['Password','PasswordResetRequired'], False, False)) is required.
Why: drift results for AWS::IAM::User login profiles are wrong; a flipped reset flag is invisible.
Fix: the IAM login-profile state/serializer and the CloudFormation drift reader over it.
Traces: cloudformation__iam.drift-ignores-out-of-band-login-profile-password-change-but-reports-reset-flag.

## Evidence
Cause 1: expected ('AccessDenied', 'User: <session> is not authorized to perform: iam:CreatePolicy on resource: policy <name> because no identity-based policy allows the iam:CreatePolicy action'); got the same with 'on resource: policy arn:aws:iam::<account>:policy/<name>'.
Cause 2: "deleting a protected instance ended 'DELETE' 'SUCCEEDED'".
Cause 3: "read 'NoSuchEntity', expected 'arn:aws:iam::<account>:group/<name>'".
Cause 4: "after the stack set parameter update the imported policy serves {...pre-update document...}; instance overrides None".
Cause 5: "(expected, actual) login profile views ((['Password', 'PasswordResetRequired'], False, False), ([], False, None))".

## Steps to Reproduce
Cause 1: as a principal without iam:CreatePolicy, call CreatePolicy (directly and through a stack service role) and read the AccessDenied message.
Cause 2: create a stack set instance whose stack has termination protection enabled, then DeleteStackInstances.
Cause 3: UpdateStackSet with a custom ExecutionRoleName, run a further update that creates an IAM group, then read the group.
Cause 4: import a stack into a stack set, update the set's parameters, then read the imported resource's policy and DescribeStackInstance ParameterOverrides.
Cause 5: create an AWS::IAM::User with a LoginProfile, change the password out of band, then detect drift and read GetLoginProfile.
