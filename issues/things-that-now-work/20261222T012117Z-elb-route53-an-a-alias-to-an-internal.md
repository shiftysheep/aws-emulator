Issue-Severity: HIGH
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 8ab96f8d5654b3a43e86dbf0582ae4fde94eb247

# elb__route53: an A alias to an internal Classic Load Balancer is answered with 127.0.0.1 instead of the balancer's own network-interface addresses, contradicting the ENIs EC2 reports for the same balancer

> _Note: this issue was identified against the code base at commit `8ab96f8d5654b3a43e86dbf0582ae4fde94eb247`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeResourceRecordSets

## Description
1 net-new root cause in the Route 53 alias-target resolution for an ELB Classic alias, grounded in one failing behavioral check. The check is NOT marked ALREADY FILED or OWNED in this replay report, so no open issue carries its replay key; the open issue 20261221T054530Z-elb-route53-a-registered-classic-load-balancer-instance.md reports a LATER leg of the same scenario (DescribeInstanceHealth pinning a registered instance to OutOfService) and the failure has now moved EARLIER, to the non-evaluating control alias, which that issue does not describe. Related but distinct: 20261121T065912Z-acm-ec2-elbv2-iam-lambda-route53-... (an ALB alias is never answered at all by the delegated name servers; here the zone does answer authoritatively, with the wrong address).

Cause 1 of 1: a simple A alias whose AliasTarget names an internal Classic Load Balancer (DNSName = the balancer's DNSName, HostedZoneId = its CanonicalHostedZoneNameID, EvaluateTargetHealth=false) is answered with the loopback address 127.0.0.1 instead of the balancer's node addresses, and that answer contradicts the balancer's own network interfaces as EC2 reports them in the same run. Failing check: elb__route53.classic-load-balancer-alias-evaluating-target-health-fails-over-until-an-instance-is-in-service.

AWS: Route 53 API reference, AliasTarget (and the Smithy model com.amazonaws.route53#AWSDnsV20130401: AliasTarget {HostedZoneId required, DNSName required, EvaluateTargetHealth required boolean default false}) — an alias record is resolved by Route 53 at query time into the current addresses of the target resource, not into a CNAME or a fixed address. For a Classic Load Balancer with Scheme=internal, the balancer's DNS name resolves to the private IPv4 addresses of its nodes, one per enabled subnet; those are exactly the addresses carried by the balancer's own elastic network interfaces (the ENIs EC2 reports for that load balancer), and every one of them lies inside the VPC's CIDR. So a query for the alias name against the zone's own delegated name servers must come back NOERROR, authoritative, with an answer set that is a subset of the balancer's current interface addresses — and with EvaluateTargetHealth=false the alias answers those addresses regardless of backend health. Recorded behavior only for which subset is served on any one query; the requirement is that the answered addresses are the balancer's interface addresses.

Emulator: the zone answers the alias name authoritatively (rcode 0, AA set) with ['127.0.0.1'], while EC2 reports the same balancer's interfaces as two private VPC addresses (e.g. ['172.31.0.4', '172.31.16.4'] in the replayed run). 127.0.0.1 is neither one of the balancer's interface addresses nor inside the VPC CIDR. Hypothesis: the alias resolver substitutes the emulator's own loopback service address for any load-balancer alias target instead of reading the target balancer's allocated interface addresses out of state.

Why: the emulator contradicts itself — a client that resolves an internal balancer's name and a client that reads its ENIs get different addresses, so nothing that correlates DNS with VPC topology works. Any consumer that resolves the alias and then checks or uses the address inside the VPC (private-zone routing, security-group reasoning, failover/latency alias checks, health-evaluating sibling records that must be distinguishable from the non-evaluating one) is given an address that belongs to no resource in the account, and the loopback answer makes every internal balancer indistinguishable from every other one.

Fix: the Route 53 alias-target resolution for ELB Classic targets (the DNS answer path for an A alias whose AliasTarget DNSName/HostedZoneId name a load balancer) must project the target balancer's current node interface addresses from the balancer's state instead of a canned loopback address, and must keep answering them when EvaluateTargetHealth=false.

Traces: elb__route53.classic-load-balancer-alias-evaluating-target-health-fails-over-until-an-instance-is-in-service.

## Evidence
Replay report, service heading '### elb__route53' (1/2 passed, 1 failed):

  #### [mismatch] elb__route53.classic-load-balancer-alias-evaluating-target-health-fails-over-until-an-instance-is-in-service
  File "check_elb__route53_classic_load_balancer_alias_evaluating_target_health_fails_over_until_an_instance_is_in_service.py", line 343, in run
  (_, _, got), _ = _until(lambda: served(ignored), balancer_answer, ...)
  AssertionError: gave up after 10s waiting for ignored.sim2real-clb-63799c3ad27a.example.test to answer the balancer interface addresses; last=((0, True, ['127.0.0.1']), ['172.31.0.4', '172.31.16.4'])

The pair in `last` is (the zone's answer, the balancer's interface addresses read from EC2 at the same moment): rcode 0 (NOERROR), AA true, answer ['127.0.0.1'] versus interfaces ['172.31.0.4', '172.31.16.4'].

Expected (AWS): after CreateLoadBalancer(Scheme='internal', Subnets=[two VPC subnets], Listeners=[TCP:80 -> TCP:22]) and ChangeResourceRecordSets creating an A record `ignored.<zone>` with AliasTarget {DNSName: <balancer DNSName>, HostedZoneId: <CanonicalHostedZoneNameID>, EvaluateTargetHealth: false}, a DNS query for that name sent to one of the zone's own delegated name servers returns NOERROR with the authoritative flag set and an answer set that is a non-empty subset of the balancer's current interface addresses, every one of them inside the VPC CIDR.

Actual (emulator): the answer is the single address 127.0.0.1 — authoritative and stable, so this is a wrong answer and not a propagation delay. It is not among the balancer's interface addresses and is outside the VPC CIDR, which fails both `set(got) <= set(ips)` and the VPC-CIDR containment assertion.

Model evidence (com-amazonaws-route53-awsdnsv20130401.json): AliasTarget {HostedZoneId required (ResourceId, length 0-32), DNSName required (length 0-1024), EvaluateTargetHealth required boolean default false}; the EvaluateTargetHealth doc states that for Classic Load Balancers Elastic Load Balancing routes queries only to the healthy registered instances, i.e. the alias is resolved to the balancer's node addresses.

The zone name, the balancer name, the particular 172.31.x.y addresses, the budget seconds and the fallback 192.0.2.44 are per-run values, not requirements; the requirement is that the alias answers the balancer's own interface addresses.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1), check elb__route53.classic-load-balancer-alias-evaluating-target-health-fails-over-until-an-instance-is-in-service.
2. Create a private hosted zone `<name>.example.test` and note its DelegationSet NameServers.
3. CreateLoadBalancer(LoadBalancerName=<lb>, Scheme='internal', Subnets=[two subnets of the VPC], Listeners=[{Protocol:'TCP', LoadBalancerPort:80, InstanceProtocol:'TCP', InstancePort:22}]) and ConfigureHealthCheck(Target='TCP:22', Interval=5, Timeout=2, UnhealthyThreshold=2, HealthyThreshold=2); read DNSName and CanonicalHostedZoneNameID from DescribeLoadBalancers.
4. ChangeResourceRecordSets on the zone creating an A record `ignored.<zone>` with AliasTarget {DNSName: <balancer DNSName>, HostedZoneId: <CanonicalHostedZoneNameID>, EvaluateTargetHealth: false}; wait for the change to be INSYNC.
5. Send a DNS A query for `ignored.<zone>` over TCP 53 to one of the zone's delegated name servers, and in parallel read the balancer's network interfaces from EC2 (DescribeNetworkInterfaces for the load balancer).
6. Observe the answer is ['127.0.0.1'] (NOERROR, AA) while EC2 reports the balancer's interfaces as private addresses inside the VPC CIDR; the answer is neither a subset of those addresses nor inside the CIDR.
7. Expected after a fix: the answer set is a non-empty subset of the balancer's current interface addresses, all inside the VPC CIDR, and it keeps answering them while EvaluateTargetHealth=false regardless of backend health.
