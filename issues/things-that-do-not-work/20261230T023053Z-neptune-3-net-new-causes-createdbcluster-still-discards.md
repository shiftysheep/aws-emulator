Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: neptune.create-db-cluster-settings-read-back-member-by-member neptune.describe-db-clusters-page-size-below-twenty-rejected-and-unissued-marker-reads-empty neptune.describe-global-clusters-pages-of-twenty-cover-every-global-cluster-once
Issue-Shape-Id: com.amazonaws.neptune#AmazonRDSv19
Issue-Key: neptune.create-db-cluster-settings-read-back-member-by-member|run#22|AssertionError|assert not wrong, f"members read back differently (sent, read): {wrong!r}"
Issue-Key: neptune.describe-db-clusters-page-size-below-twenty-rejected-and-unissued-marker-reads-empty|run#16|AssertionError|assert small == (
Issue-Key: neptune.describe-global-clusters-pages-of-twenty-cover-every-global-cluster-once|_pages#8|AssertionError|raise AssertionError(f"listing still paging after {len(pages)} pages")
Issue-Finder-Service: com.amazonaws.neptune#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.neptune#AmazonRDSv19
Issue-Commit: 6255e6db5970e9f07bdc43a75ea20e96bb421bef

# neptune: 3 net-new causes — CreateDBCluster still discards the requested Port, DescribeDBClusters' MaxRecords refusal carries a trailing period AWS does not emit, and the 21-global-cluster DescribeGlobalClusters page walk never completes

> _Note: this issue was identified against the code base at commit `6255e6db5970e9f07bdc43a75ea20e96bb421bef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBCluster

## Description
Three independent net-new causes in the Neptune front door (the shared com.amazonaws.neptune#AmazonRDSv19 service). THIS ISSUE HAS 3 CAUSES. Each must be closed before this issue is submitted, and all three failing checks in trace_ids must be re-replayed.

Cause 1 of 3: CreateDBCluster still discards the request's Port, so DescribeDBClusters reads back a different port.
AWS: Smithy (services/service-com-amazonaws-neptune-amazonrdsv19/smithy-model/com-amazonaws-neptune-amazonrdsv19.json) models CreateDBClusterMessage.Port as IntegerOptional, documented "The port number on which the instances in the DB cluster accept connections. Default: 8182", and DBCluster.Port as "Specifies the port that the database engine is listening on". The port is therefore a client-chosen, cluster-scoped configuration value: a cluster created with Port=N (N inside the accepted 1150-65535 endpoint-port range) reports Port == N in CreateDBClusterResult.DBCluster.Port and in every later DescribeDBClusters, stable across reads and restarts; a create that names no Port reports the Neptune engine default 8182. The value is never chosen by the serving process.
Emulator: the request is accepted with HTTP 200 and no error, but Port is thrown away and an arbitrary high/ephemeral port is stored and published instead. Every other member the check round-trips (Engine, EngineVersion, DBClusterParameterGroup, DBSubnetGroup, PreferredBackupWindow, PreferredMaintenanceWindow, BackupRetentionPeriod, CopyTagsToSnapshot, DeletionProtection, StorageEncrypted, IAMDatabaseAuthenticationEnabled, NetworkType) reads back unchanged — only Port diverges, so the handler reads the member (the out-of-range reject path already uses it) and simply does not persist it.
Why: DBCluster.Port is the documented way a client learns where the Gremlin/openCypher/SPARQL engine listens. A client that pins a non-default Neptune port (security groups, service discovery, connection strings, IaC templates) is handed a port it never asked for, so it cannot connect; a client that reconciles its desired state against DescribeDBClusters never converges and loops forever re-modifying the port.
Fix: the CreateDBCluster handler's input handling and the cluster record it writes — persist the request's Port (defaulting to the engine constant 8182 when absent) and render DBCluster.Port from that stored value rather than from a per-call/per-process generated number; the member-instance Endpoint.Port projection and ModifyDBCluster(Port) must read the same stored value.
Note on prior work: the RESOLVED behavioral issue 20261229T121328Z-neptune-5-net-new-causes-reserved-aws-tag.md carried THIS EXACT CHECK as its Cause 3 ("CreateDBCluster discards the requested Port", recorded as {'Port': (8193, 40319)}) and was marked fixed; the behavior is unchanged in this replay ({'Port': (8193, 46569)}), so that fix did not land for this path. The open issues 20261204T213903Z-neptune-createdbcluster-discards-the-requested-port-the-cluster.md and 20261116T010226Z-neptune-dbcluster-projection-publishes-the-emulator-s-listener.md describe the same family but do not carry this check's replay key, so this check must be re-replayed with this bundle.
Traces: neptune.create-db-cluster-settings-read-back-member-by-member.

Cause 2 of 3: DescribeDBClusters' MaxRecords range refusal carries a trailing period AWS does not emit.
AWS: DescribeDBClusters with MaxRecords below the accepted page-size range is refused with HTTP 400, error code InvalidParameterValue and the message `Invalid value <n> for MaxRecords. Must be between 20 and 100` — the fixed text is `Invalid value `, ` for MaxRecords. Must be between 20 and 100`, with NO terminating period; the only variable part is `<n>`, the MaxRecords value taken from the request. Smithy: DescribeDBClusters.MaxRecords targets IntegerOptional with no modeled @range and is the operation's paginated pageSize, so the 20..100 bound and the message are recorded behavior only.
Emulator: status 400 and code InvalidParameterValue are right, the message appends a `.`: `Invalid value 19 for MaxRecords. Must be between 20 and 100.` (19 here is the request's value, not part of the template).
Why: a client that matches the documented refusal text to tell a paging-argument error apart from the other InvalidParameterValue causes of this operation never matches, and because the check stops at this assertion the sibling contract it was written for — an unissued Marker answering an empty page with no Marker, and the filtered MaxRecords=20 listing still returning the caller's cluster afterwards — is left entirely unverified, not passing.
Fix: the MaxRecords range-validation message in the DescribeDBClusters path of the Neptune front door (the shared paging-argument check used by the Describe* handlers, crate::state::check_max_records in the amazonrdsv19 service state) — drop the trailing period for this operation. Note that the resolved issue 20261229T121328Z-neptune-5-net-new-causes-reserved-aws-tag.md Cause 4 recorded the OPPOSITE requirement for DescribeDBClusterSnapshots (AWS there emits the terminating period), so the two operations word this refusal differently and a single shared string cannot satisfy both; do not fix this by flipping the shared constant. Open wire issue 20261229T234010Z-neptune-parameter-validation-and-not-found-refusals-diverge.md names the same DescribeDBClusters divergence as its Cause 7 but does not carry this behavioral check's replay key.
Traces: neptune.describe-db-clusters-page-size-below-twenty-rejected-and-unissued-marker-reads-empty.

Cause 3 of 3: with 21 global clusters, the DescribeGlobalClusters page walk is never completed — the scenario is cut off at the run budget after its first page.
AWS: an account holds far more than a handful of Neptune global clusters, and DescribeGlobalClusters "supports pagination": Smithy marks it @paginated (inputToken Marker, outputToken Marker, items GlobalClusters, pageSize MaxRecords) and documents MaxRecords as "Default: 100 Constraints: Minimum 20, maximum 100". With 21 global clusters and MaxRecords=20 the listing is therefore a full page of 20 carrying a Marker followed by a short last page of 1 with NO Marker, each global cluster appearing exactly once across the pages and the paged and unpaged listings agreeing. All 21 CreateGlobalCluster calls answer HTTP 200 and all 21 reach Status `available`.
Emulator: the 5-per-account CreateGlobalCluster cap that previously aborted this scenario is gone (the 21 creates are accepted and all 21 are observed `available`), but the check never gets past the FIRST page of the MaxRecords=20 walk: the first page comes back with a Marker and the run budget is already under 60 s when it is about to be followed, so the walk aborts with "listing still paging after 1 pages" and the whole pagination contract above stays unverified. Nothing in the sequence is refused — every call answers 2xx — so the divergence is that serving this scenario costs the emulator essentially the entire scenario budget. Hypothesis: the cost is in the 21 sequential CreateGlobalCluster calls plus the repeated full DescribeGlobalClusters status polling that the availability wait performs, i.e. per-call latency or a convergence delay before a global cluster reports `available`, not in the Marker codec itself (crate::state::paginate places the Marker in report order and resumes beyond it, which is the correct shape).
Why: a client that provisions tens of global clusters and pages them cannot complete the walk in any bounded time against this emulator; any consumer that enumerates global clusters (inventory, reconciliation, teardown) hangs or times out instead of finishing, and the second page of this listing is never observed at all, so pages-of-MaxRecords/short-last-page/each-row-once is unproven.
Fix: the Neptune/amazonrdsv19 global-cluster state and the CreateGlobalCluster + DescribeGlobalClusters handlers — make creating and settling a global cluster to `available` and serving a page of the listing cheap enough that a 21-cluster paged enumeration completes well inside a scenario budget, rather than consuming it. Note that this check was listed in the trace_ids of the RESOLVED issue 20261229T121328Z-neptune-5-net-new-causes-reserved-aws-tag.md (Cause 5, the hard 5-per-account quota): that cap is indeed gone, but the check still does not pass, and this is the next, distinct cause behind it.
Traces: neptune.describe-global-clusters-pages-of-twenty-cover-every-global-cluster-once.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 35/47 passed, bootstrap_signal false (the emulator was serving). Service `neptune`: 13/21 passed, 8 failed; five of those eight are marked OWNED by 20261204T213903Z-neptune-createdbcluster-discards-the-requested-port-the-cluster.md and are not re-filed here. The three below are the surviving, unowned failures — all verdict `mismatch`, all under the `### neptune` heading.

Cause 1 — neptune.create-db-cluster-settings-read-back-member-by-member, at check line 149:
  assert not wrong, f"members read back differently (sent, read): {wrong!r}"
  AssertionError: members read back differently (sent, read): {'Port': (8193, 46569)}
  The check sends CreateDBCluster(Engine='neptune', Port=8193, BackupRetentionPeriod=3, PreferredBackupWindow='07:10-07:40', PreferredMaintenanceWindow='sun:10:15-sun:10:45', DBSubnetGroupName=<sng>, a mixed-case DBClusterIdentifier) and compares every sent member against DescribeDBClusters once Status=='available'. Port is the ONLY member in the diff: expected 8193, served 46569. 46569 is a per-run value and is not part of any requirement; the requirement is DBCluster.Port == CreateDBClusterMessage.Port (else 8182). The same check reported {'Port': (8193, 40319)} against the commit of the resolved issue 20261229T121328Z-neptune-5-net-new-causes-reserved-aws-tag.md, so the served port is freshly generated per call and the behavior is unchanged.

Cause 2 — neptune.describe-db-clusters-page-size-below-twenty-rejected-and-unissued-marker-reads-empty, at check line 124:
  AssertionError: MaxRecords=19 was answered ('InvalidParameterValue', 'Invalid value 19 for MaxRecords. Must be between 20 and 100.')
  Expected exactly ('InvalidParameterValue', 'Invalid value 19 for MaxRecords. Must be between 20 and 100') for DescribeDBClusters(Filters=[{'Name':'db-cluster-id','Values':[<cluster>]}], MaxRecords=19). Status 400 and the code match; the served message differs from AWS's by one trailing '.'. Fixed text: `Invalid value ` + `<n>` + ` for MaxRecords. Must be between 20 and 100`; variable part: `<n>` = the request's MaxRecords (19 in this run). The preceding MaxRecords=20 filtered listing passed (it returned exactly the caller's cluster and carried no Marker), so the divergence is isolated to this message. The assertions after it — an unissued base64 Marker must answer DBClusters == [] with no Marker, and the MaxRecords=20 listing must still return the cluster afterwards — were never reached.

Cause 3 — neptune.describe-global-clusters-pages-of-twenty-cover-every-global-cluster-once, at check line 117 -> line 39:
  paged = _pages(neptune, ctx, _PAGE)
  raise AssertionError(f"listing still paging after {len(pages)} pages")
  AssertionError: listing still paging after 1 pages
  The check creates 21 global clusters (CreateGlobalCluster(Engine='neptune', DeletionProtection=False), distinct identifiers), polls DescribeGlobalClusters until all 21 report Status 'available' — both of which now succeed, so the formerly reported GlobalClusterQuotaExceededFault '(5 per account)' cap is no longer hit — and then walks the listing at MaxRecords=20. The first page returned a Marker (correct for 21 rows) and the walk's guard `if _left(ctx) < 60` fired immediately, i.e. the scenario's remaining budget was already under 60 s at the first page, so the second page was never requested. Consequently sizes==[20, 1] (full pages of MaxRecords with a shorter last page), each identifier appearing exactly once across pages, and agreement between the paged and unpaged listings are all UNVERIFIED rather than passing. No call in the sequence was refused; the only external input is elapsed time, and every call in that sequence is served by the emulator.

Model evidence (smithy_query, model services/service-com-amazonaws-neptune-amazonrdsv19/smithy-model/com-amazonaws-neptune-amazonrdsv19.json):
  CreateDBCluster input Port -> IntegerOptional, doc "The port number on which the instances in the DB cluster accept connections. Default: 8182".
  DescribeDBClusters paginated {inputToken: Marker, outputToken: Marker, items: DBClusters, pageSize: MaxRecords}; MaxRecords -> IntegerOptional, no modeled range.
  DescribeGlobalClusters paginated {inputToken: Marker, outputToken: Marker, items: GlobalClusters, pageSize: MaxRecords}; MaxRecords doc "Default: 100 Constraints: Minimum 20, maximum 100"; CreateGlobalCluster models GlobalClusterQuotaExceededFault with no numeric limit.

Code citations: the Neptune front door serves DescribeGlobalClusters through the shared amazonrdsv19 implementation (services/service-com-amazonaws-neptune-amazonrdsv19/src/ops/describe_global_clusters.rs is still the SCAFFOLDED stub; services/service-com-amazonaws-rds-amazonrdsv19/src/ops/describe_global_clusters.rs lines 220-297 is the implementation that answers, calling crate::state::check_max_records at line 231 and crate::state::paginate at line 291).

Not claimed as requirements: the generated cluster/global-cluster identifiers, ARNs, DbClusterResourceId, ClusterCreateTime, endpoint hosts, request ids, and the specific wrong port number 46569 or the specific MaxRecords value 19.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from the checkout, and replay simparity-behavioral-aws-v1 (bootstrap_signal must be false — the neptune front door answers).

Cause 1 (CreateDBCluster Port):
1. neptune.create_db_subnet_group(DBSubnetGroupName=<sng>, DBSubnetGroupDescription=..., SubnetIds=<subnets>).
2. neptune.create_db_cluster(DBClusterIdentifier=<MixedCaseId>, Engine='neptune', Port=8193, BackupRetentionPeriod=3, PreferredBackupWindow='07:10-07:40', PreferredMaintenanceWindow='sun:10:15-sun:10:45', DBSubnetGroupName=<sng>, DeletionProtection=False).
3. Assert the response's DBCluster.Port == 8193, then poll describe_db_clusters(DBClusterIdentifier=<id>) until Status=='available' and assert DBClusters[0]['Port'] == 8193. It currently returns an unrelated high port (46569 in this run).
4. Create a second cluster in the same boot with Port=8183 and a third with no Port at all: the three must report 8193, 8183 and 8182 respectively, not three freshly generated numbers.
5. Re-replay neptune.create-db-cluster-settings-read-back-member-by-member.

Cause 2 (DescribeDBClusters MaxRecords message):
6. With the cluster above available, call neptune.describe_db_clusters(Filters=[{'Name':'db-cluster-id','Values':[<id>]}], MaxRecords=19) and compare the refusal byte-for-byte with ('InvalidParameterValue', 'Invalid value 19 for MaxRecords. Must be between 20 and 100') — the emulator appends a trailing '.'.
7. Confirm the opposite wording still holds for DescribeDBClusterSnapshots (resolved issue 20261229T121328Z-neptune-5-net-new-causes-reserved-aws-tag.md Cause 4 records AWS emitting the terminating period there), so the two messages must not be driven from one shared string.
8. Then confirm the assertions the check never reached: describe_db_clusters(Filters=<same>, Marker=base64('sim2real-unissued-page')) must answer DBClusters == [] with no Marker, and a following MaxRecords=20 call must still return the cluster.
9. Re-replay neptune.describe-db-clusters-page-size-below-twenty-rejected-and-unissued-marker-reads-empty.

Cause 3 (DescribeGlobalClusters page walk):
10. Call neptune.create_global_cluster(GlobalClusterIdentifier=<base>-NN, Engine='neptune', DeletionProtection=False) 21 times with distinct identifiers — all 21 must answer 200 (they now do).
11. Poll describe_global_clusters() until all 21 report Status 'available', timing both step 10 and this poll: together they must not consume a scenario-sized budget.
12. Walk neptune.describe_global_clusters(MaxRecords=20) following Marker to exhaustion: expect page sizes [20, 1], the last page carrying no Marker, and each of the 21 identifiers appearing exactly once; then walk it with no MaxRecords and assert the unpaged listing contains each of the 21 exactly once and agrees with the paged one. Today the walk aborts after page 1 because the budget is already spent.
13. Re-replay neptune.describe-global-clusters-pages-of-twenty-cover-every-global-cluster-once.
