Issue-Source: trace-sweep-divergence
Issue-Trace: autoscaling-abs-allowed-instance-type-length-30-accepted-31-refused
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: autoscaling-abs-allowed-instance-type-length-30-accepted-31-refused autoscaling-abs-allowed-instance-type-underscore-refused autoscaling-abs-cpu-manufacturer-outside-enum-refused autoscaling-create-group-baseline-ebs-bandwidth-minimum-range autoscaling-create-group-excluded-instance-types-count autoscaling-create-group-launch-configuration-name-length-bound autoscaling-create-group-load-balancer-name-member-length-bound autoscaling-create-group-placement-group-character-pattern create-group-availability-zone-id-member-length-bounds create-group-mixed-policy-template-version-control-character-refused create-group-on-demand-allocation-strategy-character-range create-group-override-image-id-pattern autoscaling-abs-on-demand-price-protection-zero-and-negative-refused autoscaling-create-group-health-check-type-length autoscaling-create-group-hook-spec-metadata-length-bounds create-group-tag-resource-type-control-character autoscaling-create-group-launch-template-id-control-character update-group-member-range-and-pattern-refusals
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling|CreateAutoScalingGroup|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: autoscaling|CreateAutoScalingGroup|4xx->2xx|$.ErrorResponse
Issue-Key: autoscaling|CreateAutoScalingGroup|4xx->2xx|status
Issue-Key: autoscaling|CreateAutoScalingGroup|2xx->4xx|$.CreateAutoScalingGroupResponse
Issue-Key: autoscaling|CreateAutoScalingGroup|2xx->4xx|status
Issue-Key: autoscaling|CreateAutoScalingGroup|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: autoscaling|CreateAutoScalingGroup|4xx->4xx|$
Issue-Key: autoscaling|UpdateAutoScalingGroup|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Commit: a3b87774667110add7fae6ca594bdb1c27261f32

# autoscaling: CreateAutoScalingGroup and UpdateAutoScalingGroup validation diverges — invalid input accepted, valid input refused, refusal text re-worded (6 causes)

> _Note: this issue was identified against the code base at commit `a3b87774667110add7fae6ca594bdb1c27261f32`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAutoScalingGroup

## Description
Six net-new root causes in the autoscaling group-create/group-update request-validation path. All six share one fault family: member constraints on CreateAutoScalingGroup / UpdateAutoScalingGroup input are enforced at the wrong place, with the wrong bound, or reported with the wrong text, so the emulator accepts input AWS refuses, refuses input AWS accepts, and words its refusals differently. All causes must be closed before this issue is submitted.

Cause 1 of 6: constraint-violation ValidationError message text for list/struct members is re-worded (CreateAutoScalingGroup, 12 fixtures clustered).
AWS: for a violated constraint on a list member, the Query-protocol ErrorResponse carries Type=Sender, Code=ValidationError and a message of the form "1 validation error detected: Value '[<the whole submitted list, comma-separated>]' at '<member path WITHOUT an element index>' failed to satisfy constraint: Member must satisfy constraint: [<EVERY constraint modelled on the member, comma-separated>]". Fixed text: "1 validation error detected: Value ", " at ", " failed to satisfy constraint: Member must satisfy constraint: "; variable parts: the submitted list value, the lowerCamel member path from the request, and the member's modelled constraint list. Smithy: AllowedInstanceTypes @length 0..400 whose member AllowedInstanceType is @length 1..30 + @pattern ^[a-zA-Z0-9\.\*\-]+$ — hence the recorded bracketed set [Member must have length less than or equal to 30, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z0-9\.\*\-]+]. The same clustered divergence covers launchConfigurationName length, loadBalancerNames member length, placementGroup pattern, availabilityZoneIds member length, mixedInstancesPolicy.launchTemplate.version character class, onDemandAllocationStrategy character class, overrides ImageId pattern and baselineEbsBandwidthMbps range.
Emulator: status and code match, but the message names only the single offending element and only the one constraint it checked, and appends an element index plus ".member" to the path — e.g. "1 validation error detected: Value 't3.****************************' at 'mixedInstancesPolicy.launchTemplate.overrides.1.member.instanceRequirements.allowedInstanceTypes.1.member' failed to satisfy constraint: Member must have length less than or equal to 30" where AWS says "Value '[t3.****************************, t3.micro]' at 'mixedInstancesPolicy.launchTemplate.overrides.1.member.instanceRequirements.allowedInstanceTypes' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 30, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z0-9\.\*\-]+]".
Why: clients and test suites that assert on the validation message, or parse the member path out of it to point at the offending field, get a path that does not exist in the request shape and a constraint list that omits the other constraints AWS reports.
Fix: the shared Query validation-error renderer used by the CreateAutoScalingGroup handler's input validation — it must render the container value, the un-indexed member path and the full modelled constraint set.
Traces: autoscaling-abs-allowed-instance-type-length-30-accepted-31-refused#task#5 (representative, 12 steps clustered).

Cause 2 of 6: CreateAutoScalingGroup accepts requests AWS refuses — 400 vs 200 (8 steps clustered).
AWS: refuses the request with HTTP 400 and ErrorResponse Error{Type=Sender, Code=ValidationError}. For the representative, InstanceRequirements.OnDemandMaxPricePercentageOverLowestPrice = 0 is refused with the message "OnDemandMaxPricePercentageOverLowestPrice must be greater than 0." — fixed text naming the member, no variable part. Smithy models the member as NullablePositiveInteger @range min 0, so the >0 rule is recorded behavior only. The same cluster also covers over-count ExcludedInstanceTypes, over-length HealthCheckType, over-length LifecycleHookSpecification metadata, an override ImageId that violates its pattern, and a Tag ResourceType containing a control character.
Emulator: answers HTTP 200 with a CreateAutoScalingGroupResponse and creates the group; no ErrorResponse at all.
Why: a client's invalid configuration is silently persisted, so the group exists with values AWS would never store, and the client's error path is never exercised.
Fix: CreateAutoScalingGroup input validation (services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/src/ops/create_auto_scaling_group.rs) — add the missing member checks and the price-protection >0 rule before the group is written to state.
Traces: autoscaling-abs-on-demand-price-protection-zero-and-negative-refused#task#6 (representative, 8 steps clustered).

Cause 3 of 6: CreateAutoScalingGroup refuses requests AWS accepts — 200 vs 400 (5 steps clustered).
AWS: accepts the in-bounds request with HTTP 200 and a CreateAutoScalingGroupResponse carrying only ResponseMetadata.RequestId.
Emulator: answers HTTP 400 and no CreateAutoScalingGroupResponse. Hypothesis: these steps re-create the same group name with the valid value after the preceding invalid create that AWS refused; because cause 2 let the invalid create succeed, the name is already taken and the emulator answers its AlreadyExists refusal instead of creating the group (cause 5 shows that body verbatim for the same probe shape).
Why: the boundary-accepted configuration a client actually wants is rejected, so the group never exists and every later call against it fails.
Fix: same handler as cause 2 — once the invalid create is refused, the subsequent in-bounds create must succeed; verify the accepted boundary of each member is not itself rejected.
Traces: autoscaling-abs-on-demand-price-protection-zero-and-negative-refused#task#7 (representative, 5 steps clustered).

Cause 4 of 6: LifecycleHookSpecification.NotificationMetadata over the recorded 1023-byte limit is not refused.
AWS: refuses with HTTP 400, Code=ValidationError, message "1 validation error detected: Value '<the submitted metadata string>' at 'lifecycleHookDescriptionList.1.member.notificationMetadata' failed to satisfy constraint: Member must have length less than or equal to 1023" — fixed text as quoted, with the submitted value, the indexed member path and the limit as its variable parts. Smithy: LifecycleHookSpecification.NotificationMetadata targets AnyPrintableAsciiStringMaxLen4000 (@length 1..4000, @pattern ^[\u0009\u000A\u000D\u0020-\u007e]+$); the 1023 ceiling enforced for this member on CreateAutoScalingGroup is recorded behavior only and is the requirement here.
Emulator: performs no length check, so the group is created; the step's reply is HTTP 400 with the WRONG code and message — Code 'AlreadyExists' and message "AutoScalingGroup by this name already exists - A group with the name <group name> already exists" (the group name is the variable part), because the emulator had already created the group in the preceding step.
Why: a client that submits oversized hook metadata gets a name-collision error instead of a field-level validation error, so it retries with a new name instead of fixing the field, and the oversized metadata is persisted.
Fix: CreateAutoScalingGroup input validation for LifecycleHookSpecificationList members.
Traces: autoscaling-create-group-hook-spec-metadata-length-bounds#task#4.

Cause 5 of 6: a control character in LaunchTemplate.LaunchTemplateId is resolved instead of pattern-validated.
AWS: refuses with HTTP 400, ErrorResponse Error{Type=Sender, Code=ValidationError}, message "1 validation error detected: Value at 'launchTemplate.launchTemplateId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*" — note AWS omits the value itself for a character-class violation; the member path is the only variable part. Smithy: LaunchTemplateSpecification.LaunchTemplateId targets XmlStringMaxLen255 with exactly that @pattern.
Emulator: skips the character-class check, looks the id up, and answers HTTP 400 with Code=ValidationError but the message "The specified launch template, with template ID <id>, does not exist." (id echoed with the control byte still in it).
Why: the client is told the template is missing rather than that the field is malformed, so it creates/retries a template instead of sanitising its input; the control byte is also echoed into the response body.
Fix: enforce the character-class pattern on launchTemplate.launchTemplateId in the CreateAutoScalingGroup handler's validation, before launch-template resolution.
Traces: autoscaling-create-group-launch-template-id-control-character#task#2.

Cause 6 of 6: UpdateAutoScalingGroup reports a character-class violation as an enum violation (2 steps clustered).
AWS: refuses with HTTP 400, Code=ValidationError and the pattern message "1 validation error detected: Value at 'mixedInstancesPolicy.instancesDistribution.onDemandAllocationStrategy' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*" (member path is the variable part). Smithy: InstancesDistribution.OnDemandAllocationStrategy targets XmlString, which carries that @pattern and NO enum constraint — the character class is the only modelled rule, so it must be checked first.
Emulator: same status and code, but the message is the value-set rejection "OnDemandAllocationStrategy is not valid. Valid options are: [prioritized, lowest-price]."
Why: a client that sent a malformed (control-character-bearing) strategy string is told its value is out of an enum set, which misdescribes the fault and names a value set AWS does not model.
Fix: UpdateAutoScalingGroup input validation — run the member's character-class pattern check before the value-set check, and keep AWS's pattern wording.
Traces: update-group-member-range-and-pattern-refusals#task#6 (representative, 2 steps clustered).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (246 fixtures, 2727 steps, 2665 passed, 62 mismatched, score 97.7%).

Cause 1 — autoscaling-abs-allowed-instance-type-length-30-accepted-31-refused#task#5, CreateAutoScalingGroup, expected 400 / actual 400:
  $.ErrorResponse.Error.Message: value_mismatch
  expected "1 validation error detected: Value '[t3.****************************, t3.micro]' at 'mixedInstancesPolicy.launchTemplate.overrides.1.member.instanceRequirements.allowedInstanceTypes' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 30, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z0-9\.\*\-]+]"
  actual   "1 validation error detected: Value 't3.****************************' at 'mixedInstancesPolicy.launchTemplate.overrides.1.member.instanceRequirements.allowedInstanceTypes.1.member' failed to satisfy constraint: Member must have length less than or equal to 30"
  12 steps clustered (also autoscaling-abs-allowed-instance-type-underscore-refused#task#5, autoscaling-abs-cpu-manufacturer-outside-enum-refused#task#5, autoscaling-create-group-baseline-ebs-bandwidth-minimum-range#task#2, autoscaling-create-group-excluded-instance-types-count#task#5, autoscaling-create-group-launch-configuration-name-length-bound#task#2, autoscaling-create-group-load-balancer-name-member-length-bound#task#2, autoscaling-create-group-placement-group-character-pattern#task#2, create-group-availability-zone-id-member-length-bounds#task#6, create-group-mixed-policy-template-version-control-character-refused#task#1, create-group-on-demand-allocation-strategy-character-range#task#5, create-group-override-image-id-pattern#task#5).

Cause 2 — autoscaling-abs-on-demand-price-protection-zero-and-negative-refused#task#6, CreateAutoScalingGroup, expected 400 / actual 200:
  status: expected 400, got 200
  $.ErrorResponse: missing (expected {'Error': {'Type': 'Sender', 'Code': 'ValidationError', 'Message': 'OnDemandMaxPricePercentageOverLowestPrice must be greater than 0.'}, 'RequestId': '<shaped-not-asserted>'}, got None)
  8 steps clustered (also autoscaling-create-group-excluded-instance-types-count#task#6, autoscaling-create-group-health-check-type-length#task#6 and #task#7, autoscaling-create-group-hook-spec-metadata-length-bounds#task#3, create-group-override-image-id-pattern#task#6, create-group-tag-resource-type-control-character#task#4 and #task#8).

Cause 3 — autoscaling-abs-on-demand-price-protection-zero-and-negative-refused#task#7, CreateAutoScalingGroup, expected 200 / actual 400:
  status: expected 200, got 400
  $.CreateAutoScalingGroupResponse: missing (expected {'ResponseMetadata': {'RequestId': '<shaped-not-asserted>'}}, got None)
  5 steps clustered (also autoscaling-create-group-excluded-instance-types-count#task#8, autoscaling-create-group-health-check-type-length#task#8, autoscaling-create-group-hook-spec-metadata-length-bounds#task#6, create-group-override-image-id-pattern#task#7).

Cause 4 — autoscaling-create-group-hook-spec-metadata-length-bounds#task#4, CreateAutoScalingGroup, expected 400 / actual 400:
  $.ErrorResponse.Error.Code: value_mismatch (expected 'ValidationError', got 'AlreadyExists')
  $.ErrorResponse.Error.Message: value_mismatch (expected "1 validation error detected: Value '{\"purpose\":\"drain\",\"note\":\"payload~0123456789 ...\"}' at 'lifecycleHookDescriptionList.1.member.notificationMetadata' failed to satisfy constraint: Member must have length less than or equal to 1023", got 'AutoScalingGroup by this name already exists - A group with the name sim2real-probe-autoscaling-grp-9d109cc6 already exists')

Cause 5 — autoscaling-create-group-launch-template-id-control-character#task#2, CreateAutoScalingGroup, expected 400 / actual 400:
  $: type_mismatch
  expected ErrorResponse.Error = {Type: Sender, Code: ValidationError, Message: "1 validation error detected: Value at 'launchTemplate.launchTemplateId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*"}
  actual   <ErrorResponse ...><Error><Type>Sender</Type><Code>ValidationError</Code><Message>The specified launch template, with template ID lt-0000002cf31206aac\x07, does not exist.</Message></Error>...

Cause 6 — update-group-member-range-and-pattern-refusals#task#6, UpdateAutoScalingGroup, expected 400 / actual 400:
  $.ErrorResponse.Error.Message: value_mismatch (expected "1 validation error detected: Value at 'mixedInstancesPolicy.instancesDistribution.onDemandAllocationStrategy' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*", got 'OnDemandAllocationStrategy is not valid. Valid options are: [prioritized, lowest-price].')
  2 steps clustered (also update-group-member-range-and-pattern-refusals#task#7).

Model evidence used (services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/smithy-model/com-amazonaws-autoscaling-autoscaling-2011-01-01.json): AllowedInstanceTypes @length 0..400 / member AllowedInstanceType @length 1..30 @pattern ^[a-zA-Z0-9\.\*\-]+$; InstanceRequirements.OnDemandMaxPricePercentageOverLowestPrice -> NullablePositiveInteger @range min 0; LifecycleHookSpecification.NotificationMetadata -> AnyPrintableAsciiStringMaxLen4000 @length 1..4000; LaunchTemplateSpecification.LaunchTemplateId -> XmlStringMaxLen255 @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$; InstancesDistribution.OnDemandAllocationStrategy -> XmlString (@pattern only, no enum).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus) and look at the autoscaling CreateAutoScalingGroup / UpdateAutoScalingGroup clusters.
3. Cause 1: replay autoscaling-abs-allowed-instance-type-length-30-accepted-31-refused step task#5 — CreateAutoScalingGroup with a mixed-instances override whose instanceRequirements.allowedInstanceTypes holds a 31-character member; compare $.ErrorResponse.Error.Message with the recording.
4. Cause 2: replay autoscaling-abs-on-demand-price-protection-zero-and-negative-refused step task#6 — CreateAutoScalingGroup with InstanceRequirements.OnDemandMaxPricePercentageOverLowestPrice=0; the emulator answers 200 instead of 400 ValidationError.
5. Cause 3: replay the same fixture's step task#7 — the following in-bounds create answers 400 instead of 200.
6. Cause 4: replay autoscaling-create-group-hook-spec-metadata-length-bounds step task#4 — LifecycleHookSpecification.NotificationMetadata of 1024 bytes; expect ValidationError on notificationMetadata, observe AlreadyExists.
7. Cause 5: replay autoscaling-create-group-launch-template-id-control-character step task#2 — LaunchTemplate.LaunchTemplateId containing \x07; expect the character-class ValidationError, observe 'launch template ... does not exist'.
8. Cause 6: replay update-group-member-range-and-pattern-refusals steps task#6 and task#7 — UpdateAutoScalingGroup with a control character in mixedInstancesPolicy.instancesDistribution.onDemandAllocationStrategy; expect the pattern message, observe the enum message.
