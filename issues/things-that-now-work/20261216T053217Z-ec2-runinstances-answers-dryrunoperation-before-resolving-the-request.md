Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-asgeni-traj-run-instances-ni-device-index-and-placement
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-asgeni-traj-run-instances-ni-device-index-and-placement ec2-asgeni-traj-run-instances-ni-param-conflicts ec2-run-instances-placement-zone-subnet-zone-mismatch ec2-run-instances-rejects-burstable-type-in-cluster-placement-group ec2-trajwire-deb-deb-instance-type-casing-and-absent-ami ec2-trajwire-deb-deb-security-group-name-passed-with-subnet
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|RunInstances|4xx->4xx|$.Response.Errors.Error.Code
Issue-Related: 20261123T135115Z-ec2-launch-path-dryrun-precedence-and-network-interface.md
Issue-Related: 20261206T073215Z-ec2-launch-path-requests-that-aws-refuses-are.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 7909e9ee003e5e76a1218050976e481c6d9394f8

# ec2 RunInstances answers DryRunOperation before resolving the request's security groups

> _Note: this issue was identified against the code base at commit `7909e9ee003e5e76a1218050976e481c6d9394f8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
Cause 1 of 1 - RunInstances with DryRun set and a request that cannot succeed (fixture ec2-asgeni-traj-run-instances-ni-device-index-and-placement, step task#10; the same cluster covers five more steps across ec2-asgeni-traj-run-instances-ni-param-conflicts, ec2-run-instances-placement-zone-subnet-zone-mismatch, ec2-run-instances-rejects-burstable-type-in-cluster-placement-group, ec2-trajwire-deb-deb-instance-type-casing-and-absent-ami and ec2-trajwire-deb-deb-security-group-name-passed-with-subnet).

AWS: recorded behavior only for the ordering; the DryRun member itself is modeled on RunInstances. AWS resolves the request before honouring DryRun: a DryRun request whose referenced resources do not exist is refused with the real fault, not with the dry-run acknowledgement. In the recording the request names a security group id that exists in no VPC and AWS answers HTTP 400 with Code InvalidGroup.NotFound and the message fixed text "The security group '<group-id>' does not exist in VPC '<vpc-id>'", the group id taken from the request and the VPC id from the subnet/VPC the launch resolves to. DryRunOperation (HTTP 412, "Request would have succeeded, but DryRun flag is set.") is reserved for the case where the request WOULD have succeeded - that is literally what the sentence asserts.
Emulator: short-circuits on DryRun before resolving the security groups and answers HTTP 412 with Code DryRunOperation and Message 'Request would have succeeded, but DryRun flag is set.' for a request that would in fact have been refused.
Why: DryRun exists so a client can validate a launch without creating anything. A client that uses it as a pre-flight check is told its launch would have succeeded, then gets a hard failure on the real call - the exact outcome DryRun is meant to prevent. It also inverts the status class (412 success-acknowledgement instead of 400 refusal), so retry/abort logic branches the wrong way.
Fix: the RunInstances handler's request pipeline - run resource resolution and validation first and only emit DryRunOperation when every check has passed; the DryRun short-circuit must be the last gate, not the first.
Traces: ec2-asgeni-traj-run-instances-ni-device-index-and-placement#task#10 and the five further steps listed above.

The open issue 20261123T135115Z-ec2-launch-path-dryrun-precedence-and-network-interface.md names DryRun precedence in its title but does not carry this cluster's replay key (the replay reports owned_by empty for it), so it does not cover this divergence.

## Evidence
Replay cluster (simparity-wire-aws-v1), verdict mismatch, owned_by empty, stub_path empty, affected_count 6:
  status: expected 400, got 412
  $.Response.Errors.Error.Code: expected 'InvalidGroup.NotFound', got 'DryRunOperation'
  $.Response.Errors.Error.Message: expected "The security group 'sg-01eeee4696a5c0ace' does not exist in VPC 'vpc-00000000000000089'", got 'Request would have succeeded, but DryRun flag is set.'

The recorded message's fixed text is "The security group '" ... "' does not exist in VPC '" ... "'"; the group id and VPC id are values from the request and from the emulator's own state, not part of the requirement. The emulator's 412 body is the DryRun acknowledgement sentence verbatim, which is only correct when no check failed.

## Steps to Reproduce
1. git clone the project and boot the emulator built from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Re-replay ec2-asgeni-traj-run-instances-ni-device-index-and-placement#task#10: a RunInstances call carrying DryRun=true together with a SecurityGroupId that names no security group.
4. Observe HTTP 412 / DryRunOperation instead of HTTP 400 / InvalidGroup.NotFound with the "does not exist in VPC" message.
