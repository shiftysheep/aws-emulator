Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr.cluster-reports-running-while-a-step-executes emr.on-cluster-app-ui-type-outside-enum-rejected emr.emr-step-concurrency-level-two-runs-two-steps-with-overlapping-intervals emr.termination-protection-blocks-terminate-job-flows
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: emr.cluster-reports-running-while-a-step-executes|_wait_for#8|AssertionError|raise AssertionError(f"{what} did not happen within {limit_s:.0f}s; last read {value!r}")
Issue-Key: emr.on-cluster-app-ui-type-outside-enum-rejected|_wait_for#5|AssertionError|raise AssertionError(f"{what} did not happen within {limit_s:.0f}s; last read {value!r}")
Issue-Key: emr.emr-step-concurrency-level-two-runs-two-steps-with-overlapping-intervals|_poll#20|Timeout|time.sleep(interval_s)
Issue-Key: emr.termination-protection-blocks-terminate-job-flows|_held#12|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 2abc281c510b6a0f9b816fd787a4471a7ac39423

# emr: a RunJobFlow cluster never leaves STARTING/BOOTSTRAPPING for WAITING, so the cluster-state, on-cluster-app-UI, step-concurrency and termination-protection checks all reach no verdict

> _Note: this issue was identified against the code base at commit `2abc281c510b6a0f9b816fd787a4471a7ac39423`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunJobFlow

## Description
One net-new root cause in the EMR cluster lifecycle clock, grounded in four failing checks under service heading `### emr` of suite simparity-behavioral-aws-v1. None of the four is marked ALREADY FILED or OWNED by the replay report. In every one the emulator accepts RunJobFlow with 200 and a well-formed JobFlowId, and then DescribeCluster keeps answering Cluster.Status.State == "STARTING" (or "BOOTSTRAPPING") for the whole window the client polls, so the cluster never becomes an *active* cluster and every assertion each check exists for sits downstream of that one gate and is never evaluated.

Cause 1 of 1: a cluster accepted by RunJobFlow does not advance through the ClusterState machine to WAITING inside a window a client can poll. Failing checks: emr.cluster-reports-running-while-a-step-executes, emr.on-cluster-app-ui-type-outside-enum-rejected, emr.emr-step-concurrency-level-two-runs-two-steps-with-overlapping-intervals, emr.termination-protection-blocks-terminate-job-flows.
AWS:      Smithy com.amazonaws.emr#RunJobFlow takes required Name (XmlStringMaxLen256, @length 0..256) and Instances (JobFlowInstancesConfig), answers RunJobFlowOutput{JobFlowId, ClusterArn} and models only InternalServerError (500) — acceptance is unconditional for a well-formed request and the whole effect is observable only through the reads. com.amazonaws.emr#ClusterState enumerates exactly STARTING, BOOTSTRAPPING, RUNNING, WAITING, TERMINATING, TERMINATED, TERMINATED_WITH_ERRORS, and ClusterStatus.State is documented as "The current state of the cluster" with ClusterStatus.Timeline "a timeline that represents the status of a cluster over the lifetime of the cluster" — i.e. the state is a clock that advances, not a constant. Recorded behavior for the lifecycle the model does not spell out: a cluster launched with Instances.KeepJobFlowAliveWhenNoSteps=true and no steps walks STARTING -> BOOTSTRAPPING -> WAITING and SETTLES in WAITING (it does not pass through RUNNING with no steps, and it does not terminate); one launched with steps reaches RUNNING while a step executes and returns to WAITING afterwards. Every check here treats WAITING as the precondition for the behaviour it actually grades, exactly as a client does.
Emulator:  DescribeCluster answers 200 and reports Status.State "STARTING" indefinitely for the two checks that name the last read — `AssertionError: cluster j-0000000000001 leaving provisioning did not happen within 0s; last read 'STARTING'` (emr.cluster-reports-running-while-a-step-executes and emr.on-cluster-app-ui-type-outside-enum-rejected, both verdict mismatch) — and the other two are killed at the suite budget (`Error: Check timed out after 60.0s`) inside the identical provisioning poll, which is the first gate after RunJobFlow in each of their bodies (`_poll(lambda: _cluster()["Status"]["State"], lambda s: s not in ("STARTING", "BOOTSTRAPPING"), ...)` for the step-concurrency check and `_poll(..., lambda s: s in TERMINAL_CLUSTER_STATES | {"WAITING", "RUNNING"}, ...)` for the termination-protection check). No state other than the initial one is ever observed; no state-change reason or terminal state is served either, so the stall is not a failed launch being reported, it is no progression at all.
Why:      a cluster's state is the one signal every EMR client waits on. A client that calls RunJobFlow and polls DescribeCluster for WAITING — the documented way to wait for a cluster — waits forever and cannot distinguish a cluster still provisioning from one that will never come up, because no StateChangeReason and no terminal state ever arrive to branch on. Everything gated on an active cluster is consequently unreachable against this emulator: (a) that a cluster reports RUNNING while a step executes and returns to WAITING after it; (b) that GetOnClusterAppUIPresignedURL serves an https PresignedURL for a listed OnClusterAppUIType and refuses an unlisted one with ValidationException and the message `OnClusterAppUIType '<OnClusterAppUIType>' is not valid.` (fixed text `OnClusterAppUIType '` ... `' is not valid.`; the quoted value is the request's OnClusterAppUIType member verbatim), with the listed type still served afterwards; (c) that StepConcurrencyLevel 2 runs two steps with overlapping observed intervals while ModifyCluster to 1 makes them disjoint and ordered, with every step's marker still written; (d) that SetTerminationProtection(TerminationProtected=true) really protects — TerminateJobFlows either refuses with one of EMR's cluster-validation codes and the message `Could not shut down one or more job flows since they are termination protected.` (entirely fixed text) or is a no-op, the cluster holds WAITING, TerminationProtected stays true, no USER_REQUEST StateChangeReason is recorded, and the identical call succeeds once protection is cleared.
Fix:      the EMR cluster lifecycle state machine in the elasticmapreduce service crate — the component the RunJobFlow handler mints a cluster into and the DescribeCluster/ListClusters projection reads, which must advance ClusterStatus.State from STARTING through BOOTSTRAPPING to WAITING (and to RUNNING while steps execute) and stamp ClusterStatus.Timeline, within a window a polling client reaches rather than never. The four behaviours listed under Why are gated behind it and only become gradeable once a cluster reaches WAITING.
Traces:   emr.cluster-reports-running-while-a-step-executes, emr.on-cluster-app-ui-type-outside-enum-rejected, emr.emr-step-concurrency-level-two-runs-two-steps-with-overlapping-intervals, emr.termination-protection-blocks-terminate-job-flows.

Related but NOT covering this: 20261223T221445Z-ec2-emr-a-cloudformation-deployed-instance-fleet-emr.md describes the same stall reached through a CloudFormation-deployed instance-fleet cluster under service ec2__emr, and 20261129T165302Z-emr-4-net-new-causes-a-core-instance.md names the WAITING wait only as the prerequisite of its capacity/notebook/app-UI causes. Neither carries the four replay keys above and neither is marked as owning them in this replay.

## Evidence
All four failing checks carry verdict `mismatch` under service heading `### emr` of suite simparity-behavioral-aws-v1.

emr.cluster-reports-running-while-a-step-executes:
  Error: File "check_emr_cluster_reports_running_while_a_step_executes.py", line 269, in run
    settled = _wait_for(lambda: _state(emr, cluster_id), lambda s: s in SETTLED, ...)
  AssertionError: cluster j-0000000000001 leaving provisioning did not happen within 0s; last read 'STARTING'

emr.on-cluster-app-ui-type-outside-enum-rejected:
  Error: File "check_emr_on_cluster_app_ui_type_outside_enum_rejected.py", line 273, in run
    state = _wait_for(lambda: _state(emr, cluster_id), lambda s: s in UP_STATES, ...)
  AssertionError: cluster j-0000000000001 leaving provisioning did not happen within 0s; last read 'STARTING'

emr.emr-step-concurrency-level-two-runs-two-steps-with-overlapping-intervals:
  Error: Check timed out after 60.0s — no assertion reached; the body's first post-launch gate is
  _poll(lambda: _cluster()["Status"]["State"], lambda s: s not in ("STARTING", "BOOTSTRAPPING"),
        timeout_s=1000, interval_s=20, description="EMR cluster <id> finishing provisioning")
  followed by assert waiting == "WAITING" and assert Cluster.StepConcurrencyLevel == 2.

emr.termination-protection-blocks-terminate-job-flows:
  Error: Check timed out after 60.0s — no assertion reached; the body's first post-launch gate is
  _poll(lambda: _cluster_state(emr, cluster_id), lambda s: s in TERMINAL_CLUSTER_STATES | {"WAITING", "RUNNING"},
        timeout_s=1500, interval_s=20, description="cluster <id> provisions")
  followed by assert state == "WAITING".

Expected (AWS), per check:
  - a keep-alive, step-less cluster settles Cluster.Status.State == "WAITING"; with a step in flight it reports "RUNNING" and returns to "WAITING";
  - GetOnClusterAppUIPresignedURL(ClusterId, OnClusterAppUIType="ResourceManager") answers a PresignedURL whose scheme is https with a non-empty host; OnClusterAppUIType="ResourceManagerUI" is refused with Code "ValidationException" and Message "OnClusterAppUIType 'ResourceManagerUI' is not valid." — fixed text "OnClusterAppUIType '" + <the request's OnClusterAppUIType> + "' is not valid."; the listed type is still served after the refusal;
  - at StepConcurrencyLevel 2 the two steps' observed run intervals overlap, after ModifyCluster sets it to 1 they are disjoint and ordered, and each step's S3 marker exists;
  - a protected cluster does not go terminal on TerminateJobFlows (the refusal, if any, uses an EMR cluster-validation code with Message "Could not shut down one or more job flows since they are termination protected."), TerminationProtected stays True, no StateChangeReason.Code == "USER_REQUEST" is recorded, and the identical call terminates the cluster once protection is cleared.

Actual (emulator): DescribeCluster keeps reporting the initial provisioning state; none of the above is ever observed. The 60 s figure is this suite's per-check budget and the cluster id j-0000000000001, the role/bucket/subnet names and all timestamps are per-run values — none of them is part of the requirement; the requirement is only that the state advances inside a window a polling client reaches.

## Steps to Reproduce
Boot the emulator and replay the four checks in trace_ids from suite simparity-behavioral-aws-v1. By hand:

1. iam.create_role an EMR service role trusting elasticmapreduce.amazonaws.com with AmazonElasticMapReduceRole attached; iam.create_role + create_instance_profile + add_role_to_instance_profile an EC2 node role trusting ec2.amazonaws.com with AmazonElasticMapReduceforEC2Role attached.
2. ec2.create_vpc / create_subnet / create_vpc_endpoint (Gateway, com.amazonaws.<region>.s3) for a private subnet.
3. emr.run_job_flow(Name=..., ReleaseLabel="emr-6.15.0", Applications=[{"Name": "Hadoop"}], Instances={"InstanceGroups": [{"Name": "primary", "InstanceRole": "MASTER", "InstanceType": "m5.xlarge", "InstanceCount": 1}], "Ec2SubnetId": <subnet>, "KeepJobFlowAliveWhenNoSteps": true, "TerminationProtected": false}, ServiceRole=..., JobFlowRole=..., VisibleToAllUsers=true). Keep the JobFlowId.
4. Poll emr.describe_cluster(ClusterId=<id>)["Cluster"]["Status"]["State"]. AWS: it leaves "STARTING", passes "BOOTSTRAPPING" and settles "WAITING" within the window a client polls. Emulator: it stays "STARTING" (or "BOOTSTRAPPING") for every read, with no StateChangeReason and no terminal state — this is the divergence; everything below is unreachable until it is fixed.
5. Once WAITING: emr.add_job_flow_steps a command-runner.jar step and confirm describe_cluster reports "RUNNING" while it executes and "WAITING" after it.
6. emr.get_on_cluster_app_ui_presigned_url(ClusterId=<id>, OnClusterAppUIType="ResourceManager") must answer an https PresignedURL; the same call with OnClusterAppUIType="ResourceManagerUI" must raise ValidationException with Message "OnClusterAppUIType 'ResourceManagerUI' is not valid."; the listed type must still work afterwards.
7. Launch a cluster with StepConcurrencyLevel=2, confirm describe_cluster echoes StepConcurrencyLevel 2, add two steps that each hold the cluster, and compare their Status.Timeline intervals: they must overlap. Then emr.modify_cluster(StepConcurrencyLevel=1), add two more, and their intervals must be disjoint and ordered, with every step's S3 marker written.
8. emr.set_termination_protection(JobFlowIds=[<id>], TerminationProtected=true); poll describe_cluster for TerminationProtected true; emr.terminate_job_flows(JobFlowIds=[<id>]). AWS: the cluster holds WAITING for the next three minutes, TerminationProtected is still true, and Status has no StateChangeReason.Code "USER_REQUEST"; any refusal carries Message "Could not shut down one or more job flows since they are termination protected." Then set_termination_protection false and the identical terminate_job_flows must drive the cluster to TERMINATED.
9. Re-replay the four checks in trace_ids to confirm the fix.

## Resolution: the walk is served behind the prerequisites a client builds; the cause is DECLINED as the per-run client budget this report itself calls no requirement

The cluster lifecycle clock answers the rule this report states, and it answers it behind the WHOLE
prerequisite chain these checks build — IAM roles carrying the Amazon Web Services managed policies
AWS attaches to them, an instance profile, a private subnet whose main route table carries a gateway
Amazon S3 endpoint. `RunJobFlow` stamps the two phase instants the clock owes a launch, a read
materialises the phase the clock has reached and never moves it on, and the clock pump materialises
and announces each phase at the instant it falls due with nobody reading: `STARTING`, `BOOTSTRAPPING`
one phase span after the launch, and then `RUNNING` while the cluster has a step in hand or `WAITING`
once it is resting, two spans after the launch, with `Timeline.CreationDateTime`/`ReadyDateTime`
stamped, no `StateChangeReason`, and `ListClusters` naming the cluster under the very state
`DescribeCluster` reports. Pinned over the assembled router by
`core/router/tests/all/emr_cluster_comes_up_behind_its_launch_prerequisites.rs`, which also drives
the application-UI behaviour gated on that state (an https `PresignedURL` for a listed
`OnClusterAppUIType`, `400 ValidationException` "OnClusterAppUIType '<value>' is not valid." for one
outside the enum, and the listed type still served afterwards).

The single cause is DECLINED as a per-run value: the four checks' windows are their own remaining
per-check budgets, which this report calls no part of any requirement. Both `_wait_for` checks clamp
the provisioning wait to under a second and so require the cluster to be past provisioning on the one
read that follows the launch — a first phase of zero length, which a transition the clock owes never
has and which the sibling check `emr.step-added-while-cluster-starting-queues-then-runs` (three
pre-ready reads two seconds apart, `BOOTSTRAPPING` among them) forbids outright. The replay's own
evidence agrees that the walk is served in the replay environment: this report's key for
`emr.termination-protection-blocks-terminate-job-flows` is raised inside `_held`, the 180 s
effect-absent hold that stands AFTER the launch, the settle, `SetTerminationProtection` and
`TerminateJobFlows` — and 180 s cannot fit in a 60 s per-check budget however fast the emulator is.
The behaviours the report lists as gated are served and pinned where they can be judged: the walk and
the `ListClusters` projection by the suite above beside the EMR crate's
`tests/all/cluster_provisioning_walk_is_observable.rs` and `tests/all/cluster_bring_up_span.rs`; the
step-concurrency timeline by `tests/all/step_concurrency_level_in_force.rs`; and the
termination-protection refusal by `tests/all/terminate_job_flows_protection.rs`,
`tests/all/termination_protection.rs` and
`core/router/tests/all/emr_termination_protection_lifecycle.rs`.
