Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.op-contract-assignIpv6Addresses
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.op-contract-assignIpv6Addresses|run#22|AssertionError|assert message == "The interface ID 'eni-00000000000000000' does not exist", message
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 92669df98ef7bbb86b53c09cd56d38738128e79e

# AssignIpv6Addresses words its InvalidNetworkInterfaceID.NotFound message as "The networkInterface ID ... does not exist" instead of "The interface ID ... does not exist"

> _Note: this issue was identified against the code base at commit `92669df98ef7bbb86b53c09cd56d38738128e79e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssignIpv6Addresses

## Description
One net-new cause.

Cause 1 of 1: AssignIpv6Addresses refuses a well-formed but nonexistent network interface id with the right error code and status but the wrong error message text. Failing check: ec2.op-contract-assignIpv6Addresses.

AWS: recorded behavior only — the Smithy model binds no operation-specific errors to AssignIpv6Addresses (smithy_query operation=AssignIpv6Addresses: "errors": []; input member NetworkInterfaceId -> NetworkInterfaceId, required, ec2QueryName NetworkInterfaceId), so the not-found class and its wording come from the recording rather than the model. The recording shows AWS answering HTTP 400 with code InvalidNetworkInterfaceID.NotFound and the message "The interface ID '<network-interface-id>' does not exist". Fixed text of that template: "The interface ID '" + "' does not exist". Variable part: the network interface id, taken verbatim from the request's NetworkInterfaceId member (the check's value eni-00000000000000000 is only one filling of the template, not part of it). Note that this operation words the class differently from the IPv4 assignment beside it: the per-operation sentence is the requirement, so sharing one sentence across operations is what goes wrong here.

Emulator: same HTTP status and same code (InvalidNetworkInterfaceID.NotFound), but the message is "The networkInterface ID '<network-interface-id>' does not exist" — the noun in the fixed text is "networkInterface ID" where AWS writes "interface ID". Replay output: assert message == "The interface ID 'eni-00000000000000000' does not exist" -> AssertionError: The networkInterface ID 'eni-00000000000000000' does not exist.

Why: a client (or an operator reading a log, or a test asserting on the refusal text) that matches AWS's not-found sentence for AssignIpv6Addresses never matches the emulator's, so error-text-driven handling and diagnostics diverge even though the code is right. It also makes the emulator indistinguishable between operations that AWS words differently for the same class.

Fix: belongs in this operation's handler — the not-found branch of AssignIpv6Addresses must word its own sentence rather than reusing the shared helper whose wording belongs to the IPv4 assignment path. Either give the operation its own message construction or parameterize the shared helper per operation, leaving the status (400) and code (InvalidNetworkInterfaceID.NotFound) unchanged. Everything else the check exercises (assigning one address out of the subnet's /64 and reading it back through DescribeNetworkInterfaces) already passes, so only the refusal wording is at issue.

Traces: services/service-com-amazonaws-ec2-amazonec2/src/ops/assign_ipv6_addresses.rs lines 258-269 (the not-found branch, calling state::invalid_network_interface_id_not_found, with the module comment at lines 260-264 explicitly choosing the "networkInterface ID" wording). Failing check ec2.op-contract-assignIpv6Addresses, assertion at check_ec2_op_contract_assignIpv6Addresses.py line 86.

## Evidence
Check: ec2.op-contract-assignIpv6Addresses [mismatch]

Request: AssignIpv6Addresses(NetworkInterfaceId="eni-00000000000000000", Ipv6AddressCount=1) — a well-formed network interface id the account holds no interface for.

Expected (AWS, from the recording): HTTP 400, Error.Code = InvalidNetworkInterfaceID.NotFound, Error.Message = "The interface ID '<NetworkInterfaceId from the request>' does not exist".

Actual (emulator): HTTP 400, Error.Code = InvalidNetworkInterfaceID.NotFound (correct), Error.Message = "The networkInterface ID '<NetworkInterfaceId from the request>' does not exist".

Replay excerpt:
  File "check_ec2_op_contract_assignIpv6Addresses.py", line 86, in run
    assert message == "The interface ID 'eni-00000000000000000' does not exist", message
  AssertionError: The networkInterface ID 'eni-00000000000000000' does not exist

The differing part is the fixed text only: "interface ID" vs "networkInterface ID". The quoted id is the request's own NetworkInterfaceId value in both.

## Steps to Reproduce
1. Create a VPC with an Amazon-provided IPv6 CIDR block, then a subnet in it carrying both an IPv4 block and a /64 out of the VPC's IPv6 block.
2. CreateNetworkInterface in that subnet; AssignIpv6Addresses(NetworkInterfaceId=<eni>, Ipv6AddressCount=1) and read it back with DescribeNetworkInterfaces — this part already behaves.
3. Call AssignIpv6Addresses(NetworkInterfaceId="eni-00000000000000000", Ipv6AddressCount=1) (any well-formed eni id the account does not hold).
4. Observe the refusal: code InvalidNetworkInterfaceID.NotFound with message "The networkInterface ID 'eni-00000000000000000' does not exist"; AWS answers "The interface ID 'eni-00000000000000000' does not exist".

Re-replay check ec2.op-contract-assignIpv6Addresses to confirm the fix.
