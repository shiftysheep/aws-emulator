Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__s3__ssm.private-instance-reaches-s3-only-through-the-gateway-endpoint
Issue-Key: ec2__s3__ssm.private-instance-reaches-s3-only-through-the-gateway-endpoint|_holds_for#7|Timeout|return last
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3 com.amazonaws.ssm#AmazonSSM
Issue-Commit: a405d0f146a2c72b8cc9de1dca39845b2d3e1dce

# ec2/s3/ssm — the S3 gateway-VPC-endpoint data-plane check never completes: the emulator never converges on a state the check polls for (60s budget exhausted)

> _Note: this issue was identified against the code base at commit `a405d0f146a2c72b8cc9de1dca39845b2d3e1dce`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVpcEndpoint

## Description
Cause 1 of 1: the private-subnet S3 gateway-endpoint scenario never reaches a terminal result — the emulator never settles one of the states the check waits on, so the check burns its whole 60s budget and is reported as a timeout rather than as an assertion.

AWS: Smithy (com.amazonaws.ec2#AmazonEC2) models VpcEndpoint.State over the enum com.amazonaws.ec2#State = [PendingAcceptance, Pending, Available, Deleting, Deleted, Rejected, Failed, Expired, Partial]. On real AWS an Interface endpoint created by CreateVpcEndpoint for com.amazonaws.<region>.ssm / .ssmmessages / .ec2messages leaves Pending and reaches Available; a Gateway endpoint for com.amazonaws.<region>.s3 with RouteTableIds installs exactly one route on each named table whose DestinationPrefixListId is the in-region S3 managed prefix list (DescribePrefixLists PrefixListName == "com.amazonaws.<region>.s3") and whose GatewayId is the vpce-* id; DeleteVpcEndpoints on that gateway endpoint returns an empty Unsuccessful list and removes that prefix-list route. An SSM-managed instance in the private subnet reaches PingStatus Online over those interface endpoints, and every SendCommand invocation reaches a terminal InvocationStatus (Success/Failed/Cancelled/TimedOut) rather than staying Pending/InProgress forever.

Emulator: recorded behavior only — the replay reports exactly `Check timed out after 60.0s` with no exception and no assertion, so the emulator returned a 2xx for the requests it was asked and then simply never advanced. The check's own internal polls are budgeted far above the harness budget (interface endpoint becoming Available: 420s; the prefix-list route appearing/disappearing after CreateVpcEndpoint/DeleteVpcEndpoints: 300s; the guest losing and regaining S3 reachability: 420s each; the Run Command invocation reaching a terminal status), so none of them can themselves have fired — the harness cap was hit first while one of those polls was still spinning on a state the emulator never produces. The candidate convergence points, in the order the check reaches them, are: (a) DescribeVpcEndpoints never reporting State=Available for the three Interface endpoints, (b) CreateVpcEndpoint(Gateway, RouteTableIds=[...]) / DeleteVpcEndpoints never installing or never removing the S3 prefix-list route in DescribeRouteTables, (c) DescribeInstanceInformation never reporting PingStatus=Online for the private instance, or (d) a SendCommand invocation never reaching a terminal status in GetCommandInvocation.

Why: a client that creates a VPC endpoint and waits for it to become usable — which is what every waiter, every CDK/CloudFormation deployment and every `aws ec2 wait` does — hangs forever instead of proceeding. The same hang makes the whole private-subnet-via-gateway-endpoint pattern (the standard way a no-internet subnet reaches S3) unobservable: neither the positive arm (write/read through the endpoint) nor the negative arm (connect timeout once the endpoint is deleted) can be reached at all.

Fix: whichever of the above does not advance — the CreateVpcEndpoint/DescribeVpcEndpoints endpoint-state transition for Interface endpoints, the gateway-endpoint route installation/removal in the CreateVpcEndpoint and DeleteVpcEndpoints handlers and the route-table state they write, the SSM agent-registration state behind DescribeInstanceInformation, or the Run Command invocation state machine behind GetCommandInvocation. Open issue 20261218T185735Z-ec2-10-causes-flow-logs-gateway-endpoints-multi.md already carries a related gateway-endpoint cause (DeleteVpcEndpoints not removing the prefix-list routes) and a guest-userland cause, but it does NOT carry this check's replay key and the report did not mark this check as owned, so it is filed separately here.

Traces: ec2__s3__ssm.private-instance-reaches-s3-only-through-the-gateway-endpoint.

## Evidence
Replay output for ec2__s3__ssm.private-instance-reaches-s3-only-through-the-gateway-endpoint:

  [mismatch] ec2__s3__ssm.private-instance-reaches-s3-only-through-the-gateway-endpoint
  Error: Check timed out after 60.0s

Expected: the check runs to completion — the three interface endpoints reach State=Available, the gateway endpoint installs exactly one DestinationPrefixListId route pointing at the vpce-* id on the private route table (prefix list name com.amazonaws.<region>.s3), the private instance comes PingStatus=Online, and each Run Command invocation reaches a terminal status, so the three arms (write through the endpoint, 255/"Connect timeout on endpoint URL" once it is deleted, success again once recreated) can be asserted.

Actual: no assertion is ever reached. The harness aborts the check at its 60s cap while one of the check's own polls — all of which are budgeted at 300-420s, i.e. far above the cap — is still waiting on a state the emulator never reaches. No error response and no exception is produced by the emulator, so the divergence is a non-advancing state, not a wrong payload.

Note: the sibling checks under the same ec2__s3__ssm heading pass (2/3), so the emulator does serve these operations; only this scenario's convergence fails.

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite.
2. Run check ec2__s3__ssm.private-instance-reaches-s3-only-through-the-gateway-endpoint.
3. The scenario creates a VPC (10.70.0.0/16) with a public and a private subnet, an internet gateway with a 0.0.0.0/0 route on the public table only, three Interface VPC endpoints for com.amazonaws.<region>.ssm/.ssmmessages/.ec2messages, and a Gateway VPC endpoint for com.amazonaws.<region>.s3 bound to the private route table, then launches an SSM-managed instance with no public address in the private subnet.
4. Observe that the check never produces an assertion failure and is cut off with "Check timed out after 60.0s".
5. To localise, poll each step by hand against the emulator: DescribeVpcEndpoints for the three Interface endpoints (does State ever become Available?); DescribeRouteTables on the private route table after CreateVpcEndpoint(Gateway) and again after DeleteVpcEndpoints (does the DestinationPrefixListId route appear and then disappear?); DescribeInstanceInformation for the instance (does PingStatus ever become Online?); GetCommandInvocation for a SendCommand against it (does Status ever reach a terminal value?). The first of these that never converges is the defect.
