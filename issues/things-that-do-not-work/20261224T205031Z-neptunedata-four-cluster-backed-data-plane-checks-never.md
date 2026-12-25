Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: neptunedata.gremlin-status-unknown-well-formed-query-id-rejected neptunedata.list-ml-model-transform-jobs-max-items-above-limit-rejected neptunedata.ml-model-transform-cancel-unknown-id-not-found neptunedata.opencypher-explain-update-query-refused-graph-unchanged
Issue-Shape-Id: com.amazonaws.neptunedata#AmazonNeptuneDataplane
Issue-Key: neptunedata.gremlin-status-unknown-well-formed-query-id-rejected|_graph_client#1|AssertionError|assert state == "available", f"the cluster instance last reported status {state!r}"
Issue-Key: neptunedata.list-ml-model-transform-jobs-max-items-above-limit-rejected|_graph_client#1|AssertionError|raise AssertionError(f"the writer instance never became available; last status {state!r}")
Issue-Key: neptunedata.ml-model-transform-cancel-unknown-id-not-found|_graph_client#1|AssertionError|assert state == "available", f"the cluster instance last reported status {state!r}"
Issue-Key: neptunedata.opencypher-explain-update-query-refused-graph-unchanged|_graph_client#1|AssertionError|assert state == "available", f"the cluster instance last reported status {state!r}"
Issue-Finder-Service: com.amazonaws.neptunedata#AmazonNeptuneDataplane
Issue-Trace-Services: com.amazonaws.neptunedata#AmazonNeptuneDataplane
Issue-Commit: 440feda2f735d51650976495e37405e28eb796b3

# neptunedata: four cluster-backed data-plane checks never reach a single data-plane call — the writer DB instance is never observed 'available' and the provisioning wait is spent before DescribeDBInstances is even polled

> _Note: this issue was identified against the code base at commit `440feda2f735d51650976495e37405e28eb796b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBInstances

## Description
THIS ISSUE HAS 1 CAUSE — it must be closed before submitting.

Cause 1 of 1: a neptunedata check that stands up its own one-instance Neptune cluster (EC2 CreateSecurityGroup + AuthorizeSecurityGroupIngress on 8182, Neptune CreateDBSubnetGroup, CreateDBCluster with Engine=neptune/StorageEncrypted/EnableIAMDatabaseAuthentication, CreateDBInstance for the writer) never gets a writer that reports DBInstanceStatus 'available', so it dies in its setup and NOT ONE of its neptunedata operations is ever exercised. Failing check ids for this cause: neptunedata.gremlin-status-unknown-well-formed-query-id-rejected, neptunedata.list-ml-model-transform-jobs-max-items-above-limit-rejected, neptunedata.ml-model-transform-cancel-unknown-id-not-found, neptunedata.opencypher-explain-update-query-refused-graph-unchanged. None of the four is marked ALREADY FILED and none is marked OWNED by an open issue.

AWS: a Neptune DB instance created by CreateDBInstance is returned in status 'creating' and transitions to 'available' once the engine is provisioned; DescribeDBInstances is the documented way a client observes that. Smithy (services/service-com-amazonaws-neptune-amazonrdsv19/smithy-model/com-amazonaws-neptune-amazonrdsv19.json): com.amazonaws.neptune#DBInstance member DBInstanceStatus — "Specifies the current state of this database"; the model fixes no provisioning duration, so this is recorded behavior only: a client that creates a cluster and its writer and polls DescribeDBInstances observes 'creating' and then 'available', and the control-plane calls that precede that poll (one CreateSecurityGroup, one AuthorizeSecurityGroupIngress, one CreateDBSubnetGroup, one CreateDBCluster, one CreateDBInstance) each answer promptly, leaving the caller's provisioning window intact. The suite's other cluster-backed neptunedata checks DO reach 'available' against this same emulator (28/33 pass, and neptunedata.data-plane-parameter-refusals-name-the-rejected-value gets all the way to ListMLEndpoints), so the capability exists and these four diverge from it.

Emulator: two distinct signatures, one setup:
  (a) neptunedata.list-ml-model-transform-jobs-max-items-above-limit-rejected polls DescribeDBInstances for the writer and its last reported DBInstanceStatus is 'creating' — the instance is never reported 'available'; the check ends in AssertionError "the writer instance never became available; last status 'creating'".
  (b) the other three never complete a single poll: their wait loop (`while time.monotonic() < now + min(1500, ctx.time_left() - 400)`) is not entered even once, so DescribeDBInstances is not asked at all and the check ends in AssertionError "the cluster instance last reported status None". Hypothesis: the check's wall-clock window is already spent by the time its writer is created — either by the setup calls above or by the teardown of earlier checks, whose cleanup re-polls Neptune/EC2 Describe* until the resource answers its gone code (DBInstanceNotFound / DBClusterNotFoundFault / DBSubnetGroupNotFoundFault / InvalidGroup.NotFound) with 300–1500 s bounds and gives up only on that bound. Neither the model nor the recording states which of those spends it; what the recording shows is that these four checks reach the writer-availability wait with no usable window and the one that still had a window saw only 'creating'. No HTTP status, error code or message diverges here — the calls that are made succeed; the divergence is that the provisioned writer is not observed reaching 'available' inside a provisioning wait a client would consider generous. Per-run hosts, cluster/instance identifiers and the exact elapsed seconds are environment values, not requirements.

Why: DBInstanceStatus reaching 'available' is the only documented gate a client has before it may use a Neptune cluster; a client that does the documented thing — create the cluster and the writer, poll DescribeDBInstances, then address the data plane at DBCluster.Endpoint:Port — waits out its own timeout and never gets a usable cluster. Because setup dies, four neptunedata behaviors stay completely ungraded and unusable: GetGremlinQueryStatus for a well-formed UUID naming no running query (must be HTTP 400 InvalidParameterException, message "Supplied queryId <queryId> is invalid" — fixed text "Supplied queryId " + " is invalid", the queryId taken from the request) together with ListGremlinQueries answering a list; ExecuteOpenCypherExplainQuery refusing an update query (HTTP 400 UnsupportedOperationException, message exactly "EXPLAIN is not supported for update queries") while leaving the graph unchanged and serving the static operator table (header ID, Out #1, Out #2, Name, Arguments, Mode, first row SolutionInjection); ListMLModelTransformJobs refusing maxItems above its 1024 ceiling; and the ML model-transform cancel/get path refusing an unknown job id.

Related but NOT covering these: open issue 20261127T094259Z-neptunedata-ten-further-data-plane-checks-are-refused.md is about the published cluster endpoint not being served at the transport level — these four checks die before any neptunedata client is constructed, so that issue's cause cannot be theirs. Open issue 20261116T010226Z-neptune-dbcluster-projection-publishes-the-emulator-s-listener.md concerns the published Port value only. Open issue 20261224T163038Z-neptunedata-listmlendpoints-the-no-ml-role-refusal-is.md owns the fifth failing check of this replay and is excluded here.

Fix: the Neptune control plane's DB-instance lifecycle and the paths a client's provisioning wait traverses — services/service-com-amazonaws-neptune-amazonrdsv19/src/ops/create_db_instance.rs (sets status 'creating' and available_at = created + PROVISIONING_SPAN), src/state.rs (PROVISIONING_SPAN and ComAmazonawsNeptuneAmazonrdsv19State::settle, which must materialise 'creating' -> 'available' for the instance the caller names), and src/ops/describe_db_instances.rs — plus the delete handlers a check's cleanup polls (DeleteDBInstance / DeleteDBCluster / DeleteDBSubnetGroup and EC2 DeleteSecurityGroup), which must make the resource answer its modelled gone code instead of being re-polled to the caller's bound. A writer created on a cluster must be reported 'available' by DescribeDBInstances within a bounded, short provisioning span under every path these four checks take.

Traces: the four failing check ids above; signature (a) is list-ml-model-transform-jobs-max-items-above-limit-rejected, signature (b) is the other three.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: Total 28/33 passed (84.8%); neptunedata 28/33 (85%), 5 failed — Mismatched 5, Errored 0, Skipped 0, Unloadable 0. One of the five (neptunedata.data-plane-parameter-refusals-name-the-rejected-value) is marked OWNED by 20261224T163038Z-neptunedata-listmlendpoints-the-no-ml-role-refusal-is.md and is excluded. The four below carry no ownership marker.

Signature (a) — the writer stays 'creating':
  File "check_neptunedata_list_ml_model_transform_jobs_max_items_above_limit_rejected.py", line 24, in run
    graph = _graph_client(ctx, "db.t4g.medium")
  File "...", line 105, in _graph_client
    raise AssertionError(f"the writer instance never became available; last status {state!r}")
  AssertionError: the writer instance never became available; last status 'creating'
The loop it came from:
  deadline = time.monotonic() + min(1500, ctx.time_left() - 120)
  while True:
      state = neptune.describe_db_instances(DBInstanceIdentifier=f"{name}-w")["DBInstances"][0]["DBInstanceStatus"]
      if state == "available": break
      if state in ("failed", "incompatible-network", "incompatible-parameters", "storage-full"): raise ...
      if time.monotonic() > deadline: raise AssertionError(...)

Signature (b) — no poll happened at all:
  neptunedata.gremlin-status-unknown-well-formed-query-id-rejected
  neptunedata.ml-model-transform-cancel-unknown-id-not-found
  neptunedata.opencypher-explain-update-query-refused-graph-unchanged
each end in:
  File "check_neptunedata_<check>.py", line 2x, in run
    graph = _graph_client(ctx)
  File "...", in _graph_client
    assert state == "available", f"the cluster instance last reported status {state!r}"
  AssertionError: the cluster instance last reported status None
with the loop
  limit = time.monotonic() + min(1500, ctx.time_left() - 400)
  state = None
  while time.monotonic() < limit:
      state = neptune.describe_db_instances(...)["DBInstances"][0]["DBInstanceStatus"]
'None' can only mean the body never ran, i.e. no DescribeDBInstances call was made because no window remained.

Everything before the wait answered in all four checks: ec2.create_security_group, ec2.authorize_security_group_ingress(8182), neptune.create_db_subnet_group over the private subnets, neptune.create_db_cluster(Engine=neptune, StorageEncrypted=true, EnableIAMDatabaseAuthentication=true, DeletionProtection=false) and neptune.create_db_instance(DBInstanceClass=db.t4g.medium, PubliclyAccessible=false). The emulator's own source says the transition is owed 500 ms after the create (services/service-com-amazonaws-neptune-amazonrdsv19/src/state.rs: PROVISIONING_SPAN = 500 ms, materialised by State::settle, which src/ops/describe_db_instances.rs does call), so 'creating' after a full wait, and a wait window of zero, both contradict what this control plane is supposed to do.

Expected: DescribeDBInstances reports the writer 'available' within a short bounded provisioning span, the check builds its neptunedata client from DBCluster.Endpoint:Port, and is then graded on its real assertions — HTTP 400 InvalidParameterException "Supplied queryId <queryId> is invalid" for a Gremlin status lookup of a UUID naming no query; HTTP 400 UnsupportedOperationException "EXPLAIN is not supported for update queries" for an openCypher explain of an update query, with the graph unchanged; a refusal of ListMLModelTransformJobs maxItems above 1024; and a not-found refusal for cancelling an unknown ML model-transform job.
Actual: all four die in setup — one with the writer last reported 'creating', three without a single DescribeDBInstances poll (status None) — and no neptunedata operation is exercised.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout, and replay the simparity-behavioral-aws-v1 behavioral suite.
2. Observe neptunedata 28/33, with neptunedata.list-ml-model-transform-jobs-max-items-above-limit-rejected failing on "the writer instance never became available; last status 'creating'" and neptunedata.gremlin-status-unknown-well-formed-query-id-rejected, neptunedata.ml-model-transform-cancel-unknown-id-not-found and neptunedata.opencypher-explain-update-query-refused-graph-unchanged failing on "the cluster instance last reported status None".
3. Reproduce by hand: CreateSecurityGroup + AuthorizeSecurityGroupIngress on 8182 in the private subnets, CreateDBSubnetGroup over those subnets, CreateDBCluster(Engine=neptune, StorageEncrypted=true, EnableIAMDatabaseAuthentication=true, DeletionProtection=false), then CreateDBInstance(DBInstanceClass=db.t4g.medium, Engine=neptune, PubliclyAccessible=false) as the writer.
4. Poll DescribeDBInstances(DBInstanceIdentifier=<writer>) and time how long DBInstanceStatus takes to leave 'creating': it must reach 'available' within a short bounded span and must never remain 'creating' indefinitely.
5. Time each call in step 3 as well: every one must answer promptly, so a caller arriving at step 4 still has its provisioning window.
6. Tear the estate down the way the checks do — DeleteDBInstance, DeleteDBCluster(SkipFinalSnapshot=true), DeleteDBSubnetGroup, DeleteSecurityGroup — and poll the matching Describe* after each: each must start answering its gone code (DBInstanceNotFound, DBClusterNotFoundFault, DBSubnetGroupNotFoundFault, InvalidGroup.NotFound) rather than being re-polled until the caller's bound expires.
7. Re-replay the four check ids in trace_ids: each must get past _graph_client and then be graded on its own neptunedata assertions (Gremlin query status, openCypher explain of an update query, ListMLModelTransformJobs maxItems ceiling, ML model-transform cancel of an unknown id).
