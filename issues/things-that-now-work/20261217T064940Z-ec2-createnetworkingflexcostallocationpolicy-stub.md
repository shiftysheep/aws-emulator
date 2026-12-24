Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-create-networking-fca-policy-invalid-cidr-range-refused
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-create-networking-fca-policy-invalid-cidr-range-refused ec2-fca-instance-policy-cidr-prefix-count-bound ec2-fca-instance-policy-cidr-range-embedded-ipv4-refused ec2-fca-policy-cidr-label-charset ec2-fca-policy-cidr-label-length ec2-fca-policy-cidr-prefix-count-bound ec2-fca-policy-cidr-range-length-bounds ec2-flex-cost-allocation-cidr-label-length-bound ec2-flex-cost-allocation-instance-policy-dimensions-count ec2-flex-cost-allocation-policy-versions-follow-document-changes ec2-networking-flex-cost-allocation-cidr-label-pattern ec2-networking-flex-cost-allocation-policy-cidr-prefix-count-bounds ec2-networking-flex-cost-allocation-policy-client-token-replay ec2-networking-flex-cost-allocation-policy-dimension-outside-enum-rejected ec2-networking-flex-cost-allocation-policy-dimensions-limit ec2-networking-flex-cost-allocation-policy-resource-type-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|stub:CreateNetworkingFlexCostAllocationPolicy
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# Implement ec2 CreateNetworkingFlexCostAllocationPolicy: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNetworkingFlexCostAllocationPolicy

## Description
`CreateNetworkingFlexCostAllocationPolicy` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-ec2-amazonec2/src/ops/create_networking_flex_cost_allocation_policy.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

19 recorded unit(s) fail on their `CreateNetworkingFlexCostAllocationPolicy` call, so each one unblocks only when `CreateNetworkingFlexCostAllocationPolicy` works: `ec2-create-networking-fca-policy-invalid-cidr-range-refused#task#1`, `ec2-fca-instance-policy-cidr-prefix-count-bound#task#1`, `ec2-fca-instance-policy-cidr-range-embedded-ipv4-refused#task#1`, `ec2-fca-policy-cidr-label-charset#task#1`, `ec2-fca-policy-cidr-label-length#task#2`, `ec2-fca-policy-cidr-prefix-count-bound#task#2`, `ec2-fca-policy-cidr-range-length-bounds#task#2`, `ec2-flex-cost-allocation-cidr-label-length-bound#task#3`, `ec2-flex-cost-allocation-instance-policy-dimensions-count#task#1`, `ec2-flex-cost-allocation-instance-policy-dimensions-count#task#5`, `ec2-flex-cost-allocation-policy-versions-follow-document-changes#task#1`, `ec2-networking-flex-cost-allocation-cidr-label-pattern#task#3`, `ec2-networking-flex-cost-allocation-policy-cidr-prefix-count-bounds#task#1`, `ec2-networking-flex-cost-allocation-policy-client-token-replay#task#1`, `ec2-networking-flex-cost-allocation-policy-client-token-replay#task#2`, `ec2-networking-flex-cost-allocation-policy-client-token-replay#task#4`, `ec2-networking-flex-cost-allocation-policy-dimension-outside-enum-rejected#task#2`, `ec2-networking-flex-cost-allocation-policy-dimensions-limit#task#2`, `ec2-networking-flex-cost-allocation-policy-resource-type-outside-enum-rejected#task#2`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-ec2-amazonec2/src/ops/create_networking_flex_cost_allocation_policy.rs`. Replaying the corpus, the emulator refused the `CreateNetworkingFlexCostAllocationPolicy` call: status: expected 200, got 501
$.CreateNetworkingFlexCostAllocationPolicyResponse: missing (expected {'requestId': '<shaped-not-asserted>', 'createdAt': '<shaped-not-asserted>', 'expectedEffectiveAt': '<shaped-not-asserted>', 'fcaPolicyId': '<shaped-not-asserted>', 'fcaPolicyArn': '<shaped-not-asserted>'}, got None)

## Steps to Reproduce
Boot the ec2 emulator
Call CreateNetworkingFlexCostAllocationPolicy and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
