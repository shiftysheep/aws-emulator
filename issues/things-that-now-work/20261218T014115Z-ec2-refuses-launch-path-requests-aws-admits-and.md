Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-launch-template-market-type-stored-verbatim
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-launch-template-market-type-stored-verbatim ec2-instance-export-container-format-enum ec2-instance-export-target-environment-enum ec2-instance-requirements-allowed-type-length-limit ec2-instance-requirements-architecture-types-past-three ec2-instance-requirements-excluded-type-length-bound ec2-replace-image-instance-type-spec-entry-length ec2-verified-access-delete-lifecycle
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateLaunchTemplateVersion|2xx->4xx|$.CreateLaunchTemplateVersionResponse
Issue-Key: ec2|CreateLaunchTemplateVersion|2xx->4xx|status
Issue-Key: ec2|DescribeLaunchTemplateVersions|2xx->4xx|$.DescribeLaunchTemplateVersionsResponse
Issue-Key: ec2|DescribeLaunchTemplateVersions|2xx->4xx|status
Issue-Key: ec2|CreateInstanceExportTask|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateInstanceExportTask|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|GetInstanceTypesFromInstanceRequirements|2xx->4xx|$.GetInstanceTypesFromInstanceRequirementsResponse
Issue-Key: ec2|GetInstanceTypesFromInstanceRequirements|2xx->4xx|status
Issue-Key: ec2|DescribeImages|2xx->2xx|$.DescribeImagesResponse.imagesSet.item.instanceTypeSpecification
Issue-Key: ec2|DescribeImages|2xx->2xx|$.DescribeImagesResponse.imagesSet.item.instanceTypeSpecification.unsupportedInstanceTypeSet.item.instanceType
Issue-Key: ec2|DeleteVerifiedAccessInstance|2xx->2xx|$.DeleteVerifiedAccessInstanceResponse.verifiedAccessInstance.lastUpdatedTime
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: e4680371faf9cf08582b146c48ee5d1ccf5c9056

# ec2 refuses launch-path requests AWS admits and never reads back accepted state

> _Note: this issue was identified against the code base at commit `e4680371faf9cf08582b146c48ee5d1ccf5c9056`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLaunchTemplateVersion

## Description
6 causes sharing one fault: the emulator's request-validation pass runs ahead of (and more strictly than) EC2's own resolution order, so requests AWS accepts are refused with 400, and state AWS stores is therefore never read back. Related open issues that do NOT cover these clusters (none carries their replay key): 20261217T064940Z-ec2-out-of-enum-parameter-refusals-answer-validationerror.md and 20261216T053217Z-ec2-runinstances-answers-dryrunoperation-before-resolving-the-request.md.

Cause 1 of 6: CreateLaunchTemplateVersion refuses launch-template data AWS stores verbatim.
  AWS: 200. EC2 stores RequestLaunchTemplateData as supplied and echoes it back - the recording shows launchTemplateData.instanceMarketOptions.marketType returned with the exact casing it was sent ('Spot'), together with launchTemplateId, launchTemplateName, versionNumber '2', defaultVersion 'false', createTime, createdBy and operator.managed 'false'. Smithy: CreateLaunchTemplateVersion.LaunchTemplateData (RequestLaunchTemplateData) is required and models no errors for this member; the verbatim-echo behavior is recorded behavior only.
  Emulator: 400 - no CreateLaunchTemplateVersionResponse at all; the version is never created.
  Why: a client that templates its market options (or any member whose value AWS does not canonicalise) cannot create a template version at all, and loses the whole launch path behind it.
  Fix: CreateLaunchTemplateVersion's input validation - store launch-template data verbatim instead of enum-checking nested launch data.
  Traces: ec2-launch-template-market-type-stored-verbatim#task#5.

Cause 2 of 6: DescribeLaunchTemplateVersions cannot read the version AWS would have stored.
  AWS: 200 with launchTemplateVersionSet.item carrying the same verbatim launchTemplateData.instanceMarketOptions.marketType and versionNumber '2'.
  Emulator: 400 - no DescribeLaunchTemplateVersionsResponse (the version from cause 1 does not exist).
  Why: the read side of the same flow diverges too; a fixer must re-replay this step, not only the create.
  Fix: follows cause 1 (state), plus the DescribeLaunchTemplateVersions read path for nested launch data.
  Traces: ec2-launch-template-market-type-stored-verbatim#task#6.

Cause 3 of 6: CreateInstanceExportTask validates a nested enum before resolving the instance.
  AWS: 400 with Error.Code 'InvalidParameter' and Error.Message 'The instance ID provided (<instance-id>) does not exist. Please make sure the ID is correct.' - fixed text with the instance id copied from the request. EC2 resolves the required InstanceId first, so an unknown instance is reported even when ExportToS3Task.containerFormat is out of its enum. Smithy: CreateInstanceExportTask.InstanceId, TargetEnvironment and ExportToS3Task are all required; no errors are modeled, so the code/sentence are recorded behavior only.
  Emulator: 400 with Error.Code 'ValidationError' and Error.Message "1 validation error detected: Value 'OVA' at 'exportToS3Task.containerFormat' failed to satisfy constraint: Member must satisfy enum value set: [ova]" - the constraint pass answers before the instance lookup.
  Why: a client gets a different code and is told the wrong thing is wrong, so its remediation (fix the instance id) never happens.
  Fix: CreateInstanceExportTask handler ordering - resolve InstanceId before the nested enum/constraint validation.
  Traces: ec2-instance-export-container-format-enum#task#2 (cluster also covers ec2-instance-export-target-environment-enum#task#2).

Cause 4 of 6: GetInstanceTypesFromInstanceRequirements refuses instance requirements AWS accepts.
  AWS: 200 with an (empty) instanceTypeSet for the requirement sets these steps send - AWS admits the request and simply matches no instance type. Smithy: ArchitectureTypes @length max 3 and VirtualizationTypes @length max 2 are the only list bounds on the input; the allowed/excluded instance-type entries in these steps are within the modeled bounds.
  Emulator: 400 - no GetInstanceTypesFromInstanceRequirementsResponse. (Other steps of these fixtures hit the operation's NotImplemented stub, whose issue is filed separately; this cluster is the validation pass refusing before that.)
  Why: a client probing instance requirements is told its request is invalid when AWS answers 200 with no matches, which is a different decision.
  Fix: GetInstanceTypesFromInstanceRequirements input validation (bounds must follow the model; non-matching requirements return an empty set, not a refusal).
  Traces: ec2-instance-requirements-allowed-type-length-limit#task#5 (cluster also covers ec2-instance-requirements-architecture-types-past-three#task#3 and ec2-instance-requirements-excluded-type-length-bound#task#2).

Cause 5 of 6: DescribeImages never reports an image's instanceTypeSpecification.
  AWS: 200; after an image's unsupported instance types are set, imagesSet.item.instanceTypeSpecification.unsupportedInstanceTypeSet.item.instanceType lists them back.
  Emulator: 200 with imagesSet.item.instanceTypeSpecification missing entirely (polled 20 times, never appears). Note the producing operation ReplaceImageInstanceTypeSpecification is a scaffolded stub in this build, so closing this cause needs that stub implemented AND DescribeImages taught to serialise the member.
  Why: a client reading the image's unsupported-instance-type list sees no such member and treats every instance type as supported.
  Fix: the DescribeImages serializer plus the image state record that holds instanceTypeSpecification.
  Traces: ec2-replace-image-instance-type-spec-entry-length#task#13.

Cause 6 of 6: DeleteVerifiedAccessInstance restamps lastUpdatedTime instead of echoing the stored value.
  AWS: 200; the verifiedAccessInstance in the delete response carries the lastUpdatedTime already stored on the resource by its last modification - the value an earlier step of the same flow returned.
  Emulator: 200 but lastUpdatedTime is generated from the clock at delete time, so it differs from the stored value (in replay, the delete-time stamp is tens of milliseconds later than the one the preceding step returned).
  Why: a client using lastUpdatedTime for optimistic concurrency or change detection sees a modification that never happened.
  Fix: the DeleteVerifiedAccessInstance response builder - read lastUpdatedTime from state rather than re-stamping it.
  Traces: ec2-verified-access-delete-lifecycle#task#13.

## Evidence
Replay of simparity-wire-aws-v1 (service ec2, 6 mismatch clusters). Representative: fixture ec2-launch-template-market-type-stored-verbatim step task#5 - expected 200 with launchTemplateVersion.launchTemplateData.instanceMarketOptions.marketType 'Spot' (plus versionNumber '2', defaultVersion 'false', operator.managed 'false'); actual 400 and no CreateLaunchTemplateVersionResponse. task#6 of the same fixture: expected 200 with the same verbatim marketType in launchTemplateVersionSet.item, actual 400. ec2-instance-export-container-format-enum#task#2: expected Code 'InvalidParameter' / Message 'The instance ID provided (i-0000000000deadbee) does not exist. Please make sure the ID is correct.', actual Code 'ValidationError' / "1 validation error detected: Value 'OVA' at 'exportToS3Task.containerFormat' failed to satisfy constraint: Member must satisfy enum value set: [ova]". ec2-instance-requirements-allowed-type-length-limit#task#5: expected 200 with an empty instanceTypeSet, actual 400. ec2-replace-image-instance-type-spec-entry-length#task#13: $.DescribeImagesResponse.imagesSet.item.instanceTypeSpecification missing after 20 polls (expected unsupportedInstanceTypeSet.item.instanceType). ec2-verified-access-delete-lifecycle#task#13: $.DeleteVerifiedAccessInstanceResponse.verifiedAccessInstance.lastUpdatedTime differs from the stored value returned earlier in the same flow (recorded 2026-12-18T01:23:09.833074Z vs served 2026-12-18T01:23:09.892039Z).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay simparity-wire-aws-v1. 2. Cause 1/2: CreateLaunchTemplate, then CreateLaunchTemplateVersion with LaunchTemplateData.InstanceMarketOptions.MarketType='Spot' - the call answers 400 instead of 200, and the follow-up DescribeLaunchTemplateVersions for version 2 then also answers 400. 3. Cause 3: CreateInstanceExportTask with InstanceId of a non-existent instance and ExportToS3Task.ContainerFormat='OVA' - read Error.Code/Message. 4. Cause 4: GetInstanceTypesFromInstanceRequirements with the requirement set from ec2-instance-requirements-allowed-type-length-limit task#5 - expect 200/empty set, observe 400. 5. Cause 5: set an image's unsupported instance types and poll DescribeImages for imagesSet.item.instanceTypeSpecification. 6. Cause 6: create, modify and delete a Verified Access instance and compare lastUpdatedTime in the delete response with the value the modify response returned.
