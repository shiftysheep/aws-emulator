Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.cluster-parameter-group-listing-rejects-out-of-range-page-size rds.describe-engine-default-cluster-parameters rds.describe-engine-default-parameters rds.describe-engine-versions-mysql rds.describe-events-contract rds.cluster-rename-moves-endpoint-and-arn-keeps-resource-id rds.cluster-iam-auth-enabled-live-keeps-open-session-serving rds.rename-db-instance-moves-identifier-and-endpoint-keeps-resource rds.cluster-port-change-restarts-the-writer-and-moves-its-endpoint rds.cluster-minor-engine-upgrade-moves-every-instance rds.cluster-deferred-iam-auth-change-listed-pending-until-applied rds.cluster-dual-network-type-refused-until-subnets-carry-ipv6 rds.scaling-configuration-on-provisioned-cluster-rejected rds.cluster-group-add-cluster-below-minimum-version-rejected rds.cluster-leaves-cluster-group-and-stays-standalone rds.delete-member-cluster-rejected-until-removed-from-group
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.cluster-parameter-group-listing-rejects-out-of-range-page-size|run#11|AssertionError|assert got == (
Issue-Key: rds.describe-engine-default-cluster-parameters|run#9|AssertionError|assert err.get("Message") == "Invalid value 5 for MaxRecords. Must be between 20 and 100", (
Issue-Key: rds.describe-engine-default-parameters|run#9|AssertionError|assert err.get("Message") == "Invalid value 1000 for MaxRecords. Must be between 20 and 100", (
Issue-Key: rds.describe-engine-versions-mysql|run#19|AssertionError|assert err.get("Message") == "Invalid value 1000 for MaxRecords. Must be between 20 and 100", (
Issue-Key: rds.describe-events-contract|run#9|AssertionError|assert err.get("Message") == "Invalid value 5 for MaxRecords. Must be between 20 and 100", (
Issue-Key: rds.cluster-rename-moves-endpoint-and-arn-keeps-resource-id|run#19|AssertionError|assert old_host.split(".", 1)[0] == old, f"writer endpoint does not lead with the identifier: {old_host!r}"
Issue-Key: rds.cluster-iam-auth-enabled-live-keeps-open-session-serving|token#32|ValueError|return rds.generate_db_auth_token(DBHostname=address, Port=port, DBUsername=_TOKEN_USER, Region=ctx.region)
Issue-Key: rds.rename-db-instance-moves-identifier-and-endpoint-keeps-resource|run#14|AssertionError|assert old_address.split(".")[0] == old_id, (
Issue-Key: rds.cluster-port-change-restarts-the-writer-and-moves-its-endpoint|run#22|AssertionError|assert up["Endpoint"]["Port"] == _OLD_PORT, f"writer port before the change: {up['Endpoint']!r}"
Issue-Key: rds.cluster-minor-engine-upgrade-moves-every-instance|run#20|AssertionError|assert first["EngineVersion"] == older, (
Issue-Key: rds.cluster-deferred-iam-auth-change-listed-pending-until-applied|run#16|AssertionError|assert answer.get("PendingModifiedValues") == {"IAMDatabaseAuthenticationEnabled": True}, (
Issue-Key: rds.cluster-dual-network-type-refused-until-subnets-carry-ipv6|_refusal#21|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Key: rds.scaling-configuration-on-provisioned-cluster-rejected|_refusal#13|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: rds.cluster-group-add-cluster-below-minimum-version-rejected|_refusal#22|AssertionError|raise AssertionError(f"the call was accepted, but a refusal was expected: {answer!r}")
Issue-Key: rds.cluster-leaves-cluster-group-and-stays-standalone|run#45|AssertionError|assert again == (
Issue-Key: rds.delete-member-cluster-rejected-until-removed-from-group|run#30|AssertionError|assert refused == (
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: f4940c32886d758e921d6233495eb405705331a1

# rds: 10 causes — cluster-group membership refusals missing/misworded, deferred ModifyDBCluster loses PendingModifiedValues, DUAL/ScalingConfiguration accepted, endpoints published as loopback host:port, MaxRecords refusal trailing period

> _Note: this issue was identified against the code base at commit `f4940c32886d758e921d6233495eb405705331a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Resolution: causes 1, 4, 5, 6, 7, 8, 9 and 10 are fixed. Causes 2 and 3 — the endpoint HOST a
> served engine publishes, and the PORT its members publish — are NOT fixed: they are gated on a
> core change (`vendor/server/src/listeners.rs` lets no service request the port a resource's
> listener is bound on, and the core answers no name service, so a minted DNS name reaches nothing a
> client can dial), so they are re-filed as
> `issues/things-that-do-not-work/20261230T080000Z-rds-a-served-engines-published-endpoint-is-the-core-listeners-address-and-port.md`
> rather than recorded as working, and their four behavioural `Issue-Key`s moved with them._

## Operation
ModifyDBCluster

## Description
Ten distinct root causes in the rds control plane, all grounded in failing behavioral checks of this suite. This bundle carries TEN causes (Cause 1 of 10 .. Cause 10 of 10); all ten must be closed before the issue is submitted, and each names its own failing check ids.

Cause 1 of 10: the MaxRecords range refusal message ends with a full stop AWS does not emit.
AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) DescribeEventsMessage.MaxRecords documents "Constraints: Minimum 20, maximum 100."; the message AWS emits for an out-of-range page size is exactly 'Invalid value <value> for MaxRecords. Must be between <min> and <max>' (recorded behavior only for the wording). Fixed text: 'Invalid value ', ' for MaxRecords. Must be between ', ' and ' — and NO terminating period. Variable parts: <value> is the rejected MaxRecords from the request, <min>/<max> are the operation's page-size bounds (20 and 100 for these reads). Code InvalidParameterValue, HTTP 400, Error.Type Sender.
Emulator: same status, same code, but Message 'Invalid value 5 for MaxRecords. Must be between 20 and 100.' / '... 19 ... 100.' / '... 1000 ... 100.' — one extra '.' appended by the shared formatter. Reproduced on DescribeDBClusterParameters, DescribeEngineDefaultClusterParameters, DescribeEngineDefaultParameters, DescribeDBEngineVersions and DescribeEvents.
Why: a client that matches the refusal sentence (test oracle, log scrape, error-to-user mapping) against AWS's text does not match.
Fix: the shared MaxRecords range-validation message formatter in the rds crate's request-validation layer. NOTE: open issue 20261230T002424Z-rds-maxrecords-range-refusal-appends-a-trailing-period.md reports this same formatter from the WIRE corpus, but its replay keys do not carry these behavioral checks and do not carry DescribeDBClusterParameters or DescribeEvents; this cause binds those.
Traces: rds.cluster-parameter-group-listing-rejects-out-of-range-page-size, rds.describe-engine-default-cluster-parameters, rds.describe-engine-default-parameters, rds.describe-engine-versions-mysql, rds.describe-events-contract.

Cause 2 of 10: published endpoints are the emulator's loopback listener, and the cluster endpoint splices a port into the host.
AWS: Smithy DBCluster.Endpoint is documented as 'The connection endpoint for the primary instance of the DB cluster' — a DNS NAME only; the port is carried separately (DBCluster.Port, Endpoint.Port). An Aurora writer endpoint has the form <cluster-identifier>.cluster-<hash>.<region>.rds.amazonaws.com and a DB instance endpoint <instance-identifier>.<hash>.<region>.rds.amazonaws.com, i.e. its FIRST DNS label is the resource's identifier, and a rename moves that label to the new identifier while the suffix stays.
Emulator: DBCluster.Endpoint/ReaderEndpoint are strings of the form '127.0.0.1:33659' / '127.0.0.1:35959' (loopback address with a port spliced in), and DBInstance Endpoint.Address is '127.0.0.1'. The spliced port additionally breaks client-side IAM auth: botocore's URL parse of the endpoint raises ValueError: Port could not be cast to integer value as '40653:5432' when generating a DB auth token.
Why: no client can derive the resource from its endpoint, rename is unobservable, and generate_db_auth_token crashes outright instead of producing a token.
Fix: the cluster/instance endpoint publication — endpoint minting in the rds state plus the DBCluster/DBInstance serializers. Related open issues that do NOT carry these checks: 20261221T111018Z-rds-db-instance-endpoint-address-and-endpoint-port.md, 20261224T061500Z-rds-2-causes-the-db-instance-endpoint-is-one-loopback-address.md, 20261217T020504Z-ec2-rds-6-net-new-causes-clone-group.md.
Traces: rds.cluster-rename-moves-endpoint-and-arn-keeps-resource-id, rds.cluster-iam-auth-enabled-live-keeps-open-session-serving, rds.rename-db-instance-moves-identifier-and-endpoint-keeps-resource.

Cause 3 of 10: a cluster member's Endpoint.Port is an ephemeral listener port, not the cluster's Port.
AWS: CreateDBCluster/ModifyDBCluster Port (IntegerOptional) sets the port the cluster and every member instance listens on; DescribeDBInstances reports Endpoint.Port equal to the cluster's Port, and a ModifyDBCluster Port change moves both.
Emulator: with the cluster created on an explicit Port, the writer reports Endpoint {'Address': '127.0.0.1', 'Port': 45529} — an ephemeral port unrelated to the requested one — so the check cannot even reach the port-change step.
Why: a client connects to the wrong port; the requested port is silently discarded.
Fix: port publication for cluster member instances in the CreateDBInstance/DescribeDBInstances path (endpoint derivation from cluster state).
Traces: rds.cluster-port-change-restarts-the-writer-and-moves-its-endpoint.

Cause 4 of 10: a DB instance created into an Aurora cluster does not inherit the cluster's EngineVersion.
AWS: an Aurora instance has no EngineVersion of its own — CreateDBInstance with DBClusterIdentifier takes the cluster's version, and DescribeDBInstances reports that version (here the cluster was created at the older of two minor versions).
Emulator: the member instance reports the engine's latest default version ('17.9') while its cluster is at the requested older version ('17.7').
Why: version-pinned clients read a version the cluster is not running, and no minor-version upgrade can be observed moving the instance.
Fix: the CreateDBInstance handler's Aurora branch — inherit EngineVersion from the cluster record rather than defaulting.
Traces: rds.cluster-minor-engine-upgrade-moves-every-instance.

Cause 5 of 10: a deferred ModifyDBCluster reports no PendingModifiedValues.
AWS: Smithy ModifyDBCluster takes ApplyImmediately (Boolean) and EnableIAMDatabaseAuthentication (BooleanOptional); with ApplyImmediately false the change is held for the maintenance window and DescribeDBClusters reports PendingModifiedValues carrying {"IAMDatabaseAuthenticationEnabled": true} until it is applied.
Emulator: PendingModifiedValues is absent from the DBCluster envelope (answered None), so the deferred change is invisible.
Why: a client cannot tell that a requested change is queued (or distinguish 'already applied' from 'pending'), and drift-detecting tooling re-issues the modification.
Fix: ModifyDBCluster's deferred-change state plus the DBCluster response serializer (PendingModifiedValues).
Traces: rds.cluster-deferred-iam-auth-change-listed-pending-until-applied.

Cause 6 of 10: ModifyDBCluster accepts NetworkType=DUAL on an IPv4-only DB subnet group.
AWS: Smithy ModifyDBCluster declares error NetworkTypeNotSupported, errorKind client, httpError 400, awsQueryError code 'NetworkTypeNotSupported'/400. For a subnet group whose SupportedNetworkTypes is ['IPV4'] the refusal message is "The requested DB subnet group <subnet-group> isn't compatible with the modification to DUAL network type. The supported network types for the DB subnet group are: [IPV4]." Fixed text: "The requested DB subnet group ", " isn't compatible with the modification to ", " network type. The supported network types for the DB subnet group are: "; variable parts: the cluster's DB subnet group name, the requested network type, and the subnet group's SupportedNetworkTypes list from state.
Emulator: answers 200 with the whole DBCluster echoed back (Status 'available'), so the modification is accepted.
Why: a client gets a cluster it believes is dual-stack while its subnets carry no IPv6, and the refusal path AWS guarantees is unreachable.
Fix: ModifyDBCluster's request validation — compare the requested NetworkType against the subnet group's supported types before mutating state.
Traces: rds.cluster-dual-network-type-refused-until-subnets-carry-ipv6.

Cause 7 of 10: ModifyDBCluster accepts ScalingConfiguration on a provisioned cluster.
AWS: ScalingConfiguration is the Aurora Serverless v1 capacity range; on a cluster whose EngineMode is 'provisioned' the call is refused HTTP 400 with Code InvalidParameterCombination and Message "You can only specify scaling configuration for an Aurora Serverless v1 cluster." (the sentence is entirely fixed text), and the cluster keeps no ScalingConfigurationInfo.
Emulator: answers 200 and the cluster afterwards reports a ScalingConfigurationInfo member.
Why: a serverless-only setting is silently stored on a provisioned cluster, so reads of that cluster advertise a capacity range AWS would never report.
Fix: ModifyDBCluster's request validation (EngineMode guard) in the rds crate.
Traces: rds.scaling-configuration-on-provisioned-cluster-rejected.

Cause 8 of 10: AddDBClusterToDBClusterGroup accepts a cluster below the group's minimum engine version.
AWS: the add is refused HTTP 400 with Code InvalidParameterValue and Message "Aurora can't add the DB cluster to the cluster group because engine version <cluster-engine-version> isn't supported. Upgrade to engine version Aurora MySQL version <group-engine-version> or higher." Fixed text: "Aurora can't add the DB cluster to the cluster group because engine version ", " isn't supported. Upgrade to engine version Aurora MySQL version ", " or higher."; variable parts: the candidate cluster's EngineVersion from state and the group's minimum version. The group's member list is unchanged.
Emulator: answers HTTP 200 with an empty body (content-length 295, no Error element) and joins the below-minimum cluster.
Why: a cluster that cannot be upgraded in the group's wave becomes a member, so the group's upgrade contract is broken and the documented refusal never fires.
Fix: AddDBClusterToDBClusterGroup's validation in the rds crate (engine-version floor check before the membership mutation).
Traces: rds.cluster-group-add-cluster-below-minimum-version-rejected.

Cause 9 of 10: RemoveDBClusterFromDBClusterGroup's not-a-member refusal uses the wrong error class and an emulator-authored sentence.
AWS: Smithy declares InvalidDBClusterStateFault (client, httpError 400, awsQueryError code 'InvalidDBClusterStateFault'/400). Removing a cluster that is not a member of the named group is refused with that class and Message "RDS can't remove the DB cluster from the cluster group because the DB cluster isn't a member of the specified cluster group. Verify that the cluster group identifier is correct." — entirely fixed text, interpolating neither identifier.
Emulator: answers Code 'InvalidParameterValue' with 'Cluster <cluster-identifier> is not found in cluster group <group-identifier>' — the wrong class, and a sentence that injects two identifiers AWS's wording does not carry.
Why: a client that keys retry/idempotent-cleanup behavior off the error class sees a parameter error where AWS reports a state error, and the sentence cannot be matched.
Fix: the RemoveDBClusterFromDBClusterGroup refusal path in the rds crate (class and message).
Traces: rds.cluster-leaves-cluster-group-and-stays-standalone.

Cause 10 of 10: DeleteDBCluster's member refusal message is emulator-authored.
AWS: the delete of a cluster that is still a group member is refused with InvalidDBClusterStateFault (client, httpError 400, awsQueryError 'InvalidDBClusterStateFault'/400) and Message "DB cluster <db-cluster-resource-id> is a member of DB cluster group <cluster-group-identifier>. Remove it with RemoveDBClusterFromDBClusterGroup before deleting it." Fixed text: "DB cluster ", " is a member of DB cluster group ", ". Remove it with RemoveDBClusterFromDBClusterGroup before deleting it."; variable parts: the cluster's DbClusterResourceId (NOT its identifier) and the group identifier, both from state.
Emulator: the class and status are right but the Message is "Cluster can't be deleted. It's still a member of a DB cluster group." — a locally composed sentence naming neither resource.
Why: the refusal does not tell the client WHICH group blocks the delete, and matching on AWS's wording fails.
Fix: the DeleteDBCluster handler's member guard message in the rds crate.
Traces: rds.delete-member-cluster-rejected-until-removed-from-group.

## Evidence
Behavioral suite replay against the emulator built from this checkout (783/887 passed). Each cause below quotes the failing check's own assertion output.

Cause 1 — expected Message 'Invalid value 5 for MaxRecords. Must be between 20 and 100', got {'Type': 'Sender', 'Code': 'InvalidParameterValue', 'Message': 'Invalid value 5 for MaxRecords. Must be between 20 and 100.'} (describe-engine-default-cluster-parameters, describe-events-contract); same with value 1000 (describe-engine-default-parameters, describe-engine-versions-mysql) and with value 19 (cluster-parameter-group-listing-rejects-out-of-range-page-size: "MaxRecords=19 gave ('InvalidParameterValue', 'Invalid value 19 for MaxRecords. Must be between 20 and 100.')").

Cause 2 — "AssertionError: writer endpoint does not lead with the identifier: '127.0.0.1:33659'" (cluster-rename); "AssertionError: the endpoint's first label is '127', not the instance name" (rename-db-instance); "ValueError: Port could not be cast to integer value as '40653:5432'" raised inside botocore auth._host_from_url (cluster-iam-auth-enabled-live). A DescribeDBClusters body from the same run shows 'Endpoint': '127.0.0.1:42353', 'ReaderEndpoint': '127.0.0.1:35959'.

Cause 3 — "AssertionError: writer port before the change: {'Address': '127.0.0.1', 'Port': 45529, 'HostedZoneId': 'Z1PVIF0B656C1W'}" where the cluster was created with an explicit Port.

Cause 4 — "AssertionError: the instance should start at 17.7: '17.9'".

Cause 5 — "AssertionError: the deferred modification answered PendingModifiedValues=None".

Cause 6 — "AssertionError: expected a refusal, the call succeeded: {'DBCluster': {... 'Status': 'available', 'Engine': 'aurora-postgresql' ...}}" for modify_db_cluster(NetworkType='DUAL', ApplyImmediately=True) against a subnet group whose SupportedNetworkTypes is ['IPV4']; expected ('NetworkTypeNotSupported', "The requested DB subnet group <group> isn't compatible with the modification to DUAL network type. The supported network types for the DB subnet group are: [IPV4].").

Cause 7 — "AssertionError: expected the call to be refused, but it succeeded: {'DBCluster': {... 'EngineMode': 'provisioned', 'ScalingConfigurationInfo': ...}}"; expected ('InvalidParameterCombination', 'You can only specify scaling configuration for an Aurora Serverless v1 cluster.').

Cause 8 — "AssertionError: the call was accepted, but a refusal was expected: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'text/xml', 'content-length': '295'}}}".

Cause 9 — "AssertionError: repeated removal answered ('InvalidParameterValue', 'Cluster <cluster-id> is not found in cluster group <group-id>')"; expected ('InvalidDBClusterStateFault', "RDS can't remove the DB cluster from the cluster group because the DB cluster isn't a member of the specified cluster group. Verify that the cluster group identifier is correct.").

Cause 10 — "AssertionError: deleting a member cluster answered ('InvalidDBClusterStateFault', \"Cluster can't be deleted. It's still a member of a DB cluster group.\")"; expected message 'DB cluster <resource-id> is a member of DB cluster group <group>. Remove it with RemoveDBClusterFromDBClusterGroup before deleting it.'

## Steps to Reproduce
1. git_clone this repo and boot the emulator from the checkout.
2. Replay the behavioral suite (run_behavioral_suite), or replay the individual checks listed in trace_ids.
3. Cause 1: call DescribeEvents / DescribeEngineDefaultParameters / DescribeEngineDefaultClusterParameters / DescribeDBEngineVersions / DescribeDBClusterParameters with MaxRecords outside 20..100 and read Error.Message in the 400 body — it ends with '.'.
4. Cause 2: create an Aurora cluster and a DB instance; read DBCluster.Endpoint (a '127.0.0.1:<port>' string) and DBInstance.Endpoint.Address ('127.0.0.1'); then call botocore's generate_db_auth_token against the cluster endpoint and observe the ValueError.
5. Cause 3: CreateDBCluster with an explicit Port, add a writer, and read the writer's Endpoint.Port.
6. Cause 4: CreateDBCluster at an older minor EngineVersion, CreateDBInstance into it, and read the instance's EngineVersion.
7. Cause 5: ModifyDBCluster(EnableIAMDatabaseAuthentication=True, ApplyImmediately=False) then DescribeDBClusters and read PendingModifiedValues.
8. Cause 6: create a DB subnet group over IPv4-only subnets, create a cluster on it, then ModifyDBCluster(NetworkType='DUAL', ApplyImmediately=True) — observe 200 instead of 400 NetworkTypeNotSupported.
9. Cause 7: ModifyDBCluster(ScalingConfiguration={...}) on a provisioned cluster — observe 200 instead of 400 InvalidParameterCombination.
10. Cause 8: CreateDBClusterGroup at the group version, create a cluster at a lower engine version, and AddDBClusterToDBClusterGroup — observe 200 and the join.
11. Cause 9: RemoveDBClusterFromDBClusterGroup twice; compare the second refusal's Code and Message.
12. Cause 10: add a cluster to a group, then DeleteDBCluster(SkipFinalSnapshot=True) on it and compare Error.Message.
