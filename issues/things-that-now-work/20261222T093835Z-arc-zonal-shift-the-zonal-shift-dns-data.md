Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: arc-zonal-shift.zonal-shift-withdraws-the-shifted-zone-address-from-nlb-dns
Issue-Shape-Id: com.amazonaws.arczonalshift#PercDataPlane
Issue-Key: arc-zonal-shift.zonal-shift-withdraws-the-shifted-zone-address-from-nlb-dns|answer_until#35|Timeout|got = _resolve(ctx, lam, name, host, next(counter))
Issue-Finder-Service: com.amazonaws.arczonalshift#PercDataPlane
Issue-Trace-Services: com.amazonaws.arczonalshift#PercDataPlane
Issue-Commit: 1755ec94b1a04720b2aadf48074e98ef7fb7f165

# arc-zonal-shift: the zonal-shift DNS data-plane scenario reaches no verdict — the managed NLB's name never yields per-AZ A records, so the check consumes its whole budget without ever observing a shifted zone's address being withdrawn

> _Note: this issue was identified against the code base at commit `1755ec94b1a04720b2aadf48074e98ef7fb7f165`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartZonalShift

## Description
One root cause, grounded in one failing behavioral check.

Cause 1 of 1: the observable effect of a zonal shift — the shifted zone's address leaving the ARC-managed network load balancer's DNS answer — is never produced, and the scenario that exercises it never reaches a verdict against the emulator.
Failing check id: arc-zonal-shift.zonal-shift-withdraws-the-shifted-zone-address-from-nlb-dns
  AWS:      recorded behavior only for the DNS answer itself — it is not in the arc-zonal-shift model (Smithy: StartZonalShift POST /zonalshifts, HTTP 201, input resourceIdentifier/awayFrom/expiresIn/comment, output status=ACTIVE; GetManagedResource GET /managedresources/{resourceIdentifier} with required appliedWeights). On AWS the managed resource is a network load balancer whose DNSName is a port-free, resolvable hostname; resolving that name from inside the VPC returns one A record per enabled zone — the load balancer node address in each zone, each record carrying a 60 s TTL. While a zonal shift is ACTIVE on the resource, the shifted-away zone's address is withdrawn from that answer, leaving only the remaining zone's address; cancelling the shift restores both addresses. That withdrawal is the entire point of the API (https://docs.aws.amazon.com/r53recovery/latest/dg/arc-zonal-autoshift.how-it-works.precedence.html): the control-plane status is only a report of it.
  Emulator: the check creates the VPC, two subnets and the internal NLB, enables zonal_shift.config.enabled, and then never reaches its first DNS comparison: it consumes its whole 60 s budget and is reported as "Check timed out after 60.0s" with no response and no assertion. Nothing in the run ever observes an A-record answer for the load balancer's name, let alone the shifted-zone withdrawal. Note that this is a NEW failure point for this check: the same check previously failed fast on the DNSName-form assertion (see the open issue below), so the run now gets past that assertion and instead blocks in one of the waits that follow — the load-balancer-available poll, the in-VPC resolver relay, the ARC registration poll on GetManagedResource.appliedWeights, or the DNS answer poll itself. Hypothesis: the DNS answer for the load-balancer name is simply never served, so the poll loop that waits for the pre-shift answer (both zones' addresses) can never be satisfied and the check can only run out of time.
  Why:      a client that does what every real traffic client does — resolve the load balancer name and send to the addresses it gets — gets nothing from the emulator, and a client that starts a zonal shift to take a zone out of rotation sees no data-plane consequence at all. Zonal shift is a traffic-steering API; with no resolvable per-zone answer, a shift is an entry in a table and nothing more, and any test or runbook that verifies 'the zone is actually out of rotation' cannot be written against the emulator. Worse, the operation does not fail — it reports ACTIVE — so the client is told the shift took effect while traffic distribution is unchanged/unobservable.
  Fix:      the DNS answers served for a network load balancer's published name (the elbv2 resource's DNS-name projection and the per-AZ A-record answer derived from its node interfaces), plus the zonal-shift effect on that answer in the arc-zonal-shift state: an ACTIVE shift on a resource must remove the awayFrom zone's node address from the answer and a cancel must restore it. The concrete host, port and addresses of any one run are environment values and are not the requirement; the requirement is that the published name is resolvable and that its answer set tracks the resource's active shifts.
  Related open issues (none of them carries this check's current replay key — the suite report marked it neither filed nor owned): 20261217T012403Z-arc-zonal-shift-4-net-new-causes-listzonalshifts.md lists this check under its Cause 4, but that cause is keyed to the earlier DNSName-form assertion ('127.0.0.1:46525') which the run no longer reaches; 20261207T053635Z-elbv2-the-zonal-name-az-dnsname-of-an.md and 20261206T204249Z-elbv2-3-net-new-causes-createloadbalancer-publishes-dnsname.md describe the elbv2 side of the same family (zonal names answering nothing, DNSName announced on a host the emulator does not serve).
  Traces:   arc-zonal-shift.zonal-shift-withdraws-the-shifted-zone-address-from-nlb-dns

## Evidence
Check: arc-zonal-shift.zonal-shift-withdraws-the-shifted-zone-address-from-nlb-dns (verdict: mismatch).
Replay output: "Error: Check timed out after 60.0s" — no exception, no response, no assertion reached.

Expected (AWS): after CreateLoadBalancer(Scheme='internal', Type='network') across two subnets and zonal_shift.config.enabled=true, resolving the load balancer's DNSName from inside the VPC answers rcode 0 with exactly the two per-zone node addresses; after StartZonalShift(awayFrom=<zone id>, expiresIn='30m') the same name answers rcode 0 with only the remaining zone's address; after CancelZonalShift it answers both again.
Actual (emulator): the run never reaches the first of those three comparisons within its budget — no A-record answer for the load balancer name is ever observed, so neither the pre-shift answer, nor the withdrawal, nor the restoration is produced. StartZonalShift itself reports status ACTIVE (per the sibling arc-zonal-shift checks), so the control plane claims a shift that has no observable data-plane effect.

Contrast: the same emulator build answers the arc-zonal-shift control plane (28/32 checks pass, and sibling checks get as far as GetManagedResource.appliedWeights and ListZonalShifts assertions), so the control-plane prerequisites this scenario shares with them are served; what is missing is the DNS answer the scenario grades.

## Steps to Reproduce
1. ec2 DescribeAvailabilityZones, CreateVpc(CidrBlock='10.91.0.0/16') and CreateSubnet in two of the zones.
2. elbv2 CreateLoadBalancer(Name=<name>, Subnets=[both], Scheme='internal', Type='network'); wait for the load_balancer_available waiter; ModifyLoadBalancerAttributes(zonal_shift.config.enabled='true'). Record LoadBalancers[0].DNSName.
3. ec2 DescribeNetworkInterfaces filtered to those subnets and interface-type 'network_load_balancer' to get the per-zone node addresses (one per zone, inside 10.91.0.0/16).
4. From inside the VPC (e.g. a Lambda in those subnets relaying a DNS query over TCP to its own resolver), resolve the DNSName recorded in step 2 for A records. AWS answers rcode 0 with both node addresses; the emulator never produces that answer, so the poll that waits for it exhausts the check budget.
5. arc-zonal-shift StartZonalShift(resourceIdentifier=<lb arn>, awayFrom=<one zone id>, expiresIn='30m', comment=...) — it reports status ACTIVE — then resolve the name again: AWS now answers only the remaining zone's address.
6. CancelZonalShift(zonalShiftId=...) and resolve once more: AWS answers both addresses again.

Replay to confirm: arc-zonal-shift.zonal-shift-withdraws-the-shifted-zone-address-from-nlb-dns
