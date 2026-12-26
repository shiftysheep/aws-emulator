Issue-Source: trace-sweep-divergence
Issue-Trace: group-attribute-and-configuration-refusals
Issue-Step: task#18
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: group-attribute-and-configuration-refusals resource-groups-create-group-owner-length-bound
Issue-Shape-Id: com.amazonaws.resourcegroups#Ardi
Issue-Key: resource-groups|GetGroupConfiguration|2xx->2xx|$.GroupConfiguration.Status
Issue-Key: resource-groups|GroupResources|2xx->2xx|$.Failed[*]
Issue-Key: resource-groups|GroupResources|2xx->2xx|$.Succeeded[*]
Issue-Key: resource-groups|GetGroup|2xx->2xx|$.Group.Owner
Issue-Finder-Service: com.amazonaws.resourcegroups#Ardi
Issue-Trace-Services: com.amazonaws.resourcegroups#Ardi
Issue-Commit: 3b5ad3b2be0de82b82e8ff0def738be8d3dfb07d

# resource-groups misreports configuration status, GroupResources failures and group attributes in successful responses

> _Note: this issue was identified against the code base at commit `3b5ad3b2be0de82b82e8ff0def738be8d3dfb07d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetGroupConfiguration

## Description
Three net-new root causes in 200-status response bodies: the status and shape are right but the values describe a different state than AWS's. All three must be closed before submitting.

Cause 1 of 3 - a completed configuration update is still reported as in progress.
AWS: Smithy - GroupConfiguration.Status targets the GroupConfigurationStatus enum with values UPDATING, UPDATE_COMPLETE and UPDATE_FAILED, documented as 'the current status of an attempt to update the group configuration', and ProposedConfiguration is 'the new configuration that is in the process of being applied'. Once an accepted PutGroupConfiguration has been applied, a following GetGroupConfiguration reports Status 'UPDATE_COMPLETE' with the applied items under Configuration.
Emulator: GetGroupConfiguration answers 200 with GroupConfiguration.Status 'UPDATING' - the configuration never advances out of the in-progress state.
Why: any client that polls the status for UPDATE_COMPLETE before using the group (the normal pattern, since PutGroupConfiguration is a 202/async operation) waits forever or times out, and a UPDATE_FAILED/UPDATE_COMPLETE branch is never taken.
Fix: the resource-groups configuration state - PutGroupConfiguration must settle the group's configuration (move ProposedConfiguration into Configuration and set Status to UPDATE_COMPLETE) rather than leaving it pinned at UPDATING.
Traces: group-attribute-and-configuration-refusals#task#18.

Cause 2 of 3 - GroupResources reports a resource AWS rejects as successfully grouped.
AWS: Smithy - GroupResourcesOutput carries Succeeded (ResourceArnList), Failed (list of FailedResource{ResourceArn, ErrorMessage, ErrorCode}) and Pending. A resource ARN that is not a valid member for the group's configuration is reported per-resource rather than as a request-level error: HTTP 200, Succeeded empty, and one Failed entry whose ResourceArn echoes the request's ARN, ErrorCode is 'ResourceGroupsValidationException' and ErrorMessage is "Capacity Reservation ARN '<arn>' is not valid" - fixed text around the ARN, which is the variable part taken verbatim from the request.
Emulator: HTTP 200 with the ARN in Succeeded[0] and Failed absent - the invalid resource is reported as grouped.
Why: a client that checks Failed to decide which resources to retry or report sees a clean success and believes a resource is in the group that AWS never admitted; subsequent membership reads then disagree with the grouping call.
Fix: GroupResources' handler in resource-groups - validate each requested ARN against the group's configuration/type and route the rejects into Failed (with the ResourceGroupsValidationException code and AWS's message) instead of Succeeded.
Traces: group-attribute-and-configuration-refusals#task#20.

Cause 3 of 3 - GetGroup reports an Owner on a group that AWS reports without one.
AWS: Smithy - Group declares Criticality, Owner, DisplayName and ApplicationTag, and Owner/DisplayName/ApplicationTag are documented as application-group members ('this tag is only supported for application groups'). For a group that is not an application group, AWS's GetGroup answers 200 with Group carrying no Owner member at all, even when a create request mentioned one.
Emulator: GetGroup answers 200 with Group.Owner set to the value supplied at create time.
Why: a client reading the group's owner identity gets a value AWS does not report, so ownership/attribution logic keyed on Group.Owner behaves differently against the emulator than against AWS, and the absence that signals 'not an application group' is lost.
Fix: the resource-groups state and GetGroup's response serializer - do not persist or emit the application-group attributes for groups that cannot carry them (this pairs with the refusal gap filed in the input-validation issue, where the create that supplied the member should itself have been refused or had it dropped).
Traces: resource-groups-create-group-owner-length-bound#task#5.

## Evidence
Wire replay of simparity-wire-aws-v1; all three clusters are 200 == 200 with body divergences.

Cause 1 - group-attribute-and-configuration-refusals#task#18 (GetGroupConfiguration): $.GroupConfiguration.Status expected 'UPDATE_COMPLETE', got 'UPDATING'.

Cause 2 - group-attribute-and-configuration-refusals#task#20 (GroupResources): $.Succeeded[0] unexpected (the capacity-reservation ARN from the request), and $.Failed[0] missing - expected {'ResourceArn': <the request's ARN>, 'ErrorMessage': "Capacity Reservation ARN '<that ARN>' is not valid", 'ErrorCode': 'ResourceGroupsValidationException'}.

Cause 3 - resource-groups-create-group-owner-length-bound#task#5 (GetGroup): $.Group.Owner unexpectedly present - expected the member to be absent, got the 300-character owner string supplied at create time.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay simparity-wire-aws-v1.
2. Cause 1: PutGroupConfiguration a valid configuration on an existing group, then POST /get-group-configuration. Emulator reports Status 'UPDATING' indefinitely; AWS reports 'UPDATE_COMPLETE' with the items under Configuration. Replay group-attribute-and-configuration-refusals#task#18.
3. Cause 2: POST /group-resources (GroupResources) for that group with a capacity-reservation ARN that is not valid for its configuration. Emulator returns it in Succeeded with no Failed; AWS returns Succeeded empty and one Failed entry with ErrorCode 'ResourceGroupsValidationException' and message "Capacity Reservation ARN '<arn>' is not valid". Replay group-attribute-and-configuration-refusals#task#20.
4. Cause 3: create a tag-query group whose request names an Owner, then POST /get-group. Emulator's Group carries Owner; AWS's does not. Replay resource-groups-create-group-owner-length-bound#task#5.
