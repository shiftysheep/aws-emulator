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
Issue-Commit: 0943105fb15c66d330d157f0807b274a1a4824ab

# neptunedata: the Neptune writer DB instance never reaches DBInstanceStatus 'available', so four data-plane checks (Gremlin query status, ML transform listing/cancel, openCypher explain) reach no verdict

> _Note: this issue was identified against the code base at commit `0943105fb15c66d330d157f0807b274a1a4824ab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBInstance

## Description
THIS ISSUE HAS 1 CAUSE — it must be closed before submitting.

Cause 1 of 1: a DB instance created into a Neptune DB cluster (Engine=neptune, DBInstanceClass=db.t4g.medium, PubliclyAccessible=false) never converges out of the transient DBInstanceStatus 'creating', so every neptunedata check that first provisions its own single-instance cluster is killed at its provisioning deadline and the data-plane operation it exists to grade is never called. Failing check ids for this cause: neptunedata.gremlin-status-unknown-well-formed-query-id-rejected, neptunedata.list-ml-model-transform-jobs-max-items-above-limit-rejected, neptunedata.ml-model-transform-cancel-unknown-id-not-found, neptunedata.opencypher-explain-update-query-refused-graph-unchanged. None of the four is marked ALREADY FILED and none is marked OWNED by an open issue in this replay.

AWS: Smithy (services/service-com-amazonaws-neptune-amazonrdsv19) — com.amazonaws.neptune#DBInstance member DBInstanceStatus, "Specifies the current state of this database"; see "Viewing DB instance status" in the Amazon Neptune/RDS User Guide. CreateDBInstance is asynchronous: it accepts the request and returns the instance in status 'creating', and the instance then advances unconditionally (for a healthy request) to the terminal status 'available', at which point DescribeDBInstances reports DBInstanceStatus == 'available' and DescribeDBClusters publishes the cluster's Endpoint/Port for the data plane. The only other documented outcomes are the terminal failure statuses 'failed', 'incompatible-network', 'incompatible-parameters' and 'storage-full'; the replay shows none of them. Real AWS reaches 'available' for a db.t4g.medium Neptune writer well inside the checks' 1500 s provisioning budget, and an emulator — which provisions no hardware — should settle in seconds.

Emulator: DescribeDBInstances(DBInstanceIdentifier=<writer>) answers HTTP 200 and keeps reporting DBInstanceStatus 'creating' for the whole provisioning budget. The instance is accepted (CreateDBInstance succeeds and DescribeDBInstances finds it — no DBInstanceNotFound), but it never advances to 'available' and never lands in any terminal failure status, so neither success nor failure is ever reported. neptunedata.list-ml-model-transform-jobs-max-items-above-limit-rejected observes this directly and aborts with `AssertionError: the writer instance never became available; last status 'creating'`. The other three abort in the same provisioning helper with `AssertionError: the cluster instance last reported status None` — their wait window (`min(1500, ctx.time_left() - 400)`) had already elapsed by the time the helper reached its polling loop, because the never-converging wait consumes the check's budget, so not a single poll was taken. In all four the neptunedata client is never constructed and not one neptunedata request is sent. Per-run cluster/instance identifiers, hosts and ports are not part of the requirement; the requirement is the status value — 'available' where the emulator reports 'creating' (or never reports at all).

Why: a client that follows AWS's documented lifecycle — create the cluster and its writer, wait for DBInstanceStatus 'available', then read DBCluster.Endpoint/Port and talk to the graph — waits forever. Every waiter built on DescribeDBInstances (botocore's db_instance_available, CloudFormation's Neptune DBInstance create, and any Neptune data-plane consumer) hangs instead of completing, and client retrying cannot rescue it because the emulator reports neither convergence nor failure. The downstream effect visible here is that four neptunedata behaviors remain entirely ungradable: GetGremlinQueryStatus' refusal of a well-formed UUID naming no running query (HTTP 400 InvalidParameterException, message "Supplied queryId <queryId> is invalid" — fixed text "Supplied queryId " + " is invalid", with the queryId taken from the request) alongside a successful ListGremlinQueries; ListMLModelTransformJobs accepting maxItems at the documented ceiling 1024 and refusing 1025 with InvalidParameterException "Max allowed value of maxItems is 1024" (fixed text "Max allowed value of maxItems is " + the modelled ceiling); CancelMLModelTransformJob for an id the cluster never started answering HTTP 404 MLResourceNotFoundException with message "Invalid ID provided. Please check whether a resource with the given ID exists." (wholly fixed text); and ExecuteOpenCypherExplainQuery refusing an update query with HTTP 400 UnsupportedOperationException "EXPLAIN is not supported for update queries" (wholly fixed text) while serving the static operator table for a read query and leaving the graph unchanged.

Fix: the Neptune control plane's DB-instance lifecycle — the CreateDBInstance handler and the instance state that backs DescribeDBInstances must advance a newly created Neptune cluster member out of 'creating' to 'available' instead of parking it in the transient status indefinitely. Related but NOT covering these checks: open issue 20261226T020121Z-pi-the-pi-source-db-instance-never-leaves.md reports the same non-convergence for an RDS mysql instance created for Performance Insights and carries only the three pi check ids; open issues 20261116T010226Z-neptune-dbcluster-projection-publishes-the-emulator-s-listener.md, 20261204T213903Z-neptune-createdbcluster-discards-the-requested-port-the-cluster.md and 20261127T094259Z-neptunedata-ten-further-data-plane-checks-are-refused.md concern the ADDRESS a cluster publishes and whether it is served, which presupposes an instance that becomes available; none of them mentions an instance stuck in 'creating'.

Traces: the four failing neptunedata check ids above; one aborts on the observed status 'creating' at its deadline, three abort on status None after the wait window had already been consumed, all inside the same `_graph_client` provisioning helper and all before any neptunedata call.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: Total 29/33 passed (87.9%); neptunedata 29/33 (88%), 4 failed (Mismatched 4, Errored 0, Skipped 0, Unloadable 0). All four failures are the ones listed here.

Expected (AWS): after ec2:CreateSecurityGroup + AuthorizeSecurityGroupIngress(8182), neptune:CreateDBSubnetGroup, neptune:CreateDBCluster(Engine=neptune, StorageEncrypted=true, EnableIAMDatabaseAuthentication=true) and neptune:CreateDBInstance(DBInstanceClass=db.t4g.medium, Engine=neptune, PubliclyAccessible=false), polling neptune:DescribeDBInstances(DBInstanceIdentifier=<writer>) reports 'creating' briefly and then 'available'; the check then builds a neptunedata client on https://<DBCluster.Endpoint>:<DBCluster.Port> and grades the data-plane assertions.

Actual (emulator): DescribeDBInstances answers 200 with DBInstanceStatus 'creating' on every poll for the whole budget; no terminal status and no error ever appear.

  [mismatch] neptunedata.list-ml-model-transform-jobs-max-items-above-limit-rejected
    File "check_neptunedata_list_ml_model_transform_jobs_max_items_above_limit_rejected.py", line 105, in _graph_client
      raise AssertionError(f"the writer instance never became available; last status {state!r}")
    AssertionError: the writer instance never became available; last status 'creating'

  [mismatch] neptunedata.gremlin-status-unknown-well-formed-query-id-rejected   (line 85, in _graph_client)
  [mismatch] neptunedata.ml-model-transform-cancel-unknown-id-not-found         (line 91, in _graph_client)
  [mismatch] neptunedata.opencypher-explain-update-query-refused-graph-unchanged (line 107, in _graph_client)
    AssertionError: the cluster instance last reported status None

'None' is the helper's initial value for the status: its loop (`limit = time.monotonic() + min(1500, ctx.time_left() - 400)`) had no window left when it was reached, so DescribeDBInstances was not polled even once — the check never got an instance it could call available. The assertion wording is the harness's own; the requirement it encodes is the status value 'available'.

Because the provisioning gate is never passed, no neptunedata request is issued in any of the four checks, so the graded behaviors (GetGremlinQueryStatus 400 InvalidParameterException "Supplied queryId <queryId> is invalid"; ListMLModelTransformJobs maxItems ceiling 1024 vs 400 InvalidParameterException "Max allowed value of maxItems is 1024"; CancelMLModelTransformJob 404 MLResourceNotFoundException "Invalid ID provided. Please check whether a resource with the given ID exists."; ExecuteOpenCypherExplainQuery 400 UnsupportedOperationException "EXPLAIN is not supported for update queries") are all ungradable.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout.
2. ec2:CreateSecurityGroup in the harness VPC and AuthorizeSecurityGroupIngress on TCP 8182 from the private CIDR.
3. neptune:CreateDBSubnetGroup over the private subnets.
4. neptune:CreateDBCluster(DBClusterIdentifier=<unique>, Engine=neptune, DBSubnetGroupName=<above>, VpcSecurityGroupIds=[<group>], EnableIAMDatabaseAuthentication=true, StorageEncrypted=true, DeletionProtection=false).
5. neptune:CreateDBInstance(DBInstanceIdentifier=<unique>-w, DBClusterIdentifier=<unique>, DBInstanceClass=db.t4g.medium, Engine=neptune, PubliclyAccessible=false).
6. Poll neptune:DescribeDBInstances(DBInstanceIdentifier=<unique>-w) and read DBInstances[0].DBInstanceStatus.
   Expected: it leaves 'creating' and becomes 'available' (promptly for an emulator; within 1500 s on AWS).
   Actual: it stays 'creating' indefinitely — no terminal status ('available', 'failed', 'incompatible-network', 'incompatible-parameters', 'storage-full') and no error ever appear.
7. Consequently neptunedata calls on https://<DBCluster.Endpoint>:<DBCluster.Port> are never reached: GetGremlinQueryStatus(queryId=00000000-0000-4000-8000-000000000001), ListMLModelTransformJobs(maxItems=1024 and 1025), CancelMLModelTransformJob(id=<never-started id>) and ExecuteOpenCypherExplainQuery(explainMode=static) on a read query and on a CREATE query.
8. Re-replay the four check ids in trace_ids to confirm the fix — each must get past provisioning and then be graded on its actual neptunedata assertions.
