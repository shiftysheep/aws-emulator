Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-create-vpc-encryption-control-exclusion-outside-enum
Issue-Step: task#4
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-create-vpc-encryption-control-exclusion-outside-enum ec2-modify-vpc-encryption-control-vgw-exclusion-enum-refused ec2-vpc-encryption-control-exclusion-enum
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateVpc|2xx->2xx|$.CreateVpcResponse.vpc.encryptionControl.vpcEncryptionControlId
Issue-Key: ec2|CreateVpcEncryptionControl|2xx->2xx|$.CreateVpcEncryptionControlResponse.vpcEncryptionControl.vpcEncryptionControlId
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 62c91f1366a03d602b7b1a8c3e830cca4e175faf

# ec2 mints vpcEncryptionControlId from a zero-padded global counter, not AWS's identifier shape (2 causes)

> _Note: this issue was identified against the code base at commit `62c91f1366a03d602b7b1a8c3e830cca4e175faf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVpc

## Description
Two net-new causes, one root fault: the VPC-encryption-control identifier the emulator mints does not satisfy the shape AWS mints for that id, so every response that carries the id fails its shape assertion. A fixer must close BOTH before submitting.

Cause 1 of 2: CreateVpc's inline encryptionControl block carries a counter-derived vpcEncryptionControlId.
AWS: Smithy: CreateVpc -> CreateVpcResult.Vpc (xmlName vpc) -> Vpc.encryptionControl -> VpcEncryptionControl.vpcEncryptionControlId. The model types the id as a plain string, so the format is recorded behavior only: AWS mints 'vec-' followed by a 17-character lowercase hexadecimal suffix drawn independently per resource, so two ids minted in the same account share no common prefix. The fixture asserts the id's SHAPE, not its value.
Emulator: HTTP 200 (status matches) but the id is 'vec-0000002cf318d02c9' - a zero-padded rendering of a process-global monotonic counter. Successive ids differ only in their last few characters and every id in a run carries the same leading run of zeros and the same high-order digits, so the value does not satisfy the asserted shape.
Why: clients and tests treat these ids as opaque but shape-checked tokens; a counter-derived id is also predictable and collides across replays of the same fixture, and any consumer that validates the id against AWS's published format rejects it. The same counter is already reported for other EC2 ids (see 20261228T131535Z-cloudformation-ec2-redshift-an-ec2-minted-subnet-id.md, which covers subnet ids only), so the minting helper, not this operation, is the fault.
Fix: the shared EC2 identifier-minting helper used by the VPC-encryption-control state - mint the 17-character suffix as independent hex per resource rather than formatting a global counter, and have CreateVpc's serializer emit that id.
Traces: ec2-create-vpc-encryption-control-exclusion-outside-enum#task#4.

Cause 2 of 2: CreateVpcEncryptionControl returns the same counter-derived id on its own response.
AWS: Smithy: CreateVpcEncryptionControl.VpcId (required) -> CreateVpcEncryptionControlResult.VpcEncryptionControl (xmlName vpcEncryptionControl) -> vpcEncryptionControlId; recorded behavior only for the format, as above - 'vec-' plus an independently drawn 17-character lowercase hex suffix.
Emulator: HTTP 200 with 'vec-0000002cf31b053b2' - the same zero-padded global-counter rendering, failing the same shape assertion on the direct create path as well as the inline CreateVpc path.
Why: same as cause 1; this is the path that mints the id, so it is where the shape is first observable.
Fix: the same shared EC2 identifier-minting helper, exercised through CreateVpcEncryptionControl's state write.
Traces: ec2-modify-vpc-encryption-control-vgw-exclusion-enum-refused#setup#2 (2 steps in the cluster, with ec2-vpc-encryption-control-exclusion-enum#setup#2).

Related open issue that does NOT cover these: 20261229T034022Z-ec2-response-state-vpc-encryption-control-tags-dropped.md concerns the tags on a VPC encryption control, not its id; neither of these steps is owned by an open issue.

## Evidence
Cause 1 - ec2-create-vpc-encryption-control-exclusion-outside-enum#task#4 (CreateVpc): $.CreateVpcResponse.vpc.encryptionControl.vpcEncryptionControlId - expected a shape-asserted id ('<shaped-not-asserted>'), actual 'vec-0000002cf318d02c9' (status 200 both sides).
Cause 2 - ec2-modify-vpc-encryption-control-vgw-exclusion-enum-refused#setup#2 (CreateVpcEncryptionControl): $.CreateVpcEncryptionControlResponse.vpcEncryptionControl.vpcEncryptionControlId - expected a shape-asserted id ('<shaped-not-asserted>'), actual 'vec-0000002cf31b053b2' (status 200 both sides). 2 affected steps, with ec2-vpc-encryption-control-exclusion-enum#setup#2.
Both actual ids share the leading run 'vec-0000002cf3', which is the signature of a single process-global counter rather than per-resource random hex.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Inspect fixture ec2-create-vpc-encryption-control-exclusion-outside-enum at step task#4 and fixture ec2-modify-vpc-encryption-control-vgw-exclusion-enum-refused at step setup#2.
4. Both responses carry a vpcEncryptionControlId of the form 'vec-0000002cf3XXXXX', which fails the recorded id-shape assertion.
