Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-create-vpc-encryption-control-egress-only-igw-exclusion-outside-enum
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-create-vpc-encryption-control-egress-only-igw-exclusion-outside-enum ec2-create-vpc-encryption-control-lambda-exclusion-outside-enum ec2-create-vpc-encryption-control-lattice-exclusion-outside-enum ec2-create-vpc-encryption-exclusion-outside-enum ec2-create-vpc-encryption-control-exclusion-outside-enum ec2-create-vpc-encryption-global-accelerator-exclusion-enum ec2-modify-encryption-control-egress-only-exclusion-enum ec2-modify-vpc-encryption-control-vgw-exclusion-enum-refused ec2-vpc-encryption-control-exclusion-state-enum ec2-vpc-encryption-control-global-accelerator-exclusion-outside-enum-rejected ec2-vpc-encryption-control-lambda-exclusion-outside-enable-disable-refused ec2-vpc-encryption-control-exclusion-enum ec2-vpc-encryption-control-peering-exclusion-enum
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateVpc|4xx->5xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateVpc|4xx->5xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateVpc|4xx->5xx|status
Issue-Key: ec2|CreateVpc|2xx->5xx|$.CreateVpcResponse
Issue-Key: ec2|CreateVpc|2xx->5xx|status
Issue-Key: ec2|ModifyVpcEncryptionControl|2xx->2xx|$.ModifyVpcEncryptionControlResponse.vpcEncryptionControl.stateMessage
Issue-Key: ec2|DescribeVpcEncryptionControls|2xx->2xx|$.DescribeVpcEncryptionControlsResponse.vpcEncryptionControlSet.item.stateMessage
Issue-Key: ec2|CreateVpcEncryptionControl|2xx->2xx|$.CreateVpcEncryptionControlResponse.vpcEncryptionControl.stateMessage
Issue-Key: ec2|CreateVpcEncryptionControl|2xx->2xx|$.CreateVpcEncryptionControlResponse.vpcEncryptionControl.vpcEncryptionControlId
Issue-Key: ec2|ModifyVpcEncryptionControl|2xx->2xx|$.ModifyVpcEncryptionControlResponse.vpcEncryptionControl.vpcEncryptionControlId
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b86b83ec27debed2fb097e8c76de0ff620d743b5

# ec2 VPC encryption control is a scaffold on CreateVpc and never reports stateMessage

> _Note: this issue was identified against the code base at commit `b86b83ec27debed2fb097e8c76de0ff620d743b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVpc

## Description
7 causes. CreateVpc carrying a VpcEncryptionControl configuration answers 501 'NotImplemented' with the message 'operation CreateVpc with a VPC encryption control configuration is scaffolded but not implemented in this emulator', and every encryption-control response omits stateMessage. Note the 501 clusters carry NO stub_path, so they are not covered by a scaffold-stub issue.

Cause 1 of 7: CreateVpc dry run with an encryption-control configuration.
  AWS: 412 DryRunOperation, 'Request would have succeeded, but DryRun flag is set.'
  Emulator: 501 NotImplemented with the scaffold message.
  Why: no client can probe the call, and 501 is not a modelled EC2 outcome.
  Fix: implement VpcEncryptionControl in the CreateVpc handler.
  Traces: ec2-create-vpc-encryption-control-egress-only-igw-exclusion-outside-enum#task#2

Cause 2 of 7: CreateVpc exclusions enabled in monitor mode.
  AWS: 400 InvalidParameterValue, 'Exclusions cannot be enabled in monitor mode.'
  Emulator: 501 NotImplemented with the scaffold message.
  Why: the documented refusal of an illegal combination never happens.
  Fix: that rule in the CreateVpc handler.
  Traces: ec2-create-vpc-encryption-control-exclusion-outside-enum#task#3

Cause 3 of 7: CreateVpc with a legal encryption-control configuration.
  AWS: 200 with vpc.encryptionControl {vpcId, vpcEncryptionControlId, mode: 'monitor', state: 'available', stateMessage: 'succeeded'}.
  Emulator: 501, no CreateVpcResponse — the VPC is never created.
  Fix: as cause 1.
  Traces: ec2-create-vpc-encryption-control-exclusion-outside-enum#task#4

Cause 4 of 7: ModifyVpcEncryptionControl omits stateMessage.
  AWS: 200 with vpcEncryptionControl.stateMessage = 'succeeded' (fixed text for a completed modification).
  Emulator: the member is absent.
  Why: a client waiting for the control to settle has nothing to read.
  Fix: the encryption-control state record and ModifyVpcEncryptionControl serializer.
  Traces: ec2-modify-encryption-control-egress-only-exclusion-enum#task#7

Cause 5 of 7: DescribeVpcEncryptionControls omits stateMessage.
  AWS: vpcEncryptionControlSet.item.stateMessage = 'succeeded'.  Emulator: absent.
  Fix: as cause 4, in the Describe serializer.
  Traces: ec2-modify-encryption-control-egress-only-exclusion-enum#task#8

Cause 6 of 7: CreateVpcEncryptionControl omits stateMessage.
  AWS: 200 with vpcEncryptionControl.stateMessage = 'creating' on the create.
  Emulator: absent.
  Fix: CreateVpcEncryptionControl handler/serializer.
  Traces: ec2-modify-vpc-encryption-control-vgw-exclusion-enum-refused#setup#2

Cause 7 of 7: ModifyVpcEncryptionControl omits stateMessage on the peering-exclusion path.
  AWS: stateMessage = 'succeeded'.  Emulator: absent.
  Fix: as cause 4.
  Traces: ec2-vpc-encryption-control-peering-exclusion-enum#task#7

## Evidence
Replay of simparity-wire-aws-v1 (ec2, 7 mismatch clusters). Representative: fixture ec2-create-vpc-encryption-control-egress-only-igw-exclusion-outside-enum step task#2 — expected 412 / 'DryRunOperation' / 'Request would have succeeded, but DryRun flag is set.'; actual 501 / 'NotImplemented' / 'operation CreateVpc with a VPC encryption control configuration is scaffolded but not implemented in this emulator'. stateMessage clusters: expected 'succeeded' (or 'creating' on create), actual None.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. CreateVpc with a VpcEncryptionControl block (with and without DryRun) and observe 501; CreateVpcEncryptionControl/ModifyVpcEncryptionControl/DescribeVpcEncryptionControls and observe stateMessage missing.
