Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2.maintenance-policy-max-healthy-outside-100-to-200-rejected autoscaling__ec2.warm-pool-on-a-group-whose-template-requests-spot-rejected autoscaling__ec2.group-termination-deletes-only-the-delete-on-termination-volumes autoscaling__ec2.instance-refresh-replaces-in-service-instances-before-the-warm-pool autoscaling__ec2.stopping-an-in-service-instance-gets-it-terminated-and-replaced
Issue-Key: autoscaling__ec2.maintenance-policy-max-healthy-outside-100-to-200-rejected|_refusal#19|AssertionError|raise AssertionError(f"the request was accepted, expected a refusal: {out!r}")
Issue-Key: autoscaling__ec2.warm-pool-on-a-group-whose-template-requests-spot-rejected|_refusal#19|AssertionError|raise AssertionError(f"the call was expected to be refused but answered {result!r}")
Issue-Key: autoscaling__ec2.group-termination-deletes-only-the-delete-on-termination-volumes|run#26|AssertionError|assert sorted(mapped) == sorted([root, "/dev/xvdf", "/dev/xvdg"]), (
Issue-Key: autoscaling__ec2.instance-refresh-replaces-in-service-instances-before-the-warm-pool|run#29|AssertionError|assert progress[-1] == (100, 100), f"the finished refresh reports progress {progress[-1]!r}"
Issue-Key: autoscaling__ec2.stopping-an-in-service-instance-gets-it-terminated-and-replaced|_until#17|AssertionError|raise AssertionError(f"timed out waiting for {what}")
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ec2#AmazonEC2
Issue-Commit: 835d9048498e92936632bb4d757b2c108fae73b2

# autoscaling__ec2: 5 net-new causes — InstanceMaintenancePolicy and warm-pool guards are missing, launch-template BlockDeviceMappings are not applied, refresh progress is null, and a stopped member is never replaced

> _Note: this issue was identified against the code base at commit `835d9048498e92936632bb4d757b2c108fae73b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAutoScalingGroup

## Description
Five further independent root causes in the `autoscaling__ec2` suite, distinct from the message/validation bundle filed alongside it. Numbered; a fixer must close all five before submitting.

Cause 1 of 5 — InstanceMaintenancePolicy MaxHealthyPercentage bounds are not enforced.
AWS enforces three distinct refusals, all ValidationError (HTTP 400):
  • CreateAutoScalingGroup with MaxHealthyPercentage below 100 → `MaxHealthyPercentage must be between 100 and 200 (inclusive).`
  • UpdateAutoScalingGroup with MaxHealthyPercentage below 100 → `MaxHealthyPercentage must be either equal to -1 or between 100 and 200 (inclusive). A value of -1 is used to remove a previously set value.`
  • either operation with a value above the modeled maximum → `1 validation error detected: Value '<value>' at 'instanceMaintenancePolicy.maxHealthyPercentage' failed to satisfy constraint: Member must have value less than or equal to 200` (fixed text, with the request's value as the variable part).
A refused create leaves no group; a refused update leaves the stored policy unchanged.
Emulator: all of these answer HTTP 200 and store the out-of-range policy.
Why: a client stores a maintenance window AWS would reject, and the three distinct AWS messages (create rule, update rule with the -1 escape, model bound) are all unobservable.
Fix: InstanceMaintenancePolicy validation in the CreateAutoScalingGroup and UpdateAutoScalingGroup handlers (model bound first, then the operation-specific range rule).
Traces: autoscaling__ec2.maintenance-policy-max-healthy-outside-100-to-200-rejected.

Cause 2 of 5 — PutWarmPool is accepted for a group whose launch template requests Spot.
AWS: PutWarmPool on such a group is refused with ValidationError and the message `You can't add a warm pool to an Auto Scaling group that requests Spot Instances or uses a mixed instances policy with Spot allocation or instance weights. Warm pools support mixed instances policies only when they are configured for On-Demand Instances without instance weights.` (fixed text), and the group is left with no WarmPoolConfiguration; the same call succeeds once the group moves to an On-Demand template.
Emulator: answers HTTP 200 and attaches a warm pool.
Why: the emulator creates a configuration AWS forbids, so warm-pool-with-Spot behavior cannot be tested and the client's group ends up in a state AWS cannot represent.
Fix: the PutWarmPool handler's precondition on the group's resolved launch source.
Traces: autoscaling__ec2.warm-pool-on-a-group-whose-template-requests-spot-rejected.

Cause 3 of 5 — instances launched by a group do not get the launch template's BlockDeviceMappings.
AWS: an instance launched from a template carrying extra EBS mappings describes all of them — the root device plus each mapped device, each with the template's DeleteOnTermination flag — and group termination deletes only the DeleteOnTermination=true volumes, leaving the false one behind.
Emulator: DescribeInstances for the group's member maps only the root device, so the extra mappings and their DeleteOnTermination flags do not exist and the retain-on-terminate behavior cannot occur.
Why: a client that provisions data volumes through its launch template gets instances without them, and volume retention on scale-in silently differs.
Fix: the group's launch path (how launch-template LaunchTemplateData.BlockDeviceMappings are projected onto the EC2 instance it creates) and the termination path that honours DeleteOnTermination.
Traces: autoscaling__ec2.group-termination-deletes-only-the-delete-on-termination-volumes.

Cause 4 of 5 — a finished instance refresh reports null progress.
AWS: DescribeInstanceRefreshes reports PercentageComplete for the refresh and, for a group with a warm pool, the per-pool progress under ProgressDetails; a Successful refresh ends at 100 for the live instances and 100 for the warm pool, and the warm-pool progress does not begin before the InService instances are done.
Emulator: the finished refresh reports both as absent/None, so no progress is ever observable.
Why: a client polling a refresh cannot report how far it has got or distinguish the live-instance phase from the warm-pool phase; a completed refresh looks identical to one that did nothing.
Fix: the instance-refresh state and the DescribeInstanceRefreshes serializer (PercentageComplete and ProgressDetails).
Traces: autoscaling__ec2.instance-refresh-replaces-in-service-instances-before-the-warm-pool.

Cause 5 of 5 — an InService member stopped out of band is never terminated and replaced.
AWS: when a group member is stopped outside Auto Scaling, the EC2 health check marks it unhealthy, Auto Scaling terminates it and launches a replacement that reaches InService.
Emulator: no replacement ever reaches InService within the check's budget — the stopped member is not reacted to.
Why: self-healing, the core guarantee of an Auto Scaling group, does not happen; a client's capacity silently degrades.
Fix: the group's health-check/reconciliation loop (EC2 instance state → unhealthy → terminate → replace).
Traces: autoscaling__ec2.stopping-an-in-service-instance-gets-it-terminated-and-replaced.

## Evidence
Cause 1: CreateAutoScalingGroup with MaxHealthyPercentage 99 returned HTTPStatusCode 200; expected ('ValidationError', 'MaxHealthyPercentage must be between 100 and 200 (inclusive).'), with the update variant expecting 'MaxHealthyPercentage must be either equal to -1 or between 100 and 200 (inclusive). A value of -1 is used to remove a previously set value.' and the over-200 variant expecting the 'instanceMaintenancePolicy.maxHealthyPercentage ... less than or equal to 200' constraint message.
Cause 2: PutWarmPool returned HTTPStatusCode 200; expected ('ValidationError', "You can't add a warm pool to an Auto Scaling group that requests Spot Instances or uses a mixed instances policy with Spot allocation or instance weights. Warm pools support mixed instances policies only when they are configured for On-Demand Instances without instance weights.").
Cause 3: 'AssertionError: the group instance maps devices ['/dev/xvda']'; expected the root device plus '/dev/xvdf' and '/dev/xvdg', with DeleteOnTermination {root: True, /dev/xvdf: True, /dev/xvdg: False}.
Cause 4: 'AssertionError: the finished refresh reports progress (None, None)'; expected (100, 100).
Cause 5: 'AssertionError: timed out waiting for an InService replacement for the stopped member'.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Cause 1: CreateAutoScalingGroup with InstanceMaintenancePolicy {MinHealthyPercentage: 0, MaxHealthyPercentage: 99}; then with 201; then UpdateAutoScalingGroup with 99 and with 201 on a group holding a valid policy.
3. Cause 2: create a launch template whose InstanceMarketOptions request Spot, create a group on it, then PutWarmPool(MinSize=0, PoolState='Stopped').
4. Cause 3: create a launch template with BlockDeviceMappings for /dev/xvdf (DeleteOnTermination true) and /dev/xvdg (false), create a group with one member, then DescribeInstances on the member.
5. Cause 4: create a group with a warm pool, StartInstanceRefresh, and poll DescribeInstanceRefreshes for PercentageComplete and ProgressDetails until the refresh ends.
6. Cause 5: create a group with one InService member, StopInstances it through EC2, then poll DescribeAutoScalingGroups for a terminated member and an InService replacement.
