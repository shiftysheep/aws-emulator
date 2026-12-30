Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift__redshift-data.classic-resize-to-two-nodes-keeps-rows-and-takes-new-writes redshift__redshift-data.data-api-statement-on-a-renamed-clusters-old-identifier-rejected
Issue-Key: redshift__redshift-data.classic-resize-to-two-nodes-keeps-rows-and-takes-new-writes|_sql#23|AssertionError|assert done["Status"] == "FINISHED", f"{sql!r} ended {done['Status']!r}: {done.get('Error')!r}"
Issue-Key: redshift__redshift-data.data-api-statement-on-a-renamed-clusters-old-identifier-rejected|_statement#29|AssertionError|assert done["Status"] == "FINISHED", f"{sql!r} ended {done['Status']!r}: {done.get('Error')!r}"
Issue-Finder-Service: com.amazonaws.redshiftdata#RedshiftData
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201 com.amazonaws.redshiftdata#RedshiftData
Issue-Commit: 29528e51943b134459deac5d1be3c668a1139717

# redshift__redshift-data: 2 net-new causes — the STV_SLICES system view does not exist, and renaming a cluster with ModifyCluster loses the database's tables and rows

> _Note: this issue was identified against the code base at commit `29528e51943b134459deac5d1be3c668a1139717`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
Two independent root causes in the redshift SQL layer behind the Data API.

Cause 1 of 2 — the system view `stv_slices` is not present on any cluster, so topology queries fail instead of answering.
AWS: every provisioned Redshift cluster exposes the system table `STV_SLICES`, one row per data slice, with a `node` column giving the compute node that owns the slice; `SELECT COUNT(DISTINCT node) FROM stv_slices` therefore answers the cluster's compute-node count — 1 for a single-node cluster, 2 after a classic resize to two nodes — and is the canonical way to see the resize from inside the database. Smithy says nothing about system views (the redshift model covers the control plane only); this is recorded behavior.
Emulator: the statement ends terminal `Status` `FAILED` with `Error` `ERROR: relation "stv_slices" does not exist` — the fixed text is `ERROR: relation "` ... `" does not exist` with the relation name from the request, so the SQL layer carries no STV_SLICES at all.
Why: a client cannot confirm from inside the database that a cluster has the node topology the control plane reports, which is exactly what a resize runbook checks before and after `ResizeCluster`. Any query joining or reading STV_SLICES (slice/node distribution checks, skew diagnostics) fails outright rather than returning rows, and because the failure arrives as a FAILED statement rather than an API error, callers see a generic SQL error instead of an unsupported-feature signal.
Fix: the redshift SQL-layer catalog of system views backing Data API statement execution — register STV_SLICES and populate it from cluster state (one row per slice, `node` derived from the cluster's current NumberOfNodes) so it tracks ResizeCluster.
Traces: redshift__redshift-data.classic-resize-to-two-nodes-keeps-rows-and-takes-new-writes (the check failed at its PRE-resize read, so everything after it — DescribeResize's ClassicResize/TargetNumberOfNodes, row retention across the resize and post-resize writes — is untested and may hide further defects).

Cause 2 of 2 — after `ModifyCluster` renames a cluster, the database served under the new identifier is empty: the tables and rows written before the rename are gone.
AWS: `ModifyCluster` with `NewClusterIdentifier` renames the cluster in place (Smithy: redshift `ModifyClusterMessage$NewClusterIdentifier`). The storage and the database are untouched — only the identifier and the endpoint address change. A Data API `ExecuteStatement` naming the NEW identifier therefore reads back exactly the rows committed under the old one; only the OLD identifier stops resolving (and a statement naming it is refused with `ValidationException` / `Redshift endpoint doesn't exist in this region.`).
Emulator: `ExecuteStatement(ClusterIdentifier=<new id>, Sql='SELECT entry, note FROM ledger ORDER BY entry')` ends terminal `Status` `FAILED` with `Error` `ERROR: relation "ledger" does not exist`, for a table created and populated through the Data API on the same cluster minutes earlier under the old identifier. Hypothesis: the SQL state is keyed by cluster identifier rather than by the cluster's durable namespace, so the rename orphans the database.
Why: a client that renames a cluster — a documented, routine operation (blue/green cutovers, restore-and-rename) — silently loses all of its data in the emulator. Every subsequent read fails as a missing relation, which reads like an application bug rather than the rename, and any test or deployment that renames before verifying is destroyed. Writes made after the rename land in a second, disconnected database.
Fix: the redshift `ModifyCluster` handler and the SQL-layer state it mutates — carry the existing database state across a `NewClusterIdentifier` rename (key SQL state by the cluster's stable internal/namespace id and remap the identifier lookup) instead of resolving a fresh, empty database for the new name.
Traces: redshift__redshift-data.data-api-statement-on-a-renamed-clusters-old-identifier-rejected (the old-identifier refusal assertion immediately before this one passed; the failure is the post-rename read).

## Evidence
Cause 1 — check redshift__redshift-data.classic-resize-to-two-nodes-keeps-rows-and-takes-new-writes, line 183 via _sql line 109:
  AssertionError: 'SELECT COUNT(DISTINCT node) FROM stv_slices' ended 'FAILED': 'ERROR: relation "stv_slices" does not exist'
  Expected (AWS): Status='FINISHED' and GetStatementResult records [[1]] on the single-node cluster (and [[2]] after the classic resize to two nodes).
  Actual (emulator): Status='FAILED', Error='ERROR: relation "stv_slices" does not exist'.

Cause 2 — check redshift__redshift-data.data-api-statement-on-a-renamed-clusters-old-identifier-rejected, line 186 via _statement line 110:
  AssertionError: 'SELECT entry, note FROM ledger ORDER BY entry' ended 'FAILED': 'ERROR: relation "ledger" does not exist'
  Sequence: CREATE TABLE ledger + INSERT two rows under the OLD identifier (both FINISHED), ModifyCluster(NewClusterIdentifier=<new>), cluster settles 'available' as <new> and the old identifier stops resolving (both asserted and passing), ExecuteStatement under <new>.
  Expected (AWS): Status='FINISHED', records [[7, 'kept'], [9, 'carried']] — the rows written before the rename.
  Actual (emulator): Status='FAILED', Error='ERROR: relation "ledger" does not exist' — the pre-rename database is gone. (The literal entry/note values are this run's seed data; the requirement is that the pre-rename contents survive.)

## Steps to Reproduce
Cause 1:
1. CreateCluster single-node, NodeType ra3.large, in a subnet group; wait for ClusterStatus 'available' and NumberOfNodes == 1.
2. redshift-data ExecuteStatement: SELECT COUNT(DISTINCT node) FROM stv_slices; poll DescribeStatement to terminal.
Expected: FINISHED, GetStatementResult records [[1]].
Actual: FAILED, Error 'ERROR: relation "stv_slices" does not exist'.
3. (Blocked follow-on) ResizeCluster(ClusterType='multi-node', NumberOfNodes=2, Classic=True), wait for DescribeResize Status 'SUCCEEDED', then re-run the same query — it must answer [[2]].

Cause 2:
1. CreateCluster single-node with DBName 'dev'; wait for 'available'.
2. Through redshift-data under the OLD identifier: CREATE TABLE ledger (entry INT, note VARCHAR(12)); INSERT INTO ledger VALUES (7, 'kept'), (9, 'carried'). Both must FINISH.
3. ModifyCluster(ClusterIdentifier=<old>, NewClusterIdentifier=<new>); wait until DescribeClusters answers 'available' for <new> and no longer resolves <old>.
4. ExecuteStatement(ClusterIdentifier=<new>, Database='dev', Sql='SELECT entry, note FROM ledger ORDER BY entry'); poll to terminal and read GetStatementResult.
Expected: FINISHED with the two rows written in step 2.
Actual: FAILED, Error 'ERROR: relation "ledger" does not exist'.
