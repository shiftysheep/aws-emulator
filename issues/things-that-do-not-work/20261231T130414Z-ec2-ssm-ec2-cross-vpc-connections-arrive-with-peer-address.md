Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them ec2__ssm.runbook-create-tags-step-naming-a-missing-vpc-rejected-and-tags-nothing ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer
Issue-Key: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them|_legs#5|AssertionError|assert peer["peer"] == st["client_ip"], (
Issue-Key: ec2__ssm.runbook-create-tags-step-naming-a-missing-vpc-rejected-and-tags-nothing|run#26|AssertionError|assert message.startswith(
Issue-Key: ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer|_inv#5|Timeout|return ssm.get_command_invocation(CommandId=command_id, InstanceId=instance_id)
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 228252d7974de642c5bbc1e7dde3ddf107b0d1ac

# EC2: cross-VPC connections arrive with peer address 0.0.0.0, CreateTags on an unknown id reports the wrong error identity, and the prefix-list/Reachability-Analyzer flow never settles

> _Note: this issue was identified against the code base at commit `228252d7974de642c5bbc1e7dde3ddf107b0d1ac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTags

## Description
Three net-new root causes in the ec2__ssm surface.

Cause 1 of 3: a TCP connection forwarded between two VPCs by a transit gateway reaches the far host with no client source address.
AWS: recorded behavior only (no model surface). A transit gateway ROUTES packets, it does not translate addresses, so the accepting socket on the far instance sees the client's private address inside the source VPC's CIDR as its peer; the server logs/echoes that address. Only a NAT would rewrite it, and there is none on this path.
Emulator: the connection succeeds and the body is served, but the accepted socket's peer is reported as '0.0.0.0' instead of the client's private address (the client's address in the source subnet's CIDR). Observed: {'ok': True, 'kind': 'connected', 'peer': '0.0.0.0', ...} where the peer must be the client instance's PrivateIpAddress.
Why: anything that authorizes, logs or routes by source address — in-guest allow-lists, access logs, SG/NACL reasoning, per-client accounting — sees every cross-VPC caller as 0.0.0.0, so a client cannot distinguish peers and cannot prove a packet was not NATed.
Fix: the data-plane forwarding path for transit-gateway (cross-VPC) traffic — preserve the originating ENI's private address as the connection's source instead of binding/forwarding from the wildcard address.
Failing check: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them.

Cause 2 of 3: EC2 CreateTags naming a well-formed but never-issued resource id is refused with the wrong error code and message.
AWS: Smithy — CreateTags takes Resources (ResourceIdList) + Tags and models no operation errors, so the refusal is a service-common EC2 query error. For a syntactically valid id that does not exist, the batch CreateTags refusal is HTTP 400 with error code `InvalidID` and message "The ID '<resource-id>' is not valid" — fixed text "The ID '" ... "' is not valid", with the id taken verbatim from the request's Resources member. (The per-resource not-found codes such as InvalidVpcID.NotFound are what DescribeVpcs/DeleteVpc return, not what CreateTags returns for an id it cannot resolve.) Nothing is tagged: the other, existing ids in the same request keep exactly the tags they had.
Emulator: the refusal carries the not-found wording "The vpc ID 'vpc-00000000000000000' does not exist" (the id is the request's value; the fixed text is "The vpc ID '" ... "' does not exist"), i.e. a per-resource InvalidVpcID.NotFound-style refusal rather than EC2's InvalidID for CreateTags.
Why: a client branching on the error code or matching the message to tell "this id is not a resource I can tag" from "this VPC is gone" takes the wrong branch, and retry/compensation logic keyed on InvalidID never fires.
Fix: EC2 CreateTags' id-resolution validation — emit code InvalidID with AWS's message template for any id in Resources that resolves to nothing.
Failing check: ec2__ssm.runbook-create-tags-step-naming-a-missing-vpc-rejected-and-tags-nothing.

Cause 3 of 3: the SSM Automation step that made the refused EC2 call reports the raw service message, not the SDK-formatted exception string.
AWS: Smithy — StepExecution.FailureDetails is a FailureDetails whose Details is an AutomationParameterMap; for an aws:createTags/aws:executeAwsApi step Automation populates ServiceName/APIName/StatusCode/ExceptionMessage/ErrorCode. ExceptionMessage is the SDK's rendering of the refusal: the service message followed by " (Service: AmazonEC2; Status Code: 400; Error Code: <code>; Request ID: <id>; Proxy: null)" — the parenthetical's keys and the trailing "; Proxy: null)" are fixed text, while Service, Status Code, Error Code and Request ID are the values of the refused call, and ErrorCode in Details equals the code quoted inside that message.
Emulator: ExceptionMessage is the bare service message with no "(Service: ...; Status Code: ...; Error Code: ...; Request ID: ...; Proxy: null)" suffix at all, so neither the status code nor the error code can be read out of it.
Why: Automation consumers parse ExceptionMessage to recover the refused call's error code and status; with the suffix missing, every such parse fails and the step's failure cannot be attributed to an API error.
Fix: the Automation executor's step-failure serializer (FailureDetails/Details assembly for API-calling actions) — render the refused call's exception in the SDK's format and set Details.ErrorCode to the code it quotes.
Failing check: ec2__ssm.runbook-create-tags-step-naming-a-missing-vpc-rejected-and-tags-nothing.

Note on a fourth failing check in this service, ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer: it ends "Check timed out after 60.0s" with no response captured, so no single operation can be named; it is reported here only so it is not lost, and re-replaying it is the way to see whether a poll (managed prefix-list propagation into SG resolution, or a network-insights analysis that never reaches a terminal state) never settles.

## Evidence
Cause 1 — expected: L1's connection is sourced at the client's private address (e.g. the client ENI's 10.60.1.4); actual: {'ok': True, 'kind': 'connected', 'peer': '0.0.0.0', 'body': 'HTTP/1.0 200 OK...'} (assert peer["peer"] == st["client_ip"], _legs line 194).
Cause 2 — expected message starting "The ID 'vpc-00000000000000000' is not valid (Service: AmazonEC2; Status Code: 400; Error Code: InvalidID; Request ID: " and ending "; Proxy: null)"; actual: "The vpc ID 'vpc-00000000000000000' does not exist" (assert message.startswith(...), check line 141).
Cause 3 — same assertion: the actual ExceptionMessage carries no " (Service: AmazonEC2; Status Code: 400; Error Code: ...; Request ID: ...; Proxy: null)" suffix.
Fourth check (unattributable to an operation): ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer — "Check timed out after 60.0s".

## Steps to Reproduce
Cause 1: create two VPCs with subnets, attach both to a transit gateway with routes each way, run a listener on the instance in VPC B that reports its accepted socket's peer, and connect to it from the instance in VPC A. The reported peer is 0.0.0.0 instead of the client's private IP.
Causes 2 and 3: create a VPC; create an Automation runbook with one aws:createTags step (ResourceType EC2, ResourceIds from a StringList parameter); StartAutomationExecution with VpcIds=[<real-vpc-id>, "vpc-00000000000000000"]; after the run fails, read StepExecutions[0].FailureDetails.Details — ExceptionMessage is "The vpc ID 'vpc-00000000000000000' does not exist" with no SDK suffix, instead of "The ID 'vpc-00000000000000000' is not valid (Service: AmazonEC2; Status Code: 400; Error Code: InvalidID; Request ID: <id>; Proxy: null)". Equivalent direct call: ec2.create_tags(Resources=["vpc-00000000000000000"], Tags=[{"Key":"k","Value":"v"}]).
