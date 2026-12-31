Issue-Source: trace-sweep-divergence
Issue-Trace: create-fleet-reserved-capacity-allocation-strategy-enum
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-fleet-reserved-capacity-allocation-strategy-enum ec2-create-fleet-allowed-instance-type-entry-over-length-refused-past-dry-run ec2-create-fleet-default-target-capacity-type-outside-enum-refused ec2-create-fleet-dry-run-admits-burstable-performance-outside-enum ec2-create-fleet-launch-template-name-pattern ec2-create-fleet-oversized-allowed-list-answered-by-dry-run-and-template-lookup ec2-create-fleet-reservation-type-outside-allowed-values ec2-create-fleet-reserved-capacity-fallback-market-type-refused ec2-create-fleet-spot-allocation-strategy-enum ec2-create-fleet-spot-interruption-behavior-outside-its-enum-refused ec2-create-fleet-target-capacity-unit-type-enum-refused ec2-create-fleet-type-outside-allowed-values-rejected ec2-fleet-allowed-instance-type-pattern ec2-fleet-instance-requirements-accelerator-manufacturer-outside-enum-rejected ec2-fleet-instance-requirements-local-storage-outside-enum-rejected ec2-fleet-on-demand-allocation-strategy-enum ec2-fleet-override-accelerator-name-outside-enum-rejected ec2-fleet-override-placement-tenancy-unrecognized ec2-access-scope-packet-header-protocol-values ec2-get-instance-types-from-requirements-cpu-manufacturer-enum ec2-get-instance-types-from-requirements-local-storage-values ec2-instance-requirements-accelerator-manufacturer-enum ec2-instance-requirements-accelerator-type-outside-enum ec2-instance-requirements-allowed-type-length-limit ec2-instance-requirements-burstable-performance-enum-values ec2-instance-requirements-excluded-type-length-bound ec2-instance-requirements-excluded-type-pattern ec2-instance-requirements-instance-generation-enum ec2-instance-requirements-virtualization-type-values ec2-instance-types-from-requirements-allowed-list-size-bound ec2-instance-types-from-requirements-architecture-value-refused ec2-instance-types-from-requirements-bare-metal-values ec2-instance-types-from-requirements-excluded-count-bounds ec2-instance-types-from-requirements-local-storage-type-enum ec2-instance-connect-endpoint-ip-address-type-values ec2-instance-metadata-defaults-http-endpoint-enum ec2-instance-metadata-defaults-http-tokens-values ec2-instance-metadata-defaults-tags-option-outside-enum-refused ec2-modify-account-vpc-encryption-control-vpc-lattice-enum ec2-modify-encryption-control-egress-only-exclusion-enum ec2-modify-vpc-encryption-control-vgw-exclusion-enum-refused ec2-vpc-encryption-control-exclusion-enum ec2-vpc-encryption-control-exclusion-state-enum ec2-vpc-encryption-control-global-accelerator-exclusion-outside-enum-rejected ec2-vpc-encryption-control-lambda-exclusion-outside-enable-disable-refused ec2-vpc-encryption-control-peering-exclusion-enum ec2-multicast-domain-igmpv2-support-enum ec2-transit-gateway-multicast-domain-auto-accept-value-refused ec2-network-acl-entry-rule-action-outside-allow-deny-refused ec2-transit-gateway-dns-support-off-enum-refused
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateFleet|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateFleet|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateNetworkInsightsAccessScope|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateNetworkInsightsAccessScope|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|GetInstanceTypesFromInstanceRequirements|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|GetInstanceTypesFromInstanceRequirements|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateInstanceConnectEndpoint|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateInstanceConnectEndpoint|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ModifyInstanceMetadataDefaults|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ModifyInstanceMetadataDefaults|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ModifyAccountVpcEncryptionControl|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ModifyAccountVpcEncryptionControl|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ModifyVpcEncryptionControl|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ModifyVpcEncryptionControl|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateTransitGatewayMulticastDomain|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateTransitGatewayMulticastDomain|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateNetworkAclEntry|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateNetworkAclEntry|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateTransitGateway|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateTransitGateway|4xx->4xx|$.Response.Errors.Error.Message
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# ec2 out-of-enum parameter refusals answer ValidationError with the generic Smithy constraint message

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFleet

## Description
10 causes. When a request carries a value outside a modelled enum, the emulator answers the generic Smithy constraint report -- Error.Code 'ValidationError' and Error.Message "1 validation error detected: Value '<value>' at '<wire path>' failed to satisfy constraint: Member must satisfy enum value set: [<members>]" -- on every EC2 operation. EC2 does not serve that error class for out-of-enum values: it answers Error.Code 'InvalidParameterValue' with the operation's own sentence. The code is the same for all ten causes; the required sentence differs per operation, so each is listed with its template.

Smithy (services/service-com-amazonaws-ec2-amazonec2): the enum members are modelled (e.g. GetSpotPlacementScores.TargetCapacityUnitType -> TargetCapacityUnitType), but the bound operations declare errors: [] -- ec2Query carries the code in the body, so the code and wording below are recorded behavior only, taken from each fixture's recorded response.

Cause 1 of 10: CreateFleet, ReservedCapacityOptions.AllocationStrategy outside its enum. AWS: 400, 'InvalidParameterValue', message 'AllocationStrategy must be "prioritized"' -- all fixed text; the quoted value is the member's one legal value. Emulator: 400, 'ValidationError', "1 validation error detected: Value 'lowest-price' at 'reservedCapacityOptions.allocationStrategy' failed to satisfy constraint: Member must satisfy enum value set: [prioritized]". Traces: create-fleet-reserved-capacity-allocation-strategy-enum#task#1 (cluster of 32 steps, covering CreateFleet Type, SpotOptions.AllocationStrategy, SpotOptions.InstanceInterruptionBehavior, TargetCapacitySpecification.DefaultTargetCapacityType, TargetCapacityUnitType, InstanceRequirements members and LaunchTemplateName pattern).

Cause 2 of 10: CreateNetworkInsightsAccessScope, PacketHeaderStatement.Protocols outside [tcp, udp]. AWS: 400, 'InvalidParameterValue', 'Protocol (icmp) is not valid' -- fixed text 'Protocol (' , ') is not valid'; the value is the rejected protocol from the request. Emulator: 'ValidationError' + "...at 'matchPaths.1.member.destination.packetHeaderStatement.protocols.1.member' failed to satisfy constraint: Member must satisfy enum value set: [tcp, udp]". Traces: ec2-access-scope-packet-header-protocol-values#task#1.

Cause 3 of 10: GetInstanceTypesFromInstanceRequirements, InstanceRequirements.CpuManufacturers outside its enum. AWS: 400, 'InvalidParameterValue', "The value 'arm' for CpuManufacturers is not valid. Valid values: [intel, amd, amazon-web-services, apple]" -- fixed text "The value '", "' for ", ' is not valid. Valid values: ['; variables are the rejected value, the member name as AWS spells it in the message, and the member's legal set. Emulator: 'ValidationError' + the generic report. Traces: ec2-get-instance-types-from-requirements-cpu-manufacturer-enum#task#1 (cluster of 23 steps across AcceleratorManufacturers, AcceleratorTypes, BareMetal, BurstablePerformance, InstanceGenerations, LocalStorage, LocalStorageTypes, VirtualizationTypes and the allowed/excluded instance-type lists).

Cause 4 of 10: CreateInstanceConnectEndpoint, IpAddressType outside its enum. AWS: 400, 'InvalidParameterValue', "The value for ipAddressType isn't valid. Valid values: ipv4, ipv6, dualstack" -- note AWS lists the legal values in its own order, not the model's. Emulator: 'ValidationError' + "...enum value set: [ipv4, dualstack, ipv6]". Traces: ec2-instance-connect-endpoint-ip-address-type-values#task#5.

Cause 5 of 10: ModifyInstanceMetadataDefaults, HttpEndpoint outside its enum. AWS: 400, 'InvalidParameterValue', 'Invalid value for HttpEndpoint. Expected "enabled", "disabled", or "no-preference".' -- fixed text apart from the member name. Emulator: 'ValidationError' + the generic report. Traces: ec2-instance-metadata-defaults-http-endpoint-enum#task#4 (cluster also covers HttpTokens and InstanceMetadataTags).

Cause 6 of 10: ModifyAccountVpcEncryptionControl, per-service exclusion member outside [enable, disable]. AWS: 400, 'InvalidParameterValue', 'Value (exclude) for parameter vpcLattice is invalid. Must be one of: enable, disable' -- fixed text 'Value (', ') for parameter ', ' is invalid. Must be one of: '; variables are the rejected value, the member's wire name and its legal set. Emulator: 'ValidationError' + the generic report. Traces: ec2-modify-account-vpc-encryption-control-vpc-lattice-enum#task#1.

Cause 7 of 10: ModifyVpcEncryptionControl, any exclusion member outside [enable, disable]. AWS: 400, 'InvalidParameterValue', 'Exclusions must be one of: [enable, disable]' -- entirely fixed text, and notably NOT per-member. Emulator: 'ValidationError' + "Value 'allow' at 'egressOnlyInternetGatewayExclusion' ...". Traces: ec2-modify-encryption-control-egress-only-exclusion-enum#task#4 (cluster of 10 steps across the egress-only, VGW, peering, lambda, global-accelerator and state exclusions).

Cause 8 of 10: CreateTransitGatewayMulticastDomain, Options.Igmpv2Support outside [enable, disable]. AWS: 400, 'InvalidParameterValue', 'Value (enabled) for parameter Igmpv2Support is invalid.' -- fixed text with the rejected value and the PascalCase parameter name interpolated, and no valid-value list. Emulator: 'ValidationError' + the generic report. Traces: ec2-multicast-domain-igmpv2-support-enum#task#3 (cluster also covers AutoAcceptSharedAssociations).

Cause 9 of 10: CreateNetworkAclEntry, RuleAction outside [allow, deny]. AWS: 400, 'InvalidParameterValue', 'Value (reject) for parameter ruleAction is invalid. Not a valid action.' -- fixed text with the rejected value and the member's wire name. Emulator: 'ValidationError' + the generic report. Traces: ec2-network-acl-entry-rule-action-outside-allow-deny-refused#task#3.

Cause 10 of 10: CreateTransitGateway, Options.DnsSupport outside [enable, disable]. AWS: 400, 'InvalidParameterValue', 'Value (enabled) for parameter DnsSupport is invalid.' Emulator: 'ValidationError' + the generic report. Traces: ec2-transit-gateway-dns-support-off-enum-refused#task#2.

Why: an SDK or client that branches on Error.Code sees an error class EC2 never returns for a bad parameter value. Retry/classification logic keyed on 'InvalidParameterValue' never fires, and operator-facing text loses the parameter-specific guidance AWS gives.

Fix: the shared request-validation layer of the ec2 service crate -- the component that renders Smithy constraint violations into an ec2Query Response/Errors/Error body. It must map an enum violation to 'InvalidParameterValue' and let each operation's handler supply its own message template rather than emitting the generic 'N validation error(s) detected' sentence.

Related open issue 20261209T142827Z-ec2-out-of-enum-parameter-values-refused-with.md owns the same fault for ModifyInstanceMaintenanceOptions, ModifyInstanceMetadataOptions and CreatePlacementGroup; none of the ten causes above are covered by it (the replay reports no owner for them).

## Evidence
Representative (create-fleet-reserved-capacity-allocation-strategy-enum#task#1, CreateFleet): expected status 400 with $.Response.Errors.Error.Code 'InvalidParameterValue' and $.Response.Errors.Error.Message 'AllocationStrategy must be "prioritized"'; actual status 400 with Code 'ValidationError' and Message "1 validation error detected: Value 'lowest-price' at 'reservedCapacityOptions.allocationStrategy' failed to satisfy constraint: Member must satisfy enum value set: [prioritized]". The other nine causes diverge identically on Code (always 'InvalidParameterValue' -> 'ValidationError') and each on its own Message, quoted per cause in the description. Cluster sizes: 32, 2, 23, 2, 4, 1, 10, 2, 1, 1 steps.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture create-fleet-reserved-capacity-allocation-strategy-enum, step task#1: CreateFleet with ReservedCapacityOptions.AllocationStrategy='lowest-price'.
3. Read $.Response.Errors.Error.Code and .Message from the 400 body: Code is 'ValidationError' instead of 'InvalidParameterValue'.
4. Repeat for each fixture#step in trace_ids; each sends one out-of-enum value to its operation and reads the same two fields.
