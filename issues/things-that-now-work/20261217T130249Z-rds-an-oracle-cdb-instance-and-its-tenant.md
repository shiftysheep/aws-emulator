Issue-Source: trace-sweep-divergence
Issue-Trace: rds-cdb-tenant-database-rename-and-delete
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-cdb-tenant-database-rename-and-delete
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeTenantDatabases|2xx->2xx|$.DescribeTenantDatabasesResponse.DescribeTenantDatabasesResult.TenantDatabases.TenantDatabase.TenantDatabaseARN
Issue-Key: rds|CreateTenantDatabase|2xx->2xx|$.CreateTenantDatabaseResponse.CreateTenantDatabaseResult.TenantDatabase.TenantDatabaseARN
Issue-Key: rds|DescribeDBInstances|2xx->2xx|$.DescribeDBInstancesResponse.DescribeDBInstancesResult.DBInstances.DBInstance.Endpoint.Address
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 24b785de9dc0cb5269cf653433b606e95f9a178d

# rds: an Oracle CDB instance and its tenant databases publish a derived TenantDatabaseARN and an unreachable Endpoint.Address (3 causes)

> _Note: this issue was identified against the code base at commit `24b785de9dc0cb5269cf653433b606e95f9a178d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTenantDatabases

## Description
Three net-new causes, all on the Oracle container-database (CDB) / multi-tenant path of this front door and all reached from fixture `rds-cdb-tenant-database-rename-and-delete`. Causes 1 and 2 are the SAME projection seen through two envelopes (`TenantDatabaseRecord::to_wire`, which both the create and the describe answer with); cause 3 is the DB INSTANCE projection of the same instance. They are bundled because the one fixture exercises all three and a fixer re-replays the one fixture to confirm, but they are THREE causes and all three must be closed.

Cause 1 of 3: DescribeTenantDatabases reports a TenantDatabaseARN that is not the recorded ARN (fixture rds-cdb-tenant-database-rename-and-delete, step task#8).
  AWS: recorded behavior only. The Smithy model constrains nothing about this member — `TenantDatabase$TenantDatabaseARN` targets plain `String` with no @pattern/@length, and its whole documentation is "The Amazon Resource Name (ARN) for the tenant database." (Smithy: shape com.amazonaws.rds#TenantDatabase, member TenantDatabaseARN; operation DescribeTenantDatabases -> output TenantDatabasesMessage{Marker, TenantDatabases}, errors DBInstanceNotFoundFault 404). So the requirement here IS the recording: the replayed step carries a recorded ARN for the member that the corpus asserts by SHAPE rather than literally, and the emulator's value is not of that shape. The recorded status is 200 and the emulator also answers 200, so the divergence is purely this member's value.
  Emulator: it DERIVES the ARN from the tenant database's own minted resource id — `TenantDatabaseRecord::arn()` builds `arn:aws:rds:<region>:<account>:tenant-database:<TenantDatabaseResourceId>`, where the resource id is `tdb-<26 minted chars>`. On this replay that produced `arn:aws:rds:us-west-2:000000000000:tenant-database:tdb-CDOTDCQJEE5IKXC08Z2G7FPRXN` against a shaped recorded value the comparator refused to match (replay detail: `$.DescribeTenantDatabasesResponse.DescribeTenantDatabasesResult.TenantDatabases.TenantDatabase.TenantDatabaseARN: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:rds:us-west-2:000000000000:tenant-database:tdb-CDOTDCQJEE5IKXC08Z2G7FPRXN')`). Of that produced string only `arn:aws:rds:` and `:tenant-database:` are fixed text the emulator authors; `us-west-2` comes from the request's credential scope, `000000000000` is the emulator's ambient account id and the `tdb-…` segment is the stored record's minted id — per-run values, never part of the requirement. The TEMPLATE is what diverges, not the quoted instance.
  Hypothesis: AWS does not name a tenant database in its ARN by the tenant database's own minted resource id. The sibling member `TenantDatabaseResourceId` in the SAME envelope was not flagged by the comparator, so the minted `tdb-…` id itself is of the recorded shape while the ARN built out of it is not — which points at the ARN's resource SEGMENT (what identifier follows `:tenant-database:`, most plausibly the DB instance the tenant lives in together with the tenant name, or the instance's `DbiResourceId`) rather than at the id generator. The fixer should read the recorded ARN for this step out of the fixture and mint that form.
  Why: the ARN is the handle a client stores, tags and writes IAM/resource policies against. A client that reads a tenant database's ARN out of a describe and persists it, matches it, or writes a policy against it holds an identifier no AWS account ever issues — the policy names a resource that does not exist and a correlation against a real ARN never matches.
  Fix: the `TenantDatabase` projection in this service's state — `TenantDatabaseRecord::arn()` and the `ARN_RESOURCE_TYPE` segment it composes — so every envelope that carries the shape publishes the one identifier. Whatever reads an identifier back OUT of a tenant-database ARN must change with it so minting and parsing stay one rule.
  Traces: rds-cdb-tenant-database-rename-and-delete#task#8 (1 of 1 member in this cluster). Source: services/service-com-amazonaws-rds-amazonrdsv19/src/state/tenant_databases.rs:33 (ARN_RESOURCE_TYPE), :219-227 (`arn()`), :283 (`to_wire` sets `tenant_database_arn`), :139-141 (`mint_tenant_database_resource_id`).

Cause 2 of 3: CreateTenantDatabase acknowledges the create with the same non-matching TenantDatabaseARN (fixture rds-cdb-tenant-database-rename-and-delete, step task#9).
  AWS: recorded behavior only, same member and the same model facts (Smithy: operation CreateTenantDatabase, input {DBInstanceIdentifier, TenantDBName, MasterUsername} required, output CreateTenantDatabaseResult{TenantDatabase}; errors DBInstanceNotFoundFault 404, InvalidDBInstanceStateFault 400, KMSKeyNotAccessibleFault 400, TenantDatabaseAlreadyExistsFault 400, TenantDatabaseQuotaExceededFault 400). The recorded step is a 200 whose `CreateTenantDatabaseResult.TenantDatabase.TenantDatabaseARN` is a shaped ARN; the emulator answers 200 too, so again only this member diverges.
  Emulator: the create answers the identical `TenantDatabaseRecord::to_wire` projection, so it republishes the same derived `arn:aws:rds:<region>:<account>:tenant-database:<TenantDatabaseResourceId>` — on this replay `arn:aws:rds:us-west-2:000000000000:tenant-database:tdb-VKGBMW1P54FYRY85ZNCIQR3W4Z` (replay detail: `$.CreateTenantDatabaseResponse.CreateTenantDatabaseResult.TenantDatabase.TenantDatabaseARN: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:rds:us-west-2:000000000000:tenant-database:tdb-VKGBMW1P54FYRY85ZNCIQR3W4Z')`). Same fixed-text/variable split as cause 1.
  Why: the create's answer is where a client FIRST learns the ARN of the tenant database it just made — it is what a provisioning tool records for the resource. Recording an identifier AWS never issued makes every later reference to that resource (tagging, policy, inventory reconciliation) wrong from the moment of creation.
  Fix: the same projection and ARN helper as cause 1. This envelope needs no second rule once `arn()` publishes the right identifier, which is why the two travel together — but they are two divergence clusters and both replay keys must pass.
  Traces: rds-cdb-tenant-database-rename-and-delete#task#9 (1 of 1 member in this cluster). Source: services/service-com-amazonaws-rds-amazonrdsv19/src/state/tenant_databases.rs:219-227, :274-294.

Cause 3 of 3: DescribeDBInstances publishes an Endpoint.Address the emulator does not answer on, for a DB instance whose engine it serves no data plane for (fixture rds-cdb-tenant-database-rename-and-delete, step task#11).
  AWS: recorded behavior only for the literal hostname — `DBInstance$Endpoint$Address` is "the DNS address of the DB instance" with no modelled constraint — but the corpus asserts this member by OWNERSHIP rather than by value: the published address must be one the emulator is actually reached on, because the address and the port together have to name one socket a database client can dial. The replay verdict for it is `host_not_own`, i.e. the emulator announced an address other than the one it is reachable at. The emulator's own source states this same requirement for the served case ("a name this machine does not resolve would be no endpoint at all").
  Emulator: `DbInstanceRecord::endpoint_address()` returns `served_endpoint.host` ONLY when this emulator opened a listener for the instance's engine wire; for every other engine it falls through to a synthesized AWS-form name `<identifier>.<minted endpoint_host>.<region>.<endpoint_domain(engine)>`. The Oracle container-database engines (`oracle-ee-cdb`, `oracle-se2-cdb` and their `custom-` forms — the engines `is_multi_tenant_engine` selects) have no served wire here, so the fall-through fires and the instance publishes a hostname under `rds.amazonaws.com`. On this replay that produced `sim2real-probe-rds-cdb-8e35e345.6ggi45a41yih.us-west-2.rds.amazonaws.com` (replay detail: `$.DescribeDBInstancesResponse.DescribeDBInstancesResult.DBInstances.DBInstance.Endpoint.Address: host_not_own (expected None, got 'sim2real-probe-rds-cdb-8e35e345.6ggi45a41yih.us-west-2.rds.amazonaws.com')`). Of that string only `.rds.amazonaws.com` is fixed text; the instance identifier, the minted host label and the region are per-run values. The defect is that ANY name outside the emulator's own reachable set is published here, not that one run produced that one name. The same cluster reproduces on the two later reads of the instance in this fixture (task#15, task#18), which is why it is one cause and not three.
  Why: `Endpoint.Address` is the single thing a database client is told to connect to. A client that resolves and dials the published address gets a name this host does not resolve, or — worse — resolves the real public AWS name and tries to open a database connection to Amazon's production endpoint from inside the sandbox. Every other DescribeDBInstances step in the corpus passes precisely because those instances run engines the emulator serves and therefore publish their own listener's host; the CDB instance is the one that escapes.
  Fix: the DB instance endpoint projection in this service's state — the fall-through branch of `DbInstanceRecord::endpoint_address()`, together with whatever decides that a CDB-engine instance gets no `served_endpoint`. The address published for an instance this emulator serves no wire for must be an address this emulator answers on (the same source its served siblings take their host from), not a name composed from `endpoint_domain(engine)`. `published_port()` has to agree with it so the pair still names one dialable socket.
  Traces: rds-cdb-tenant-database-rename-and-delete#task#11 (representative), #task#15, #task#18 — 3 members of the one cluster. Source: services/service-com-amazonaws-rds-amazonrdsv19/src/state/instances.rs:982-1005 (`endpoint_address`, the `served_endpoint` test and the fall-through format), :1007-1024 (`published_port`); services/service-com-amazonaws-rds-amazonrdsv19/src/state.rs:4105-4122 (`endpoint_domain`), :4130-4131 (`RDS_ENDPOINT_DOMAIN`); services/service-com-amazonaws-rds-amazonrdsv19/src/state/tenant_databases.rs:95-97 (`is_multi_tenant_engine`, the engines on this path).

No open issue covers any of these three members. The nearest open rds issues concern other members: '20261108T233943Z-rds-db-cluster-envelopes-report-the-emulator-s-random.md' and '20261216T000000Z-rds-a-served-engines-published-port-is-the-core-listeners.md' are about DBCluster.Port, '20261215T203112Z-rds-the-dbclusterautomatedbackupsarn-both-cluster-automated-backup-operations.md' is about DBClusterAutomatedBackupsArn, and '20261120T080154Z-rds-4-net-new-behavioral-causes-the-db.md' is about the DB PROXY ARN. None carries a replay key for these three steps, and the replay report lists all three clusters with an empty `owned_by` and an empty `stub_path`.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, 151 fixtures replayed, 1545 steps, 1244 passed, 289 mismatched, 10 blocked, 2 errored, score 80.5%, 59 divergence clusters. Of those 59, exactly 4 carry an empty `stub_path` AND an empty `owned_by`; the three below are them for the CDB path (the fourth is filed separately for CreateDBProxy).

Cause 1 — fixture `rds-cdb-tenant-database-rename-and-delete`, step `task#8`, operation DescribeTenantDatabases, verdict mismatch:
  expected_status 200, actual_status 200
  detail: $.DescribeTenantDatabasesResponse.DescribeTenantDatabasesResult.TenantDatabases.TenantDatabase.TenantDatabaseARN: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:rds:us-west-2:000000000000:tenant-database:tdb-CDOTDCQJEE5IKXC08Z2G7FPRXN')
  divergence_key: service=rds|DescribeTenantDatabases|status=200->200|keys=$.DescribeTenantDatabasesResponse.DescribeTenantDatabasesResult.TenantDatabases.TenantDatabase.TenantDatabaseARN
  affected_count: 1 (['rds-cdb-tenant-database-rename-and-delete#task#8'])

Cause 2 — fixture `rds-cdb-tenant-database-rename-and-delete`, step `task#9`, operation CreateTenantDatabase, verdict mismatch:
  expected_status 200, actual_status 200
  detail: $.CreateTenantDatabaseResponse.CreateTenantDatabaseResult.TenantDatabase.TenantDatabaseARN: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:rds:us-west-2:000000000000:tenant-database:tdb-VKGBMW1P54FYRY85ZNCIQR3W4Z')
  divergence_key: service=rds|CreateTenantDatabase|status=200->200|keys=$.CreateTenantDatabaseResponse.CreateTenantDatabaseResult.TenantDatabase.TenantDatabaseARN
  affected_count: 1 (['rds-cdb-tenant-database-rename-and-delete#task#9'])

Cause 3 — fixture `rds-cdb-tenant-database-rename-and-delete`, step `task#11`, operation DescribeDBInstances, verdict mismatch:
  expected_status 200, actual_status 200
  detail: $.DescribeDBInstancesResponse.DescribeDBInstancesResult.DBInstances.DBInstance.Endpoint.Address: host_not_own (expected None, got 'sim2real-probe-rds-cdb-8e35e345.6ggi45a41yih.us-west-2.rds.amazonaws.com')
  divergence_key: service=rds|DescribeDBInstances|status=200->200|keys=$.DescribeDBInstancesResponse.DescribeDBInstancesResult.DBInstances.DBInstance.Endpoint.Address
  affected_count: 3 (['rds-cdb-tenant-database-rename-and-delete#task#11', 'rds-cdb-tenant-database-rename-and-delete#task#15', 'rds-cdb-tenant-database-rename-and-delete#task#18'])

Expected (causes 1 and 2): the `TenantDatabaseARN` the recording carries for the tenant database — an ARN of the form the real service issues for this resource, which tagging and IAM accept back.
Actual (causes 1 and 2): `arn:aws:rds:<region>:<account>:tenant-database:<TenantDatabaseResourceId>`, derived from the tenant database's own minted `tdb-…` id. Fixed text authored by the emulator: `arn:aws:rds:` and `:tenant-database:`. Variable parts taken from the request/state: region (credential scope), account id (ambient), `tdb-…` (minted on create).

Expected (cause 3): an `Endpoint.Address` the emulator itself answers on — the same kind of host its served-engine instances publish from `served_endpoint.host`.
Actual (cause 3): a synthesized `<DBInstanceIdentifier>.<minted endpoint_host>.<region>.rds.amazonaws.com`. Fixed text: `.rds.amazonaws.com` (from `endpoint_domain(engine)`). Variable parts: the instance identifier from the request, the minted host label and the region from the credential scope.

Model evidence (smithy_query, model_path services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json):
  query=doc shape=TenantDatabase member=TenantDatabaseARN -> "<p>The Amazon Resource Name (ARN) for the tenant database.</p>" — no pattern, length or format trait, hence "recorded behavior only".
  query=operation operation=CreateTenantDatabase -> input {DBInstanceIdentifier, TenantDBName, MasterUsername required}, output {TenantDatabase}; errors DBInstanceNotFoundFault(404), InvalidDBInstanceStateFault(400), KMSKeyNotAccessibleFault(400), TenantDatabaseAlreadyExistsFault(400), TenantDatabaseQuotaExceededFault(400).
  query=operation operation=DescribeTenantDatabases -> output {Marker, TenantDatabases}, paginated {Marker/Marker/TenantDatabases/MaxRecords}; error DBInstanceNotFoundFault(404).

Source evidence:
  services/service-com-amazonaws-rds-amazonrdsv19/src/state/tenant_databases.rs:33 — `const ARN_RESOURCE_TYPE: &str = "tenant-database";`
  :219-227 — `TenantDatabaseRecord::arn()` = `emulator_arn(ARN_NAMESPACE, region, "tenant-database:<resource_id>")`, documented as "from the stored region and the minted resource id".
  :283 — `to_wire` sets `tenant_database_arn: Some(self.arn())` — the single origin of causes 1 and 2.
  :139-141 — `mint_tenant_database_resource_id` = `tdb-<minted_token("tenant-database", mint, 26)>`.
  :95-97 — `is_multi_tenant_engine` selects the `-cdb` engines, i.e. the instances on this path.
  services/service-com-amazonaws-rds-amazonrdsv19/src/state/instances.rs:994-1005 — `endpoint_address()` returns `served.host` when `served_endpoint` is set and otherwise formats `<identifier>.<endpoint_host>.<region>.<endpoint_domain(engine)>` — cause 3.
  :991-993 — the doc comment states the requirement cause 3 breaks: "An instance whose engine this emulator SERVES publishes the host its own listener is bound to instead: that is the address a client connects to, and a name this machine does not resolve would be no endpoint at all."
  services/service-com-amazonaws-rds-amazonrdsv19/src/state.rs:4114-4122 — `endpoint_domain` returns `RDS_ENDPOINT_DOMAIN` for every engine that is not DocumentDB/Neptune.

## Steps to Reproduce
1. git_clone the repo and build/boot the emulator from the checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1). All three causes live in fixture `rds-cdb-tenant-database-rename-and-delete`, which creates a DB instance on an Oracle container-database engine (an `-cdb` engine, so the multi-tenant configuration), then creates, renames, reads and deletes tenant databases inside it.
3. Cause 1 — step `task#8`: DescribeTenantDatabases for that instance. The step answers 200 and `TenantDatabases.TenantDatabase.TenantDatabaseARN` diverges from the recorded ARN; the emulator serves `arn:aws:rds:<request-region>:<ambient-account>:tenant-database:<the record's minted tdb- id>`.
4. Cause 2 — step `task#9`: CreateTenantDatabase on the same instance. The step also answers 200 and `CreateTenantDatabaseResult.TenantDatabase.TenantDatabaseARN` carries the identical derived form.
5. Cause 3 — step `task#11`: DescribeDBInstances for that instance. The step answers 200 and `DBInstances.DBInstance.Endpoint.Address` is a `<identifier>.<minted host>.<region>.rds.amazonaws.com` name the emulator does not answer on, flagged `host_not_own`. Steps `task#15` and `task#18` re-read the instance and reproduce the same cluster.
6. To confirm a fix, re-replay `rds-cdb-tenant-database-rename-and-delete#task#8`, `#task#9` and `#task#11` (and `#task#15`, `#task#18`); all must pass. Re-replay the whole fixture too, since the rename moves the tenant records between instance keys and the endpoint projection feeds the proxy-target and in-VPC name registers.
