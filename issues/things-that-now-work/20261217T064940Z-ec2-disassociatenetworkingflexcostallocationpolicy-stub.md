Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-fca-policy-disassociate-id-count-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-fca-policy-disassociate-id-count-bound
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|stub:DisassociateNetworkingFlexCostAllocationPolicy
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# Implement ec2 DisassociateNetworkingFlexCostAllocationPolicy: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisassociateNetworkingFlexCostAllocationPolicy

## Description
`DisassociateNetworkingFlexCostAllocationPolicy` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-ec2-amazonec2/src/ops/disassociate_networking_flex_cost_allocation_policy.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `DisassociateNetworkingFlexCostAllocationPolicy` call, so each one unblocks only when `DisassociateNetworkingFlexCostAllocationPolicy` works: `ec2-fca-policy-disassociate-id-count-bound#task#1`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-ec2-amazonec2/src/ops/disassociate_networking_flex_cost_allocation_policy.rs`. Replaying the corpus, the emulator refused the `DisassociateNetworkingFlexCostAllocationPolicy` call: status: expected 200, got 501
$.DisassociateNetworkingFlexCostAllocationPolicyResponse: missing (expected {'requestId': '<shaped-not-asserted>', 'fcaPolicyDisassociations': '', 'fcaPolicyDisassociationFailures': {'item': [{'failureCode': 'InvalidResource', 'failureReason': 'The association fcapassoc-1527c0472ce9ce000 does not exist or is not accessible to the caller.', 'resourceId': 'fcapassoc-1527c0472ce9ce000'}, {'failureCode': 'InvalidResource', 'failureReason': 'The association fcapassoc-1527c0472ce9ce001 does not exist or is not accessible to the caller.', 'resourceId': 'fcapassoc-1527c0472ce9ce001'}, {'failureCode': 'InvalidResource', 'failureReason': 'The association fcapassoc-1527c0472ce9ce002 does not exist or is not accessible to the caller.', 'resourceId': 'fcapassoc-1527c0472ce9ce002'}, {'failureCode': 'InvalidResource', 'failureReason': 'The association fcapassoc-1527c0472ce9ce003 does not exist or is not accessible to the caller.', 'resourceId': 'fcapassoc-1527c0472ce9ce003'}, {'failureCode': 'InvalidResource', 'failureReason': 'The association fcapassoc-1527c0472ce9ce004 does not exist or is not accessible to the caller.', 'resourceId': 'fcapassoc-1527c0472ce9ce004'}, {'failureCode': 'InvalidResource', 'failureReason': 'The association fcapassoc-1527c0472ce9ce005 does not exist or is not accessible to the caller.', 'resourceId': 'fcapassoc-1527c0472ce9ce005'}, {'failureCode': 'InvalidResource', 'failureReason': 'The association fcapassoc-1527c0472ce9ce006 does not exist or is not accessible to the caller.', 'resourceId': 'fcapassoc-1527c0472ce9ce006'}, {'failureCode': 'InvalidResource', 'failureReason': 'The association fcapassoc-1527c0472ce9ce007 does not exist or is not accessible to the caller.', 'resourceId': 'fcapassoc-1527c0472ce9ce007'}, {'failureCode': 'InvalidResource', 'failureReason': 'The association fcapassoc-1527c0472ce9ce008 does not exist or is not accessible to the caller.', 'resourceId': 'fcapassoc-1527c0472ce9ce008'}, {'failureCode'

## Steps to Reproduce
Boot the ec2 emulator
Call DisassociateNetworkingFlexCostAllocationPolicy and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
