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
Issue-Commit: 921aacee578ca279d89c91c7fe94c311df634a31

# neptune/neptunedata: the Neptune writer DB instance never converges to DBInstanceStatus 'available' in time, so four neptunedata data-plane checks reach no verdict

> _Note: this issue was identified against the code base at commit `921aacee578ca279d89c91c7fe94c311df634a31`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBInstance

## Description
THIS ISSUE HAS 1 CAUSE — it must be closed before submitting.

Cause 1 of 1: a Neptune writer DB instance (Engine=neptune, DBInstanceClass=db.t4g.medium, created into a freshly created DB cluster) does not advance out of the transient DBInstanceStatus 'creating' to the terminal status 'available' within the provisioning window these checks allow, so every one of them dies inside its `_graph_client` helper — before the neptunedata client is even constructed and before a single neptunedata operation is called. Failing check ids for this cause: neptunedata.gremlin-status-unknown-well-formed-query-id-rejected, neptunedata.list-ml-model-transform-jobs-max-items-above-limit-rejected, neptunedata.ml-model-transform-cancel-unknown-id-not-found, neptunedata.opencypher-explain-update-query-refused-graph-unchanged.

AWS: Smithy (services/service-com-amazonaws-neptune-amazonrdsv19) — com.amazonaws.neptune#DBInstance member DBInstanceStatus, documented "Specifies the current state of this database"; CreateDBInstance is asynchronous and returns the instance in 'creating'. Per the Amazon Neptune/RDS "DB instance status" documentation the instance then advances through transient statuses to the terminal status 'available', at which point DescribeDBInstances reports DBInstanceStatus == 'available' and the owning cluster's Endpoint/Port serve the graph API. The only other terminal outcomes modelled/documented are the failure statuses 'failed', 'incompatible-network', 'incompatible-parameters' and 'storage-full' — none of which the recording shows. The requirement the checks encode is therefore: a healthy CreateDBInstance converges to 'available' (real AWS does so well inside the 1500 s these checks budget, and an emulator that provisions no hardware should settle in seconds, not minutes).

Emulator: DescribeDBInstances(DBInstanceIdentifier=<cluster>-w) keeps answering HTTP 200 with DBInstanceStatus 'creating' and never reaches 'available' nor any terminal failure status within the window. neptunedata.list-ml-model-transform-jobs-above-limit-rejected polls to its deadline and aborts with `AssertionError: the writer instance never became available; last status 'creating'`. The other three abort at the same wait in the same helper with `AssertionError: the cluster instance last reported status None` — their provisioning window (`min(1500, ctx.time_left() - 400)`) had already been consumed by the preceding control-plane calls (CreateSecurityGroup, AuthorizeSecurityGroupIngress, CreateDBSubnetGroup, CreateDBCluster, CreateDBInstance), so the poll loop never got to run even once and no status was ever read. Note that 29 checks in the same replay did get an available writer, so the lifecycle is not uniformly dead — it is too slow/non-deterministic to converge, and these four are cut off by it. The per-run cluster identifiers, hosts and the exact elapsed seconds are not part of the requirement; the status value and the fact of convergence are.

Why: DBInstanceStatus is the only documented way a client knows a Neptune cluster is usable. A client doing the documented thing — CreateDBInstance, then wait for 'available' (botocore's `db_instance_available` waiter, CloudFormation's AWS::Neptune::DBInstance create, or any Neptune bring-up script) — waits without ever getting success or failure, and no retry rescues it because the emulator reports neither. Downstream, the whole neptunedata data plane addressed at DBCluster.Endpoint:Port is ungradable for these paths: the Gremlin query-status refusal for a well-formed but unknown queryId (HTTP 400 InvalidParameterException, message "Supplied queryId <queryId> is invalid" — fixed text "Supplied queryId " + " is invalid" with the queryId taken from the request), CancelMLModelTransformJob's unknown-id refusal (HTTP 404 MLResourceNotFoundException, message "Invalid ID provided. Please check whether a resource with the given ID exists." — entirely fixed text), ListMLModelTransformJobs' maxItems ceiling (1024 accepted, 1025 refused InvalidParameterException "Max allowed value of maxItems is 1024" — fixed text with the limit as the modelled ceiling), and ExecuteOpenCypherExplainQuery's update-query refusal (HTTP 400 UnsupportedOperationException, message "EXPLAIN is not supported for update queries" — entirely fixed text) are all never exercised.

Fix: the Neptune/RDS control-plane DB-instance lifecycle — the CreateDBInstance handler and the state that backs DescribeDBInstances must advance a newly created Engine=neptune instance out of 'creating' to 'available' promptly and deterministically (and keep the control-plane calls that precede the wait fast enough that the provisioning window is not consumed before polling starts). Related but NOT covering these checks: open issue 20261226T020121Z-pi-the-pi-source-db-instance-never-leaves.md reports the same symptom for an RDS mysql Performance Insights source instance and carries only the three pi check ids; the four neptunedata ids above are not in its Issue-Trace-Ids and this replay marks none of them OWNED or ALREADY FILED. Open issues 20261116T010226Z-neptune-dbcluster-projection-publishes-the-emulator-s-listener.md, 20261204T213903Z-neptune-createdbcluster-discards-the-requested-port.md and 20261127T094259Z-neptunedata-ten-further-data-plane-checks-are-refused.md concern the ADDRESS a cluster publishes, which presupposes a writer that became available, and say nothing about the instance lifecycle.

Traces: the four failing check ids above, each aborting inside `_graph_client` at the DescribeDBInstances provisioning wait.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: Total 29/33 passed (87.9%); neptunedata 29/33 (88%), 4 failed — Mismatched 4, Errored 0, Skipped 0, Unloadable 0. None of the four is marked ALREADY FILED or OWNED.

Expected (AWS): after CreateDBInstance(DBInstanceIdentifier=<cluster>-w, DBClusterIdentifier=<cluster>, Engine=neptune, DBInstanceClass=db.t4g.medium, PubliclyAccessible=false) against a cluster created with Engine=neptune, StorageEncrypted=true, EnableIAMDatabaseAuthentication=true, polling DescribeDBInstances(DBInstanceIdentifier=<cluster>-w) reports DBInstanceStatus 'creating' briefly and then 'available'; the check then reads DBCluster.Endpoint/Port and exercises the neptunedata operation it exists to grade.

Actual (emulator):
  - neptunedata.list-ml-model-transform-jobs-max-items-above-limit-rejected: every poll returns HTTP 200 with DBInstanceStatus 'creating' until the deadline, then
      AssertionError: the writer instance never became available; last status 'creating'
    raised at check_neptunedata_list_ml_model_transform_jobs_max_items_above_limit_rejected.py:105 in _graph_client.
  - neptunedata.gremlin-status-unknown-well-formed-query-id-rejected: 
      AssertionError: the cluster instance last reported status None
    at check_neptunedata_gremlin_status_unknown_well_formed_query_id_rejected.py:85 in _graph_client — the bounded wait `min(1500, ctx.time_left() - 400)` had already elapsed when the poll loop was entered, so DescribeDBInstances was never polled and no status was observed.
  - neptunedata.ml-model-transform-cancel-unknown-id-not-found: same assertion at check_neptunedata_ml_model_transform_cancel_unknown_id_not_found.py:91.
  - neptunedata.opencypher-explain-update-query-refused-graph-unchanged: same assertion at check_neptunedata_opencypher_explain_update_query_refused_graph_unchanged.py:107.

The assertion wording is the harness's own; the requirement it encodes is the status value — 'creating' (or no observable status inside the provisioning window) where AWS reports 'available'. No neptunedata request is issued by any of the four, so the graded operations — GetGremlinQueryStatus, ListMLModelTransformJobs, CancelMLModelTransformJob and ExecuteOpenCypherExplainQuery — produce no status, no error code and no body to compare. 29 other checks in the same replay reached an available writer, so the divergence is the lifecycle's failure to converge reliably and promptly, not an outright absence of the transition.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout.
2. ec2:CreateSecurityGroup in the harness VPC and ec2:AuthorizeSecurityGroupIngress for TCP 8182 from the private CIDRs.
3. neptune:CreateDBSubnetGroup over the private subnets.
4. neptune:CreateDBCluster with DBClusterIdentifier=<name>, Engine=neptune, DBSubnetGroupName=<name>, VpcSecurityGroupIds=[<sg>], EnableIAMDatabaseAuthentication=true, StorageEncrypted=true, DeletionProtection=false.
5. neptune:CreateDBInstance with DBInstanceIdentifier=<name>-w, DBClusterIdentifier=<name>, Engine=neptune, DBInstanceClass=db.t4g.medium, PubliclyAccessible=false. Time how long steps 2-5 take: together they must be fast (seconds), not consume a multi-minute provisioning budget.
6. Poll neptune:DescribeDBInstances(DBInstanceIdentifier=<name>-w) and read DBInstances[0].DBInstanceStatus.
   Expected: it leaves 'creating' and becomes 'available' promptly.
   Actual: it stays 'creating' for the whole window; no terminal status ('available', 'failed', 'incompatible-network', 'incompatible-parameters', 'storage-full') and no error ever appear.
7. Consequently DescribeDBClusters' Endpoint/Port is never used and the four neptunedata operations below are never called. Once the writer reaches 'available', confirm each: GetGremlinQueryStatus(queryId=00000000-0000-4000-8000-000000000001) -> HTTP 400 InvalidParameterException "Supplied queryId 00000000-0000-4000-8000-000000000001 is invalid"; ListMLModelTransformJobs(maxItems=1024) -> 200 with ids=[] and maxItems=1025 -> InvalidParameterException "Max allowed value of maxItems is 1024"; CancelMLModelTransformJob(id=<never-started id>) -> HTTP 404 MLResourceNotFoundException "Invalid ID provided. Please check whether a resource with the given ID exists."; ExecuteOpenCypherExplainQuery on a CREATE query -> HTTP 400 UnsupportedOperationException "EXPLAIN is not supported for update queries".
8. Re-replay the four check ids in trace_ids to confirm the fix.
