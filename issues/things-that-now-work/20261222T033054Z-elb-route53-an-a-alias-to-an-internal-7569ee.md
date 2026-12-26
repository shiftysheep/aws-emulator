Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elb__route53.classic-load-balancer-alias-evaluating-target-health-fails-over-until-an-instance-is-in-service
Issue-Key: elb__route53.classic-load-balancer-alias-evaluating-target-health-fails-over-until-an-instance-is-in-service|_until#31|AssertionError|raise AssertionError(f"gave up after {budget_s:.0f}s waiting for {what}; last={last!r}")
Issue-Finder-Service: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Trace-Services: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7 com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 881bbe7136c554917b305d4ccc17722eb405c5f1

# elb__route53: an A alias to an internal Classic Load Balancer is answered with the loopback address instead of the balancer's own network-interface addresses

> _Note: this issue was identified against the code base at commit `881bbe7136c554917b305d4ccc17722eb405c5f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeResourceRecordSets

## Description
1 net-new root cause in the Route 53 alias-target resolution path for an ELB Classic alias target, grounded in one failing behavioral check. The replay report does NOT mark this check as ALREADY FILED or OWNED, so no open issue carries its replay key; it is filed per the sweep rules. Naming the open issues it touches: 20261222T012117Z-elb-route53-an-a-alias-to-an-internal.md describes the same loopback alias answer (this filing restates it from a fresh replay, because the check is still failing and is not owned), 20261221T054530Z-elb-route53-a-registered-classic-load-balancer-instance.md covers a LATER leg of the same scenario (DescribeInstanceHealth pinning a registered instance to OutOfService), and 20261121T065912Z-acm-ec2-elbv2-iam-lambda-route53-acm-ec2-elbv2-route53-an-a-alias-to.md is the related-but-distinct ALB case where the zone answers nothing at all.

Cause 1 of 1: a simple A alias whose AliasTarget names an internal Classic Load Balancer (DNSName = the balancer's DNSName, HostedZoneId = its CanonicalHostedZoneNameID, EvaluateTargetHealth=false) is answered authoritatively with the loopback address 127.0.0.1 instead of the balancer's node addresses, and that answer contradicts the balancer's own elastic network interfaces as EC2 reports them in the same run. Failing check: elb__route53.classic-load-balancer-alias-evaluating-target-health-fails-over-until-an-instance-is-in-service.

AWS: Smithy (com.amazonaws.route53#AWSDnsV20130401): AliasTarget {HostedZoneId required, ResourceId @length 0-32; DNSName required, @length 0-1024; EvaluateTargetHealth required boolean @default false}; the EvaluateTargetHealth documentation's 'ELB load balancers / Classic Load Balancers' clause states that when an ELB Classic Load Balancer is named in DNSName, Elastic Load Balancing routes queries only to the healthy registered instances of that balancer — i.e. an alias is resolved at query time into the target balancer's current node addresses, never into a CNAME or a fixed address. For a Classic Load Balancer with Scheme=internal, the balancer's name resolves to the private IPv4 addresses of its nodes, one per enabled subnet, which are exactly the addresses carried by the balancer's own ENIs and all inside the VPC CIDR. So a query for the alias name sent to one of the zone's delegated name servers must answer NOERROR with the authoritative flag set and a non-empty answer set that is a subset of the balancer's current interface addresses; with EvaluateTargetHealth=false it answers those addresses regardless of backend health. Which subset is served on any single query is recorded behavior only; the requirement is that the answered addresses are the balancer's interface addresses.

Emulator: the zone answers the alias name authoritatively (rcode 0 NOERROR, AA set) with the single address 127.0.0.1, while EC2 reports the same balancer's interfaces as two private VPC addresses in the same run. The loopback answer is neither one of the balancer's interface addresses nor inside the VPC CIDR, and it is stable across the polling budget, so this is a wrong answer rather than a propagation delay. Hypothesis: the alias resolver substitutes the emulator's own loopback service address for any load-balancer alias target instead of projecting the target balancer's allocated interface addresses out of state.

Why: the emulator contradicts itself — a client that resolves an internal balancer's name and a client that reads the same balancer's ENIs get different addresses, so nothing that correlates DNS with VPC topology works. Any consumer that resolves the alias and then uses or checks the address inside the VPC (private-zone routing, security-group reasoning, failover/latency alias behavior, distinguishing a health-evaluating alias from its non-evaluating sibling) is handed an address belonging to no resource in the account, and the loopback answer makes every internal balancer indistinguishable from every other one.

Fix: the Route 53 alias-target resolution in the authoritative DNS answer path for an A alias whose AliasTarget DNSName/HostedZoneId name an ELB Classic load balancer — it must project the target balancer's current node interface addresses from the load-balancer state instead of a canned loopback address, and must keep answering them while EvaluateTargetHealth=false irrespective of backend health.

Traces: elb__route53.classic-load-balancer-alias-evaluating-target-health-fails-over-until-an-instance-is-in-service.

## Evidence
Replay report, service heading '### elb__route53' (1/2 passed, 1 failed):

  #### [mismatch] elb__route53.classic-load-balancer-alias-evaluating-target-health-fails-over-until-an-instance-is-in-service
  File "check_elb__route53_classic_load_balancer_alias_evaluating_target_health_fails_over_until_an_instance_is_in_service.py", line 343, in run
  (_, _, got), _ = _until(lambda: served(ignored), balancer_answer, budget_s=_budget(ctx, 300), ...)
  AssertionError: gave up after 10s waiting for ignored.<zone>.example.test to answer the balancer interface addresses; last=((0, True, ['127.0.0.1']), ['172.31.0.4', '172.31.16.4'])

The pair in `last` is (the zone's answer, the balancer's interface addresses read from EC2 at the same moment): rcode 0 (NOERROR), AA true, answer ['127.0.0.1'] versus interfaces ['172.31.0.4', '172.31.16.4'].

Expected (AWS): after CreateLoadBalancer(Scheme='internal', Subnets=[two VPC subnets], Listeners=[TCP:80 -> TCP:22]) and ChangeResourceRecordSets creating an A record `ignored.<zone>` with AliasTarget {DNSName: <balancer DNSName>, HostedZoneId: <CanonicalHostedZoneNameID>, EvaluateTargetHealth: false}, a DNS A query for that name sent over TCP/53 to one of the zone's own delegated name servers returns NOERROR with AA set and a non-empty answer set that is a subset of the balancer's current interface addresses, every one of them inside the VPC CIDR (the check asserts `set(got) <= set(ips)` and CIDR containment).

Actual (emulator): NOERROR + AA with the answer ['127.0.0.1'] — stable for the whole budget. It is not among the balancer's interface addresses and is outside the VPC CIDR, failing both assertions.

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): AliasTarget {HostedZoneId required (ResourceId, length 0-32), DNSName required (length 0-1024), EvaluateTargetHealth required boolean default false}; EvaluateTargetHealth's doc states that for an ELB Classic Load Balancer named in DNSName, Elastic Load Balancing routes queries only to the healthy registered instances — the alias resolves to the balancer's node addresses.

The zone name, the balancer name, the particular 172.31.x.y addresses, the 10 s budget and the 192.0.2.44 fallback are per-run values, not requirements; the requirement is that the alias answers the balancer's own interface addresses, all inside the VPC CIDR.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1), check elb__route53.classic-load-balancer-alias-evaluating-target-health-fails-over-until-an-instance-is-in-service.
2. CreateHostedZone for `<name>.example.test` and note DelegationSet.NameServers.
3. CreateLoadBalancer(LoadBalancerName=<lb>, Scheme='internal', Subnets=[two subnets of the VPC], Listeners=[{Protocol:'TCP', LoadBalancerPort:80, InstanceProtocol:'TCP', InstancePort:22}]); ConfigureHealthCheck(Target='TCP:22', Interval=5, Timeout=2, UnhealthyThreshold=2, HealthyThreshold=2); read DNSName and CanonicalHostedZoneNameID from DescribeLoadBalancers.
4. ChangeResourceRecordSets on the zone creating an A record `ignored.<zone>` with AliasTarget {DNSName: <balancer DNSName>, HostedZoneId: <CanonicalHostedZoneNameID>, EvaluateTargetHealth: false}; wait for the change to be INSYNC.
5. Send a DNS A query for `ignored.<zone>` over TCP/53 to one of the zone's delegated name servers and, at the same moment, read the balancer's network interfaces from EC2.
6. Observe the answer is ['127.0.0.1'] (NOERROR, AA) while EC2 reports the balancer's interfaces as private addresses inside the VPC CIDR; the answer is neither a subset of those addresses nor inside the CIDR.
7. Expected after a fix: the answer set is a non-empty subset of the balancer's current interface addresses, all inside the VPC CIDR, and it keeps answering them while EvaluateTargetHealth=false regardless of backend health.
