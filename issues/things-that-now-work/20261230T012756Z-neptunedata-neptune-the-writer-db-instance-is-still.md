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
Issue-Commit: e4a3cf86e5becdd83d8ccd867c59f1fcab736549

# neptunedata/neptune: the writer DB instance is still never observed at DBInstanceStatus 'available', so the same four neptunedata data-plane checks reach no verdict

> _Note: this issue was identified against the code base at commit `e4a3cf86e5becdd83d8ccd867c59f1fcab736549`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBInstances

## Description
THIS ISSUE HAS 1 CAUSE — it must be closed before submitting.

Cause 1 of 1: a Neptune writer DB instance (Engine=neptune, DBInstanceClass=db.t4g.medium, created into a freshly created DB cluster) is never OBSERVED reaching the terminal DBInstanceStatus 'available' inside the provisioning window the behavioural checks allow, so all four checks die inside their `_graph_client` helper — before the neptunedata client is constructed and before a single neptunedata operation is called. Failing check ids for this cause: neptunedata.gremlin-status-unknown-well-formed-query-id-rejected, neptunedata.list-ml-model-transform-jobs-max-items-above-limit-rejected, neptunedata.ml-model-transform-cancel-unknown-id-not-found, neptunedata.opencypher-explain-update-query-refused-graph-unchanged.

This is a RECURRENCE, not a new defect. The identical replay signature (29/33, these same four ids, the same two assertion texts in the same helper) was filed and marked fixed as 20261228T143815Z-neptunedata-neptune-neptunedata-the-neptune-writer-db-instance-never.md, and before it as 20261211T012637Z-neptunedata-neptune-the-writer-db-instance-of-a.md, 20261208T071402Z-neptunedata-neptune-neptunedata-the-writer-db-instance-of-a.md, 20261203T073836Z-neptunedata-neptune-db-instance-provisioning-never-reaches-available-describedbinstances.md and 20261127T094259Z-neptunedata-a-neptune-writer-db-instance-never-reaches-dbinstancestatus.md. None of those is open, this replay marks none of the four checks ALREADY FILED or OWNED, and the behaviour is unchanged, so the fix did not reach the path these checks exercise.

AWS: Smithy (services/service-com-amazonaws-neptune-amazonrdsv19/smithy-model/com-amazonaws-neptune-amazonrdsv19.json) — com.amazonaws.neptune#DBInstance member DBInstanceStatus, documented "Specifies the current state of this database"; CreateDBInstance is asynchronous and returns the instance in a transient status. Per the Neptune/RDS DB-instance-status documentation the instance then advances to the terminal status 'available', at which point DescribeDBInstances reports DBInstanceStatus == 'available' and the owning cluster's Endpoint/Port serve the graph API; the only other terminal outcomes are the failure statuses 'failed', 'incompatible-network', 'incompatible-parameters' and 'storage-full', none of which is recorded here. The requirement the checks encode: after CreateDBInstance, a polling client sees DBInstanceStatus leave the transient value and become 'available' promptly — and the control-plane calls that precede the poll (ec2 CreateSecurityGroup/AuthorizeSecurityGroupIngress, neptune CreateDBSubnetGroup/CreateDBCluster/CreateDBInstance) complete in seconds, so a caller still has its provisioning window left when it starts polling. Everything else in the recording (cluster/instance identifiers, hosts, elapsed seconds, request ids) is per-run and not a requirement.

Emulator: no poll ever reports 'available'. neptunedata.list-ml-model-transform-jobs-max-items-above-limit-rejected polls DescribeDBInstances(DBInstanceIdentifier=<cluster>-w), reads HTTP 200 with DBInstanceStatus 'creating', and aborts at its deadline with `AssertionError: the writer instance never became available; last status 'creating'`. The other three abort at the same wait in the same helper with `AssertionError: the cluster instance last reported status None` — their window (`min(1500, ctx.time_left() - 400)`) was already consumed by the preceding bring-up calls, so the poll loop never ran once and no status was read at all. Note what the checkout says about the intended lifecycle: services/service-com-amazonaws-neptune-amazonrdsv19/src/state.rs defines PROVISIONING_SPAN = 500 ms and ComAmazonawsNeptuneAmazonrdsv19State::settle() materialises creating -> available, and src/ops/describe_db_instances.rs calls settle() on every read — so the stored transition is meant to be sub-second, yet the only check that actually polled still read 'creating' and three never got to poll. The divergence therefore lives in the OBSERVABLE lifecycle end to end: either the transition is not materialised on the record these checks read, or the bring-up path ahead of the poll is slow enough to eat the whole provisioning window. 29 other checks in the same replay did get an available writer, so it is non-deterministic rather than uniformly dead.

Why: DBInstanceStatus is the only documented way a client learns a Neptune cluster is usable. A client doing the documented thing — CreateDBInstance, then wait for 'available' (botocore's db_instance_available waiter, CloudFormation's AWS::Neptune::DBInstance create, or any bring-up script) — waits and is given neither success nor a failure status, and no retry rescues it. Downstream, four neptunedata contracts stay ungradable: GetGremlinQueryStatus for a well-formed UUID naming no query (HTTP 400 InvalidParameterException, message "Supplied queryId <queryId> is invalid" — fixed text "Supplied queryId " + " is invalid", the queryId taken from the request), ListMLModelTransformJobs' maxItems ceiling (1024 accepted with ids=[], 1025 refused InvalidParameterException "Max allowed value of maxItems is <ceiling>", the ceiling being the modelled 1024), CancelMLModelTransformJob for an id never started (HTTP 404 MLResourceNotFoundException, message "Invalid ID provided. Please check whether a resource with the given ID exists." — entirely fixed text) and ExecuteOpenCypherExplainQuery of an update query (HTTP 400 UnsupportedOperationException, message "EXPLAIN is not supported for update queries" — entirely fixed text).

Fix: the Neptune/RDS control-plane DB-instance lifecycle — the CreateDBInstance handler and the instance state that DescribeDBInstances projects must advance a newly created Engine=neptune instance out of its transient status to 'available' promptly and deterministically for the very record these checks poll, and the EC2/Neptune bring-up calls that precede the poll must return fast enough that the caller's provisioning window is not already spent. Related but NOT covering these checks: open issue 20261226T020121Z-pi-the-pi-source-db-instance-never-leaves.md reports the same symptom for an RDS mysql Performance Insights source instance and carries only the three pi check ids; open issues 20261116T010226Z-neptune-dbcluster-projection-publishes-the-emulator-s-listener.md, 20261204T213903Z-neptune-createdbcluster-discards-the-requested-port.md and 20261127T094259Z-neptunedata-ten-further-data-plane-checks-are-refused.md concern the ADDRESS a cluster publishes, which presupposes a writer that became available.

Traces: the four failing check ids above, each aborting inside `_graph_client` at the DescribeDBInstances provisioning wait; lifecycle code at services/service-com-amazonaws-neptune-amazonrdsv19/src/state.rs:145-158 and :359-381 and src/ops/describe_db_instances.rs:170-172.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: Total 29/33 passed (87.9%); neptunedata 29/33 (88%), 4 failed — Mismatched 4, Errored 0, Skipped 0, Unloadable 0. None of the four is marked ALREADY FILED or OWNED — the byte-for-byte same result as the replay that produced the now-fixed 20261228T143815Z issue.

Expected (AWS): after neptune CreateDBInstance(DBInstanceIdentifier=<cluster>-w, DBClusterIdentifier=<cluster>, Engine=neptune, DBInstanceClass=db.t4g.medium, PubliclyAccessible=false) into a cluster created with Engine=neptune, StorageEncrypted=true, EnableIAMDatabaseAuthentication=true, polling DescribeDBInstances(DBInstanceIdentifier=<cluster>-w) reports a transient status briefly and then DBInstanceStatus == 'available'; the check then reads DBCluster.Endpoint/Port and grades its neptunedata operation.

Actual (emulator):
  - neptunedata.list-ml-model-transform-jobs-max-items-above-limit-rejected: every poll answers HTTP 200 with DBInstanceStatus 'creating' until the deadline, then `AssertionError: the writer instance never became available; last status 'creating'` at check_neptunedata_list_ml_model_transform_jobs_max_items_above_limit_rejected.py:105 in _graph_client.
  - neptunedata.gremlin-status-unknown-well-formed-query-id-rejected: `AssertionError: the cluster instance last reported status None` at check_neptunedata_gremlin_status_unknown_well_formed_query_id_rejected.py:85 in _graph_client — the bounded window min(1500, ctx.time_left() - 400) had already elapsed when the poll loop was entered, so DescribeDBInstances was never polled and no status was observed.
  - neptunedata.ml-model-transform-cancel-unknown-id-not-found: the same assertion at check_neptunedata_ml_model_transform_cancel_unknown_id_not_found.py:91.
  - neptunedata.opencypher-explain-update-query-refused-graph-unchanged: the same assertion at check_neptunedata_opencypher_explain_update_query_refused_graph_unchanged.py:107.

The assertion wording is the harness's own; the requirement it encodes is the status VALUE — 'creating' (or no observable status inside the window) where AWS reports 'available'. Because no neptunedata request is issued by any of the four, the graded operations GetGremlinQueryStatus, ListMLModelTransformJobs, CancelMLModelTransformJob and ExecuteOpenCypherExplainQuery produce no HTTP status, no error code and no body to compare.

Notable contradiction inside the checkout: services/service-com-amazonaws-neptune-amazonrdsv19/src/state.rs documents PROVISIONING_SPAN = 500 ms with settle() materialising creating -> available on every touch, and describe_db_instances.rs calls settle() before reading — so a sub-second transition is intended, yet the one check that polled read 'creating' for its whole window and three never reached a poll at all.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout, and replay simparity-behavioral-aws-v1.
2. ec2 CreateSecurityGroup in the harness VPC and AuthorizeSecurityGroupIngress for TCP 8182 from the private CIDRs; time both calls.
3. neptune CreateDBSubnetGroup over the private subnets; time it.
4. neptune CreateDBCluster with DBClusterIdentifier=<name>, Engine=neptune, DBSubnetGroupName=<name>, VpcSecurityGroupIds=[<sg>], EnableIAMDatabaseAuthentication=true, StorageEncrypted=true, DeletionProtection=false; time it.
5. neptune CreateDBInstance with DBInstanceIdentifier=<name>-w, DBClusterIdentifier=<name>, Engine=neptune, DBInstanceClass=db.t4g.medium, PubliclyAccessible=false. Steps 2-5 together must take seconds, not consume a multi-minute provisioning budget.
6. Poll neptune DescribeDBInstances(DBInstanceIdentifier=<name>-w) and read DBInstances[0].DBInstanceStatus. Expected: it leaves the transient status and becomes 'available' promptly. Actual: it stays 'creating' for the whole window and no terminal status ('available', 'failed', 'incompatible-network', 'incompatible-parameters', 'storage-full') and no error ever appear.
7. Once the writer reaches 'available', read DBCluster.Endpoint/Port and confirm each graded refusal: GetGremlinQueryStatus(queryId=<a well-formed UUID naming no query>) -> HTTP 400 InvalidParameterException "Supplied queryId <that uuid> is invalid"; ListMLModelTransformJobs(maxItems=1024) -> HTTP 200 with ids=[] and maxItems=1025 -> InvalidParameterException "Max allowed value of maxItems is 1024"; CancelMLModelTransformJob(id=<an id never started>) -> HTTP 404 MLResourceNotFoundException "Invalid ID provided. Please check whether a resource with the given ID exists."; ExecuteOpenCypherExplainQuery(openCypherQuery="CREATE (v:<Label> {seq: 1}) RETURN v", explainMode="static") -> HTTP 400 UnsupportedOperationException "EXPLAIN is not supported for update queries".
8. Re-replay the four check ids in trace_ids to confirm the fix.

## Resolution: cause 1 DECLINED — the end-to-end lifecycle converges on the started binary; the four waits give it no window

Closed with no behaviour change, and with the observable lifecycle this report doubts now pinned on the
emulator a customer STARTS, which is where the report says the divergence lives
(`core/router/tests/all/neptune_writer_converges_on_a_started_emulator.rs`). That suite drives the
recorded bring-up against the built binary over its own TLS port with every call signed as an SDK
signs one — EC2 VPC, two zonal subnets, a security group with ingress on 8182, `CreateDBSubnetGroup`,
`CreateDBCluster(Engine=neptune, StorageEncrypted, EnableIAMDatabaseAuthentication)`,
`CreateDBInstance(<cluster>-w, db.t4g.medium, PubliclyAccessible=false)` — and asserts that each
create is answered in the transient `creating` it stored and that the writer then reports `available`
within the first few `DescribeDBInstances` reads of a client that makes no other call, after which a
further report does not move it and the cluster reports `available` while still publishing the
`Endpoint`/`Port` the caller dials. Measured on that binary: the five control-plane/EC2 calls ahead of
the wait cost the client ~0.11 s in total, and the writer answers `available` to the client's second or
third read, about 0.6 s after its create. So neither half of the report's hypothesis holds — the
transition IS materialised on the record these checks read (`settle_due_transitions` at the top of
`DescribeDBInstances`, against the due instant `CreateDBInstance` stored), and the bring-up ahead of
the poll consumes nothing of the caller's window.

What the four replay keys fail on is the WINDOW each check computes for itself, not a status the
emulator withholds: three of them enter `min(1500, ctx.time_left() - 400)` already non-positive, so
`DescribeDBInstances` is never called at all and no emulator response takes part in the failure
(`status None`), and the fourth makes a single read immediately after the create and reports what AWS
reports there too — the transient status. Only a provisioning span of ZERO would satisfy that single
read, and a zero span is not AWS behaviour: `CreateDBInstance` is asynchronous, a newly created DB
instance is never reported `available` to the first read after the create, and the transient window is
what the state errors of a provisioning instance are observable in. The elapsed seconds of one recorded
run are per-run, as this report itself says. The same single-read placement was located by the two
reverted replay experiments recorded in
`issues/things-that-now-work/20261127T094259Z-neptunedata-a-neptune-writer-db-instance-never-reaches-dbinstancestatus.md`.

Downstream, the four graded neptunedata contracts (GetGremlinQueryStatus' invalid-queryId refusal,
ListMLModelTransformJobs' maxItems ceiling, CancelMLModelTransformJob's unknown id and
ExecuteOpenCypherExplainQuery's update-query refusal) are untouched by this report and remain graded by
their own checks once a window exists.

On the report's own observation that 29 other checks in the same replay DID get an available writer:
nothing about the emulator's answer differs between those 29 and these four. What differs is the window
each check computes for itself out of the session's REMAINING time (`ctx.time_left()` less a reserve of
400 s, or 120 s for the one that reads once): a check that still has budget polls and sees the
transition, and a check whose remaining budget has fallen to the reserve gets a non-positive window and
reads once or not at all. That is why the same four ids fail every replay while the rest pass, and why
the symptom looks non-deterministic from outside — it tracks how much of the session's clock was left
when each check ran, not anything the control plane did differently. The convergence itself is
deterministic and is now asserted on the started binary by the suite named above.
