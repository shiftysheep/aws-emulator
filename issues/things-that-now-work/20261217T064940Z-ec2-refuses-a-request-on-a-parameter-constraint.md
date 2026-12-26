Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-create-mac-sip-task-instance-id-checked-before-exception-value
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-create-mac-sip-task-instance-id-checked-before-exception-value ec2-create-vpn-concentrator-transit-gateway-checked-before-type ec2-disable-instance-sql-ha-standby-detections-instance-id-count ec2-modify-instance-cpu-options-unknown-instance-answered-before-nested-virtualization-value ec2-transit-gateway-attachment-nat-lookup-precedes-enum-validation
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateMacSystemIntegrityProtectionModificationTask|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateMacSystemIntegrityProtectionModificationTask|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateVpnConcentrator|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateVpnConcentrator|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DisableInstanceSqlHaStandbyDetections|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DisableInstanceSqlHaStandbyDetections|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ModifyInstanceCpuOptions|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ModifyInstanceCpuOptions|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ModifyTransitGatewayAttachmentNatConfiguration|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ModifyTransitGatewayAttachmentNatConfiguration|4xx->4xx|$.Response.Errors.Error.Message
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# ec2 refuses a request on a parameter constraint before resolving the resource id it names

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMacSystemIntegrityProtectionModificationTask

## Description
5 causes, one fault: when a request names a resource that does not exist AND carries an invalid parameter value, EC2 answers the resource lookup first (an InvalidXxxID.NotFound code naming the id), while the emulator answers the Smithy constraint violation first ('ValidationError' + the generic "1 validation error detected: ..." sentence). The id-resolution step never runs, so the NotFound a client depends on is never served.

Smithy: the id members are modelled and required (e.g. ModifyInstanceCpuOptions.InstanceId -> InstanceId, required), but the operations declare errors: [] -- the NotFound codes and their wording are recorded behavior only, taken from each fixture's recorded response. AWS's message template for this class is "The <resource-kind> ID '<id>' does not exist": fixed text "The ", " ID '", "' does not exist", with the hyphenated resource kind and the id from the request interpolated.

Cause 1 of 5: CreateMacSystemIntegrityProtectionModificationTask naming an absent instance with MacSystemIntegrityProtectionConfiguration.DebuggingRestrictions='partial'. AWS: 400, 'InvalidInstanceID.NotFound', "The instance ID 'i-0a1b2c3d4e5f60718' does not exist". Emulator: 400, 'ValidationError', "... 'macSystemIntegrityProtectionConfiguration.debuggingRestrictions' ... enum value set: [enabled, disabled]". Traces: ec2-create-mac-sip-task-instance-id-checked-before-exception-value#task#1 (cluster of 2).

Cause 2 of 5: CreateVpnConcentrator naming an absent transit gateway with Type='ipsec.2'. AWS: 400, 'InvalidTransitGatewayID.NotFound', "The transit-gateway ID 'tgw-00000000000000000' does not exist". Emulator: 'ValidationError' on 'type'. Traces: ec2-create-vpn-concentrator-transit-gateway-checked-before-type#task#1 (cluster of 4).

Cause 3 of 5: DisableInstanceSqlHaStandbyDetections with 31 instance ids (one over the 30-entry list limit) naming an absent instance. AWS resolves the ids first: 400, 'InvalidInstanceID.NotFound', "The instance ID 'i-0a1b2c3d4e5f60718' does not exist". Emulator: 'ValidationError', "Value '31 items' at 'instanceIds' failed to satisfy constraint: Member must have length less than or equal to 30". Traces: ec2-disable-instance-sql-ha-standby-detections-instance-id-count#task#2.

Cause 4 of 5: ModifyInstanceCpuOptions naming an absent instance with NestedVirtualization='on'. AWS: 400, 'InvalidInstanceID.NotFound', "The instance ID 'i-0f3c9a2b7d61e4058' does not exist". Emulator: 'ValidationError' on 'nestedVirtualization'. Traces: ec2-modify-instance-cpu-options-unknown-instance-answered-before-nested-virtualization-value#task#1.

Cause 5 of 5: ModifyTransitGatewayAttachmentNatConfiguration naming an absent attachment with NatSystemRouteSupport='enabled'. AWS: 400, 'InvalidTransitGatewayAttachmentID.NotFound', "The transit-gateway-attachment ID 'tgw-attach-0123456789abcdef0' does not exist". Emulator: 'ValidationError' on 'natSystemRouteSupport'. Traces: ec2-transit-gateway-attachment-nat-lookup-precedes-enum-validation#task#2.

Why: NotFound is the signal clients use to decide whether a resource must be created, re-resolved or waited for. Under the emulator a stale or wrong id is reported as a parameter-format problem, so reconcilers retry the same absent id forever instead of recreating it; and because the id is never echoed, the caller cannot even tell which id was wrong.

Fix: the per-operation handler ordering in the ec2 crate -- resource resolution for the request's id members must precede the shared Smithy constraint validator, and the NotFound must be rendered with the operation's resource-kind token and the id as sent.

## Evidence
Representative (ec2-create-mac-sip-task-instance-id-checked-before-exception-value#task#1): expected 400 Code 'InvalidInstanceID.NotFound' / Message "The instance ID 'i-0a1b2c3d4e5f60718' does not exist"; actual 400 Code 'ValidationError' / Message "1 validation error detected: Value 'partial' at 'macSystemIntegrityProtectionConfiguration.debuggingRestrictions' failed to satisfy constraint: Member must satisfy enum value set: [enabled, disabled]". The four other clusters diverge the same way with codes InvalidTransitGatewayID.NotFound, InvalidInstanceID.NotFound (twice) and InvalidTransitGatewayAttachmentID.NotFound. Cluster sizes 2, 4, 1, 1, 1.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Fixture ec2-create-mac-sip-task-instance-id-checked-before-exception-value, step task#1: call the operation with an instance id that does not exist and one out-of-enum member.
3. Read $.Response.Errors.Error.Code: it is 'ValidationError' instead of the InvalidXxxID.NotFound the recording carries.
4. Repeat for each fixture#step in trace_ids.
