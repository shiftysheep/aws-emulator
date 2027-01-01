Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.instant-fleet-unknown-override-instance-type-rejected-per-override ec2.launch-template-data-wrapped-in-its-get-output-rejected ec2.associate-application-status-check-unknown-and-deleted-ids-rejected ec2.copy-image-keeps-each-snapshot-encryption-state-on-a-two-snapshot-ami ec2.replace-root-volume-foreign-architecture-image-rejected ec2.replace-root-volume-with-existing-volume-accepts-initialization-rate-and-attaches-it ec2.report-instance-status-with-unlisted-status-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateFleet|InvalidParameterValue
Issue-Key: ec2.launch-template-data-wrapped-in-its-get-output-rejected|_refusal#30|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Key: ec2.associate-application-status-check-unknown-and-deleted-ids-rejected|run#29|AssertionError|assert (code, message) == (
Issue-Key: ec2.copy-image-keeps-each-snapshot-encryption-state-on-a-two-snapshot-ami|run#16|AssertionError|assert snaps[_DATA]["Encrypted"] is True and snaps[_DATA].get("KmsKeyId"), (
Issue-Key: ec2.replace-root-volume-foreign-architecture-image-rejected|run#14|AssertionError|assert message == expected, f"the architecture refusal said {message!r}"
Issue-Key: ec2.replace-root-volume-with-existing-volume-accepts-initialization-rate-and-attaches-it|run#31|AssertionError|assert (code, message) == ("InvalidParameterValue",
Issue-Key: ec2.report-instance-status-with-unlisted-status-rejected|run#19|AssertionError|assert got == want, f"a report with status {status!r} was refused with {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 806c094990d1f283e6b86a26d7b0d5dec326a86c

# ec2: 8 net-new causes — CreateFleet refuses per-override failures request-wide, CreateLaunchTemplate accepts a double-named zone, encrypted snapshots omit KmsKeyId, replace-root-volume and ReportInstanceStatus refusals misworded, and a transit-gateway read chain never settles

> _Note: this issue was identified against the code base at commit `806c094990d1f283e6b86a26d7b0d5dec326a86c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFleet

## Description
Eight net-new root causes in the EC2 emulator, spanning response shape, missing validation, a missing response member, refusal wording and one never-settling read chain. Each is independent and must be closed separately.

Cause 1 of 8: CreateFleet (Type=instant) reports a per-override failure as a request-level error instead of in the 200 response.
AWS: an instant fleet whose only override names a nonexistent instance type answers HTTP 200 with a FleetId, an empty Instances set, and one entry in Errors carrying ErrorCode 'InvalidParameterValue', ErrorMessage "Invalid value '<type>' for InstanceType." and LaunchTemplateAndOverrides naming the launch template and the rejected override. Smithy: CreateFleetResult has FleetId, Errors (CreateFleetErrorsSet, xmlName errorSet) and Instances, and CreateFleet binds no operation errors (errors: []) — per-override failures belong in the 200 body. The fleet exists and later reads back with Type 'instant' and reaches state 'deleted' after DeleteFleets.
Emulator: raises the refusal as the whole call: HTTP 400 ClientError (InvalidParameterValue) "Invalid value 't3.gigantic' for InstanceType." for CreateFleet, so no FleetId is returned and no Errors list exists. (Note it does so even though the DryRun of the same request correctly answers DryRunOperation.)
Why: a client that submits a multi-override instant fleet gets an exception instead of a fleet plus a per-override error report, so it cannot see which override failed, cannot track or delete the fleet, and partial-success fleets are impossible.
Fix: the CreateFleet handler for Type=instant — move per-override validation into the response's Errors member instead of raising a request-level error.
Traces: ec2.instant-fleet-unknown-override-instance-type-rejected-per-override.

Cause 2 of 8: CreateLaunchTemplate accepts LaunchTemplateData.Placement naming the zone twice.
AWS: LaunchTemplateData whose Placement carries both AvailabilityZone and AvailabilityZoneId is refused with HTTP 400, code InvalidParameterCombination and the message "You cannot specify a value for AvailabilityZone and AvailabilityZoneId in the same request. Specify either a AvailabilityZoneId or an AvailabilityZone and try again." (fixed text), and no launch template is created. This is exactly the object GetLaunchTemplateData returns for a running instance, which names the zone by both name and id.
Emulator: creates the template and answers HTTP 200 with a LaunchTemplate (LaunchTemplateId, version 1).
Why: an over-permissive accept — a template that AWS would never store is created, so a caller that round-trips GetLaunchTemplateData into CreateLaunchTemplate succeeds against the emulator and fails against AWS.
Fix: CreateLaunchTemplate's validation of LaunchTemplateData.Placement.
Traces: ec2.launch-template-data-wrapped-in-its-get-output-rejected.

Cause 3 of 8: AssociateApplicationStatusCheck on a deleted check answers the not-found code instead of InvalidParameter.
AWS: associating tags with a check that existed and was deleted is refused with HTTP 400, code InvalidParameter and the message "The ApplicationStatusCheck '<id>' does not exist." (fixed text with the id from the request) — distinct from a never-created id of the same shape, which is refused InvalidApplicationStatusCheckId.NotFound with "The application-status-check ID '<id>' does not exist". Smithy: AssociateApplicationStatusCheck, errors: [].
Emulator: answers the never-created form for the deleted check too: ('InvalidApplicationStatusCheckId.NotFound', "The application-status-check ID 'asc-...' does not exist").
Why: the two refusal classes collapse into one, so a client cannot tell a deleted resource from an id this account never issued.
Fix: AssociateApplicationStatusCheck's id lookup/validation (keep deleted ids distinguishable from unknown ones).
Traces: ec2.associate-application-status-check-unknown-and-deleted-ids-rejected.

Cause 4 of 8: DescribeSnapshots omits KmsKeyId for a snapshot of an encrypted volume.
AWS: a snapshot of a volume created with Encrypted=true completes with Encrypted=true and a KmsKeyId naming the key it is encrypted under (the account's default EBS key when none was named).
Emulator: the completed snapshot reads Encrypted=true but carries no KmsKeyId member at all.
Why: callers that resolve a snapshot's key (to grant it, to copy under the same key, or to assert encryption state before sharing) get nothing, and CopyImage/CopySnapshot flows that carry the source key cannot be driven.
Fix: the snapshot state/serializer — record and emit KmsKeyId for encrypted snapshots in DescribeSnapshots.
Traces: ec2.copy-image-keeps-each-snapshot-encryption-state-on-a-two-snapshot-ami.

Cause 5 of 8: CreateReplaceRootVolumeTask's architecture-mismatch refusal uses the RunInstances wording.
AWS: replacing a running x86_64 instance's root volume from an arm64 image is refused with HTTP 400, code InvalidParameterValue and the message "The target ami architecture [<ami architecture>] is not the same as that of the source instance [<instance architecture>]." — fixed text with the two architectures taken from the AMI and the instance; no task is started. Smithy: CreateReplaceRootVolumeTask.ImageId -> ImageId, errors: [].
Emulator: the code is right but the message is the launch-time wording "The architecture 'x86_64' of the specified instance type does not match the architecture 'arm64' of the specified AMI. Specify an instance type and an AMI that have matching architectures, and try again. You can use 'describe-instance-types' or 'describe-images' to discover the architecture of the instance type or AMI."
Why: the refusal names instance *type* vs AMI, not the source instance, so operators are pointed at the wrong request member.
Fix: CreateReplaceRootVolumeTask's architecture validation message.
Traces: ec2.replace-root-volume-foreign-architecture-image-rejected.

Cause 6 of 8: CreateReplaceRootVolumeTask's VolumeInitializationRate out-of-range refusal is misworded.
AWS: a VolumeInitializationRate above the allowed maximum is refused with HTTP 400, code InvalidParameterValue and the message "The value specified for VolumeInitializationRate is not in the allowed range." (fixed text, no variable part). Smithy: CreateReplaceRootVolumeTask.VolumeInitializationRate -> Long (no range trait in the model, so the bound is enforced by the service).
Emulator: code InvalidParameterValue with "Invalid value '301' for volumeInitializationRate. The volume initialization rate is between 100 and 300 MiB/s".
Why: the message echoes the rejected value and the bounds where AWS returns fixed text, so message-matching clients diverge.
Fix: CreateReplaceRootVolumeTask's VolumeInitializationRate validation message.
Traces: ec2.replace-root-volume-with-existing-volume-accepts-initialization-rate-and-attaches-it.

Cause 7 of 8: ReportInstanceStatus refuses a status outside the enum with the wrong message.
AWS: a Status value other than ok/impaired is refused with HTTP 400, code InvalidParameterValue and the message "status <value> is neither ok nor impaired" — fixed text with the rejected value from the request. Smithy: ReportInstanceStatus.Status -> ReportStatusType (required enum), errors: [].
Emulator: code InvalidParameterValue with "Invalid value 'degraded' for status."
Why: the message loses the enumeration AWS states, so a caller cannot learn the permitted values from the refusal.
Fix: ReportInstanceStatus's Status validation message.
Traces: ec2.report-instance-status-with-unlisted-status-rejected.

Cause 8 of 8: a transit-gateway attachment/route read chain never settles, so the check outlives its budget.
AWS: after AssociateTransitGatewayRouteTable and CreateTransitGatewayRoute, DescribeTransitGatewayAttachments reports Association.State 'associated' for the attachment and SearchTransitGatewayRoutes with route-search.exact-match reports the 0.0.0.0/0 route in state 'active' pointing at the DMZ attachment, each within a client's normal polling budget.
Emulator: the check is killed after its 60 s budget with no answer satisfying those polls, so the control-plane chain (instance visible -> subnet route table -> attachment association -> TGW route 'active') never reaches the settled values. Hypothesis: one of the attachment-association or transit-gateway-route states is never published, so the poll can never succeed.
Why: any client that waits for a transit gateway attachment to read 'associated' or for a TGW route to read 'active' hangs instead of proceeding.
Fix: the transit-gateway attachment/route state machine (AssociateTransitGatewayRouteTable, CreateTransitGatewayRoute and their describe/search serializers).
Traces: ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment.

## Evidence
Replayed behavioral checks, expected (AWS) vs actual (emulator):
1. ec2.instant-fleet-unknown-override-instance-type-rejected-per-override — expected HTTP 200 with FleetId, Instances=[] and Errors=[{ErrorCode:'InvalidParameterValue', ErrorMessage:"Invalid value 't3.gigantic' for InstanceType.", LaunchTemplateAndOverrides:{...Overrides.InstanceType:'t3.gigantic'}}]; got botocore.exceptions.ClientError: An error occurred (InvalidParameterValue) when calling the CreateFleet operation: Invalid value 't3.gigantic' for InstanceType.
2. ec2.launch-template-data-wrapped-in-its-get-output-rejected — expected ('InvalidParameterCombination', 'You cannot specify a value for AvailabilityZone and AvailabilityZoneId in the same request. Specify either a AvailabilityZoneId or an AvailabilityZone and try again.'); got HTTP 200 creating the template: {'LaunchTemplate': {'LaunchTemplateId': 'lt-0000002cf34bd040b', 'LaunchTemplateName': 'sim2real-ltverb-...', 'DefaultVersionNumber': 1, 'LatestVersionNumber': 1, ...}} (ids/names are this run's values).
3. ec2.associate-application-status-check-unknown-and-deleted-ids-rejected — for the DELETED check expected ('InvalidParameter', "The ApplicationStatusCheck '<id>' does not exist."); got ('InvalidApplicationStatusCheckId.NotFound', "The application-status-check ID 'asc-01cbbc9323cfe67f9' does not exist").
4. ec2.copy-image-keeps-each-snapshot-encryption-state-on-a-two-snapshot-ami — expected the snapshot of the Encrypted=True volume to read Encrypted=True AND carry a KmsKeyId; got Encrypted=True with no KmsKeyId ('the Encrypted=True volume's snapshot read Encrypted=True').
5. ec2.replace-root-volume-foreign-architecture-image-rejected — expected message 'The target ami architecture [arm64] is not the same as that of the source instance [x86_64].'; got "The architecture 'x86_64' of the specified instance type does not match the architecture 'arm64' of the specified AMI. Specify an instance type and an AMI that have matching architectures, and try again. You can use 'describe-instance-types' or 'describe-images' to discover the architecture of the instance type or AMI."
6. ec2.replace-root-volume-with-existing-volume-accepts-initialization-rate-and-attaches-it — expected ('InvalidParameterValue', 'The value specified for VolumeInitializationRate is not in the allowed range.'); got ('InvalidParameterValue', "Invalid value '301' for volumeInitializationRate. The volume initialization rate is between 100 and 300 MiB/s").
7. ec2.report-instance-status-with-unlisted-status-rejected — expected ('InvalidParameterValue', 'status degraded is neither ok nor impaired'); got ('InvalidParameterValue', "Invalid value 'degraded' for status.").
8. ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment — expected the attachment to read Association.State 'associated' and SearchTransitGatewayRoutes exact-match 0.0.0.0/0 to read state 'active' on the DMZ attachment; got 'the check timed out: its process outlived its 60s budget and was killed' with those polls never satisfied.

## Steps to Reproduce
Boot the emulator and replay the behavioral suite, or drive each path with an AWS SDK:
1. CreateLaunchTemplate with only an ImageId, then CreateFleet(Type='instant', LaunchTemplateConfigs=[{LaunchTemplateSpecification:{LaunchTemplateId:lt,Version:'$Latest'}, Overrides:[{InstanceType:'t3.gigantic'}]}], TargetCapacitySpecification={TotalTargetCapacity:1,DefaultTargetCapacityType:'on-demand'}) — expect a 200 with Errors, not an exception.
2. RunInstances, GetLaunchTemplateData(InstanceId=...), then CreateLaunchTemplate(LaunchTemplateData=<that object verbatim>, which names Placement.AvailabilityZone and Placement.AvailabilityZoneId).
3. CreateApplicationStatusCheck, DeleteApplicationStatusCheck, then AssociateApplicationStatusCheck on the deleted id.
4. CreateVolume(Encrypted=True), CreateSnapshot of it, then DescribeSnapshots and read KmsKeyId.
5. RunInstances with an x86_64 AMI, then CreateReplaceRootVolumeTask(ImageId=<arm64 AMI>).
6. CreateReplaceRootVolumeTask(InstanceId=..., VolumeInitializationRate=301).
7. ReportInstanceStatus(Instances=[i-...], Status='degraded', ReasonCodes=[...]).
8. Create two VPCs/subnets, a transit gateway and route table, attach both VPCs, AssociateTransitGatewayRouteTable for each attachment, CreateTransitGatewayRoute 0.0.0.0/0 to the DMZ attachment, then poll DescribeTransitGatewayAttachments for Association.State=='associated' and SearchTransitGatewayRoutes(route-search.exact-match, ['0.0.0.0/0']) for state 'active'.
