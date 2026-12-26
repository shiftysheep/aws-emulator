Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__scheduler.interface-endpoint-policy-serves-get-schedule-while-list-schedules-rejected
Issue-Key: ec2__scheduler.interface-endpoint-policy-serves-get-schedule-while-list-schedules-rejected|run#35|AssertionError|assert host.startswith(f"{endpoint_id}-"), f"the first DNS entry {host!r} does not name the endpoint"
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.scheduler#AWSChronosService
Issue-Commit: 8c51e8625d8880c2e9c63109ee2eba8eda305a6f

# ec2__scheduler: DescribeVpcEndpoints publishes DnsEntries[0].DnsName as a bare IP address instead of a DNS hostname whose first label names the endpoint

> _Note: this issue was identified against the code base at commit `8c51e8625d8880c2e9c63109ee2eba8eda305a6f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeVpcEndpoints

## Description
Cause 1 of 1: an interface VPC endpoint's DnsEntries publish a raw IP literal where AWS publishes a DNS hostname that identifies the endpoint.

AWS: CreateVpcEndpoint/DescribeVpcEndpoints for VpcEndpointType=Interface return DnsEntries, a list of DnsEntry{DnsName, HostedZoneId} (Smithy: VpcEndpoint.DnsEntries -> DnsEntry.DnsName is a String). Recorded behaviour: each DnsName is a DNS hostname, never an address literal, and the FIRST entry — the endpoint-specific regional name — begins with the endpoint's own id followed by a hyphen, i.e. its first label is `<VpcEndpointId>-<suffix>`, as in `<vpce-id>-<suffix>.<service endpoint prefix>.<region>.vpce.amazonaws.com`. Clients take that name as the host to address the endpoint on, and the fact that it names the endpoint is how an endpoint's own name is told apart from the service's public name and from a sibling endpoint's.
Emulator: DescribeVpcEndpoints reports the endpoint as State 'available' with a well-formed VpcEndpointId matching `vpce-[0-9a-f]{8,17}`, but DnsEntries[0].DnsName is the literal `127.0.0.1` — an address, with no label structure and nothing naming the endpoint. The check fails at `assert host.startswith(f"{endpoint_id}-")` with `the first DNS entry '127.0.0.1' does not name the endpoint`.
Why: the concrete address an emulator serves is environment-specific and not a requirement, but the SHAPE is: a client that uses DnsEntries[0].DnsName as a hostname (to build a URL, to set an SNI/Host header, to create a Route 53 ALIAS or a private-DNS record, or simply to log which endpoint it is talking to) gets a value that is not a hostname and cannot be attributed to any endpoint. Code that derives the endpoint id back out of the name, or that distinguishes two endpoints of the same service by their first DNS entry, breaks outright. Here it also blocks the rest of the check: everything downstream — calling scheduler:GetSchedule through the endpoint, observing the endpoint policy refuse scheduler:ListSchedules, and observing the widened policy admit it — is never reached.
Fix: the VPC-endpoint DnsEntries construction in the ec2 crate's state/response projection — mint DnsName as a hostname whose first label is `<VpcEndpointId>-<suffix>` for the endpoint-specific entry (with the service's endpoint prefix and the region in the remaining labels, and the regional/zonal entries in AWS's order), keeping whatever address the emulator actually serves as a resolution detail rather than publishing it as the DnsName.
Traces: ec2__scheduler.interface-endpoint-policy-serves-get-schedule-while-list-schedules-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator: service ec2__scheduler 0/1 (0%); the single check fails and is marked neither ALREADY FILED nor OWNED.

ec2__scheduler.interface-endpoint-policy-serves-get-schedule-while-list-schedules-rejected (check line 186)
  setup: a VPC with subnets and a security group; CreateVpcEndpoint(VpcEndpointType="Interface", ServiceName=<com.amazonaws.<region>.scheduler>, SubnetIds=[...], SecurityGroupIds=[...], PrivateDnsEnabled=False, PolicyDocument=<allows only scheduler:GetSchedule on one schedule ARN for the caller role>).
  observed and asserted OK: VpcEndpointId matches vpce-[0-9a-f]{8,17}; DescribeVpcEndpoints settles State 'available'.
  expected: DnsEntries[0]["DnsName"].startswith(f"{VpcEndpointId}-") — the first entry is a hostname whose first label names the endpoint.
  actual:   AssertionError: the first DNS entry '127.0.0.1' does not name the endpoint.
  blocked behind it (never reached): invoking a VPC-attached Lambda that calls GetSchedule through that host (expects the schedule's name/input), ListSchedules through the same host refused with AccessDeniedException 'User: <assumed-role session> is not authorized to perform: scheduler:ListSchedules on resource: arn:<partition>:scheduler:<region>:<account>:schedule/*/* because no VPC endpoint policy allows the scheduler:ListSchedules action', and the same call succeeding after ModifyVpcEndpoint widens the policy.

The endpoint id and the address are per-run values; the requirement is that DnsEntries[0].DnsName is a DNS hostname whose first label is '<VpcEndpointId>-<suffix>', not an address literal.

## Steps to Reproduce
1. Boot the emulator.
2. Create a VPC, two subnets and a security group.
3. CreateVpcEndpoint(VpcEndpointType="Interface", VpcId=<vpc>, ServiceName="com.amazonaws.<region>.scheduler", SubnetIds=[<subnets>], SecurityGroupIds=[<sg>], PrivateDnsEnabled=False, PolicyDocument=<any policy>).
4. Poll DescribeVpcEndpoints(VpcEndpointIds=[<vpce-id>]) until State is 'available'.
5. Read DnsEntries[0]["DnsName"]: it is '127.0.0.1'. It must instead be a DNS hostname whose first label is '<vpce-id>-<suffix>' (e.g. '<vpce-id>-<suffix>.scheduler.<region>.vpce.amazonaws.com'), and every DnsEntry's DnsName must be a hostname rather than an address literal.
6. Repeat with a second interface endpoint for the same service: the two endpoints' first DnsEntry names must differ and each must name its own endpoint id.
