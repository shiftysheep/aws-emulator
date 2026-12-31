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
Issue-Commit: aabfdbb7cd91222c3c0111c9baff89e9cdb04556

# neptunedata: the Neptune writer DB instance never reaches DBInstanceStatus 'available', so four data-plane checks (Gremlin query status, ML model-transform listing/cancel, openCypher explain) reach no verdict

> _Note: this issue was identified against the code base at commit `aabfdbb7cd91222c3c0111c9baff89e9cdb04556`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBInstance

## Description
THIS ISSUE HAS 1 CAUSE — it must be closed before submitting.

Cause 1 of 1: a Neptune cluster's writer DB instance, created with CreateDBInstance(Engine=neptune, DBInstanceClass=db.t4g.medium, DBClusterIdentifier=<cluster>, PubliclyAccessible=false), never converges to DBInstanceStatus 'available'. Every neptunedata check builds its client by first standing up a private, IAM-authenticated cluster and waiting for that writer to report 'available' before it can read DBCluster.Endpoint/Port, so the four checks below are killed inside that wait and the neptunedata operations they exist to grade are never called. Failing check ids for this cause: neptunedata.gremlin-status-unknown-well-formed-query-id-rejected, neptunedata.list-ml-model-transform-jobs-max-items-above-limit-rejected, neptunedata.ml-model-transform-cancel-unknown-id-not-found, neptunedata.opencypher-explain-update-query-refused-graph-unchanged. (The suite report lists all four under '### neptunedata'; the defect itself is in the Neptune control plane that neptunedata's client construction depends on, hence the operation named above.)

AWS: Smithy (services/service-com-amazonaws-neptune-amazonrdsv19/smithy-model/com-amazonaws-neptune-amazonrdsv19.json) — com.amazonaws.neptune#DBInstance member DBInstanceStatus, "Specifies the current state of this database". CreateDBInstance is asynchronous: it answers with the instance in the transient status 'creating', and a healthy request then advances unconditionally to the terminal status 'available', at which point DescribeDBInstances reports DBInstanceStatus == 'available' and the owning DBCluster publishes a usable Endpoint/Port pair. The only other documented outcomes are the terminal failure statuses 'failed', 'incompatible-network', 'incompatible-parameters' and 'storage-full'; the replay shows none of them. Real AWS settles a single db.t4g.medium Neptune writer well inside the checks' provisioning budget, and an emulator — which provisions no hardware — should settle in seconds. Recorded behavior only for the exact dwell time; the requirement is convergence to a terminal status, not a duration.

Emulator: the writer is accepted (CreateDBInstance succeeds and DescribeDBInstances finds it — no DBInstanceNotFound, HTTP 200 on every poll) but DescribeDBInstances(DBInstanceIdentifier=<cluster>-w) keeps answering DBInstanceStatus 'creating' and never reaches 'available' or any terminal failure status. neptunedata.list-ml-model-transform-jobs-max-items-above-limit-rejected polls to its deadline and aborts with `AssertionError: the writer instance never became available; last status 'creating'`; the other three exhaust their provisioning window during the same create-and-wait sequence without a single poll completing and abort with `AssertionError: the cluster instance last reported status None`. No neptunedata request is issued in any of the four.

Why: DBInstanceStatus is the only documented signal that a Neptune cluster is usable, and DBCluster.Endpoint/Port is the only documented way to address its data plane. A client doing exactly the documented thing — create the cluster and writer, wait for 'available', then connect to https://<Endpoint>:<Port> — waits forever: the emulator reports neither success nor failure, so no client-side retry or waiter (botocore's db_instance_available, CloudFormation's AWS::Neptune::DBInstance create) can ever complete. Downstream, the whole Gremlin-status / ML model-transform / openCypher-explain surface stays ungradable: nothing in this replay ever exercised GetGremlinQueryStatus (HTTP 400 InvalidParameterException, message "Supplied queryId <queryId> is invalid" — fixed text "Supplied queryId " + " is invalid", the queryId taken verbatim from the request, for a well-formed UUID naming no running query), ListMLModelTransformJobs (Smithy: maxItems @range min 1 max 1024 — 1024 accepted and answering an empty ids list on a cluster that ran no transform job, 1025 refused with InvalidParameterException and message "Max allowed value of maxItems is <max>", fixed text with the modelled ceiling 1024 substituted), CancelMLModelTransformJob (Smithy: MLResourceNotFoundException, httpError 404 — message "Invalid ID provided. Please check whether a resource with the given ID exists.", wholly fixed text) or ExecuteOpenCypherExplainQuery (Smithy: UnsupportedOperationException, httpError 400 — message "EXPLAIN is not supported for update queries", wholly fixed text, for an update query, with the graph left unchanged; explainMode=static over a read query returning the operator table whose header row is ID / Out #1 / Out #2 / Name / Arguments / Mode led by the SolutionInjection operator at ID 0).

Fix: the Neptune control-plane DB-instance lifecycle — the CreateDBInstance handler and the DB-instance state that backs DescribeDBInstances must advance a newly created cluster-member instance out of the transient 'creating' status to 'available' (or to a modelled terminal failure status when the request is unserviceable), instead of parking it in 'creating' indefinitely. Related but NOT covering these checks: open issue 20261226T020121Z-pi-the-pi-source-db-instance-never-leaves.md reports the same non-convergence for an RDS mysql Performance Insights source under service 'pi' and carries only pi check ids; open issue 20261127T094259Z-neptunedata-ten-further-data-plane-checks-are-refused.md and 20261116T010226Z-neptune-dbcluster-projection-publishes-the-emulator-s-listener.md concern the ADDRESS a cluster publishes once its writer IS available, which presupposes the convergence that is missing here.

Traces: the four failing neptunedata check ids listed above, all aborting inside their `_graph_client` provisioning wait before any neptunedata call.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: Total 29/33 passed (87.9%); neptunedata 29/33 (88%), 4 failed — Mismatched 4, Errored 0, Skipped 0, Unloadable 0. None of the four is marked ALREADY FILED and none is marked OWNED by an open issue.

Expected (AWS): after ec2:CreateSecurityGroup + AuthorizeSecurityGroupIngress(tcp 8182), neptune:CreateDBSubnetGroup over the private subnets, neptune:CreateDBCluster(Engine=neptune, StorageEncrypted=true, EnableIAMDatabaseAuthentication=true, DeletionProtection=false) and neptune:CreateDBInstance(DBInstanceClass=db.t4g.medium, Engine=neptune, DBClusterIdentifier=<cluster>, PubliclyAccessible=false), polling neptune:DescribeDBInstances(DBInstanceIdentifier=<cluster>-w) reports DBInstanceStatus 'creating' briefly and then 'available'.

Actual (emulator): DescribeDBInstances answers HTTP 200 with DBInstanceStatus 'creating' on every poll for the whole provisioning window; no terminal status and no error ever appear. The four checks abort in their `_graph_client` helper:

  neptunedata.list-ml-model-transform-jobs-max-items-above-limit-rejected
    check_neptunedata_list_ml_model_transform_jobs_max_items_above_limit_rejected.py, line 105, in _graph_client
    AssertionError: the writer instance never became available; last status 'creating'

  neptunedata.gremlin-status-unknown-well-formed-query-id-rejected
    check_neptunedata_gremlin_status_unknown_well_formed_query_id_rejected.py, line 85, in _graph_client
    AssertionError: the cluster instance last reported status None

  neptunedata.ml-model-transform-cancel-unknown-id-not-found
    check_neptunedata_ml_model_transform_cancel_unknown_id_not_found.py, line 91, in _graph_client
    AssertionError: the cluster instance last reported status None

  neptunedata.opencypher-explain-update-query-refused-graph-unchanged
    check_neptunedata_opencypher_explain_update_query_refused_graph_unchanged.py, line 107, in _graph_client
    AssertionError: the cluster instance last reported status None

The assertion wording is the harness's; the requirement it encodes is the status VALUE — 'creating' (or no poll completing at all inside the provisioning window) where AWS reports 'available'. The per-run cluster/instance identifiers, host, port and wall-clock durations are environment values and are not part of the requirement.

Because provisioning never completes, these assertions were never reached and remain ungraded:
  - GetGremlinQueryStatus(queryId=00000000-0000-4000-8000-000000000001) must answer HTTP 400, code InvalidParameterException, message "Supplied queryId 00000000-0000-4000-8000-000000000001 is invalid" (the UUID is the request's value filling the template), while ListGremlinQueries succeeds with a `queries` list.
  - ListMLModelTransformJobs(maxItems=1024) must answer HTTP 200 with ids == [] on a cluster that ran no transform job; maxItems=1025 must be refused with code InvalidParameterException and message "Max allowed value of maxItems is 1024" (1024 is the modelled @range max); the default page must also list no ids.
  - CancelMLModelTransformJob(id=<id the cluster never started>) must answer HTTP 404, code MLResourceNotFoundException, message "Invalid ID provided. Please check whether a resource with the given ID exists.", while GetEngineStatus reports status 'healthy' and ListMLModelTransformJobs does not name that id.
  - ExecuteOpenCypherExplainQuery(explainMode=static) over an update query (CREATE ...) must answer HTTP 400, code UnsupportedOperationException, message "EXPLAIN is not supported for update queries", and write nothing (a subsequent MATCH ... RETURN count(v) must be 0); the same call over a read query must return the static operator table with header ID / Out #1 / Out #2 / Name / Arguments / Mode and first row ID 0 = SolutionInjection.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout, and replay the simparity-behavioral-aws-v1 behavioral suite. Observe neptunedata 29/33 with the four check ids in trace_ids failing inside `_graph_client`.
2. Reproduce by hand: ec2:CreateSecurityGroup in the harness VPC and ec2:AuthorizeSecurityGroupIngress for tcp/8182 from the private CIDR.
3. neptune:CreateDBSubnetGroup(DBSubnetGroupName=<name>, SubnetIds=<private subnets>).
4. neptune:CreateDBCluster(DBClusterIdentifier=<name>, Engine=neptune, DBSubnetGroupName=<name>, VpcSecurityGroupIds=[<sg>], EnableIAMDatabaseAuthentication=true, StorageEncrypted=true, DeletionProtection=false).
5. neptune:CreateDBInstance(DBInstanceIdentifier=<name>-w, DBClusterIdentifier=<name>, DBInstanceClass=db.t4g.medium, Engine=neptune, PubliclyAccessible=false).
6. Poll neptune:DescribeDBInstances(DBInstanceIdentifier=<name>-w) and read DBInstances[0].DBInstanceStatus.
   Expected: it leaves 'creating' and becomes 'available' (or reaches a modelled terminal failure status).
   Actual: it stays 'creating' indefinitely; no terminal status and no error ever appear, so the wait never ends.
7. Once it is available, read DBCluster.Endpoint/Port from neptune:DescribeDBClusters and point a neptunedata client at https://<Endpoint>:<Port>, then check the four refusals listed in the evidence (GetGremlinQueryStatus unknown UUID -> 400 InvalidParameterException; ListMLModelTransformJobs maxItems 1024 accepted / 1025 -> InvalidParameterException "Max allowed value of maxItems is 1024"; CancelMLModelTransformJob unknown id -> 404 MLResourceNotFoundException; ExecuteOpenCypherExplainQuery of an update query -> 400 UnsupportedOperationException with the graph unchanged).
8. Re-replay the four check ids in trace_ids to confirm the fix — each must get past provisioning and then be graded on its actual neptunedata assertions.
