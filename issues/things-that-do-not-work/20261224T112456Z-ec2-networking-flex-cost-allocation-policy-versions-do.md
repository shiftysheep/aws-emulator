Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-flex-cost-allocation-policy-versions-follow-document-changes
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-flex-cost-allocation-policy-versions-follow-document-changes ec2-networking-flex-cost-allocation-cidr-label-pattern
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|GetNetworkingFlexCostAllocationPolicyVersions|2xx->2xx|$.GetNetworkingFlexCostAllocationPolicyVersionsResponse.fcaPolicyVersions.item.description
Issue-Key: ec2|GetNetworkingFlexCostAllocationPolicyVersions|2xx->2xx|$.GetNetworkingFlexCostAllocationPolicyVersionsResponse.fcaPolicyVersions
Issue-Key: ec2|GetNetworkingFlexCostAllocationPolicyVersions|4xx->2xx|$.Response
Issue-Key: ec2|GetNetworkingFlexCostAllocationPolicyVersions|4xx->2xx|status
Issue-Key: ec2|CreateNetworkingFlexCostAllocationPolicy|2xx->2xx|$.CreateNetworkingFlexCostAllocationPolicyResponse.createdAt
Issue-Key: ec2|CreateNetworkingFlexCostAllocationPolicy|2xx->2xx|$.CreateNetworkingFlexCostAllocationPolicyResponse.expectedEffectiveAt
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 8e2d8e30b540b02247b46c706613b151a1563434

# EC2 networking flex cost allocation policy versions do not track document updates

> _Note: this issue was identified against the code base at commit `8e2d8e30b540b02247b46c706613b151a1563434`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetNetworkingFlexCostAllocationPolicyVersions

## Description
The networking flex cost allocation policy resource does not version itself: an update to the policy is not reflected back, the version set it serves is wrong or empty, a deleted policy is still readable, and the timestamps it mints are not in AWS's timestamp shape. Four causes, all in the flex-cost-allocation-policy state and its serializer.

Cause 1 of 4: the policy's updated description is not reflected in the version set.
AWS: Smithy: GetNetworkingFlexCostAllocationPolicyVersions output FcaPolicyVersions -> FlexCostAllocationPolicyVersionSet of FlexCostAllocationPolicyVersion, whose member Description (xmlName 'description') is documented as 'The description of this version of the policy.' After the policy's description is modified, the version set reports the NEW description for the current version; the recording shows the renamed description being read back.
Emulator: keeps serving the pre-update description - the version row still carries the description the policy was created with, so the modify never reached the stored version.
Why: a client that renames a policy and then reads its versions to confirm the change sees the stale text and concludes the update was lost; any reconciliation loop built on read-after-write diverges.
Fix: the flex-cost-allocation-policy state - have the modify path write a new/updated version row rather than only mutating a top-level field that the version projection does not read.
Traces: ec2-flex-cost-allocation-policy-versions-follow-document-changes#task#6.

Cause 2 of 4: after a policy-document change the version set comes back empty.
AWS: Smithy: FcaPolicyVersions is a list of FlexCostAllocationPolicyVersion with members fcaPolicyId, version (range min 1), networkResourceType, instanceFcaPolicyDocument, showBackEnabled, description, createdAt, expectedEffectiveAt. After the policy document is changed, AWS reports a version row for the new version (version '2' in the recording) carrying the changed instanceFcaPolicyDocument, the current description and the policy's networkResourceType; version numbers increment from 1.
Emulator: returns an empty fcaPolicyVersions element (type_mismatch: the whole list is '' instead of a version item), i.e. no version at all is recorded for the changed document.
Why: the API's entire purpose - enumerating the versions of a cost-allocation policy and the document each version carries - returns nothing, so a client cannot tell which document is in effect or roll back to a prior version.
Fix: the flex-cost-allocation-policy state - append a version row on every document change (incrementing the version number) and serialize the list in the GetNetworkingFlexCostAllocationPolicyVersions handler.
Traces: ec2-flex-cost-allocation-policy-versions-follow-document-changes#task#7 (2 steps; also task#8).

Cause 3 of 4: a deleted policy is still served instead of being refused as not found.
AWS: recorded behavior only - the operation declares no modeled errors in the Smithy model; the EC2 query fault is carried in Response.Errors.Error. After the policy is deleted, AWS refuses the read with HTTP 400, Code 'InvalidFlexCostAllocationPolicyID.NotFound', Message "The flex-cost-allocation-policy ID 'fcap-08d4eae0a0e6c9d8a' does not exist". Fixed text: "The flex-cost-allocation-policy ID '", "' does not exist"; the variable part is the FcaPolicyId from the request (an id matching the modeled pattern ^fcap-[a-f0-9]{17}$), not the recorded literal.
Emulator: answers HTTP 200 with a body and no Response/Errors element at all - the deleted policy is still readable.
Why: delete is not observable; a client cannot confirm teardown, and a stale policy id keeps resolving, so cleanup logic and not-found error handling never trigger.
Fix: the GetNetworkingFlexCostAllocationPolicyVersions handler - look the id up in state and raise InvalidFlexCostAllocationPolicyID.NotFound when the policy is absent or deleted.
Traces: ec2-flex-cost-allocation-policy-versions-follow-document-changes#task#11.

Cause 4 of 4: CreatedAt/ExpectedEffectiveAt are serialized outside AWS's timestamp shape.
AWS: Smithy: CreateNetworkingFlexCostAllocationPolicy output CreatedAt and ExpectedEffectiveAt both target com.amazonaws.ec2#DateTime (type timestamp), which the EC2 query protocol renders as ISO-8601 UTC with at most millisecond precision (YYYY-MM-DDTHH:MM:SS.sssZ / YYYY-MM-DDTHH:MM:SSZ). The recorded step asserts the SHAPE of these fields, not their value.
Emulator: emits six-digit sub-second precision (microseconds) - the shape check fails on both members, and ExpectedEffectiveAt is minted as CreatedAt plus a fixed half-second rather than as an effective-at instant.
Why: clients and SDK date parsers that accept AWS's millisecond ISO-8601 timestamp shape mis-parse or reject a microsecond timestamp, and the half-second offset makes ExpectedEffectiveAt meaningless as 'when this version applies to network traffic'. (The divergence is in the timestamp FORMAT, not in any single run's clock value.)
Fix: the CreateNetworkingFlexCostAllocationPolicy serializer - render DateTime members with AWS's ISO-8601 millisecond precision, and derive ExpectedEffectiveAt from the policy's effective time rather than a fixed offset.
Traces: ec2-networking-flex-cost-allocation-cidr-label-pattern#task#3.

## Evidence
Cause 1 - fixture ec2-flex-cost-allocation-policy-versions-follow-document-changes step task#6: $.GetNetworkingFlexCostAllocationPolicyVersionsResponse.fcaPolicyVersions.item.description expected the renamed description, got the original one (HTTP 200 both).
Cause 2 - same fixture step task#7: $...fcaPolicyVersions expected an item with version '2', the changed instanceFcaPolicyDocument, description and networkResourceType 'ec2'; got '' (empty list). 2 steps in cluster (task#7, task#8).
Cause 3 - same fixture step task#11: expected HTTP 400 with $.Response.Errors.Error.Code 'InvalidFlexCostAllocationPolicyID.NotFound' and Message "The flex-cost-allocation-policy ID '<fcap-id>' does not exist"; got HTTP 200 with no $.Response element.
Cause 4 - fixture ec2-networking-flex-cost-allocation-cidr-label-pattern step task#3: $.CreateNetworkingFlexCostAllocationPolicyResponse.createdAt and .expectedEffectiveAt failed the shape assertion; emulator emitted microsecond-precision values ('...T11:12:32.644685Z' and '...T11:12:33.144685Z', exactly 500 ms apart).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Causes 1-3: replay fixture ec2-flex-cost-allocation-policy-versions-follow-document-changes - create a flex cost allocation policy, modify its description (step task#6), change its policy document and read the versions (task#7/task#8), then delete it and read the versions again (task#11).
3. Cause 4: replay fixture ec2-networking-flex-cost-allocation-cidr-label-pattern step task#3 - CreateNetworkingFlexCostAllocationPolicy and inspect createdAt/expectedEffectiveAt.
4. Compare the fcaPolicyVersions list, the not-found refusal and the timestamp format against the recorded responses.
