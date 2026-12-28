Issue-Source: trace-sweep-divergence
Issue-Trace: create-fleet-reserved-capacity-allocation-strategy-enum
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-fleet-reserved-capacity-allocation-strategy-enum ec2-create-fleet-allowed-instance-type-entry-over-length-refused-past-dry-run ec2-create-fleet-dry-run-admits-burstable-performance-outside-enum ec2-create-fleet-launch-template-name-pattern ec2-create-fleet-oversized-allowed-list-answered-by-dry-run-and-template-lookup ec2-create-fleet-reserved-capacity-fallback-market-type-refused ec2-create-fleet-spot-allocation-strategy-enum ec2-create-fleet-type-outside-allowed-values-rejected ec2-fleet-dry-run-override-metadata-http-tokens ec2-fleet-instance-requirements-accelerator-manufacturer-outside-enum-rejected ec2-fleet-instance-requirements-local-storage-outside-enum-rejected ec2-fleet-override-placement-tenancy-unrecognized ec2-access-scope-packet-header-protocol-values ec2-account-vpc-encryption-control-dry-run-answers-before-exclusion-value-check ec2-modify-account-vpc-encryption-control-vpc-lattice-enum ec2-image-block-public-access-dry-run-precedes-state-validation ec2-instance-connect-endpoint-ip-address-type-values ec2-instance-metadata-defaults-http-tokens-values ec2-modify-vpn-tunnel-options-unknown-connection-precedes-round-range ec2-spot-placement-target-capacity-range ec2-transit-gateway-peering-unknown-gateway-not-found-dry-run-answers-dry-run-operation ec2-vpc-peering-multipath-mode-unknown-value-refused
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateFleet|4xx->4xx|status
Issue-Key: ec2|CreateNetworkInsightsAccessScope|4xx->4xx|status
Issue-Key: ec2|ModifyAccountVpcEncryptionControl|4xx->4xx|status
Issue-Key: ec2|EnableImageBlockPublicAccess|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|EnableImageBlockPublicAccess|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|EnableImageBlockPublicAccess|4xx->4xx|status
Issue-Key: ec2|CreateInstanceConnectEndpoint|4xx->4xx|status
Issue-Key: ec2|ModifyInstanceMetadataDefaults|4xx->4xx|status
Issue-Key: ec2|ModifyVpnTunnelOptions|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ModifyVpnTunnelOptions|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ModifyVpnTunnelOptions|4xx->4xx|status
Issue-Key: ec2|GetSpotPlacementScores|4xx->4xx|status
Issue-Key: ec2|CreateTransitGatewayPeeringAttachment|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateTransitGatewayPeeringAttachment|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateTransitGatewayPeeringAttachment|4xx->4xx|status
Issue-Key: ec2|CreateVpcPeeringConnection|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateVpcPeeringConnection|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateVpcPeeringConnection|4xx->4xx|status
Issue-Related: 20261217T064940Z-ec2-length-range-pattern-and-attribute-name-refusals.md
Issue-Related: 20261217T064940Z-ec2-out-of-enum-parameter-refusals-answer-validationerror.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# ec2 DryRun is evaluated after input validation, so a dry run is refused instead of answering DryRunOperation

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFleet

## Description
10 causes, one fault: the emulator runs parameter validation before it honours DryRun. On EC2, DryRun=true is answered first -- the request is authorized and then short-circuited with HTTP 412, Error.Code 'DryRunOperation', Error.Message 'Request would have succeeded, but DryRun flag is set.' (entirely fixed text, no interpolation) -- without the request body's enum/range values being validated. The emulator instead validates first and answers HTTP 400 with Code 'ValidationError' and the generic "1 validation error detected: ..." message, so the dry run never reports the DryRunOperation outcome.

Smithy (services/service-com-amazonaws-ec2-amazonec2): DryRun is a modelled input member on every operation below (e.g. ModifyInstanceCpuOptions.DryRun -> Boolean, DescribeDhcpOptions.DryRun). The operations declare errors: [], so the 412/'DryRunOperation'/message triple is recorded behavior only, taken verbatim from each fixture's recorded response -- and it is the same triple in all ten.

Cause 1 of 10: CreateFleet with DryRun=true and ReservedCapacityOptions.AllocationStrategy outside its enum. AWS: 412 DryRunOperation. Emulator: 400 ValidationError ("... 'reservedCapacityOptions.allocationStrategy' ... enum value set: [prioritized]"). Traces: create-fleet-reserved-capacity-allocation-strategy-enum#task#3 (cluster of 14 CreateFleet dry runs).

Cause 2 of 10: CreateNetworkInsightsAccessScope with DryRun=true and an out-of-enum protocol. Traces: ec2-access-scope-packet-header-protocol-values#task#3.

Cause 3 of 10: ModifyAccountVpcEncryptionControl with DryRun=true and an out-of-enum per-service exclusion. Traces: ec2-account-vpc-encryption-control-dry-run-answers-before-exclusion-value-check#task#2 (cluster of 2).

Cause 4 of 10: EnableImageBlockPublicAccess with DryRun=true and ImageBlockPublicAccessState='block-all-sharing'. The fixture name states the rule explicitly: dry run precedes state validation. Traces: ec2-image-block-public-access-dry-run-precedes-state-validation#task#1 (cluster of 2).

Cause 5 of 10: CreateInstanceConnectEndpoint with DryRun=true and IpAddressType='ipv5'. Traces: ec2-instance-connect-endpoint-ip-address-type-values#task#4.

Cause 6 of 10: ModifyInstanceMetadataDefaults with DryRun=true and HttpTokens='Required' (wrong case). Traces: ec2-instance-metadata-defaults-http-tokens-values#task#2.

Cause 7 of 10: ModifyVpnTunnelOptions with DryRun=true and TunnelOptions.Phase1AdditionalKeyExchanges[].AdditionalKeyExchangeRound above its maximum. Traces: ec2-modify-vpn-tunnel-options-unknown-connection-precedes-round-range#task#2.

Cause 8 of 10: GetSpotPlacementScores with DryRun=true and TargetCapacity above the modelled @range max 2000000000. Traces: ec2-spot-placement-target-capacity-range#task#3.

Cause 9 of 10: CreateTransitGatewayPeeringAttachment with DryRun=true and Options.MultipathResilienceMode outside [always-on]. Traces: ec2-transit-gateway-peering-unknown-gateway-not-found-dry-run-answers-dry-run-operation#task#2.

Cause 10 of 10: CreateVpcPeeringConnection with DryRun=true and RequesterPeeringConnectionOptions.MultipathResilienceMode outside [always-on]. Traces: ec2-vpc-peering-multipath-mode-unknown-value-refused#task#6.

Why: DryRun is how a client asks 'would this be permitted?' without mutating anything. A client that dry-runs a template before applying it gets a 400 refusal describing a parameter problem that AWS would not have reported at this stage, and tooling that treats 412/DryRunOperation as 'ok, proceed' reads a hard failure instead. The ordering is also observable as a precedence rule in its own right: on AWS a dry run masks downstream validation entirely.

Fix: the ec2 crate's request pipeline ordering -- the DryRun gate must run ahead of the Smithy constraint validator for every operation that models DryRun, not after it.

Related open issues 20261123T135115Z-ec2-launch-path-dryrun-precedence-and-network-interface.md, 20261206T073215Z-ec2-launch-path-requests-that-aws-refuses-are.md and 20261216T053217Z-ec2-runinstances-answers-dryrunoperation-before-resolving-the-request.md own the same precedence fault on RunInstances only; the replay reports no owner for any of the ten causes above.

## Evidence
Representative (create-fleet-reserved-capacity-allocation-strategy-enum#task#3, CreateFleet): expected status 412 with Code 'DryRunOperation' and Message 'Request would have succeeded, but DryRun flag is set.'; actual status 400 with Code 'ValidationError' and Message "1 validation error detected: Value 'lowest-price' at 'reservedCapacityOptions.allocationStrategy' failed to satisfy constraint: Member must satisfy enum value set: [prioritized]". All nine other clusters report the identical divergence key shape status=412->400 with Code 'DryRunOperation'->'ValidationError' and the same expected message; cluster sizes 14, 1, 2, 2, 1, 1, 1, 1, 1, 1.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Fixture create-fleet-reserved-capacity-allocation-strategy-enum, step task#3: CreateFleet with DryRun=true plus one out-of-enum member.
3. Observe HTTP 400 / 'ValidationError' where the recording has HTTP 412 / 'DryRunOperation'.
4. Repeat for each fixture#step in trace_ids; each sets DryRun=true alongside one invalid member.
