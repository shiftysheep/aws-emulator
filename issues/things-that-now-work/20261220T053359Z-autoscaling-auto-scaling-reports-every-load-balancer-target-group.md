Issue-Source: trace-sweep-divergence
Issue-Trace: asg-attach-load-balancers-group-name-length-edge
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: asg-attach-load-balancers-group-name-length-edge asg-attach-load-balancers-group-name-pattern-edge attach-load-balancers-name-member-length-bounds asg-attach-target-groups-group-name-length-and-charset autoscaling-attach-target-groups-arn-length-bounds autoscaling-detach-target-groups-group-name-length-edge autoscaling-target-group-detach-empties-group-listing autoscaling-traffic-source-detach-removes-elbv2-source autoscaling-traffic-sources-forged-next-token-on-own-group-refused autoscaling-traffic-sources-page-one-at-a-time-over-own-target-groups
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling|DescribeLoadBalancers|2xx->2xx|$.DescribeLoadBalancersResponse.DescribeLoadBalancersResult.LoadBalancers.member.State
Issue-Key: autoscaling|DescribeLoadBalancerTargetGroups|2xx->2xx|$
Issue-Key: autoscaling|DescribeLoadBalancerTargetGroups|2xx->2xx|$.DescribeLoadBalancerTargetGroupsResponse.DescribeLoadBalancerTargetGroupsResult.LoadBalancerTargetGroups.member.State
Issue-Key: autoscaling|DescribeTrafficSources|2xx->2xx|$.DescribeTrafficSourcesResponse.DescribeTrafficSourcesResult.TrafficSources.member.State
Issue-Key: autoscaling|DescribeTrafficSources|2xx->2xx|$.DescribeTrafficSourcesResponse.DescribeTrafficSourcesResult.TrafficSources.member[*]
Issue-Key: autoscaling|DescribeTrafficSources|2xx->2xx|$.DescribeTrafficSourcesResponse.DescribeTrafficSourcesResult.TrafficSources.member[*].State
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Commit: e73b69443ee33af2299847b7b0ae133053058671

# Auto Scaling reports every load-balancer/target-group/traffic-source attachment as InService instead of Added

> _Note: this issue was identified against the code base at commit `e73b69443ee33af2299847b7b0ae133053058671`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTrafficSources

## Description
Seven net-new wire divergence clusters on the Auto Scaling attachment-read surface (Cause 1 of 7 .. Cause 7 of 7). They share one root cause — the attachment State the emulator projects for a freshly attached load balancer, target group or traffic source is the literal 'InService' where AWS reports 'Added' — but each cluster is listed separately with its own fixture and step, and ALL SEVEN must be re-replayed and closed before this issue is submitted.

Related open filing that does NOT carry these replay keys and therefore does not cover these failures: 20261113T064920Z-autoscaling-attachloadbalancertargetgroups-skips-target-type-validation-group-target.md (its Cause 2 is about DescribeAutoScalingGroups listing a refused TargetGroupARN and serializing TrafficSources as an empty value — not about the State member's value on the Describe*LoadBalancer*/TrafficSources reads). The replay marked none of the clusters below OWNED and none carries a stub path.

Cause 1 of 7: DescribeLoadBalancers reports State 'InService' for a Classic Load Balancer just attached to a group.
AWS: Smithy (services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/smithy-model/com-amazonaws-autoscaling-autoscaling-2011-01-01.json) DescribeLoadBalancers -> LoadBalancers: LoadBalancerStates of LoadBalancerState {LoadBalancerName, State: XmlStringMaxLen255}. The State member's own documentation enumerates the vocabulary and its meaning: 'Adding' (instances are being registered), 'Added' (all Auto Scaling instances are registered with the load balancer), 'InService' (at least one Auto Scaling instance passed an ELB health check; the load balancer enters this state immediately if you attach it in the CreateAutoScalingGroup API call), 'Removing', 'Removed'. For a load balancer attached with AttachLoadBalancers to a group that has no instance that has passed an ELB health check, AWS reports 'Added'; 'InService' is reserved for an attachment with a health-checked instance behind it (or an attach performed inside CreateAutoScalingGroup).
Emulator: the same 200 response but $.DescribeLoadBalancersResponse.DescribeLoadBalancersResult.LoadBalancers.member.State carries 'InService'.
Why: 'InService' asserts an ELB health check has passed for at least one instance, which is untrue for a group with no registered healthy instance, and a client that waits for the documented post-attach state 'Added' (the AWS CLI/SDK waiter idiom for AttachLoadBalancers) never sees it — the step's poll in this corpus is capped out rather than satisfied, so such a client hangs until its own timeout.
Fix: the autoscaling attachment state projection — the state recorded/derived for an attached load balancer in the group's traffic-source state (and read back by the DescribeLoadBalancers handler), which must start at 'Added' for an attach outside CreateAutoScalingGroup and only become 'InService' once an instance behind it passes an ELB health check.
Traces: asg-attach-load-balancers-group-name-length-edge#task#8 (cluster also affects asg-attach-load-balancers-group-name-pattern-edge#task#9, attach-load-balancers-name-member-length-bounds#task#10).

Cause 2 of 7: DescribeLoadBalancerTargetGroups reports State 'InService' for a target group just attached, and a poll for 'Added' never converges.
AWS: Smithy DescribeLoadBalancerTargetGroups -> LoadBalancerTargetGroups: LoadBalancerTargetGroupStates of LoadBalancerTargetGroupState {LoadBalancerTargetGroupARN, State}. The State documentation enumerates 'Adding'/'Added'/'InService'/'Removing'/'Removed' with the same meanings: 'Added' = all Auto Scaling instances are registered with the target group; 'InService' = at least one instance passed an ELB health check. After AttachLoadBalancerTargetGroups on a group with no health-checked instance the state is 'Added'.
Emulator: State is 'InService'; the fixture's poll for 'Added' gave up after 37 attempts (poll capped at 180s) with the ARN itself matching.
Why: the attachment is readable but permanently in a state the group has not reached, so any client (or CloudFormation-style convergence loop) that gates on 'Added' blocks forever while a health-based 'InService' reader is told a health check passed that never ran.
Fix: same component as Cause 1 — the attachment state the group records for a target group and the DescribeLoadBalancerTargetGroups read path.
Traces: asg-attach-target-groups-group-name-length-and-charset#task#11 (cluster also affects autoscaling-attach-target-groups-arn-length-bounds#task#12, autoscaling-detach-target-groups-group-name-length-edge#task#8 and #task#10).

Cause 3 of 7: the same 'InService' for a target group read back after a detach/attach sequence in the target-group listing fixture.
AWS: as Cause 2 — DescribeLoadBalancerTargetGroups reports 'Added' for an attached target group with no health-checked instance behind it.
Emulator: State 'InService'.
Why: as Cause 2; this cluster shows the defect is not specific to the group-name edge fixtures but to every read of the member.
Fix: as Cause 2.
Traces: autoscaling-target-group-detach-empties-group-listing#task#7.

Cause 4 of 7: DescribeTrafficSources reports State 'InService' for an elbv2 traffic source just attached.
AWS: Smithy DescribeTrafficSources -> TrafficSources: TrafficSourceStates of TrafficSourceState {TrafficSource (deprecated, replaced by Identifier), Identifier, Type, State}. The State documentation gives the same values: 'Added' = all Auto Scaling instances are registered with the load balancer or target group; 'InService' = at least one instance passed an ELB (or VPC_LATTICE) health check. A source attached with AttachTrafficSources to a group with no health-checked instance reports 'Added'.
Emulator: the member set and Identifier/Type are right, but State is 'InService'.
Why: as above — the modern traffic-source read (the one CloudFormation and current SDKs use) never reaches the documented post-attach state, so attach/detach convergence cannot be observed.
Fix: same attachment state projection, read back by the DescribeTrafficSources handler.
Traces: autoscaling-traffic-source-detach-removes-elbv2-source#task#7 (cluster also affects autoscaling-traffic-sources-forged-next-token-on-own-group-refused#task#8 and #task#10, autoscaling-traffic-sources-page-one-at-a-time-over-own-target-groups#task#11).

Cause 5 of 7: the paged DescribeTrafficSources read (page 1) returns its members with State 'InService', so the page-level comparison fails on every member and the poll for 'Added' exhausts 40 attempts.
AWS: as Cause 4; paging over a group's traffic sources does not change the State vocabulary — each page's members carry {Identifier, TrafficSource, Type: 'elbv2', State: 'Added'}.
Emulator: each member is otherwise identical (same Identifier/TrafficSource/Type) but State is 'InService', which the step reports as the whole member diverging.
Why: as Cause 4, plus the member-level mismatch makes a paginating client unable to match any page against expected attachment state.
Fix: as Cause 4.
Traces: autoscaling-traffic-sources-page-one-at-a-time-over-own-target-groups#task#9.

Cause 6 of 7: the paged DescribeTrafficSources read (next page) diverges the same way, with the poll on the second member's State exhausting 40 attempts.
AWS: as Cause 4.
Emulator: State 'InService' on each member.
Why: as Cause 5.
Fix: as Cause 4.
Traces: autoscaling-traffic-sources-page-one-at-a-time-over-own-target-groups#task#10.

Cause 7 of 7: the final full DescribeTrafficSources listing in the paging fixture diverges the same way (members reported both missing and extra because they differ only in State).
AWS: as Cause 4.
Emulator: State 'InService' on each member.
Why: as Cause 5.
Fix: as Cause 4.
Traces: autoscaling-traffic-sources-page-one-at-a-time-over-own-target-groups#task#12.

## Evidence
Replay of wire trace set simparity-wire-aws-v1 against the booted emulator (emulator_up=true, /__admin/health answered 200): 2275/2324 steps passed (97.9%), 15 divergence clusters. The seven clusters below carry no owning issue and no stub path.

Cause 1 — fixture asg-attach-load-balancers-group-name-length-edge, step task#8, operation DescribeLoadBalancers, verdict mismatch (expected 200, got 200):
  $.DescribeLoadBalancersResponse.DescribeLoadBalancersResult.LoadBalancers.member.State: value_mismatch (expected 'Added', got 'InService')
  affected_count 3: asg-attach-load-balancers-group-name-pattern-edge#task#9, attach-load-balancers-name-member-length-bounds#task#10.

Cause 2 — fixture asg-attach-target-groups-group-name-length-and-charset, step task#11, operation DescribeLoadBalancerTargetGroups, verdict mismatch (200 -> 200):
  $...LoadBalancerTargetGroups.member.State: value_mismatch (expected 'Added', got 'InService')
  $...LoadBalancerTargetGroups.member.State: poll: not in ['Added'] after 37 attempt(s); $: poll capped at 180s
  The target-group ARN in the recording matched; only State diverged. affected_count 4.

Cause 3 — fixture autoscaling-target-group-detach-empties-group-listing, step task#7, operation DescribeLoadBalancerTargetGroups (200 -> 200):
  $...LoadBalancerTargetGroups.member.State: value_mismatch (expected 'Added', got 'InService').

Cause 4 — fixture autoscaling-traffic-source-detach-removes-elbv2-source, step task#7, operation DescribeTrafficSources (200 -> 200):
  $...TrafficSources.member.State: value_mismatch (expected 'Added', got 'InService'). affected_count 4.

Cause 5 — fixture autoscaling-traffic-sources-page-one-at-a-time-over-own-target-groups, step task#9, operation DescribeTrafficSources (200 -> 200):
  $...TrafficSources.member[0] / member[1]: expected {'Identifier': <tg arn>, 'TrafficSource': <same tg arn>, 'State': 'Added', 'Type': 'elbv2'}, got the same entry with 'State': 'InService'
  $...TrafficSources.member[0].State: poll: not in ['Added'] after 40 attempt(s).

Cause 6 — same fixture, step task#10, same shape of diff, with member[1].State polled out after 40 attempt(s).

Cause 7 — same fixture, step task#12, same members reported missing and extra because only State differs.

The target-group/load-balancer ARNs, account id, generated group and target-group names and RequestIds in the recordings are per-run values and are not part of the requirement; the requirement is the State vocabulary value 'Added' for an attachment with no health-checked instance behind it.

Smithy consulted: services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/smithy-model/com-amazonaws-autoscaling-autoscaling-2011-01-01.json — LoadBalancerState.State, LoadBalancerTargetGroupState.State and TrafficSourceState.State (all XmlStringMaxLen255) each document the value set Adding/Added/InService/Removing/Removed, with 'Added' = all instances registered and 'InService' = at least one instance passed an ELB health check (entered immediately only when the attachment is made inside CreateAutoScalingGroup).

## Steps to Reproduce
1. Clone the repo, boot the emulator and replay trace set simparity-wire-aws-v1; the fixtures/steps named under Traces reproduce.
2. Cause 1: create a launch template and an Auto Scaling group with no capacity, create a Classic Load Balancer, call AttachLoadBalancers, then DescribeLoadBalancers for the group. Expect LoadBalancers.member.State = 'Added'; the emulator answers 'InService'.
3. Causes 2-3: attach an instance-type ELBv2 target group with AttachLoadBalancerTargetGroups and poll DescribeLoadBalancerTargetGroups for State 'Added'. The emulator reports 'InService' and the poll never converges (37 attempts / 180 s cap).
4. Causes 4-7: attach one or two elbv2 traffic sources with AttachTrafficSources and read DescribeTrafficSources, including paged reads with MaxRecords=1. Expect every TrafficSources member to carry State 'Added' (Identifier/TrafficSource/Type already match); the emulator returns 'InService' on every page.
5. Re-replay asg-attach-load-balancers-group-name-length-edge#task#8, asg-attach-target-groups-group-name-length-and-charset#task#11, autoscaling-target-group-detach-empties-group-listing#task#7, autoscaling-traffic-source-detach-removes-elbv2-source#task#7 and autoscaling-traffic-sources-page-one-at-a-time-over-own-target-groups#task#9, #task#10 and #task#12 to confirm the fix.
