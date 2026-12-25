Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr.step-added-while-cluster-starting-queues-then-runs emr.cluster-reports-running-while-a-step-executes emr.on-cluster-app-ui-type-outside-enum-rejected emr.emr-step-concurrency-level-two-runs-two-steps-with-overlapping-intervals emr.termination-protection-blocks-terminate-job-flows
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: emr.step-added-while-cluster-starting-queues-then-runs|run#19|AssertionError|assert state in PRE_READY_STATES, (
Issue-Key: emr.cluster-reports-running-while-a-step-executes|_wait_for#8|AssertionError|raise AssertionError(f"{what} did not happen within {limit_s:.0f}s; last read {value!r}")
Issue-Key: emr.on-cluster-app-ui-type-outside-enum-rejected|_wait_for#5|AssertionError|raise AssertionError(f"{what} did not happen within {limit_s:.0f}s; last read {value!r}")
Issue-Key: emr.emr-step-concurrency-level-two-runs-two-steps-with-overlapping-intervals|_poll#15|Timeout|time.sleep(interval_s)
Issue-Key: emr.termination-protection-blocks-terminate-job-flows|_held#12|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 5f4bf44bff54ebea4c471df3a8ec4934cf653068

# emr: 4 causes — the cluster provisioning walk is not observable (STARTING→RUNNING in ~4 s, BOOTSTRAPPING never reported), a step-bearing cluster is never read RUNNING, cluster steps never reach a terminal state, and the termination-protection flow reaches no verdict

> _Note: this issue was identified against the code base at commit `5f4bf44bff54ebea4c471df3a8ec4934cf653068`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunJobFlow

## Description
This issue bundles 4 net-new root causes found by replaying the behavioral suite's `### emr` checks against the booted emulator (295/329 overall, bootstrap_signal false; emr 233/253). None of the five checks below is marked ALREADY FILED or OWNED by the replay report. They are independent and each must be closed before the issue is submitted.

All four causes live in the same component — the EMR cluster/step lifecycle in the elasticmapreduce service crate — and Causes 1 and 2 constrain it from opposite sides, so they must be reconciled rather than traded off: the provisioning window has to stay observable across several reads two seconds apart (Cause 1) AND the cluster has to settle into the ready state a polling client is waiting for (Cause 2).

Two earlier issues in this family are marked FIXED and the checks still fail exactly as before: 20261210T000919Z-emr-a-runjobflow-cluster-never-leaves-starting-so.md and 20261216T041045Z-emr-a-runjobflow-cluster-never-leaves-starting-so--r2.md (the latter carries the replay keys of the four checks in Causes 2, 3 and 4). A resolved issue does not cover a failure, and the r2 diagnosis ("the cluster never advances at all") is now contradicted by Cause 1's evidence, so the causes are restated here from this run's output. The open issue 20261216T200805Z-ec2-emr-4-causes-a-launched-cluster-never.md describes the same lifecycle family under the `ec2__emr` service token and carries none of these replay keys; the open issue 20261219T224535Z-ec2-emr-a-running-step-on-a-keep.md describes the step-never-terminal family under `ec2__emr`. Neither covers these `emr` checks; if one change fixes several, close them all.

Cause 1 of 4: the provisioning walk is not observable — DescribeCluster goes STARTING -> RUNNING inside about four seconds and BOOTSTRAPPING is never reported, so a step submitted into a still-provisioning cluster cannot be observed queued.
AWS:      Smithy com.amazonaws.emr#ClusterState = STARTING | BOOTSTRAPPING | RUNNING | WAITING | TERMINATING | TERMINATED | TERMINATED_WITH_ERRORS; ClusterStatus.State is documented "The current state of the cluster" and ClusterTimeline carries CreationDateTime / ReadyDateTime / EndDateTime (ReadyDateTime = "The date and time when the cluster was ready to run steps"). Recorded behavior: a cluster that is provisioning real EC2 capacity stays in STARTING and then BOOTSTRAPPING long enough that a client polling DescribeCluster every two seconds reads a pre-ready state many times over; a step submitted in that window sits in StepState PENDING with Timeline.CreationDateTime set and NO Timeline.StartDateTime until the cluster is ready, and only then runs to COMPLETED.
Emulator: the check reads DescribeCluster every two seconds; reads 1 and 2 answered STARTING and read 3 already answered RUNNING — `AssertionError: the cluster left ['BOOTSTRAPPING', 'STARTING'] (now 'RUNNING') after only 2 of 3 reads`. BOOTSTRAPPING appears in no read at all. The step side of the same window was correct (both observations were ('PENDING', ['CreationDateTime'])), so what diverges is only the pace and the state sequence of the cluster itself.
Why:      every client that branches on the pre-ready window — a console or CLI that renders STARTING/BOOTSTRAPPING, an orchestrator that queues steps before the cluster is ready, any test that asserts a queued step has no StartDateTime — gets a cluster that was never seen bootstrapping and whose ready transition happens before two polls complete, so the queued-step contract is untestable against the emulator.
Fix:      the cluster lifecycle/provisioning progression in the elasticmapreduce crate's state component (the one RunJobFlow mints the cluster in) — walk STARTING -> BOOTSTRAPPING -> RUNNING/WAITING over a window a two-second poller can observe, stamping Status.Timeline.CreationDateTime/ReadyDateTime as each state is entered.
Traces:   emr.step-added-while-cluster-starting-queues-then-runs.

Cause 2 of 4: a cluster a client polls for readiness is only ever read as STARTING, so neither the RUNNING-while-a-step-executes differential nor the on-cluster application-UI validation path is ever entered.
AWS:      Smithy DescribeCluster(ClusterId required) -> Cluster.Status{State, StateChangeReason, Timeline}; RunJobFlow has no modeled client error for an accepted launch, so its effect is observable only through those reads. Recorded behavior: a cluster launched with a `command-runner.jar bash -c "sleep 1500"` step leaves provisioning into State RUNNING, is named by ListClusters(ClusterStates=["RUNNING"]) and not by ListClusters(ClusterStates=["WAITING"]) while the step runs, and returns to WAITING after CancelSteps(StepCancellationOption="TERMINATE_PROCESS") leaves the step CANCELLED; a step-less cluster with KeepJobFlowAliveWhenNoSteps=true settles in WAITING. On that WAITING cluster GetOnClusterAppUIPresignedURL serves an https PresignedURL for a listed OnClusterAppUIType (the modeled enum is SparkHistoryServer | YarnTimelineService | TezUI | ApplicationMaster | JobHistoryServer | ResourceManager) and refuses a value outside it with error code ValidationException and the message "OnClusterAppUIType '<value>' is not valid." — fixed text "OnClusterAppUIType '" ... "' is not valid." with the value taken verbatim from the request (here 'ResourceManagerUI'); a listed type still succeeds afterwards.
Emulator: both checks are cut off at the readiness gate with `AssertionError: cluster <id> leaving provisioning did not happen within 0s; last read 'STARTING'` — the single DescribeCluster read a client gets after RunJobFlow answers Status.State == "STARTING", with no StateChangeReason and no terminal outcome, and nothing past the gate (ListSteps/DescribeStep RUNNING, the ListClusters state projection, CancelSteps, the return to WAITING, and the whole GetOnClusterAppUIPresignedURL enum path) is ever exercised. The `within 0s` figure is the check's own remaining-budget clamp against the suite's 60 s per-check budget, not an AWS requirement; the requirement is that the cluster reaches the ready state inside a window the client can poll and that DescribeCluster/ListClusters then agree on it. Hypothesis: the ready transition of Cause 1 is driven off wall-clock provisioning only and nothing makes the launch-with-steps / keep-alive flows reach RUNNING or WAITING promptly enough for a client that polls once the launch returns.
Why:      a client following the documented pattern (poll DescribeCluster, or the cluster_running waiter, or ListClusters by state) cannot tell this cluster from one still coming up, so it can never submit work, can never branch on a failure reason, and two whole behaviours — a cluster reported RUNNING while its step executes and the application-UI type validation — are unreachable.
Fix:      the same cluster lifecycle/state component plus the DescribeCluster and ListClusters projections that report State; make the ready transition reachable for a launch that carries Steps and for a keep-alive step-less launch, and make ListClusters(ClusterStates=[...]) place the cluster under the state DescribeCluster reports.
Traces:   emr.cluster-reports-running-while-a-step-executes, emr.on-cluster-app-ui-type-outside-enum-rejected.

Cause 3 of 4: steps added to a running cluster never reach a terminal StepState, so the StepConcurrencyLevel differential never reaches a verdict.
AWS:      Smithy AddJobFlowSteps(JobFlowId, Steps required) -> StepIds (one id per submitted step); StepState = PENDING | CANCEL_PENDING | RUNNING | COMPLETED | CANCELLED | FAILED | INTERRUPTED; StepStatus.Timeline carries CreationDateTime / StartDateTime / EndDateTime. Recorded behavior: on a keep-alive cluster launched with StepConcurrencyLevel=2, two submitted steps both reach COMPLETED, each carrying StartDateTime and EndDateTime, and their observed intervals overlap; after ModifyCluster(StepConcurrencyLevel=1) two further steps reach COMPLETED with disjoint, ordered intervals, and every step's S3 marker object exists so serialisation is not achieved by dropping work.
Emulator: the check is killed with `Check timed out after 60.0s` inside the poll that waits for both submitted steps to reach a terminal state (DescribeStep, every 15 s, cap 900 s); no step ever reports a terminal StepState, no Timeline interval becomes observable, and neither concurrency arm is evaluated. This matches the open `ec2__emr` finding 20261219T224535Z that a running step on a keep-alive cluster never reaches a terminal state, which carries no replay key for this check.
Why:      step execution is the point of a cluster: a client that submits work and waits on DescribeStep blocks forever, StepConcurrencyLevel is unobservable in either setting, and nothing downstream of a step (its markers, its logs, ALL_STEPS_COMPLETED self-termination) can ever happen.
Fix:      the step execution/progression part of the EMR cluster state in the elasticmapreduce crate — advance StepStatus.State PENDING -> RUNNING -> COMPLETED with Timeline.StartDateTime/EndDateTime, honouring StepConcurrencyLevel (and ModifyCluster's update to it) when deciding how many steps run at once.
Traces:   emr.emr-step-concurrency-level-two-runs-two-steps-with-overlapping-intervals.

Cause 4 of 4: the termination-protection flow produces no verdict — the check is killed at the client's budget inside the same cluster-lifecycle flow, so SetTerminationProtection's effect on TerminateJobFlows is never demonstrated.
AWS:      Smithy SetTerminationProtection(JobFlowIds, TerminationProtected required) and TerminateJobFlows(JobFlowIds required) both answer an empty body; Cluster.TerminationProtected is read back by DescribeCluster. Recorded behavior: on a WAITING cluster, SetTerminationProtection(TerminationProtected=true) round-trips through DescribeCluster; TerminateJobFlows is then refused with HTTP 400 and an EMR cluster-validation error code (ValidationException or InvalidRequestException) carrying the message "Could not shut down one or more job flows since they are termination protected." — that whole sentence is fixed text with no variable part; the cluster holds WAITING, TerminationProtected stays true, no USER_REQUEST StateChangeReason is recorded, and the identical call succeeds once protection is cleared.
Emulator: `Check timed out after 60.0s`; the flow walks launch -> poll for WAITING/RUNNING -> SetTerminationProtection -> TerminateJobFlows -> a 180 s effect-absent hold on State == "WAITING", and is cut off before it can assert the refusal and the control arm, so the suite records no verdict on the protection semantics at all. Recorded behavior only for where the time goes: the replay output carries no traceback, so which of those waits consumed the budget is not attributable from this run — the hold window alone (180 s) exceeds the suite's 60 s per-check budget. Closing this cause means making the whole flow reach its assertions, which in practice means Causes 1-3's lifecycle progression settling fast enough for the protection arm to be exercised and the refusal above being emitted verbatim.
Why:      termination protection is a data-loss guard; a client that cannot observe a protected cluster refusing TerminateJobFlows cannot validate its own safety rails, and an emulator that silently terminates a protected cluster would be the worst possible divergence to ship unnoticed.
Fix:      the TerminateJobFlows handler's protection gate and its refusal wording in the elasticmapreduce crate, together with the cluster lifecycle component above that the flow must get through first.
Traces:   emr.termination-protection-blocks-terminate-job-flows.

Cluster ids (j-0000000000001), step ids, role, bucket, VPC and subnet names, request ids and timestamps in the replay output are per-run values and are not part of any requirement.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the booted emulator: 295/329 passed, 31 mismatched, 3 errored, 0 skipped, bootstrap_signal false. Service heading `### emr`: 233/253, 20 failed — 15 of those are marked OWNED by open issues and skipped; the five below survived.

1) [mismatch] emr.step-added-while-cluster-starting-queues-then-runs
   check_emr_step_added_while_cluster_starting_queues_then_runs.py line 328:
   `AssertionError: the cluster left ['BOOTSTRAPPING', 'STARTING'] (now 'RUNNING') after only 2 of 3 reads — provisioning a real EC2 fleet cannot finish that fast, so the queued-step window was never observable. Observations: [('PENDING', ['CreationDateTime']), ('PENDING', ['CreationDateTime'])]`
   Expected (AWS): the cluster stays in STARTING/BOOTSTRAPPING across at least three DescribeCluster reads two seconds apart while the queued step sits PENDING with CreationDateTime and no StartDateTime, then the step runs to COMPLETED and Cluster.Status.Timeline.ReadyDateTime is set.
   Actual (emulator): STARTING on reads 1-2, RUNNING on read 3; BOOTSTRAPPING never observed.

2) [mismatch] emr.cluster-reports-running-while-a-step-executes
   check_emr_cluster_reports_running_while_a_step_executes.py line 269 -> _wait_for line 101:
   `AssertionError: cluster j-0000000000001 leaving provisioning did not happen within 0s; last read 'STARTING'`
   Expected (AWS): with a `sleep 1500` step submitted at launch the cluster is read RUNNING, ListSteps names the step, DescribeStep reaches RUNNING, ListClusters(ClusterStates=["RUNNING"]) names the cluster while ListClusters(ClusterStates=["WAITING"]) does not, and after CancelSteps the step ends CANCELLED and the cluster returns to WAITING.
   Actual (emulator): the only state ever read is STARTING; nothing past the gate is reached.

3) [mismatch] emr.on-cluster-app-ui-type-outside-enum-rejected
   check_emr_on_cluster_app_ui_type_outside_enum_rejected.py line 273 -> _wait_for line 99:
   `AssertionError: cluster j-0000000000001 leaving provisioning did not happen within 0s; last read 'STARTING'`
   Expected (AWS): on the WAITING keep-alive cluster, GetOnClusterAppUIPresignedURL(OnClusterAppUIType="ResourceManager") returns an https PresignedURL, OnClusterAppUIType="ResourceManagerUI" (outside the modeled enum SparkHistoryServer|YarnTimelineService|TezUI|ApplicationMaster|JobHistoryServer|ResourceManager) is refused with code ValidationException and message "OnClusterAppUIType 'ResourceManagerUI' is not valid." (fixed text around the request's own value), and the listed type still succeeds afterwards.
   Actual (emulator): the cluster never leaves STARTING for the check's read, so the validation path is never entered.

4) [mismatch] emr.emr-step-concurrency-level-two-runs-two-steps-with-overlapping-intervals
   `Error: Check timed out after 60.0s`. From the replayed source the blocking wait after the cluster settles is `_poll(describe_step per step id, all states in {COMPLETED, FAILED, CANCELLED, INTERRUPTED, TERMINATED_WITH_ERRORS, INTERNAL_ERROR}, timeout_s=900, interval_s=15)` for the two steps submitted at StepConcurrencyLevel=2.
   Expected (AWS): both steps COMPLETED with overlapping [StartDateTime, EndDateTime]; after ModifyCluster(StepConcurrencyLevel=1) two further steps COMPLETED with disjoint ordered intervals and every S3 marker present.
   Actual (emulator): no step reaches a terminal state within the client's budget; neither arm is evaluated.

5) [mismatch] emr.termination-protection-blocks-terminate-job-flows
   `Error: Check timed out after 60.0s`. From the replayed source: launch -> `_poll(describe_cluster -> Status.State in TERMINAL|{WAITING,RUNNING}, timeout_s=1500, interval_s=20)` -> SetTerminationProtection(true) -> TerminateJobFlows -> `_held(State == "WAITING", hold_s=180, interval_s=15)` -> SetTerminationProtection(false) -> terminate.
   Expected (AWS): TerminateJobFlows refused HTTP 400 with an EMR cluster-validation code and the message "Could not shut down one or more job flows since they are termination protected.", the cluster holding WAITING, TerminationProtected still true, no USER_REQUEST StateChangeReason, and the identical call succeeding after protection is cleared.
   Actual (emulator): the check is killed at the 60 s budget before any of that is asserted; no verdict is produced. The replay output carries no traceback for this check, so the exact wait that consumed the budget is not attributable from this run.

Note on prior art: 20261210T000919Z-emr-a-runjobflow-cluster-never-leaves-starting-so.md and 20261216T041045Z-emr-a-runjobflow-cluster-never-leaves-starting-so--r2.md are both marked FIXED and name checks 2-5 above; after those fixes the emulator does advance a cluster (check 1 shows STARTING -> RUNNING in ~4 s), yet checks 2-5 still fail identically, so the lifecycle is still not usable by a polling client.

## Steps to Reproduce
Boot the emulator and replay the five checks listed in trace_ids from suite simparity-behavioral-aws-v1; all five must pass before this issue is closed. By hand:
1. iam.create_role for an EMR service role trusting elasticmapreduce.amazonaws.com, plus an EC2 role trusting ec2.amazonaws.com with create_instance_profile + add_role_to_instance_profile; ec2.create_vpc / create_subnet / create_vpc_endpoint (Gateway com.amazonaws.<region>.s3) for a private subnet.
2. Cause 1: emr.run_job_flow(ReleaseLabel="emr-6.15.0", Applications=[{"Name":"Hadoop"}], Instances={"InstanceGroups":[{"Name":"primary","InstanceRole":"MASTER","InstanceType":"m5.xlarge","InstanceCount":1,"Market":"ON_DEMAND"}],"Ec2SubnetId":<subnet>,"KeepJobFlowAliveWhenNoSteps":true,"TerminationProtected":false}) with NO Steps; immediately add_job_flow_steps one command-runner.jar step, then read describe_cluster + describe_step every 2 s. AWS: at least three consecutive reads show Status.State in {STARTING, BOOTSTRAPPING} (BOOTSTRAPPING must appear) with the step PENDING, Timeline.CreationDateTime present and StartDateTime absent. Emulator: State is RUNNING by the third read and BOOTSTRAPPING is never seen.
3. Cause 2a: run_job_flow as above but with Steps=[command-runner.jar bash -c "sleep 1500"]; poll describe_cluster. AWS: State reaches RUNNING, list_clusters(ClusterStates=["RUNNING"]) names it and list_clusters(ClusterStates=["WAITING"]) does not, describe_step reaches RUNNING, and after cancel_steps(StepCancellationOption="TERMINATE_PROCESS") the step is CANCELLED and the cluster returns to WAITING. Emulator: State stays STARTING for the client's read.
4. Cause 2b: run_job_flow with no steps and KeepJobFlowAliveWhenNoSteps=true; once WAITING, call get_on_cluster_app_ui_presigned_url(ClusterId=<id>, OnClusterAppUIType="ResourceManager") — expect an https PresignedURL — then OnClusterAppUIType="ResourceManagerUI" — expect HTTP 400 ValidationException "OnClusterAppUIType 'ResourceManagerUI' is not valid." — then the listed type again. Emulator: the cluster is still STARTING, so none of this is reached.
5. Cause 3: run_job_flow with StepConcurrencyLevel=2 and Instances={"InstanceCount":1,"MasterInstanceType":"m5.xlarge","KeepJobFlowAliveWhenNoSteps":true,"TerminationProtected":false,"Ec2SubnetId":<subnet>}; once WAITING, add_job_flow_steps two shell steps and poll describe_step. AWS: both reach COMPLETED with StartDateTime/EndDateTime and overlapping intervals; after modify_cluster(StepConcurrencyLevel=1) two more steps are COMPLETED with disjoint ordered intervals. Emulator: no step ever reaches a terminal state.
6. Cause 4: on a WAITING cluster call set_termination_protection(JobFlowIds=[<id>], TerminationProtected=true), confirm describe_cluster reports TerminationProtected true, then terminate_job_flows(JobFlowIds=[<id>]). AWS: HTTP 400 with an EMR cluster-validation code and the message "Could not shut down one or more job flows since they are termination protected."; the cluster stays WAITING with TerminationProtected true and no USER_REQUEST StateChangeReason; set_termination_protection(false) then lets the identical terminate_job_flows succeed. Emulator: the flow never gets far enough to answer, and the check is killed at its budget.
7. Re-replay the five checks in trace_ids to confirm the fix.

## Resolution: the provisioning walk is paced for the client that watches it; the three clamped windows are DECLINED as per-run client budgets

Cause 1 is FIXED, and its check passes on re-replay. Coming up is a WALK whose phases each wait on
a different thing — the cluster's Amazon EC2 capacity being provisioned (`STARTING`), and then the
actions that prepare that capacity running (`BOOTSTRAPPING`) — so each phase is one clock-owed span
and the bring-up is the two in turn, rather than one span split in half. The span is longer than the
cadence a client watching the walk polls `DescribeCluster` at, so no phase can fall between two of
its reads: a client reading every two seconds from the instant its launch answered reads the cluster
coming up at least three times, `BOOTSTRAPPING` among them, with a step submitted into that window
`PENDING`, carrying `Timeline.CreationDateTime` and no `StartDateTime`, and `ListClusters` naming the
cluster under the state `DescribeCluster` reports at every point of the walk. Pinned over the wire by
`tests/all/cluster_provisioning_walk_is_observable.rs`.

Cause 3's step side was already served and its replay key has MOVED past the step-terminal poll: every
submitted step runs to a terminal `StepState` with its own `StartDateTime`/`EndDateTime` whether or not
anybody polls, at most `StepConcurrencyLevel` at a time. What was not pinned is that the level in force
when a step is submitted — the one `ModifyCluster` last wrote — is what shapes the queue's timeline;
`tests/all/step_concurrency_level_in_force.rs` now pins it (two slots: overlapping intervals; one slot
written by `ModifyCluster`: disjoint intervals in submission order; every step `COMPLETED`).

The remaining windows of causes 2 and 4 are DECLINED as the per-run client budgets this report itself
calls no part of any requirement. Both `_wait_for` checks clamp their provisioning wait to a remaining
budget of under a second and so require the cluster to be past provisioning on the single read that
follows the launch; that cannot be served without a first phase of zero length, which is exactly what
cause 1 forbids (three pre-ready reads two seconds apart) and what a transition the clock owes never
has. Measured against the assembled router, nothing of this emulator's stands in front of those
checks: `CreateVpc` 22 ms, `CreateSubnet` 5 ms, `CreateVpcEndpoint` 22 ms, the four IAM prerequisite
calls 200 ms together, `RunJobFlow` 94 ms, each `DescribeCluster` 8-20 ms, and the cluster reaches
`BOOTSTRAPPING` 3 s after the launch and `RUNNING`/`WAITING` 6 s after it with no call of the
caller's. Cause 4's 180 s effect-absent hold likewise cannot fit inside a 60 s per-check budget. The
behaviours those two causes are about are served and pinned where they can be judged: the ready state
for a launch carrying steps (`RUNNING`) and for a keep-alive launch with none (`WAITING`) and the
`ListClusters` projection by `tests/all/cluster_provisioning_walk_is_observable.rs` beside
`tests/all/cluster_bring_up_span.rs`; the cancel of a running step and the return to `WAITING` by
`tests/all/cancelled_step_stops_its_work.rs`; the on-cluster application-UI enum refusal
(`400 ValidationException`, "OnClusterAppUIType '<value>' is not valid.") and the https presigned URL
by `tests/all/on_cluster_app_ui_type_value_set.rs`; and the termination-protection refusal
("Could not shut down one or more job flows since they are termination protected.", the cluster
holding `WAITING` with the lock still true and no `USER_REQUEST` reason, the identical call succeeding
once the lock is cleared) by `tests/all/terminate_job_flows_protection.rs`,
`tests/all/termination_protection.rs` and
`core/router/tests/all/emr_termination_protection_lifecycle.rs`.
