Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-network-interface-ipv6-assign-then-unassign
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-network-interface-ipv6-assign-then-unassign
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|UnassignIpv6Addresses|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|UnassignIpv6Addresses|4xx->4xx|$.Response.Errors.Error.Message
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 40f4d96ee6941924997fa6713444eab51237a03b

# ec2 UnassignIpv6Addresses refuses an unmapped address with InvalidParameterValue instead of InvalidAddress.NotFound

> _Note: this issue was identified against the code base at commit `40f4d96ee6941924997fa6713444eab51237a03b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UnassignIpv6Addresses

## Description
One net-new cause. UnassignIpv6Addresses, asked to unassign an IPv6 address that is not mapped to the named network interface, is refused with the right HTTP status but the wrong error code and a differently worded message.

AWS: recorded behavior only — Smithy ec2#UnassignIpv6Addresses (input members NetworkInterfaceId, required, and Ipv6Addresses/Ipv6Prefixes) declares no modelled errors, as is normal for the ec2 Query protocol, so the refusal's identity comes from the recording. The recorded response is HTTP 400 with Response.Errors.Error.Code 'InvalidAddress.NotFound' and the message "The address '<ipv6-address>' is not mapped to interface ID '<network-interface-id>'". The fixed text of that message is "The address '", "' is not mapped to interface ID '" and the trailing "'"; its variable parts are the offending IPv6 address taken from the request's Ipv6Addresses entry and the interface id taken from the request's NetworkInterfaceId — the recording's concrete address and eni id are one run's values filling that template, not part of it. AWS names the specific address it could not find, one error per address.

Emulator: answers HTTP 400 (status matches) with Code 'InvalidParameterValue' and the message 'Some of the specified addresses are not assigned to interface <network-interface-id>' — a different error code, different fixed text, and a plural summary that never names which of the submitted addresses was unmapped.

Why: the error CODE is the branch condition in client code. 'InvalidAddress.NotFound' is the signal an idempotent teardown keys on to treat 'already unassigned' as success and proceed; 'InvalidParameterValue' is the generic malformed-request code, which SDK retry/classification layers and operator runbooks read as 'the request is wrong, do not retry, fail the step'. So a teardown loop that AWS lets converge aborts against the emulator, and callers that log or match the message cannot tell which address of a batch was rejected because the emulator's wording drops the address entirely.

Fix: the UnassignIpv6Addresses handler's validation path in the ec2 service crate (services/service-com-amazonaws-ec2-amazonec2) — when a requested address is not present in the interface's IPv6 address set, raise the InvalidAddress.NotFound error class and build the message per-address from the request's address and interface id instead of emitting a generic InvalidParameterValue summary.

Related, but NOT owning this key: open issue 20261212T160736Z-ec2-eni-ipv6-lifecycle-instance-public-dns-name.md covers steps task#6 and task#8 of this same fixture (missing isPrimaryIpv6/ipv6Address, and UnassignIpv6Addresses not removing the address from state). This cause is step task#9, a different step and a different defect — the refusal path's code and wording — and the replay reports no owner for it.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Fixture ec2-network-interface-ipv6-assign-then-unassign, step task#9, UnassignIpv6Addresses, expected 400 / actual 400 (status matches; the cluster has one member):
  $.Response.Errors.Error.Code: value_mismatch (expected 'InvalidAddress.NotFound', got 'InvalidParameterValue')
  $.Response.Errors.Error.Message: value_mismatch
    expected: "The address '2600:1f00:0:9a00::4' is not mapped to interface ID 'eni-000000000000000b3'"
    got:      'Some of the specified addresses are not assigned to interface eni-000000000000000b3'

In that pair the IPv6 address and the eni id are the request's own values; the requirement is the template and the error code, not those literals.

## Steps to Reproduce
1. Clone this checkout and boot the emulator from it, then replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
2. Replay fixture ec2-network-interface-ipv6-assign-then-unassign up to step task#9: an ENI exists, an IPv6 address has been assigned and then unassigned, and task#9 calls UnassignIpv6Addresses again naming an IPv6 address that is not mapped to that interface.
3. Observe the response: HTTP 400 is correct, but Response.Errors.Error.Code must be 'InvalidAddress.NotFound' and Response.Errors.Error.Message must be "The address '<the requested IPv6 address>' is not mapped to interface ID '<the requested network interface id>'".
4. The emulator instead returns Code 'InvalidParameterValue' and 'Some of the specified addresses are not assigned to interface <eni-id>'.
5. Equivalent check without the corpus: AssignIpv6Addresses an address to an ENI, UnassignIpv6Addresses it, then call UnassignIpv6Addresses once more with the same address and compare code and message.
