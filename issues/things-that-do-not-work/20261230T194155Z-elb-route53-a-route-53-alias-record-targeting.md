Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elb__route53.classic-load-balancer-alias-evaluating-target-health-fails-over-until-an-instance-is-in-service
Issue-Key: elb__route53.classic-load-balancer-alias-evaluating-target-health-fails-over-until-an-instance-is-in-service|_until#31|AssertionError|raise AssertionError(f"gave up after {budget_s:.0f}s waiting for {what}; last={last!r}")
Issue-Finder-Service: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Trace-Services: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7 com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 669d4c5bd84e19e3ab9f93624a01c89a48068c9d

# elb__route53: a Route 53 alias record targeting an internal Classic load balancer answers the emulator's loopback address instead of the load balancer's own network-interface addresses in the VPC

> _Note: this issue was identified against the code base at commit `669d4c5bd84e19e3ab9f93624a01c89a48068c9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeResourceRecordSets

## Description
1 net-new cause. The failing check is not marked ALREADY FILED or OWNED in this replay report, so no existing issue gates it.

Cause 1 of 1: an A-record ALIAS whose AliasTarget is an internal Classic load balancer resolves to a loopback address that is not one of that load balancer's network-interface addresses and does not sit in the VPC's CIDR. Failing check: elb__route53.classic-load-balancer-alias-evaluating-target-health-fails-over-until-an-instance-is-in-service.
AWS: recorded behavior plus the Smithy models. Route 53 ChangeResourceRecordSets accepts an A ResourceRecordSet with AliasTarget {HostedZoneId, DNSName, EvaluateTargetHealth} naming a Classic load balancer (the zone id and DNS name come from DescribeLoadBalancers' CanonicalHostedZoneNameID/DNSName), and the change reaches INSYNC. Querying that alias name authoritatively (NOERROR, AA set) returns the A records of the load balancer ITSELF — i.e. its node addresses, each one an address of one of the load balancer's own elastic network interfaces; for an internal-scheme balancer every one of those addresses is a private address inside the VPC's CIDR. With EvaluateTargetHealth=false the alias answers those addresses regardless of backend health; with EvaluateTargetHealth=true it is unhealthy while the balancer has no InService instance (so a SECONDARY failover record is served) and answers the same balancer addresses once one instance is InService. The particular addresses are per-run values; the requirement is that the answered set is a non-empty SUBSET of the load balancer's current interface addresses, and for an internal balancer inside the VPC CIDR.
Emulator: the alias name answers a single address, 127.0.0.1, while the load balancer's interfaces (read with DescribeNetworkInterfaces for that balancer) carry the VPC-private addresses — in this run ['172.31.0.4', '172.31.16.4']. The check fails with "AssertionError: gave up after 10s waiting for <alias>.<zone> to answer the balancer interface addresses; last=((0, True, ['127.0.0.1']), ['172.31.0.4', '172.31.16.4'])": the response is authoritative NOERROR (rcode 0, AA true) but the answered address is the emulator's loopback, which is in neither the interface set nor the VPC CIDR. Hypothesis: the alias is resolved to the address the emulator serves the load balancer's data plane on (the same loopback authority the Classic CreateLoadBalancer publishes as DNSName) rather than to the balancer's modelled node addresses. Because this is the FIRST alias assertion in the scenario, everything after it — the EvaluateTargetHealth=true alias failing over to the SECONDARY record while no instance is registered, and it switching back to the balancer's addresses once an instance is InService — is never exercised and its fidelity is unknown.
Why: alias-to-load-balancer is the standard way to front a load balancer with a hosted-zone name, and a resolver answering a loopback address points every client at itself. No VPC-internal consumer can reach an internal balancer through its alias, the answered address violates the private-address invariant a client checks for an internal scheme, and the DNS-level failover an alias with EvaluateTargetHealth=true provides cannot be observed at all.
Fix: the alias resolution for an ELB AliasTarget in the Route 53 side (the resolver/zone answer construction) together with the Classic load balancer's modelled node addresses that it must read — an alias to a Classic load balancer must answer that balancer's own interface addresses (a non-empty subset of what DescribeNetworkInterfaces reports for it, inside the VPC CIDR for Scheme='internal'), not the emulator's serving host; and the evaluating variant must take its health from the balancer's InService instance set.
Traces: check elb__route53.classic-load-balancer-alias-evaluating-target-health-fails-over-until-an-instance-is-in-service (first alias assertion; the EvaluateTargetHealth legs are unreached). Code: services/service-com-amazonaws-route53-awsdnsv20130401 (alias/AliasTarget resolution and the zone's answer path) and services/service-com-amazonaws-elasticloadbalancing-elasticloadbalancing-v7/src/state/load_balancer_endpoint.rs plus its network-interface state. Open issue reporting the same fault for ELBv2 rather than Classic: 20261222T140655Z-elbv2-route53-an-internal-load-balancer-s-dnsname.md.

## Evidence
Per-service pass rate this replay: elb__route53 1/2 (50%), 1 failed. The failure, quoted verbatim from the report:

  #### [mismatch] elb__route53.classic-load-balancer-alias-evaluating-target-health-fails-over-until-an-instance-is-in-service
  File "check_elb__route53_classic_load_balancer_alias_evaluating_target_health_fails_over_until_an_instance_is_in_service.py", line 343, in run
    (_, _, got), _ = _until(lambda: served(ignored), balancer_answer, budget_s=_budget(ctx, 300), ...)
  AssertionError: gave up after 10s waiting for ignored.sim2real-clb-4d38c01082b4.example.test to answer the balancer interface addresses; last=((0, True, ['127.0.0.1']), ['172.31.0.4', '172.31.16.4'])

The predicate the check applies is `(rcode, aa) == (0, True) and bool(got) and set(got) <= set(ips)`, where `ips` is read live from the load balancer's network interfaces — i.e. only the SUBSET relation is required, no specific address.
Expected (AWS): after ChangeResourceRecordSets CREATEs an A record with AliasTarget {HostedZoneId: <balancer's CanonicalHostedZoneNameID>, DNSName: <balancer's DNSName>, EvaluateTargetHealth: false} and the change reaches INSYNC, an authoritative query for that name returns NOERROR/AA with a non-empty answer set drawn from the load balancer's own interface addresses, every one of them inside the VPC CIDR for an internal-scheme balancer.
Actual (emulator): NOERROR/AA with answer ['127.0.0.1'] while the balancer's interfaces hold ['172.31.0.4', '172.31.16.4'] (the specific addresses are per-run; answering the emulator's loopback instead of any balancer interface address is the defect).
Unreached because of this cause (fidelity unknown, not asserted): the EvaluateTargetHealth=true alias answering the SECONDARY fallback while the balancer has no registered instance, and the same alias answering the balancer's addresses once one instance reports InService.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1), elb__route53 checks.
2. Build a VPC estate, create an internal Classic load balancer in it, and read its DNSName and CanonicalHostedZoneNameID from DescribeLoadBalancers.
3. Create a private hosted zone and call ChangeResourceRecordSets with CREATE of an A ResourceRecordSet whose AliasTarget is {HostedZoneId: <CanonicalHostedZoneNameID>, DNSName: <balancer DNSName>, EvaluateTargetHealth: false}; wait for the change to reach INSYNC.
4. Query that alias name against the zone's authoritative server and compare the answered addresses with the balancer's interface addresses from DescribeNetworkInterfaces (filtered to that load balancer).
5. Observe the answer is NOERROR/AA with a single loopback address (127.0.0.1) that is in neither the interface set nor the VPC CIDR.
6. Expected after a fix: the alias answers a non-empty subset of the load balancer's own interface addresses, all inside the VPC CIDR for Scheme='internal'; the twin record with EvaluateTargetHealth=true answers the SECONDARY failover record while the balancer has no InService instance and switches to the balancer's addresses once an instance is InService.
