Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-application-status-check-aggregation-value-refused-and-excluded-kept
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-application-status-check-aggregation-value-refused-and-excluded-kept ec2-application-status-check-ip-scope-off-enum-refused ec2-application-status-check-ip-version-outside-enum-rejected ec2-application-status-check-port-bounds ec2-application-status-check-protocol-value-validation ec2-associate-networking-flex-cost-allocation-policy-id-length ec2-fca-policy-association-resource-id-count-bound ec2-flex-cost-allocation-policy-id-pattern ec2-capacity-manager-metric-data-filter-dimension-length ec2-capacity-manager-metric-period-granularity ec2-capacity-manager-supportability-scores-capacity-amount-minimum ec2-capacity-manager-supportability-unit-outside-enum ec2-capacity-supportability-list-limits ec2-create-flex-cost-allocation-policy-two-reporting-granularities-rejected ec2-create-networking-fca-policy-invalid-cidr-range-refused ec2-create-networking-fca-policy-reporting-granularity-count ec2-fca-instance-policy-cidr-prefix-count-bound ec2-fca-instance-policy-cidr-range-embedded-ipv4-refused ec2-fca-policy-cidr-label-charset ec2-fca-policy-cidr-label-length ec2-fca-policy-cidr-prefix-count-bound ec2-fca-policy-cidr-range-length-bounds ec2-flex-cost-allocation-cidr-label-length-bound ec2-networking-flex-cost-allocation-cidr-label-pattern ec2-networking-flex-cost-allocation-policy-cidr-prefix-count-bounds ec2-networking-flex-cost-allocation-policy-dimension-outside-enum-rejected ec2-networking-flex-cost-allocation-policy-dimensions-limit ec2-networking-flex-cost-allocation-policy-resource-type-outside-enum-rejected ec2-create-secondary-network-type-value-refused ec2-create-snapshots-copy-tags-from-source-value-refused ec2-create-vpc-encryption-control-egress-only-igw-exclusion-outside-enum ec2-create-vpc-encryption-control-exclusion-outside-enum ec2-create-vpc-encryption-control-exclusion-value-rejected ec2-create-vpc-encryption-control-lambda-exclusion-outside-enum ec2-create-vpc-encryption-control-lattice-exclusion-outside-enum ec2-create-vpc-encryption-control-peering-exclusion-outside-enum-rejected ec2-create-vpc-encryption-exclusion-outside-enum ec2-create-vpc-encryption-global-accelerator-exclusion-enum ec2-vpc-tenancy-host-and-miscased-value-refused-dedicated-kept ec2-vvd-traj-vpc-tag-spec-mistakes-and-filter-lookup ec2-create-network-insights-path-filter-destination-address-malformed-refused ec2-create-network-insights-path-filter-source-address-length ec2-create-network-insights-path-filter-source-address-malformed ec2-network-insights-path-destination-filter-source-port-bound ec2-network-insights-path-destination-filter-to-port-range ec2-network-insights-path-destination-ip-fifteen-character-bound ec2-network-insights-path-destination-ip-grammar ec2-network-insights-path-destination-port-bound ec2-network-insights-path-filter-destination-address-length ec2-network-insights-path-filter-destination-from-port-bounds ec2-network-insights-path-protocol-value-outside-enum-refused ec2-network-insights-path-source-ip-length ec2-network-insights-path-source-ip-pattern ec2-network-insights-path-source-port-range-upper-bound ec2-vpc-endpoint-dns-record-ip-type-enum ec2-vpce-traj-endpoint-lookup-mistakes
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|AssociateNetworkingFlexCostAllocationPolicy|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|AssociateNetworkingFlexCostAllocationPolicy|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateSecondaryNetwork|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateSecondaryNetwork|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateSnapshots|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateSnapshots|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateNetworkInsightsPath|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateNetworkInsightsPath|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateVpcEndpoint|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateVpcEndpoint|4xx->4xx|$.Response.Errors.Error.Message
Issue-Related: 20261217T094653Z-ec2-dryrun-is-answered-after-parameter-validation-on.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b86b83ec27debed2fb097e8c76de0ff620d743b5

# ec2 out-of-enum and malformed-value refusals answer ValidationError on ten more operations

> _Note: this issue was identified against the code base at commit `b86b83ec27debed2fb097e8c76de0ff620d743b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplicationStatusCheck

## Description
10 causes. A value outside a modelled enum, length or pattern is refused with Error.Code 'ValidationError' and the generic Smithy sentence '<n> validation error(s) detected: Value '<v>' at '<member>' failed to satisfy constraint: ...'. EC2 refuses these with the operation's own code and its own sentence naming the parameter and its allowed values. Status 400 matches; code and message do not. The rejected value and the member name are request-derived; the allowed-value list and the fixed text are AWS's. Related open issues that do NOT carry these replay keys: 20261217T064940Z-ec2-out-of-enum-parameter-refusals-answer-validationerror.md and 20261217T064940Z-ec2-length-range-pattern-and-attribute-name-refusals.md.

Cause 1 of 10: CreateApplicationStatusCheck Aggregation.
  AWS: 400 InvalidParameterValue, "Invalid value '<value>' for parameter Aggregation. Allowed values: [included, excluded]."
  Emulator: 400 ValidationError, "1 validation error detected: Value 'partial' at 'aggregation' failed to satisfy constraint: Member must satisfy enum value set: [included, excluded]".
  Why: clients keyed on InvalidParameterValue treat the refusal as a protocol fault.
  Fix: CreateApplicationStatusCheck validation and its error serializer.
  Traces: ec2-application-status-check-aggregation-value-refused-and-excluded-kept#task#1

Cause 2 of 10: AssociateNetworkingFlexCostAllocationPolicy FcaPolicyId.
  AWS: 400 InvalidFlexCostAllocationPolicyID.Malformed, 'Invalid flex-cost-allocation-policy id: <id>'.
  Emulator: 400 ValidationError reporting both the length and the regex constraint.
  Why: the id-malformed code a client retries on is never sent.
  Fix: that operation's id validation.
  Traces: ec2-associate-networking-flex-cost-allocation-policy-id-length#task#3

Cause 3 of 10: GetCapacityManagerMetricData FilterBy dimension.
  AWS: 400 InvalidParameterValue, "The FilterBy dimension(s) '<value>' aren't valid."
  Emulator: 400 ValidationError with the length and enum constraint sentences.
  Fix: GetCapacityManagerMetricData validation.
  Traces: ec2-capacity-manager-metric-data-filter-dimension-length#task#1

Cause 4 of 10: GetCapacityManagerSupportabilityScores CapacityUnit.
  AWS: 400 InvalidParameterValue, "The value '<value>' for CapacityUnit isn't valid. Valid values: vcpus, instances."
  Emulator: 400 ValidationError on 'capacityUnit'.
  Fix: that operation's validation.
  Traces: ec2-capacity-manager-supportability-scores-capacity-amount-minimum#task#2

Cause 5 of 10: CreateNetworkingFlexCostAllocationPolicy reportingGranularity.
  AWS: 400 InvalidParameterValue, "Value for parameter 'NatFcaPolicyDocument' is not valid. Reason: reportingGranularity is required and must contain exactly one value".
  Emulator: 400 ValidationError on 'natFcaPolicyDocument.reportingGranularity'.
  Fix: that operation's validation.
  Traces: ec2-create-flex-cost-allocation-policy-two-reporting-granularities-rejected#task#2

Cause 6 of 10: CreateSecondaryNetwork NetworkType.
  AWS: 400 InvalidParameterValue, 'Invalid secondary network type <value>. The secondary network type must be one of the following: [rdma]'.
  Emulator: 400 ValidationError whose enum set is '[rdma, virtual-edge]' — it also admits a value AWS does not.
  Fix: CreateSecondaryNetwork validation.
  Traces: ec2-create-secondary-network-type-value-refused#task#1

Cause 7 of 10: CreateSnapshots CopyTagsFromSource.
  AWS: 400 InvalidParameterValue, 'CopyTagsFromSource parameter must be volume.' Smithy: CreateSnapshots.CopyTagsFromSource targets enum CopyTagsFromSource.
  Emulator: 400 ValidationError on 'copyTagsFromSource'.
  Fix: CreateSnapshots validation.
  Traces: ec2-create-snapshots-copy-tags-from-source-value-refused#task#2

Cause 8 of 10: CreateVpc VpcEncryptionControl exclusions.
  AWS: 400 InvalidParameterValue, 'Exclusions must be one of: [enable, disable]'.
  Emulator: 400 ValidationError naming the individual exclusion member.
  Fix: CreateVpc validation.
  Traces: ec2-create-vpc-encryption-control-egress-only-igw-exclusion-outside-enum#task#1

Cause 9 of 10: CreateNetworkInsightsPath filter addresses.
  AWS: 400 InvalidParameterValue, 'FilterAtSource.DestinationAddress (<value>) is not valid'.
  Emulator: 400 ValidationError with length and regex constraint sentences.
  Fix: CreateNetworkInsightsPath validation.
  Traces: ec2-create-network-insights-path-filter-destination-address-malformed-refused#task#5

Cause 10 of 10: CreateVpcEndpoint DnsOptions.DnsRecordIpType.
  AWS: 400 InvalidDnsRecordIpType, 'Unrecognized VPC Endpoint Dns Record IP Type <value>, expected one of [ipv4, ipv6, dualstack, service-defined]'.
  Emulator: 400 ValidationError with the enum set in a different order.
  Fix: CreateVpcEndpoint validation.
  Traces: ec2-vpc-endpoint-dns-record-ip-type-enum#task#3

## Evidence
Replay of simparity-wire-aws-v1 (ec2, 10 mismatch clusters). Representative: fixture ec2-application-status-check-aggregation-value-refused-and-excluded-kept step task#1 — expected Code 'InvalidParameterValue' Message "Invalid value 'partial' for parameter Aggregation. Allowed values: [included, excluded]."; actual Code 'ValidationError' Message "1 validation error detected: Value 'partial' at 'aggregation' failed to satisfy constraint: Member must satisfy enum value set: [included, excluded]". Nine further clusters, one per operation, in the description.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Send each named operation with the out-of-enum/over-length value from the cited step and read $.Response.Errors.Error.Code and .Message.
