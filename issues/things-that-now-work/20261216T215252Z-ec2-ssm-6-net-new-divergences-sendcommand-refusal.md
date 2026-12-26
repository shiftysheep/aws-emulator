Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.send-command-to-an-instance-without-the-ssm-role-rejected-invalid-instance-id ec2__ssm.ssm-send-command-to-a-stopped-instance-rejected-and-no-invocation-is-created ec2__ssm.vscan-run-command-to-an-instance-without-a-profile-rejected-invalid-instance-id ec2__ssm.runbook-create-tags-step-naming-a-missing-vpc-rejected-and-tags-nothing ec2__ssm.runbook-output-selector-carries-the-vpc-association-id-into-a-subnet-tag ec2__ssm.runbook-writes-each-runs-own-execution-id-as-a-vpc-tag ec2__ssm.image-references-with-state-options-on-the-parameter-type-rejected ec2__ssm.image-typed-parameter-is-an-image-reference-until-it-is-deleted ec2__ssm.launch-template-image-from-a-text-typed-parameter-rejected ec2__ssm.window-target-with-six-tag-criteria-rejected-while-five-criteria-reach-the-tagged-instance ec2__ssm.rsa-key-imported-in-rfc4716-form-reaches-the-instance-as-its-openssh-authorized-key
Issue-Key: ec2__ssm.send-command-to-an-instance-without-the-ssm-role-rejected-invalid-instance-id|run#17|AssertionError|assert got == ("InvalidInstanceId", "Instances not in a valid state for account"), (
Issue-Key: ec2__ssm.ssm-send-command-to-a-stopped-instance-rejected-and-no-invocation-is-created|run#36|AssertionError|assert outcome == ("InvalidInstanceId", _STOPPED_MESSAGE), (
Issue-Key: ec2__ssm.vscan-run-command-to-an-instance-without-a-profile-rejected-invalid-instance-id|run#20|AssertionError|assert first == ("InvalidInstanceId", _UNMANAGED_MESSAGE), (
Issue-Key: ec2__ssm.runbook-create-tags-step-naming-a-missing-vpc-rejected-and-tags-nothing|run#11|AssertionError|assert control["AutomationExecutionStatus"] == "Success", (
Issue-Key: ec2__ssm.runbook-output-selector-carries-the-vpc-association-id-into-a-subnet-tag|run#21|AssertionError|assert ex["AutomationExecutionStatus"] == "Success", (
Issue-Key: ec2__ssm.runbook-writes-each-runs-own-execution-id-as-a-vpc-tag|run#11|AssertionError|assert first["AutomationExecutionStatus"] == "Success", (
Issue-Key: ec2__ssm.image-references-with-state-options-on-the-parameter-type-rejected|run#13|Timeout|time.sleep(2)
Issue-Key: ec2__ssm.image-typed-parameter-is-an-image-reference-until-it-is-deleted|_until#14|Timeout|time.sleep(2)
Issue-Key: ec2__ssm.launch-template-image-from-a-text-typed-parameter-rejected|_error#15|AssertionError|raise AssertionError(f"expected the call to be refused, but it returned {result!r}")
Issue-Key: ec2__ssm.window-target-with-six-tag-criteria-rejected-while-five-criteria-reach-the-tagged-instance|run#34|AssertionError|assert got == ("ValidationException", (
Issue-Key: ec2__ssm.rsa-key-imported-in-rfc4716-form-reaches-the-instance-as-its-openssh-authorized-key|_run_shell#42|AssertionError|assert inv["Status"] == "Success", (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# ec2__ssm: 6 net-new divergences — SendCommand refusal wording, aws:createTags unimplemented, image-typed parameters invisible to DescribeImageReferences, window target message, guest authorized_keys

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
Six net-new root causes across the EC2 + SSM behavioral checks. Each cause is numbered and carries its own failing check ids.

Cause 1 of 6: SendCommand's InvalidInstanceId refusal message is not AWS's fixed text.
AWS: recorded behavior only. SendCommand naming an instance SSM does not manage — a running instance with no instance profile, an instance whose role lacks the SSM core policy, or a registered but STOPPED instance — is refused HTTP 400 InvalidInstanceId with the message exactly "Instances not in a valid state for account": the whole message is fixed text, with no instance-id list and no account id, and no invocation is created.
Emulator: answers InvalidInstanceId with "Instances [[<instance-id>]] not in a valid state for account <account-id>".
Why: clients matching or displaying the refusal reason see a message AWS never emits; the message also echoes request ids and the account id that AWS keeps out of it.
Fix: the SendCommand handler's instance-resolution refusal path (same defect as the ssm-service issue filed in this sweep).
Traces: ec2__ssm.send-command-to-an-instance-without-the-ssm-role-rejected-invalid-instance-id, ec2__ssm.ssm-send-command-to-a-stopped-instance-rejected-and-no-invocation-is-created, ec2__ssm.vscan-run-command-to-an-instance-without-a-profile-rejected-invalid-instance-id.

Cause 2 of 6: the aws:createTags Automation action is not executed.
AWS: recorded behavior only. A runbook step with action aws:createTags tags the named EC2 resources (with or without ResourceType) and the execution ends Success; a step naming a VPC that does not exist fails that step and tags nothing while the run over an existing VPC succeeds; an output selector can carry a value from an earlier API step into the tag value, and the execution id itself can be written as a tag.
Emulator: the execution ends 'Failed' with FailureMessage "The aws:createTags action of step <step> runs where this emulator does not reach, so nothing ran for this step", so no tag is ever written.
Why: every runbook that stamps tags fails outright; callers cannot distinguish a genuine tagging failure from an unimplemented action, and the positive control (an existing VPC) fails too. Open issue 20261127T125407Z-ec2-ssm-7-causes-aws-createtags-aws-runcommand.md records this action for other checks; it does not carry the replay keys below.
Fix: the aws:createTags step executor in the Automation engine.
Traces: ec2__ssm.runbook-create-tags-step-naming-a-missing-vpc-rejected-and-tags-nothing, ec2__ssm.runbook-output-selector-carries-the-vpc-association-id-into-a-subnet-tag, ec2__ssm.runbook-writes-each-runs-own-execution-id-as-a-vpc-tag.

Cause 3 of 6: an SSM parameter with DataType aws:ec2:image is never reported by DescribeImageReferences.
AWS: recorded behavior only. After PutParameter(Type String, DataType aws:ec2:image, Value <ami id>), DescribeImageReferences(ImageIds=[<ami>], ResourceTypes=[{ResourceType: 'ssm:Parameter'}]) lists that parameter's ARN; a state-name ResourceTypeOption on ssm:Parameter is then refused HTTP 400 InvalidParameterValue "Invalid ResourceType options for 'ssm:Parameter'." (all fixed text); and after the parameter is deleted it stops being listed.
Emulator: the parameter's ARN never appears in DescribeImageReferences, so the checks spin on the wait and exhaust their budget before reaching the refusal assertions.
Why: image-reference tracking between Parameter Store and EC2 does not exist, so nothing that discovers which parameters reference an AMI (deprecation/clean-up tooling) can work.
Fix: the DescribeImageReferences handler and the Parameter Store state that should register an aws:ec2:image parameter as a reference to its AMI.
Traces: ec2__ssm.image-references-with-state-options-on-the-parameter-type-rejected, ec2__ssm.image-typed-parameter-is-an-image-reference-until-it-is-deleted.

Cause 4 of 6: CreateLaunchTemplate accepts resolve:ssm:<parameter> for a parameter whose data type is text.
AWS: recorded behavior only. A launch template whose ImageId is resolve:ssm:<name> for a same-account String parameter of DataType text is refused HTTP 400 SsmInvalidParameter with message "Unsupported data type. The following parameter data types are supported: aws:ec2:image" (all fixed text) and no template is created (DescribeLaunchTemplates by that name then answers InvalidLaunchTemplateName.NotFoundException). Only an aws:ec2:image parameter is accepted.
Emulator: the create succeeds and returns a LaunchTemplate.
Why: a template that cannot launch on AWS is created here, so a stack that AWS rejects at create time appears to work and fails only later.
Fix: the CreateLaunchTemplate handler's resolve:ssm: ImageId validation (parameter data-type check).
Traces: ec2__ssm.launch-template-image-from-a-text-typed-parameter-rejected.

Cause 5 of 6: the targets-length ValidationException message dumps the rejected value.
AWS: recorded behavior only. RegisterTargetWithMaintenanceWindow with six tag criteria is refused HTTP 400 ValidationException with message "1 validation error detected: Value at 'targets' failed to satisfy constraint: Member must have length less than or equal to 5" — AWS omits the value for this member; the number 5 is the modelled bound.
Emulator: same code and constraint text, but the message renders the whole list: "1 validation error detected: Value '[Target(key=tag:..., values=[...]), ...]' at 'targets' failed to satisfy constraint: Member must have length less than or equal to 5".
Why: a caller matching the documented message fails, and the refusal echoes the full request payload (tag keys and values) that AWS deliberately leaves out.
Fix: the validation-message serializer for the Targets member of RegisterTargetWithMaintenanceWindow (omit the value for this member).
Traces: ec2__ssm.window-target-with-six-tag-criteria-rejected-while-five-criteria-reach-the-tagged-instance.

Cause 6 of 6: an imported key pair never reaches the guest's authorized_keys.
AWS: recorded behavior only. After ImportKeyPair with an RFC4716-form RSA public key and a launch with that key pair, the guest's /home/ec2-user/.ssh/authorized_keys holds the key in OpenSSH authorized-key form; reading it with Run Command succeeds.
Emulator: the Run Command invocation ends 'Failed' with "cat: /home/ec2-user/.ssh/authorized_keys: No such file or directory" — the file is never materialised.
Why: anything that verifies key-pair provisioning, or that relies on the key being installed for SSH, cannot work.
Fix: the instance boot/guest provisioning that should write the launch key pair into the guest's authorized_keys.
Traces: ec2__ssm.rsa-key-imported-in-rfc4716-form-reaches-the-instance-as-its-openssh-authorized-key.

## Evidence
Cause 1 — "SendCommand against an instance SSM does not manage is rejected InvalidInstanceId with the fixed message; got ('InvalidInstanceId', 'Instances [[i-02d73aec69873bc4d]] not in a valid state for account 000000000000')"; same for the STOPPED and profile-less instances.
Cause 2 — AssertionError: the run on the real VPC alone ended 'Failed': 'The aws:createTags action of step stampAll runs where this emulator does not reach, so nothing ran for this step' (also steps stampSubnet, stamp).
Cause 3 — Check timed out after 60.0s while polling ec2.describe_image_references(ImageIds=[<ami>], ResourceTypes=[{'ResourceType':'ssm:Parameter'}]) for the parameter ARN that PutParameter(DataType='aws:ec2:image') created; expected refusal thereafter was ('InvalidParameterValue', "Invalid ResourceType options for 'ssm:Parameter'.").
Cause 4 — AssertionError: expected the call to be refused, but it returned {'LaunchTemplate': {'LaunchTemplateId': 'lt-...', 'LaunchTemplateName': 'sim2real-xsvc-lttext-...'}}; expected ('SsmInvalidParameter', 'Unsupported data type. The following parameter data types are supported: aws:ec2:image').
Cause 5 — got ('ValidationException', "1 validation error detected: Value '[Target(key=tag:sim2real-mw-k1, values=[...]), ...]' at 'targets' failed to satisfy constraint: Member must have length less than or equal to 5"); expected ('ValidationException', "1 validation error detected: Value at 'targets' failed to satisfy constraint: Member must have length less than or equal to 5").
Cause 6 — AssertionError: the command ended 'Failed': 'cat: /home/ec2-user/.ssh/authorized_keys: No such file or directory\n'.

## Steps to Reproduce
Replay the behavioral suite and re-run the checks in trace_ids. Minimal reproductions:
1. Launch an instance with no instance profile (or stop a registered one) and call ssm.send_command against it; read Error.Message.
2. Create an Automation document with an aws:createTags step over an existing VPC and start it.
3. ssm.put_parameter(Name=..., Type='String', DataType='aws:ec2:image', Value=<ami>) then ec2.describe_image_references(ImageIds=[<ami>], ResourceTypes=[{'ResourceType':'ssm:Parameter'}]).
4. ssm.put_parameter(..., DataType='text', Value=<ami>) then ec2.create_launch_template(LaunchTemplateData={'ImageId':'resolve:ssm:<name>','InstanceType':'t3.micro'}).
5. ssm.register_target_with_maintenance_window(WindowId=..., ResourceType='INSTANCE', Targets=<six tag criteria>).
6. ec2.import_key_pair with an RFC4716 RSA public key, launch with it, then Run Command 'cat /home/ec2-user/.ssh/authorized_keys'.
