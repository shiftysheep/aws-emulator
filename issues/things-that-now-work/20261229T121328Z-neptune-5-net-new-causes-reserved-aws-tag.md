Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: neptune.aws-prefixed-tag-key-rejected-on-create-and-add neptune.cluster-parameter-group-create-members-read-back-and-case-folded-name-taken neptune.create-db-cluster-settings-read-back-member-by-member neptune.describe-db-cluster-snapshots-page-size-below-twenty-and-unissued-marker-rejected neptune.describe-global-clusters-pages-of-twenty-cover-every-global-cluster-once
Issue-Shape-Id: com.amazonaws.neptune#AmazonRDSv19
Issue-Key: neptune.aws-prefixed-tag-key-rejected-on-create-and-add|_refusal#6|AssertionError|raise AssertionError(f"expected a refusal, the call returned {result!r}")
Issue-Key: neptune.cluster-parameter-group-create-members-read-back-and-case-folded-name-taken|run#27|AssertionError|assert gone == gone_want, f"describe after the delete gave {gone!r}, expected {gone_want!r}"
Issue-Key: neptune.create-db-cluster-settings-read-back-member-by-member|run#22|AssertionError|assert not wrong, f"members read back differently (sent, read): {wrong!r}"
Issue-Key: neptune.describe-db-cluster-snapshots-page-size-below-twenty-and-unissued-marker-rejected|run#20|AssertionError|assert small == (
Issue-Key: neptune|CreateGlobalCluster|GlobalClusterQuotaExceededFault
Issue-Finder-Service: com.amazonaws.neptune#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.neptune#AmazonRDSv19
Issue-Commit: 7e776a8faba9a4e477da2d5f2a95e6d7cccd2844

# neptune: 5 net-new causes — reserved aws: tag prefix accepted, not-found message not case-folded, CreateDBCluster Port discarded, MaxRecords refusal text truncated, CreateGlobalCluster capped at 5 per account

> _Note: this issue was identified against the code base at commit `7e776a8faba9a4e477da2d5f2a95e6d7cccd2844`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBClusterParameterGroup

## Description
Five independent net-new causes in the Neptune front door. Each must be closed before this issue is submitted.

Cause 1 of 5: the reserved `aws:` tag-key prefix is not enforced on CreateDBClusterParameterGroup or AddTagsToResource.
AWS: a tag key beginning with the reserved prefix `aws:` is refused for the whole request with HTTP 400, code InvalidParameterValue and the message `Tag keys cannot start with the reserved prefix "aws:".` (fixed text, no variable part) — on CreateDBClusterParameterGroup the group is NOT created (a following DescribeDBClusterParameterGroups answers DBParameterGroupNotFound `DBClusterParameterGroup not found: <name>`), and on AddTagsToResource no tag in the batch is applied even when the batch also holds a legal key. The unreserved neighbour key `aws-note` is accepted. Smithy: CreateDBClusterParameterGroup takes Tags (TagList) and models only DBParameterGroupAlreadyExists/DBParameterGroupQuotaExceeded, so the reserved-prefix rule and its message are recorded behavior only.
Emulator: CreateDBClusterParameterGroup with Tags=[{sim2real},{"aws:note","x"}] returns HTTP 200 and creates the group (response carries DBClusterParameterGroupName/DBParameterGroupFamily/Description/DBClusterParameterGroupArn), so the reserved key is silently taken; the AddTagsToResource half of the rule is never reached.
Why: a client gets a resource it believes was rejected, tagged in the AWS-reserved namespace; code that relies on the all-or-nothing refusal to keep reserved keys out of its inventory sees them appear, and the refusal path it handles never fires.
Fix: tag-key validation shared by the Neptune CreateDBClusterParameterGroup and AddTagsToResource handlers — reject the whole request before any state is written when any key starts with `aws:`.
Traces: neptune.aws-prefixed-tag-key-rejected-on-create-and-add.

Cause 2 of 5: the DBParameterGroupNotFound message echoes the identifier exactly as sent instead of the stored, case-folded name.
AWS: a DB cluster parameter group name is stored lower-cased, and every read of it answers in the stored (lower-case) form — including the refusal: DescribeDBClusterParameterGroups for a deleted group answers code DBParameterGroupNotFound with the message `DBClusterParameterGroup not found: <stored-lower-case-name>`, where the fixed text is `DBClusterParameterGroup not found: ` and the variable part is the name as STORED, not as sent. Recorded behavior only (the model declares no pattern or case rule).
Emulator: the group is case-folded for storage, but the refusal interpolates the raw request value — DescribeDBClusterParameterGroups(DBClusterParameterGroupName="SIM2REAL-nptcpg-<suffix>") after the delete answered ('DBParameterGroupNotFound', 'DBClusterParameterGroup not found: SIM2REAL-nptcpg-<suffix>') where AWS answers 'DBClusterParameterGroup not found: sim2real-nptcpg-<suffix>'.
Why: the emulator reports two different names for one group depending on how a caller spelled it, so a client that correlates the name out of the error message with the name it reads from Describe/Create gets a mismatch, and case-insensitive-identity tests cannot confirm the folding.
Fix: the not-found error construction in the Neptune DescribeDBClusterParameterGroups handler — format the message from the canonical (folded) lookup key, not the request string.
Traces: neptune.cluster-parameter-group-create-members-read-back-and-case-folded-name-taken (assertion at check line 114).

Cause 3 of 5: CreateDBCluster discards the requested Port, so DescribeDBClusters reads back a different port.
AWS: every member CreateDBCluster is given reads back unchanged from DescribeDBClusters once the cluster is available, Port included: a cluster created with Port=8193 reports Port 8193 (absent Port, the Neptune engine default 8182).
Emulator: the cluster reports Port 40319 — an ephemeral port unrelated to the request — while every other member (Engine, EngineVersion, parameter group, subnet group, windows, CopyTagsToSnapshot, DeletionProtection, StorageEncrypted, IAMDatabaseAuthenticationEnabled, NetworkType) reads back correctly.
Why: a client that connects on the port it asked for cannot reach the cluster, and any template or script that pins a non-default Neptune port is silently rewritten.
Fix: the CreateDBCluster handler's cluster state — persist the requested Port (default 8182) instead of the emulator's listener port.
Note: the open issue 20261204T213903Z-neptune-createdbcluster-discards-the-requested-port-the-cluster.md names the same cause but does not carry this check's replay key (see also 20261116T010226Z-neptune-dbcluster-projection-publishes-the-emulator-s-listener.md); this check must be re-replayed with the rest of this bundle.
Traces: neptune.create-db-cluster-settings-read-back-member-by-member (members read back differently (sent, read): {'Port': (8193, 40319)}).

Cause 4 of 5: the MaxRecords range refusal message is missing its final period.
AWS: DescribeDBClusterSnapshots with MaxRecords below the minimum is refused with code InvalidParameterValue and the message `Invalid value <n> for MaxRecords. Must be between 20 and 100.` — fixed text with the sentence-ending period, and `<n>` taken from the request. Smithy: DescribeDBClusterSnapshots.MaxRecords is an IntegerOptional page size with no modeled range, so the 20..100 bound and its message are recorded behavior only.
Emulator: answers InvalidParameterValue `Invalid value 19 for MaxRecords. Must be between 20 and 100` — the terminating period is absent.
Why: a client matching the documented refusal text exactly (a common way to distinguish a paging-argument error from other InvalidParameterValue causes) does not match, and the whole MaxRecords/Marker refusal contract for this listing is reported as diverging. Because the check stops here, the sibling refusal for an unissued Marker (`Invalid marker: <decoded-marker>. Please use the marker returned from the prior request or omit the marker parameter.`) is left unverified.
Fix: the paging-argument validation for the Neptune Describe* handlers — the MaxRecords range message.
Traces: neptune.describe-db-cluster-snapshots-page-size-below-twenty-and-unissued-marker-rejected (assertion at check line 175).

Cause 5 of 5: CreateGlobalCluster enforces a hard 5-per-account cap, refusing creates AWS accepts.
AWS: an account can hold far more Neptune global clusters than five — the recording creates 21 in one region, each CreateGlobalCluster returning HTTP 200, and then pages DescribeGlobalClusters at MaxRecords=20 over them. Smithy models GlobalClusterQuotaExceededFault (`The number of global database clusters for this account is already at the maximum allowed.`) but no numeric limit; the limit is an account quota, not a fixed 5.
Emulator: the create beyond the fifth global cluster is refused with GlobalClusterQuotaExceededFault `the request would exceed the allowed number of global database clusters (5 per account)`, aborting the check before any listing is made.
Why: a client that provisions more than five global clusters — or any test that needs enough rows to force a second page of DescribeGlobalClusters — is blocked by a quota real AWS does not impose at that level, and the pagination contract of DescribeGlobalClusters (full pages of MaxRecords, a shorter last page, every cluster listed exactly once, paged and unpaged listings agreeing) cannot be exercised at all.
Fix: the CreateGlobalCluster handler's quota check in the Neptune global-cluster state — raise/remove the hard-coded 5-per-account cap.
Traces: neptune.describe-global-clusters-pages-of-twenty-cover-every-global-cluster-once.

## Evidence
Cause 1: expected ('InvalidParameterValue', 'Tag keys cannot start with the reserved prefix "aws:".'); actual HTTP 200 — AssertionError: expected a refusal, the call returned {'DBClusterParameterGroup': {'DBClusterParameterGroupName': 'sim2real-nptrsvtag-x-<suffix>', 'DBParameterGroupFamily': 'neptune1.4', 'Description': 'create carrying a reserved tag key', 'DBClusterParameterGroupArn': 'arn:aws:rds:<region>:<account>:cluster-pg:sim2real-nptrsvtag-x-<suffix>'}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}.
Cause 2: expected ('DBParameterGroupNotFound', 'DBClusterParameterGroup not found: sim2real-nptcpg-<suffix>'); actual ('DBParameterGroupNotFound', 'DBClusterParameterGroup not found: SIM2REAL-nptcpg-<suffix>').
Cause 3: expected DescribeDBClusters Port == the Port given to CreateDBCluster (8193); actual 40319 — AssertionError: members read back differently (sent, read): {'Port': (8193, 40319)}.
Cause 4: expected ('InvalidParameterValue', 'Invalid value 19 for MaxRecords. Must be between 20 and 100.'); actual ('InvalidParameterValue', 'Invalid value 19 for MaxRecords. Must be between 20 and 100') — no trailing period.
Cause 5: expected 21 successful CreateGlobalCluster calls; actual botocore.errorfactory.GlobalClusterQuotaExceededFault: An error occurred (GlobalClusterQuotaExceededFault) when calling the CreateGlobalCluster operation: the request would exceed the allowed number of global database clusters (5 per account).

## Steps to Reproduce
Cause 1: neptune CreateDBClusterParameterGroup(DBClusterParameterGroupName=<name>, DBParameterGroupFamily='neptune1.4', Description=..., Tags=[{'Key':'sim2real',...},{'Key':'aws:note','Value':'x'}]) — observe HTTP 200 and the group existing, instead of InvalidParameterValue; then AddTagsToResource with [{'batch-ok':'1'},{'aws:note':'2'}] on an existing group.
Cause 2: CreateDBClusterParameterGroup with a MIXED-CASE name, DeleteDBClusterParameterGroup with the lower-case name, then DescribeDBClusterParameterGroups with the mixed-case name — the not-found message echoes the mixed-case spelling.
Cause 3: CreateDBCluster(Engine='neptune', Port=8193, ...), wait for Status 'available', DescribeDBClusters — Port reads back as an ephemeral port.
Cause 4: DescribeDBClusterSnapshots(MaxRecords=19, DBClusterIdentifier=<cluster>, SnapshotType='manual') — compare the message to 'Invalid value 19 for MaxRecords. Must be between 20 and 100.'.
Cause 5: call CreateGlobalCluster(Engine='neptune') 21 times with distinct identifiers — the sixth is refused with GlobalClusterQuotaExceededFault.
Replay all five checks listed in trace_ids.
