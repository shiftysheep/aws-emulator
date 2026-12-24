Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elbv2.albos-setup-reregistration-converges-to-the-stale-pair-on-every-run
Issue-Key: ec2__elbv2.albos-setup-reregistration-converges-to-the-stale-pair-on-every-run|_poll#6|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 8818c36c7c7ca3c25bd0ffe728772382d4e2ac29

# Resetting an IP target group (deregister all, register the stale pair) never converges to the registered set, so the reset flow outlives the check budget

> _Note: this issue was identified against the code base at commit `8818c36c7c7ca3c25bd0ffe728772382d4e2ac29`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
Cause 1 of 1: after DeregisterTargets of everything currently registered and RegisterTargets of a new pair, DescribeTargetHealth never reports exactly that pair, so the check's two bounded 60 s convergence polls burn the whole budget and the process is killed.
AWS: recorded behavior only (the model states no settling time). Against AWS, RegisterTargets/DeregisterTargets on an ip-type target group are reflected by DescribeTargetHealth within seconds: after deregistering every TargetHealthDescription returned for the group and registering exactly two in-VPC addresses, DescribeTargetHealth returns exactly those two targets — no tombstones for the deregistered ones and no duplicates — and repeating the identical reset reaches the identical set. Two unrouted addresses (a target group no listener forwards to) then read TargetHealth.State 'unused' with Reason 'Target.NotInUse'.
Emulator: "Check timed out after 60.0s" — the flow never answers. The convergence predicate (sorted(DescribeTargetHealth target ids) == the registered pair) is never satisfied inside its 60 s poll, and the second reset repeats the same wait. No status or error is produced to compare.
Why: a client that resets a target group's membership (the normal blue/green and stale-ENI cleanup path) cannot tell when the registration took effect; every waiter on DescribeTargetHealth hangs, and a caller reading membership back sees a set that is not the one it registered (leftover deregistered targets, duplicates, or nothing at all).
Fix: the elbv2 state for target-group membership and the DescribeTargetHealth serializer — DeregisterTargets must remove the entries it was given from what DescribeTargetHealth returns, and RegisterTargets must make the newly registered ip targets appear exactly once, with state 'unused'/Reason 'Target.NotInUse' while no listener routes to the group. Related but NOT covering this check: open issue 20261221T015400Z-ec2-elbv2-ip-type-target-health-never-settles.md owns the sibling albos checks; the replay report does not list this check's key under it.
Traces: ec2__elbv2.albos-setup-reregistration-converges-to-the-stale-pair-on-every-run.

## Evidence
check ec2__elbv2.albos-setup-reregistration-converges-to-the-stale-pair-on-every-run [mismatch]:
  expected: each reset (DeregisterTargets of everything DescribeTargetHealth returns, then RegisterTargets of the two stale in-VPC addresses on port 443) converges within 60 s to exactly that pair, twice in a row, and the final DescribeTargetHealth reports each address as ('unused', 'Target.NotInUse').
  actual:   "Error: Check timed out after 60.0s" — the convergence poll never saw the registered set.

## Steps to Reproduce
1. CreateVpc 10.80.0.0/16 with three /22 subnets across two AZs.
2. CreateTargetGroup Protocol=HTTPS Port=443 TargetType=ip in that VPC with an HTTPS:443 health check on /_cluster/health.
3. RegisterTargets with two in-VPC addresses (e.g. 10.80.9.10:443, 10.80.13.10:443).
4. Reset: read DescribeTargetHealth, DeregisterTargets everything it returned, then RegisterTargets 10.80.4.37:443 and 10.80.8.112:443; poll DescribeTargetHealth for up to 60 s until the target ids are exactly that pair.
5. Run the identical reset a second time and expect the identical set.
6. Read DescribeTargetHealth and expect each address as state 'unused', reason 'Target.NotInUse'.
7. Observe step 4 never satisfies its predicate, and the check is killed at 60 s.
