Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2.change-set-placement-group-name-conflict-rejected-unless-validation-disabled cloudformation__ec2.deploy-change-set-key-pair-name-held-by-an-existing-key-fails-name-validation-rejected cloudformation__ec2.deploy-instance-type-change-keeps-instance-id-and-elastic-ip-association cloudformation__ec2.deploy-instance-type-update-resizes-the-same-instance-without-replacement cloudformation__ec2.deploy-launch-template-ssm-dynamic-reference-ending-in-backslash-rejected
Issue-Key: cloudformation__ec2.change-set-placement-group-name-conflict-rejected-unless-validation-disabled|run#11|AssertionError|assert refused["Status"] == "FAILED", f"conflicting change set ended {refused['Status']!r}"
Issue-Key: cloudformation__ec2.deploy-change-set-key-pair-name-held-by-an-existing-key-fails-name-validation-rejected|run#20|AssertionError|assert refused["Status"] == "FAILED", (
Issue-Key: cloudformation__ec2.deploy-instance-type-change-keeps-instance-id-and-elastic-ip-association|run#8|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__ec2.deploy-instance-type-update-resizes-the-same-instance-without-replacement|run#19|AssertionError|assert changes == [("Box", "Modify", "Conditional")], f"proposed changes {changes!r}"
Issue-Key: cloudformation__ec2.deploy-launch-template-ssm-dynamic-reference-ending-in-backslash-rejected|_refusal#21|AssertionError|raise AssertionError(f"expected a refusal but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ec2#AmazonEC2
Issue-Commit: e80e83a00c274f8919f6def5569d2212e133cb36

# cloudformation__ec2: 4 net-new causes — change-set name-conflict validation missing, EIP create fails, in-place instance-type change set, and an unchecked SSM dynamic reference

> _Note: this issue was identified against the code base at commit `e80e83a00c274f8919f6def5569d2212e133cb36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
Four distinct net-new root causes, grounded in 5 failing behavioral checks under the `cloudformation__ec2` heading. A fixer must close all four before submitting.

Cause 1 of 4: CreateChangeSet runs no pre-provision name-conflict validation for EC2 resources whose name is already taken.
AWS: creating a change set runs pre-provision validation; a template whose AWS::EC2::PlacementGroup or AWS::EC2::KeyPair names an object that already exists fails the change set (Status FAILED / ExecutionStatus UNAVAILABLE) unless validation is explicitly disabled. Recorded behavior only for the exact reason text.
Emulator: both change sets reach CREATE_COMPLETE / AVAILABLE — the conflicting name is not detected at change-set time at all.
Why: a client that uses a change set as a pre-flight gate sees a clean plan and only discovers the collision when the execution fails mid-provisioning.
Fix: the change-set pre-provision validation stage for the EC2 resource providers (placement-group and key-pair name uniqueness).
Traces: cloudformation__ec2.change-set-placement-group-name-conflict-rejected-unless-validation-disabled; cloudformation__ec2.deploy-change-set-key-pair-name-held-by-an-existing-key-fails-name-validation-rejected

Cause 2 of 4: an AWS::EC2::EIP in a stack that also changes an instance's type fails to create, rolling the whole stack back.
AWS: the Elastic IP and its instance association are created, the instance-type change keeps the instance id, and the association survives it; the stack ends CREATE_COMPLETE / UPDATE_COMPLETE.
Emulator: the 'Address' resource ends CREATE_FAILED and the stack ends ROLLBACK_COMPLETE after every other resource (gateway, network, group, subnet, attachment, server) completed.
Why: no stack that allocates an Elastic IP alongside an instance can be deployed; the instance-id/association invariant cannot even be observed.
Fix: the AWS::EC2::EIP resource provider's create handler (and the reason it reports on CREATE_FAILED).
Traces: cloudformation__ec2.deploy-instance-type-change-keeps-instance-id-and-elastic-ip-association

Cause 3 of 4: the change set for an instance-type-only update does not describe the update AWS describes.
AWS: changing only AWS::EC2::Instance InstanceType is an in-place modification — the change set lists the resource with Action Modify, Replacement False, and the per-target details that name the changed property (Properties/InstanceType) and its RequiresRecreation, and executing it resizes the same instance without replacement.
Emulator: the proposed changes are only [('Box', 'Modify', 'False')] — the resource change carries no target details naming the changed property.
Why: a client that reads a change set to decide whether an update is safe cannot see which property changes or whether it recreates the instance.
Fix: the change-set differ for the AWS::EC2::Instance provider — the ResourceChange Details/Target it emits.
Traces: cloudformation__ec2.deploy-instance-type-update-resizes-the-same-instance-without-replacement

Cause 4 of 4: a malformed SSM dynamic reference is accepted instead of refused.
AWS: a dynamic reference of the form {{resolve:ssm:<parameter-name>}} whose parameter name ends in a backslash is malformed and CreateStack is refused outright — no stack is created.
Emulator: the call succeeds and returns a StackId.
Why: a template with a broken dynamic reference deploys, and the launch template is configured from an unresolved/garbled value instead of failing fast.
Fix: the dynamic-reference parser/validator in the template pre-flight.
Traces: cloudformation__ec2.deploy-launch-template-ssm-dynamic-reference-ending-in-backslash-rejected

## Evidence
Cause 1 — AssertionError: conflicting change set ended 'CREATE_COMPLETE'; AssertionError: a held key name must fail the change set, got 'CREATE_COMPLETE'.
Cause 2 — AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Gateway','CREATE_COMPLETE'), ('Network','CREATE_COMPLETE'), ('Group','CREATE_COMPLETE'), ('Subnet','CREATE_COMPLETE'), ('Attach','CREATE_COMPLETE'), ('Server','CREATE_COMPLETE'), ('Address','CREATE_FAILED'), ...].
Cause 3 — AssertionError: proposed changes [('Box', 'Modify', 'False')].
Cause 4 — AssertionError: expected a refusal but the call succeeded: 'arn:aws:cloudformation:<region>:<account>:stack/<name>/<id>'.

## Steps to Reproduce
Replay the behavioral suite and re-run the five check ids in trace_ids. Individually: create a placement group / key pair, then CreateChangeSet for a template naming the same name and poll DescribeChangeSet for FAILED/UNAVAILABLE; deploy a stack with an AWS::EC2::EIP associated to an instance and read DescribeStackEvents; create a change set that changes only InstanceType and read its ResourceChanges and Details; CreateStack with a {{resolve:ssm:...\}} dynamic reference in a launch template and expect a refusal.
