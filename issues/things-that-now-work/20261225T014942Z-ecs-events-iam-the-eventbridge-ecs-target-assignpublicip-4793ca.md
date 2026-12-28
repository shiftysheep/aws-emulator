Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5c97eb442b885ab784aba9f4a13ac4262f03a28b

# ecs__events__iam: the EventBridge ECS-target AssignPublicIp differential still reaches no verdict — the run is killed at its budget with no task, no ENI and no public-IP outcome

> _Note: this issue was identified against the code base at commit `5c97eb442b885ab784aba9f4a13ac4262f03a28b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
ONE net-new root cause, grounded in the single failing check under the `ecs__events__iam` heading (9/10, 1 failed), which the replay report marks neither ALREADY FILED nor OWNED.

RELATED OPEN ISSUES, named so this is reconciled rather than re-filed a tenth time: 20261224T235946Z-ecs-events-iam-the-eventbridge-ecs-target-assignpublicip.md, 20261224T223746Z-ecs-events-iam-the-eni-attachment-of-an.md, 20261224T204232Z-ecs-events-iam-an-eventbridge-rule-s-fargate-faf349.md, 20261224T165702Z-ecs-events-iam-an-eventbridge-ecs-target-s--r2.md, 20261224T160323Z-ecs-events-iam-an-eventbridge-rule-s-fargate-0c8824.md, 20261224T140509Z-ecs-events-iam-an-eventbridge-rule-s-fargate--r3.md and 20261223T165457Z-ecs-events-iam-an-eventbridge-rule-s-fargate-fe3776.md all name THIS check id and describe this seam; none of them carries the replay key this run produced, which is why the suite does not report the check as OWNED and why I am required to file it. A triager should treat this as the current observation on that same seam, not as a new defect — the seam has been reported on repeatedly and has not moved, which is itself the signal: the AssignPublicIp leg has never once been graded.

Cause 1 of 1: an EventBridge rule carrying two otherwise identical Fargate ECS targets that differ only in awsvpcConfiguration.AssignPublicIp produces no observable outcome at all.
  AWS: recorded behavior only for the delivery and attachment timing; the binding itself is modelled. Smithy (EventBridge EcsParameters.NetworkConfiguration -> AwsVpcConfiguration.AssignPublicIp, documented "Specifies whether the task's elastic network interface receives a public IP address. You can specify ENABLED only when LaunchType in EcsParameters is set to FARGATE") ties the flag to the launched task's ENI; PutTargets on such a target answers FailedEntryCount 0 and PutEvents of a matching event answers FailedEntryCount 0. Every event matching the rule's pattern makes EventBridge RunTask each target once, so an ecs.ListTasks (RUNNING then STOPPED) plus ecs.DescribeTasks poll shows one task per target, each carrying that target's Input containerOverrides environment marker. Smithy (ECS Attachment.status, valid values PRECREATED, CREATED, ATTACHING, ATTACHED, DETACHING, DETACHED, DELETED, FAILED; Attachment.details, "For elastic network interfaces, this includes the network interface ID, the MAC address, the subnet ID, and the private IPv4 address") gives each awsvpc task an ElasticNetworkInterface attachment that settles at ATTACHED carrying a networkInterfaceId, and ec2.DescribeNetworkInterfaces then reports Association.PublicIp (a globally routable address) for the ENABLED task's ENI and NO Association.PublicIp for the DISABLED twin's. Every one of those steps answers in ordinary API time.
  Emulator: nothing is answered for any of them. The replay records only `the check timed out: its process outlived its 60s budget and was killed` — no assertion in the check is reached, so there is no HTTP status, no error code and no message from any step, and the check's own diagnostics ("after N event(s) in 420s the targets launched [], expected one task per target") are never emitted. Hypothesis (the report carries NO emulator response for this check, so this is stated by neither the model nor the recording): the run blocks in its launch poll — PutRule, PutTargets and PutEvents all return, but the rule's ECS targets never produce a task the cluster reports, so the loop republishes every 30 s and re-polls at 5 s intervals until it is killed. A prior filing on this same check (20261224T223746Z) observed the DISABLED task's ENI attachment resting at DELETED instead of ATTACHED, so the awsvpc attachment wait is the other candidate; the stalled leg must be identified before anything is changed.
  Why: a client wiring EventBridge to ECS gets neither a launch nor a refusal. PutTargets reports success and PutEvents reports FailedEntryCount 0, yet no task, no ENI and no error ever appears, so a scheduled-task architecture is indistinguishable from a broken one and a caller waiting on the task hangs instead of converging. And because no outcome is produced, the one behavior AssignPublicIp exists for — a real public address on the ENABLED target's task ENI and none on the DISABLED twin's — can never be verified, so a workload deployed with the wrong value (a Fargate task with no route to pull its image, or one unintentionally exposed) ships undetected.
  Fix: the EventBridge ECS-target invocation path (the rule-delivery component that calls RunTask with the target's RoleArn, TaskDefinitionArn, LaunchType and NetworkConfiguration and makes the resulting task visible to ListTasks/DescribeTasks), together with the ECS awsvpc attachment state machine that must drive each task's ElasticNetworkInterface attachment to ATTACHED and publish its networkInterfaceId, and the EC2 ENI record that must carry Association.PublicIp exactly when assignPublicIp is ENABLED. No step of that path may leave the caller with neither a result nor an error.
  Traces: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip.

## Evidence
One replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 1412/1614 passed (87.5%), 163 mismatched, 39 errored, 0 skipped, 0 unloadable, bootstrap_signal false — the emulator stood up and answered. Per-service: `ecs__events__iam` 9/10 (90%), 1 failed — this check, the only failure under that heading, marked neither ALREADY FILED nor OWNED. ecs, eventbridge and iam ARE stood up (get_bootstrap_status reports an EMPTY pending set), so this is a fidelity divergence and not a bootstrap gap.

[mismatch] ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip
  Error: the check timed out: its process outlived its 60s budget and was killed

No response for any step is recorded. The process is killed with no assertion reached — no status, no error code, no message anywhere in the output. The 60 s figure is the harness's own cap; the check's internal budgets are _LAUNCH_DEADLINE_S = 420 (republishing a matching event every _REPUBLISH_S = 30 s and polling the cluster at 5 s intervals) and _ATTACH_DEADLINE_S = 240, so burning the budget means a polled condition is never satisfied and the loop sleeps until it is killed, rather than any single call being slow.

The check's sequence, quoted from its source, so the blocked leg can be located:
  ev.put_targets(Rule=tok, Targets=[_ecs_target("public", ..., assign_public_ip="ENABLED", marker="public"), _ecs_target("private", ..., assign_public_ip="DISABLED", marker="private")])
  assert resp["FailedEntryCount"] == 0
  ... every 30 s: put = ev.put_events(Entries=[{"Source": tok, "DetailType": "deploy", "Detail": "{}"}]); assert put["FailedEntryCount"] == 0
  ... launched = _launched(ctx, tok); break when {"public","private"} <= set(launched)
  public_eni = _eni_id(_await_attached(ctx, cluster_arn, launched["public"][0]["taskArn"]))
  public_ip = _eni_public_ip(ec2, public_eni)
  assert public_ip is not None and ipaddress.ip_address(public_ip).is_global
  assert private_ip is None

Expected (AWS), in order: PutTargets answers FailedEntryCount 0; PutEvents of a matching event answers FailedEntryCount 0; a cluster poll shows one task per target, resolved by the SIM2REAL target container-override environment marker ('public' / 'private'); DescribeTasks on each reports an attachment of type ElasticNetworkInterface with status ATTACHED and a networkInterfaceId in its details; DescribeNetworkInterfaces reports Association.PublicIp set to a globally routable address for the AssignPublicIp=ENABLED task's ENI and absent for the DISABLED twin's. Actual: none of those observations is produced.

The cluster, role, family and task names, the task ARNs, ENI ids, MAC addresses, IP addresses and the 60 s harness cap are all per-run values, not requirements. The requirement is that every event matching the rule launches one task per ECS target, that each awsvpc task's ENI attachment reaches ATTACHED carrying a networkInterfaceId, and that Association.PublicIp is present exactly for the ENABLED target.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1; re-run ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip (heading `ecs__events__iam`).
2. Reconcile first: read open issues 20261224T235946Z, 20261224T223746Z, 20261224T204232Z, 20261224T165702Z, 20261224T160323Z, 20261224T140509Z and 20261223T165457Z, which all name this check id. If any is in flight, fold this observation into it rather than fixing the seam twice.
3. Build the estate by hand: ecs.CreateCluster; iam.CreateRole for a task role trusting ecs-tasks.amazonaws.com and an EventBridge role trusting events.amazonaws.com with an inline policy allowing ecs:RunTask on * and iam:PassRole on the task role; ecs.RegisterTaskDefinition(family=<f>, cpu='256', memory='512', networkMode='awsvpc', requiresCompatibilities=['FARGATE']).
4. events.PutRule(Name=<r>, EventPattern={"source":["<token>"]}); events.PutTargets(Rule=<r>, Targets=[two ECS targets identical except EcsParameters.NetworkConfiguration.awsvpcConfiguration.AssignPublicIp 'ENABLED' vs 'DISABLED', each with an Input containerOverrides environment marker]). Confirm FailedEntryCount is 0.
5. events.PutEvents(Entries=[{Source:'<token>', DetailType:'deploy', Detail:'{}'}]), then poll ecs.ListTasks(cluster=<c>, desiredStatus='RUNNING') and 'STOPPED' plus ecs.DescribeTasks. Expected: one task per marker within seconds. Whether any task EVER appears is the first thing to record — it identifies the launch leg as the blocked one and distinguishes this from the attachment-leg hypothesis.
6. If tasks do appear, poll ecs.DescribeTasks for each task's ElasticNetworkInterface attachment until terminal: expected ATTACHED with a networkInterfaceId. Then ec2.DescribeNetworkInterfaces(NetworkInterfaceIds=[<eni>]): expected Association.PublicIp set and globally routable for the ENABLED task, absent for the DISABLED one.
7. Re-replay the check in trace_ids and confirm it reaches a verdict — not merely that it stops timing out.
