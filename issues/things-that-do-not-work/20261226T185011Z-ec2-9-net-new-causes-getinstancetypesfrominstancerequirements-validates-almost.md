Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.op-contract-get-instance-types-from-instance-requirements ec2.instance-types-requirements-invalid-range-rejected ec2.instance-types-from-requirements-two-price-protections-rejected ec2.instance-types-from-requirements-without-a-required-attribute-rejected ec2.instance-requirements-unsupported-baseline-family-matches-no-types ec2.create-fleet-unsupported-baseline-family-rejected ec2.create-fleet-minimal-request-defaults-to-maintain-and-fulfils-capacity ec2.create-network-insights-path ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-ena-queue-count-above-eight-on-m8a-2xlarge-rejected ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.op-contract-get-instance-types-from-instance-requirements|_error#14|AssertionError|raise AssertionError(f"expected the call to be rejected, but it SUCCEEDED and returned {result!r}")
Issue-Key: ec2.instance-types-requirements-invalid-range-rejected|_error#4|AssertionError|raise AssertionError(f"expected a ClientError, but the call succeeded and returned {result!r}")
Issue-Key: ec2.instance-types-from-requirements-two-price-protections-rejected|_refusal#5|AssertionError|raise AssertionError(f"the request was accepted instead of refused: {answer!r}")
Issue-Key: ec2.instance-types-from-requirements-without-a-required-attribute-rejected|run#11|AssertionError|assert got == expected, (
Issue-Key: ec2.instance-requirements-unsupported-baseline-family-matches-no-types|run#9|AssertionError|assert leaked == [], f"a supported baseline must exclude unsupported families, but selected {leaked!r}"
Issue-Key: ec2.create-fleet-unsupported-baseline-family-rejected|run#11|AssertionError|assert got == (
Issue-Key: ec2.create-fleet-minimal-request-defaults-to-maintain-and-fulfils-capacity|run#27|AssertionError|assert mine[launched_id]["SubnetId"] == subnet, "the fleet's instance is not in the template's subnet"
Issue-Key: ec2.create-network-insights-path|run#25|AssertionError|assert message == expected_message, f"expected message {expected_message!r}, got {message!r}"
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 301a78aae877f6df74ffbe85360f648b90bc8c27

# ec2 — 9 net-new causes: GetInstanceTypesFromInstanceRequirements validates almost nothing, CreateFleet mis-handles InstanceRequirements overrides and places an instance off-template, and the CreateNetworkInsightsPath source-type refusal is emulator-authored

> _Note: this issue was identified against the code base at commit `301a78aae877f6df74ffbe85360f648b90bc8c27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetInstanceTypesFromInstanceRequirements

## Description
NINE net-new root causes in the ec2 emulator (crate services/service-com-amazonaws-ec2-amazonec2). None of the nine failing checks is marked "ALREADY FILED" or "OWNED by" in the suite report. A fixer must close all nine before submitting.

Five of them (Causes 1-5) sit on one operation, GetInstanceTypesFromInstanceRequirements, which the emulator now answers (the open issue 20261022T235108Z-ec2-getinstancetypesfrominstancerequirements-stub.md still describes it as an unimplemented scaffold stub; it is no longer a stub — it serves 200 for every request, including the ones AWS refuses). Those five are nonetheless five distinct validation/selection rules and are numbered separately.

=== Cause 1 of 9: GetInstanceTypesFromInstanceRequirements does not validate the ArchitectureTypes enum ===
Failing check: ec2.op-contract-get-instance-types-from-instance-requirements.
AWS:      Smithy (com.amazonaws.ec2#AmazonEC2): GetInstanceTypesFromInstanceRequirements input member ArchitectureTypes -> ArchitectureTypeSet of enum ArchitectureType, whose only values are [i386, x86_64, arm64, x86_64_mac, arm64_mac] (@length 0..3, @required). A member outside that enum is refused: HTTP 400, error code InvalidParameterValue, message "Request contains an invalid value '<value>' for ArchitectureTypes. Valid values: [i386, x86_64, arm64, x86_64_mac, arm64_mac]" — the fixed text is "Request contains an invalid value '", "' for ArchitectureTypes. Valid values: [i386, x86_64, arm64, x86_64_mac, arm64_mac]"; the only variable part is the offending value echoed from the request.
Emulator: answers HTTP 200 with an empty InstanceTypes list for ArchitectureTypes=['not-a-real-architecture'] — an unmodelled value is silently treated as "matches nothing".
Why:      a client that mistypes or mis-maps an architecture (a common templating/IaC bug) is told its attribute set simply matches no instance type instead of that the value is invalid. Fleet/Auto Scaling sizing code then reports "no capacity available" and retries forever rather than failing fast on a bad request.
Fix:      the GetInstanceTypesFromInstanceRequirements handler's input validation in the ec2 crate — reject members outside the ArchitectureType enum (and, the same way, VirtualizationTypes outside VirtualizationType) before selection runs.

=== Cause 2 of 9: GetInstanceTypesFromInstanceRequirements does not validate an inverted VCpuCount range ===
Failing check: ec2.instance-types-requirements-invalid-range-rejected.
AWS:      Smithy: InstanceRequirementsRequest.VCpuCount -> VCpuCountRangeRequest with Min and Max. AWS refuses a range whose Min exceeds its Max: HTTP 400, code InvalidParameterValue, message "vCpuCount.Min must be less than or equal to vCpuCount.Max." — entirely fixed text, no variable part.
Emulator: answers HTTP 200 with an empty InstanceTypes list for VCpuCount={'Min': 96, 'Max': 1}. The identical call with a valid range (Min=1, Max=96) returns matches, so the emulator is reachable and only the bound check is missing.
Why:      an inverted range is a programming error, and AWS says so. The emulator turns it into an empty, successful preview, so a caller sizing a fleet from the preview concludes no instance type qualifies and the real defect (swapped Min/Max) is never surfaced.
Fix:      the same handler's InstanceRequirements validation — check Min <= Max on every *RangeRequest member before selection (VCpuCount is the one graded here; the same rule applies to MemoryMiB and the other ranges).

=== Cause 3 of 9: both Spot price-protection thresholds are accepted together ===
Failing check: ec2.instance-types-from-requirements-two-price-protections-rejected.
AWS:      Smithy: InstanceRequirementsRequest documents, on both SpotMaxPricePercentageOverLowestPrice and MaxSpotPriceAsPercentageOfOptimalOnDemandPrice, "Only one of SpotMaxPricePercentageOverLowestPrice or MaxSpotPriceAsPercentageOfOptimalOnDemandPrice can be specified." A request naming both is refused: HTTP 400, code InvalidParameterValue, message "You can specify either SpotMaxPricePercentageOverLowestPrice or MaxSpotPriceAsPercentageOfOptimalOnDemandPrice to select instance types for Spot Instances based on price. Specify only one of these parameters, and try again." — entirely fixed text. Either threshold ALONE is accepted for the same requirements and returns matches.
Emulator: answers HTTP 200 with a populated InstanceTypes list when both thresholds are set (the recorded replay shows a1.large, c6g.large, c6gd.large, c6gn.large, c7g.large, c7gd.large, c7gn.large, c8g.large, c8gb.large, c8gd.large, c8gn.large, c9g.large, c9gd.large for an arm64/2-vCPU/4096-MiB request — the list itself is environment data, the 200 is the defect).
Why:      a caller that sets both thresholds believes one of them is in force when AWS would have rejected the request outright; the resulting fleet/ASG configuration is accepted here and refused in production.
Fix:      the same handler's InstanceRequirements validation — a mutual-exclusion check on the two price-protection members. (The shape is shared with CreateFleet/RequestSpotFleet/CreateLaunchTemplate, so place the check where every consumer of InstanceRequirementsRequest reaches it.)

=== Cause 4 of 9: a missing required InstanceRequirements attribute is answered with the wrong error code and message ===
Failing check: ec2.instance-types-from-requirements-without-a-required-attribute-rejected.
AWS:      Smithy: InstanceRequirementsRequest.VCpuCount and .MemoryMiB are both @required ("You must specify VCpuCount and MemoryMiB"). Omitting one of them from the nested InstanceRequirements structure is refused as an InstanceRequirements content error, not a top-level missing parameter: HTTP 400, code InvalidParameterValue, message "InstanceRequirements is missing the <member> parameter. Add <member>, and try again." — fixed text "InstanceRequirements is missing the ", " parameter. Add ", ", and try again." with <member> being the omitted member name (VCpuCount or MemoryMiB). This is distinct from omitting the top-level ArchitectureTypes/VirtualizationTypes, which AWS refuses with MissingParameter and "The request must include the <member> parameter. Add the required parameter and retry the request." — the emulator already answers that top-level form correctly and it must not change.
Emulator: answers code MissingParameter with "The request must include the InstanceRequirements.VCpuCount parameter. Add the required parameter and retry the request." — the top-level template, with a dotted path spliced in, for a nested member.
Why:      the error code itself differs (MissingParameter vs InvalidParameterValue), so a client branching on the code mis-routes this refusal; and the message names a parameter path AWS never emits, breaking message-based diagnostics.
Fix:      the same handler's required-member validation — emit the InstanceRequirements-scoped InvalidParameterValue sentence for members inside InstanceRequirements and keep MissingParameter for the top-level request members.

=== Cause 5 of 9: BaselinePerformanceFactors is ignored, so unsupported instance families are never filtered out ===
Failing check: ec2.instance-requirements-unsupported-baseline-family-matches-no-types.
AWS:      Smithy: InstanceRequirementsRequest.BaselinePerformanceFactors -> BaselinePerformanceFactorsRequest.Cpu.References[].InstanceFamily (PerformanceFactorReferenceRequest), documented as "Specify an instance family to use as the baseline reference for CPU performance. All instance types that match your specified attributes will be compared against the CPU performance of the referenced instance family". The same member documents the families that are NOT supported for performance protection: c1, g3 | g3s, hpc7g, m1 | m2, mac1 | mac2 | mac2-m1ultra | mac2-m2 | mac2-m2pro, p3dn | p4d | p5, t1, u-12tb1 | u-18tb1 | u-24tb1 | u-3tb1 | u-6tb1 | u-9tb1 | u7i-12tb | u7in-16tb | u7in-24tb | u7in-32tb. Consequences AWS enforces: (a) a baseline only ever NARROWS the unbaselined selection, (b) a supported baseline reference (e.g. c6i) selects NO instance type from an unsupported family, and (c) a baseline reference that names an unsupported family itself selects nothing at all.
Emulator: the member is accepted and has no effect on selection. With a c6i baseline the emulator still returned types from documented-unsupported families — the replay names c1.medium, m1.large, m1.medium, m1.small (families c1 and m1) — and the unsupported-family baseline probe therefore cannot select nothing either.
Why:      attribute-based instance-type selection with CPU performance protection is the whole point of BaselinePerformanceFactors. A caller that pins a baseline to keep legacy, slow families out of its fleet gets them back anyway here, so a fleet validated against the emulator will be composed differently (and refused or under-performing) against AWS.
Fix:      the GetInstanceTypesFromInstanceRequirements selection logic in the ec2 crate plus the instance-type catalog it reads — apply BaselinePerformanceFactors.Cpu.References as a filter, and treat a reference naming a family on the documented unsupported list as selecting nothing.

=== Cause 6 of 9: CreateFleet refuses an InstanceRequirements override with the wrong code and an emulator-authored message ===
Failing check: ec2.create-fleet-unsupported-baseline-family-rejected.
AWS:      Smithy: CreateFleet input LaunchTemplateConfigs[].Overrides[] is a FleetLaunchTemplateOverridesRequest, which models InstanceRequirements (InstanceRequirementsRequest) — attribute-based selection IS part of the CreateFleet contract. When the requirements resolve to no instance pool (here because the CPU baseline names a family unsupported for performance protection, m1), AWS refuses the fleet: HTTP 400, code InvalidParameterValue, message "We couldn't find any instance pools that match your instance requirements. Change your instance requirements, and try again." — entirely fixed text — and launches nothing from the template. The control in the same flow is that the identical requirements with a supported baseline family (c6i) do resolve to instance types.
Emulator: answers code UnsupportedOperation with the emulator-authored sentence "CreateFleet launches the instances a launch template and the instance type, subnet, Availability Zone, key pair and AMI of an override describe; the override member 'instanceRequirements' is not one this service applies" — i.e. it declares a modelled, supported member unsupported, under a code AWS does not use for this condition.
Why:      the refusal announces that attribute-based selection does not exist rather than that these particular requirements match nothing. A client cannot tell a fixable requirements problem from an unsupported API, cannot retry with adjusted attributes, and sees an error code (UnsupportedOperation) AWS reserves for other conditions. It also contradicts the emulator's own GetInstanceTypesFromInstanceRequirements, which does accept InstanceRequirements.
Fix:      the CreateFleet handler in the ec2 crate — apply Overrides[].InstanceRequirements through the same attribute-based selection used by GetInstanceTypesFromInstanceRequirements, and when it resolves to no pool emit InvalidParameterValue with AWS's "We couldn't find any instance pools..." sentence, leaving no instance launched.

=== Cause 7 of 9: a maintain fleet launches its instance outside the launch template's subnet ===
Failing check: ec2.create-fleet-minimal-request-defaults-to-maintain-and-fulfils-capacity.
AWS:      Smithy: CreateFleet with only LaunchTemplateConfigs + TargetCapacitySpecification is a maintain-type fleet; the placement comes entirely from the launch template, whose LaunchTemplateData.NetworkInterfaces[0].SubnetId names the subnet. The instance the fleet launches is created in exactly that subnet, and DescribeInstances reports Instances[].SubnetId equal to it. (The rest of the contract this check grades — Type 'maintain', ExcessCapacityTerminationPolicy 'termination', ReplaceUnhealthyInstances false, TerminateInstancesWithExpiration false, OnDemandOptions.AllocationStrategy 'lowestPrice', the fleet-<uuid> id shape, an empty Instances list in the create answer, FulfilledCapacity 1.0 — the emulator satisfies; only the subnet diverges.)
Emulator: the fleet fulfils its capacity, but the launched instance reads back a SubnetId that is not the template's NetworkInterfaces[0].SubnetId. Hypothesis: the CreateFleet launch path ignores the template's NetworkInterfaces block and falls back to a default/arbitrary subnet of the VPC.
Why:      subnet placement decides availability zone, route table, NACL and security-group reachability. An instance the fleet puts in another subnet is on another network than the operator provisioned — it can be unreachable, in the wrong AZ for a zonal dependency, or exposed through a route table the template never named.
Fix:      the CreateFleet launch path in the ec2 crate — resolve the effective launch-template version's NetworkInterfaces (and SubnetId) and honour them when creating the fleet's instances, instead of defaulting the placement.

=== Cause 8 of 9: CreateNetworkInsightsPath's unsupported-source-type refusal is worded by the emulator ===
Failing check: ec2.create-network-insights-path.
AWS:      Smithy: CreateNetworkInsightsPath input Source -> NetworkInsightsResourceId (@required). A Source that names no known resource type is refused with HTTP 400, code InvalidParameterValue (the emulator's code is already right) and the message "<source> is not a supported Source type. Supported Source types include: [instance, network-interface, internet-gateway, vpn-gateway, vpc-endpoint, vpc-endpoint-service, vpc-peering-connection, transit-gateway, transit-gateway-attachment]" — the fixed text is " is not a supported Source type. Supported Source types include: [...]" with that exact bracketed type list; the only variable part is the Source value echoed from the request. No path is created.
Emulator: answers the same code but its own sentence, "<source> is not a valid resource type for a path source. Retry the request using one of the following source types: [instance, network-interface, internet-gateway, vpn-gateway, vpc-endpoint, vpc-endpoint-service, vpc-peering-connection, transit-gateway, transit-gateway-attachment]" — same type list, different fixed text.
Why:      the message is part of the contract; clients and operators that match or display AWS's "is not a supported Source type" sentence diverge. This is a DIFFERENT cause from the resolved 20261104T130156Z-ec2-network-insights-path-and-analysis-responses-diverge.md (which covered the missing sourceArn/destinationArn members and the not-found wording) and from the open 20261217T094653Z-ec2-network-insights-paths-lose-their-filteratsource-and.md (which covers the path filters); neither carries this refusal.
Fix:      the CreateNetworkInsightsPath handler's source/destination type classification in the ec2 crate — emit AWS's sentence for an unclassifiable Source (and the corresponding Destination form).

=== Cause 9 of 9: the m8i-flex.2xlarge ENA-queue flow still never completes within a client session ===
Failing check: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected.
AWS:      recorded behavior only, with the published per-type limit as its reference. DescribeInstanceTypes for this type reports NetworkInfo.NetworkCards[0].MaximumEnaQueueCountPerInterface; RunInstances with NetworkInterfaces[0].EnaQueueCount above that maximum is refused with InvalidParameterValue and "The ENA queue count for an interface on network card <card-index> exceeds the maximum allowed value of <maximum>" (fixed text apart from the network-card index and the type's published maximum) and starts no instance, while the same launch at the maximum succeeds and DescribeInstances reads EnaQueueCount back on the primary interface's Attachment. Each stage settles inside a client's session.
Emulator: the check is killed by the harness — "Error: the check timed out: its process outlived its 60s budget and was killed" — so neither the refusal nor the at-the-limit launch and read-back reaches a verdict. Nothing in the replay names the call that held the budget; what it does say is that this flow does not complete against the emulator.
Why:      the whole flexible-ENA-queue contract for this instance type stays unverified, and a client driving it gets no answer inside its session.
Fix:      the ec2 crate's RunInstances ENA-queue validation and the DescribeInstanceTypes network-card data it reads the maximum from, plus whatever in the launch/terminate path for this type does not settle promptly. NOTE: the open issue 20261220T002419Z-ec2-3-net-new-causes-createfleet-s-launch.md already describes this same timeout as its Cause 3 and lists this check in its Issue-Trace-Ids, but the suite report marks this check neither "ALREADY FILED" nor "OWNED by", so its replay key is not carried by that issue; it is restated here so the key is not lost. Fixing either closes both. The sibling per-type checks are owned by 20261218T114440Z-ec2-flexible-ena-queues-describeinstancetypes-omits-the-ena.md.

Traces:   ec2.op-contract-get-instance-types-from-instance-requirements, ec2.instance-types-requirements-invalid-range-rejected, ec2.instance-types-from-requirements-two-price-protections-rejected, ec2.instance-types-from-requirements-without-a-required-attribute-rejected, ec2.instance-requirements-unsupported-baseline-family-matches-no-types, ec2.create-fleet-unsupported-baseline-family-rejected, ec2.create-fleet-minimal-request-defaults-to-maintain-and-fulfils-capacity, ec2.create-network-insights-path, ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected.

## Evidence
Suite simparity-behavioral-aws-v1: 2436/3271 passed (74.5%); service ec2 1496/2004 with 508 failures. Of the 801 failing checks the report lists, 791 are marked "ALREADY FILED" or "OWNED by"; these nine are ec2's share of the ten that are not.

Cause 1 — [mismatch] ec2.op-contract-get-instance-types-from-instance-requirements
  File "check_ec2_op_contract_get_instance_types_from_instance_requirements.py", line 60, in run / line 101, in _error
  AssertionError: expected the call to be rejected, but it SUCCEEDED and returned {'InstanceTypes': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  Request: ArchitectureTypes=['not-a-real-architecture'], VirtualizationTypes=['hvm'], InstanceRequirements={'VCpuCount': {'Min': 1, 'Max': 2}, 'MemoryMiB': {'Min': 512, 'Max': 4096}}
  Expected (AWS): 400 InvalidParameterValue + "Request contains an invalid value 'not-a-real-architecture' for ArchitectureTypes. Valid values: [i386, x86_64, arm64, x86_64_mac, arm64_mac]"
  Actual (emulator): 200, InstanceTypes []

Cause 2 — [mismatch] ec2.instance-types-requirements-invalid-range-rejected
  File "check_ec2_instance_types_requirements_invalid_range_rejected.py", line 30, in run / line 54, in _error
  AssertionError: expected a ClientError, but the call succeeded and returned {'InstanceTypes': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  Request: VCpuCount={'Min': 96, 'Max': 1} (positive control VCpuCount={'Min': 1, 'Max': 96} returns matches)
  Expected (AWS): 400 InvalidParameterValue + "vCpuCount.Min must be less than or equal to vCpuCount.Max."
  Actual (emulator): 200, InstanceTypes []

Cause 3 — [mismatch] ec2.instance-types-from-requirements-two-price-protections-rejected
  File "check_ec2_instance_types_from_requirements_two_price_protections_rejected.py", line 49/31
  AssertionError: the request was accepted instead of refused: {'InstanceTypes': [{'InstanceType': 'a1.large'}, ... {'InstanceType': 'c9gd.large'}], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  Request: both SpotMaxPricePercentageOverLowestPrice=100 and MaxSpotPriceAsPercentageOfOptimalOnDemandPrice=100 (each alone is accepted and returns matches)
  Expected (AWS): 400 InvalidParameterValue + "You can specify either SpotMaxPricePercentageOverLowestPrice or MaxSpotPriceAsPercentageOfOptimalOnDemandPrice to select instance types for Spot Instances based on price. Specify only one of these parameters, and try again."
  Actual (emulator): 200 with a populated list.

Cause 4 — [mismatch] ec2.instance-types-from-requirements-without-a-required-attribute-rejected
  File "check_ec2_instance_types_from_requirements_without_a_required_attribute_rejected.py", line 99, in run
  AssertionError: the request without InstanceRequirements.VCpuCount answered ('MissingParameter', 'The request must include the InstanceRequirements.VCpuCount parameter. Add the required parameter and retry the request.')
  Expected (AWS): ('InvalidParameterValue', 'InstanceRequirements is missing the VCpuCount parameter. Add VCpuCount, and try again.'); likewise for MemoryMiB.
  Already correct in the emulator (do not change): omitting top-level ArchitectureTypes or VirtualizationTypes answers MissingParameter + "The request must include the <member> parameter. Add the required parameter and retry the request."

Cause 5 — [mismatch] ec2.instance-requirements-unsupported-baseline-family-matches-no-types
  File "check_ec2_instance_requirements_unsupported_baseline_family_matches_no_types.py", line 63, in run
  AssertionError: a supported baseline must exclude unsupported families, but selected ['c1.medium', 'm1.large', 'm1.medium', 'm1.small']
  Request: ArchitectureTypes=['x86_64'], VirtualizationTypes=['hvm','paravirtual'], InstanceRequirements={'VCpuCount':{'Min':1,'Max':2},'MemoryMiB':{'Min':1024,'Max':8192},'InstanceGenerations':['current','previous'],'BaselinePerformanceFactors':{'Cpu':{'References':[{'InstanceFamily':'c6i'}]}}}
  Expected (AWS): the baselined selection is a subset of the unbaselined one and contains no type from a family documented as unsupported for performance protection; a baseline naming an unsupported family (e.g. m1) selects nothing.
  Actual (emulator): BaselinePerformanceFactors has no effect on the selection.

Cause 6 — [mismatch] ec2.create-fleet-unsupported-baseline-family-rejected
  File "check_ec2_create_fleet_unsupported_baseline_family_rejected.py", line 123, in run
  AssertionError: a m1 baseline answered ('UnsupportedOperation', "CreateFleet launches the instances a launch template and the instance type, subnet, Availability Zone, key pair and AMI of an override describe; the override member 'instanceRequirements' is not one this service applies")
  Expected (AWS): ('InvalidParameterValue', "We couldn't find any instance pools that match your instance requirements. Change your instance requirements, and try again.") and nothing launched from the template.

Cause 7 — [mismatch] ec2.create-fleet-minimal-request-defaults-to-maintain-and-fulfils-capacity
  File "check_ec2_create_fleet_minimal_request_defaults_to_maintain_and_fulfils_capacity.py", line 190, in run
  AssertionError: the fleet's instance is not in the template's subnet
  The fleet's documented defaults and FulfilledCapacity 1.0 all read back correctly; the launched instance's SubnetId is not the template's NetworkInterfaces[0].SubnetId.

Cause 8 — [mismatch] ec2.create-network-insights-path
  File "check_ec2_create_network_insights_path.py", line 76, in run
  AssertionError: expected message '<source> is not a supported Source type. Supported Source types include: [instance, network-interface, internet-gateway, vpn-gateway, vpc-endpoint, vpc-endpoint-service, vpc-peering-connection, transit-gateway, transit-gateway-attachment]', got '<source> is not a valid resource type for a path source. Retry the request using one of the following source types: [instance, network-interface, internet-gateway, vpn-gateway, vpc-endpoint, vpc-endpoint-service, vpc-peering-connection, transit-gateway, transit-gateway-attachment]'
  Code InvalidParameterValue is already correct; only the fixed text of the message diverges.

Cause 9 — [mismatch] ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected
  Error: the check timed out: its process outlived its 60s budget and was killed
  Nothing graded: neither the over-maximum RunInstances refusal nor the at-maximum launch and EnaQueueCount read-back.

## Steps to Reproduce
Boot the emulator from this checkout and point a boto3 ec2 client at it.

Cause 1: ec2.get_instance_types_from_instance_requirements(ArchitectureTypes=['not-a-real-architecture'], VirtualizationTypes=['hvm'], InstanceRequirements={'VCpuCount': {'Min': 1, 'Max': 2}, 'MemoryMiB': {'Min': 512, 'Max': 4096}}). Expect 400 InvalidParameterValue with "Request contains an invalid value 'not-a-real-architecture' for ArchitectureTypes. Valid values: [i386, x86_64, arm64, x86_64_mac, arm64_mac]"; the emulator answers 200 with InstanceTypes [].

Cause 2: the same call with ArchitectureTypes=['x86_64'] and InstanceRequirements={'VCpuCount': {'Min': 96, 'Max': 1}, 'MemoryMiB': {'Min': 512, 'Max': 4096}}. Expect 400 InvalidParameterValue "vCpuCount.Min must be less than or equal to vCpuCount.Max."; the emulator answers 200 with InstanceTypes []. Run the same shape with Min=1, Max=96 as the positive control.

Cause 3: the same call with ArchitectureTypes=['arm64'], InstanceRequirements={'VCpuCount': {'Min': 2, 'Max': 2}, 'MemoryMiB': {'Min': 4096, 'Max': 4096}, 'SpotMaxPricePercentageOverLowestPrice': 100, 'MaxSpotPriceAsPercentageOfOptimalOnDemandPrice': 100}. Expect 400 InvalidParameterValue with the "You can specify either ... Specify only one of these parameters, and try again." sentence; the emulator answers 200 with matches. Repeat with each threshold alone to confirm both are individually accepted.

Cause 4: with a boto3 client built with Config(parameter_validation=False), send the same request with InstanceRequirements['VCpuCount'] deleted, then with ['MemoryMiB'] deleted. Expect 400 InvalidParameterValue "InstanceRequirements is missing the <member> parameter. Add <member>, and try again."; the emulator answers MissingParameter with the top-level sentence. Also delete top-level ArchitectureTypes and VirtualizationTypes to confirm those keep answering MissingParameter.

Cause 5: page get_instance_types_from_instance_requirements with ArchitectureTypes=['x86_64'], VirtualizationTypes=['hvm','paravirtual'], InstanceRequirements={'VCpuCount': {'Min': 1, 'Max': 2}, 'MemoryMiB': {'Min': 1024, 'Max': 8192}, 'InstanceGenerations': ['current','previous']} once without BaselinePerformanceFactors and once with {'Cpu': {'References': [{'InstanceFamily': 'c6i'}]}}. The baselined set must be a subset of the unbaselined one and must contain no c1/m1/m2/t1/g3/hpc7g/mac*/p3dn/p4d/p5/u-* type; then repeat with InstanceFamily 'm1' and expect an empty selection.

Cause 6: create a launch template with an ImageId only, then ec2.create_fleet(Type='instant', LaunchTemplateConfigs=[{'LaunchTemplateSpecification': {'LaunchTemplateId': <lt>, 'Version': '$Latest'}, 'Overrides': [{'SubnetId': <subnet>, 'InstanceRequirements': {...with BaselinePerformanceFactors.Cpu.References=[{'InstanceFamily': 'm1'}]}}]}], TargetCapacitySpecification={'TotalTargetCapacity': 1, 'DefaultTargetCapacityType': 'on-demand'}). Expect InvalidParameterValue + "We couldn't find any instance pools that match your instance requirements. Change your instance requirements, and try again." and no instance launched; the emulator answers UnsupportedOperation with its own sentence about 'instanceRequirements'.

Cause 7: create a launch template whose LaunchTemplateData has InstanceType t3.micro and NetworkInterfaces=[{'DeviceIndex': 0, 'SubnetId': <a specific subnet>}], then ec2.create_fleet(LaunchTemplateConfigs=[{'LaunchTemplateSpecification': {'LaunchTemplateId': <lt>, 'Version': '$Latest'}}], TargetCapacitySpecification={'TotalTargetCapacity': 1, 'DefaultTargetCapacityType': 'on-demand'}). Poll describe_fleet_instances until one ActiveInstance and FulfilledCapacity 1.0, then describe_instances for it: its SubnetId must equal the template's subnet.

Cause 8: ec2.create_network_insights_path(Source='sim2real-unclassifiable-source', Destination=<an eni id>, Protocol='tcp', ClientToken=<token>). Expect InvalidParameterValue with "<source> is not a supported Source type. Supported Source types include: [instance, network-interface, internet-gateway, vpn-gateway, vpc-endpoint, vpc-endpoint-service, vpc-peering-connection, transit-gateway, transit-gateway-attachment]" and no path created.

Cause 9: ec2.describe_instance_types(InstanceTypes=['m8i-flex.2xlarge']) and read NetworkInfo.NetworkCards[0].MaximumEnaQueueCountPerInterface; then run_instances with NetworkInterfaces=[{'DeviceIndex': 0, 'SubnetId': <subnet>, 'Groups': [<sg>], 'EnaQueueCount': <maximum + 4>}] expecting InvalidParameterValue, then the identical call at the maximum expecting success and the Attachment reading that EnaQueueCount back. Time the whole flow: against the emulator the 60 s budget expires first.

Replay: ec2.op-contract-get-instance-types-from-instance-requirements, ec2.instance-types-requirements-invalid-range-rejected, ec2.instance-types-from-requirements-two-price-protections-rejected, ec2.instance-types-from-requirements-without-a-required-attribute-rejected, ec2.instance-requirements-unsupported-baseline-family-matches-no-types, ec2.create-fleet-unsupported-baseline-family-rejected, ec2.create-fleet-minimal-request-defaults-to-maintain-and-fulfils-capacity, ec2.create-network-insights-path, ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected.
