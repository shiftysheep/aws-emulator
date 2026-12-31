Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-create-image-copy-and-usage-report
Issue-Step: task#8
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-create-image-copy-and-usage-report ec2-image-usage-report-client-token-replay-returns-one-report ec2-ipam-consolidated-delete-and-deprovision-lifecycle ec2-vpc-encryption-control-peering-exclusion-enum
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateImageUsageReport|2xx->2xx|$.CreateImageUsageReportResponse.reportId
Issue-Key: ec2|CreateIpamExternalResourceVerificationToken|2xx->2xx|$.CreateIpamExternalResourceVerificationTokenResponse.ipamExternalResourceVerificationToken.tokenName
Issue-Key: ec2|ModifyVpcEncryptionControl|2xx->2xx|$.ModifyVpcEncryptionControlResponse.vpcEncryptionControl.vpcEncryptionControlId
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: df6de625cdc635798664fd41bfae7616720a3d60

# EC2 mints reportId, tokenName and vpcEncryptionControlId from a global counter

> _Note: this issue was identified against the code base at commit `df6de625cdc635798664fd41bfae7616720a3d60`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateImageUsageReport

## Description
Three net-new causes, one root fault: three more EC2 response values that AWS draws independently per resource are rendered by the emulator from a single process-global monotonic counter, so each fails the recorded shape assertion on its field. All three answer HTTP 200 (status matches); the divergence is the value's shape. A fixer must close ALL THREE before submitting.

Cause 1 of 3: CreateImageUsageReport.reportId is a counter rendering.
AWS: Smithy: CreateImageUsageReport.ImageId (required) + ResourceTypes (required) -> CreateImageUsageReportResult.ReportId (xmlName reportId, ec2QueryName ReportId) targeting ImageUsageReportId, typed as a plain string with no pattern, so the format is recorded behavior only: AWS mints an 'imgusgrpt-' prefix followed by a suffix drawn independently per report, so two reports minted in one account share no common suffix prefix. The fixture asserts the id's SHAPE, not its literal value ('<shaped-not-asserted>').
Emulator: status 200 with reportId 'imgusgrpt-0000002cf345d2047' — a zero-padded rendering of the process-global counter, whose leading run ('0000002cf3') is identical to the one appearing in unrelated ids minted in the same run. The value does not satisfy the asserted shape.
Why: a client treats a report id as an opaque but format-checked token; a counter-derived id is predictable, is reproduced identically across replays of the same fixture (so two different runs can collide on one id), and is rejected by any consumer that validates the id against AWS's published identifier format before passing it to DescribeImageUsageReportEntries or a tagging call.
Fix: the shared EC2 identifier-minting helper used by the image-usage-report state — draw the suffix independently per resource instead of formatting a global counter, and have CreateImageUsageReport's handler use it.
Traces: ec2-create-image-copy-and-usage-report#task#8 (2 affected steps in the cluster, with ec2-image-usage-report-client-token-replay-returns-one-report#task#6).

Cause 2 of 3: CreateIpamExternalResourceVerificationToken returns the token's identifier shape in tokenName.
AWS: Smithy: CreateIpamExternalResourceVerificationToken.IpamId (required) -> CreateIpamExternalResourceVerificationTokenResult.IpamExternalResourceVerificationToken (xmlName ipamExternalResourceVerificationToken) -> member TokenName (xmlName tokenName, doc 'Token name'), a String distinct from the sibling IpamExternalResourceVerificationTokenId (doc 'The ID of the token') and from TokenValue (doc 'Token value'). The shape doc for the structure states a verification token is 'an Amazon Web Services-generated random value'. The model gives tokenName no pattern, so the format is recorded behavior only: the recording asserts a tokenName shape that is NOT the 'ipam-ext-res-ver-token-<suffix>' identifier shape carried by the id member.
Emulator: status 200 with tokenName 'ipam-ext-res-ver-token-0000002cf32bd8812' — the emulator fills the name member with the token's own identifier form, and that identifier is itself the zero-padded global counter (same '0000002cf3' leading run). Both facts break the assertion: the field carries an id where a name belongs, and the id is counter-derived.
Why: a client that keys on tokenName to distinguish the tokens of one IPAM sees a value that duplicates the id field, so name and id are no longer independent handles; and because the counter is global, the names of tokens created in one run are near-identical, which defeats any test that asserts two tokens are distinguishable by name.
Fix: the CreateIpamExternalResourceVerificationToken handler's state write / response serializer — populate tokenName from an independently generated random value as AWS does, and mint the id itself through the shared identifier helper rather than the counter.
Traces: ec2-ipam-consolidated-delete-and-deprovision-lifecycle#task#16.

Cause 3 of 3: ModifyVpcEncryptionControl echoes a counter-derived vpcEncryptionControlId.
AWS: Smithy: ModifyVpcEncryptionControl.VpcEncryptionControlId (required) -> ModifyVpcEncryptionControlResult.VpcEncryptionControl (xmlName vpcEncryptionControl) -> vpcEncryptionControlId. The model types the id as a plain string, so the format is recorded behavior only: 'vec-' plus a suffix drawn independently per resource, and the modify response must echo the stored id of the control it just updated.
Emulator: status 200 with vpcEncryptionControlId 'vec-0000002cf32bd8812' — the same zero-padded global counter rendering (note the suffix is identical to the IPAM token's in cause 2, which is the signature of one shared counter being read by both paths), and the replay reports the field as a value_mismatch against the recorded id on this response.
Why: the id on the modify path is what a client stores to re-read or delete the control; a counter-derived value is predictable, collides across replays, and is rejected by a consumer validating AWS's identifier format. Because the same counter feeds unrelated resource kinds, two different resources in one run can be told apart only by their prefix.
Fix: the same shared EC2 identifier-minting helper, reached through the VPC-encryption-control state that ModifyVpcEncryptionControl reads and re-serializes.
Traces: ec2-vpc-encryption-control-peering-exclusion-enum#task#7.

Related open issue that does NOT cover these: 20261229T200842Z-ec2-mints-vpcencryptioncontrolid-from-a-zero-padded-global.md reports the same minting fault on CreateVpc's inline encryptionControl block and on CreateVpcEncryptionControl, and its replay keys name only those two steps; ModifyVpcEncryptionControl (cause 3) and both other operations here are outside it, and the replay reports none of these three clusters as owned. 20261228T131535Z-cloudformation-ec2-redshift-an-ec2-minted-subnet-id.md covers subnet ids only. The common fix is the shared minting helper named in each cause.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. All three steps answered HTTP 200 on both sides; each divergence is a value_mismatch on an id/name field whose shape the fixture asserts.

Cause 1 — ec2-create-image-copy-and-usage-report#task#8 (CreateImageUsageReport): $.CreateImageUsageReportResponse.reportId: value_mismatch (expected '<shaped-not-asserted>', got 'imgusgrpt-0000002cf345d2047'). 2 affected steps, with ec2-image-usage-report-client-token-replay-returns-one-report#task#6.

Cause 2 — ec2-ipam-consolidated-delete-and-deprovision-lifecycle#task#16 (CreateIpamExternalResourceVerificationToken): $.CreateIpamExternalResourceVerificationTokenResponse.ipamExternalResourceVerificationToken.tokenName: value_mismatch (expected '<shaped-not-asserted>', got 'ipam-ext-res-ver-token-0000002cf32bd8812') — the token's identifier form in the name member.

Cause 3 — ec2-vpc-encryption-control-peering-exclusion-enum#task#7 (ModifyVpcEncryptionControl): $.ModifyVpcEncryptionControlResponse.vpcEncryptionControl.vpcEncryptionControlId: value_mismatch against the recorded id, actual 'vec-0000002cf32bd8812'.

Cross-cause evidence that one counter is the source: the three actual values share the leading suffix run '0000002cf3', and causes 2 and 3 carry the byte-identical suffix '0000002cf32bd8812' under two different prefixes for two unrelated resources. The literal suffixes quoted are per-run values, not requirements; the requirement is that each suffix is drawn independently per resource and that tokenName is a name rather than the token's id.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Inspect fixture ec2-create-image-copy-and-usage-report at step task#8: CreateImageUsageReport answers 200 with reportId 'imgusgrpt-' + a zero-padded counter, failing the recorded id-shape assertion.
4. Inspect fixture ec2-ipam-consolidated-delete-and-deprovision-lifecycle at step task#16: the created token's tokenName is the token's 'ipam-ext-res-ver-token-<counter>' identifier form instead of an independently generated name.
5. Inspect fixture ec2-vpc-encryption-control-peering-exclusion-enum at step task#7: ModifyVpcEncryptionControl echoes vpcEncryptionControlId 'vec-' + the same counter suffix seen at step 4 of this list, showing both paths read one process-global counter.
