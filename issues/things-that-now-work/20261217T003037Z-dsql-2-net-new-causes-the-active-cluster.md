Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dsql.cast-forms-return-value-and-out-of-range-cast-rejected dsql.create-stream-lifecycle-to-kinesis dsql.extended-protocol-typed-parameters-round-trip dsql.native-sql-round-trip-create-insert-select dsql.numeric-column-pads-declared-scale-and-overflow-rejected dsql.pg-class-regex-lookup-lists-own-table-until-dropped dsql.timestamp-with-time-zone-long-form-column-reads-back-timestamptz dsql.get-vpc-endpoint-service-name-valid
Issue-Shape-Id: com.amazonaws.dsql#DSQL
Issue-Key: dsql.cast-forms-return-value-and-out-of-range-cast-rejected|_session#11|Timeout|time.sleep(min(2 * (attempt + 1), 10))
Issue-Key: dsql.create-stream-lifecycle-to-kinesis|_connect_with_retry#34|Timeout|raise AssertionError(f"could not open a Postgres wire connection to {endpoint}: {last_err}")
Issue-Key: dsql.extended-protocol-typed-parameters-round-trip|_open_session#11|Timeout|time.sleep(min(2 * (attempt + 1), 10))
Issue-Key: dsql.native-sql-round-trip-create-insert-select|_connect_with_retry#12|Timeout|raise AssertionError(f"could not open a SQL connection within {timeout_s}s: {last_exc}")
Issue-Key: dsql.numeric-column-pads-declared-scale-and-overflow-rejected|_session#8|Timeout|time.sleep(min(2.0 * (attempt + 1), 10.0))
Issue-Key: dsql.pg-class-regex-lookup-lists-own-table-until-dropped|_connect#8|Timeout|time.sleep(min(2.0 * (attempt + 1), 10.0))
Issue-Key: dsql.timestamp-with-time-zone-long-form-column-reads-back-timestamptz|_open_session#8|Timeout|time.sleep(min(2.0 * (attempt + 1), 10.0))
Issue-Key: dsql.get-vpc-endpoint-service-name-valid|run#11|AssertionError|assert re.fullmatch(r"[A-Za-z0-9.-]+(:\d+)?", endpoint) and endpoint.startswith(f"{identifier}."), (
Issue-Finder-Service: com.amazonaws.dsql#DSQL
Issue-Trace-Services: com.amazonaws.dsql#DSQL
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# dsql: 2 net-new causes — the ACTIVE cluster's published endpoint answers no PostgreSQL connection on 5432 (7 native/CDC checks killed at connect), and GetVpcEndpointServiceName's clusterVpcEndpoint is the emulator's bare served host instead of a cluster-named VPC connection host

## Resolution

Cause 2 FIXED. `GetVpcEndpointServiceName` now reports a `clusterVpcEndpoint` composed from the
PERSISTED cluster — its identifier as the leading DNS label, the `dsql-` label carrying the same
endpoint-service suffix the reply's own `serviceName` carries, and the Region of its ARN — in the
zone this deployment answers in (`service_common::data_plane_addressing::announced_zone_of_authority`,
never a zone Amazon Web Services serves). The name is an address this emulator ANSWERS that
cluster's own PostgreSQL wire at: the cluster's plane records it, completed with the port a
PostgreSQL client dials, as one more address it serves
(`service_common::dialable_data_planes`, through the new
`sql_wire_planes::OpenedSqlPlane::publish_announced`), and the cluster admits a session on an auth
token presigned against either address it is announced at. One helper renders it
(`src/state/cluster_addressing.rs`, `cluster_vpc_endpoint`/`vpc_endpoint_host`), so two reads of
one cluster cannot drift and two clusters are never reported under one host. Pinned by
`tests/all/cluster_vpc_endpoint_host.rs`, `tests/all/vpc_endpoint_service_name.rs`,
`tests/all/cluster_lifecycle.rs` and the unit tables in `src/state/cluster_addressing.rs` and
`src/state/connection_auth.rs`.

Cause 1 NOT FIXED — BLOCKED on the read-only core, as the six related open issues already record.
A client dials the published host on TCP 5432; the core assigns the port of every listener a
service opens (`vendor/server/src/listeners.rs`: `Listeners::tcp_plaintext` takes no requested
port, and `bind_tokio`/`bind_std` use port 0 or walk the operator's `EMULATOR_LISTENER_PORT_RANGE`),
a service crate may not bind a socket of its own (`vendor/engine/src/lib.rs`), and `Endpoint`'s
`^[a-zA-Z0-9.-]+$` admits no `:port`, so nothing a service crate may write makes an OUT-OF-PROCESS
client's connection to port 5432 arrive. Required core change: a `tcp_plaintext`-style opener that
takes a REQUESTED port (and an optional loopback address, so two clusters can each answer the
engine's port), reporting whether it was granted. What this change does deliver on that path is
the in-process half: each cluster's wire now answers at its own announced name on the database
port, so a client of this emulator that reads the published endpoint and dials the database port
reaches that cluster and no other. The seven checks of cause 1 stay filed under
`20261122T190000Z-dsql-the-served-cluster-data-plane-is-not-reachable-on-postgresqls-port.md` and
its siblings.

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetVpcEndpointServiceName (and the endpoint published by CreateCluster/GetCluster)

## Description
Two net-new root causes in the dsql emulator, both grounded in failing behavioral checks that the replay report marks as owned by NO open issue.

Cause 1 of 2: a cluster that GetCluster reports ACTIVE with a published `endpoint` accepts no PostgreSQL wire connection on the port a client dials, so every check that opens a session on the published endpoint is killed at connect. Failing checks: dsql.cast-forms-return-value-and-out-of-range-cast-rejected, dsql.create-stream-lifecycle-to-kinesis, dsql.extended-protocol-typed-parameters-round-trip, dsql.native-sql-round-trip-create-insert-select, dsql.numeric-column-pads-declared-scale-and-overflow-rejected, dsql.pg-class-regex-lookup-lists-own-table-until-dropped, dsql.timestamp-with-time-zone-long-form-column-reads-back-timestamptz.
AWS: Smithy (services/service-com-amazonaws-dsql-dsql/smithy-model/com-amazonaws-dsql-dsql.json; smithy_query query="operation" operation="GetCluster") — GET /cluster/{identifier} -> 200 with required `status` (ClusterStatus enum) and `endpoint` (Endpoint, pattern ^[a-zA-Z0-9.-]+$, a bare host with no scheme, port or path). The model states no port, so for the data plane this is recorded behavior only: once `status` reads ACTIVE, the host named by `endpoint` accepts a TLS PostgreSQL connection for THAT cluster on TCP 5432, with dbname=postgres, user=admin and the password being a DSQL auth token presigned client-side against that host (GenerateDbConnectAdminAuthToken). Over that session the recordings show ordinary PostgreSQL semantics: `'42'::int4` and `CAST('42' AS integer)` return 42 with type OID 23; `'1.505'::numeric(10,2)` rounds half-away-from-zero to 1.51 with OID 1700; a value one past a type's range is refused with SQLSTATE 22003 and the primary messages `value "2147483648" is out of range for type integer` (fixed text apart from the rejected literal and the type name, both taken from the statement) and `numeric field overflow` (wholly fixed text), leaving the session usable; extended-protocol typed parameters, pg_class lookups of the session's own tables and `timestamp with time zone` reading back as timestamptz all behave as PostgreSQL does; and a row written over that wire on a cluster with a CDC stream arrives as a change record on the target Kinesis stream.
Emulator: every one of the seven checks above is reported `[mismatch] ... Error: Check timed out after 60.0s` — the check is killed inside its connect-retry loop and no SQL assertion is ever reached. The sibling check dsql.expired-auth-token-rejected-open-session-survives shows the same situation with a traceback instead of a kill: `AssertionError: no SQL connection within 180.0s: connection failed: connection to server at "127.0.0.1", port 5432 failed: Connection refused`. The loopback literal and the 60 s budget are this environment's values; the invariant is that the control plane advertises ACTIVE plus a host, and nothing accepts a PostgreSQL connection on the port a client dials that host at, so the published endpoint is not usable. No HTTP status or error code diverges — the control-plane replies are 200.
Why: a client that follows the documented flow (CreateCluster, poll GetCluster to ACTIVE, presign an admin auth token for `endpoint`, connect with libpq on 5432) hangs and then fails with "Connection refused". The whole data plane — typed casts and their 22003 refusals, numeric scale padding, the extended protocol, catalog reads, timestamptz round-tripping and CDC delivery to Kinesis — is unreachable behind that one connect, so none of it can be exercised or trusted even though the control plane reports a healthy, ACTIVE cluster.
Fix: the dsql cluster data-plane component (the per-cluster listener opened beside the cluster record) and the addressing that publishes the cluster's host must agree with what a client dials: the cluster's PostgreSQL wire has to answer on the database port at the announced host. The existing analysis in the open issues below attributes this to the core assigning listener ports, which a service crate cannot request; that dependency, not any one recording's port number, is the thing to close. Related OPEN issues carry other checks behind this same cause and do NOT cover the seven checks listed here (the replay report marks those checks as owned by no issue): 20261122T190000Z-dsql-the-served-cluster-data-plane-is-not-reachable-on-postgresqls-port.md, 20261023T121409Z-dsql-clusters-report-active-with-a-published-endpoint.md, 20261127T131522Z-dsql-the-active-cluster-s-published-endpoint-accepts.md, 20261107T211056Z-dsql-the-published-cluster-endpoint-accepts-no-postgresql.md, 20261022T193920Z-dsql-publishes-a-cluster-endpoint-but-serves-no.md and 20261109T235613Z-dsql-publishes-a-cluster-endpoint-on-a-host.md; 20261024T074208Z-dsql-createstream-event-propagation.md covers the CDC delivery that dsql.create-stream-lifecycle-to-kinesis would reach only after the connect succeeds.
Traces: dsql.cast-forms-return-value-and-out-of-range-cast-rejected, dsql.create-stream-lifecycle-to-kinesis, dsql.extended-protocol-typed-parameters-round-trip, dsql.native-sql-round-trip-create-insert-select, dsql.numeric-column-pads-declared-scale-and-overflow-rejected, dsql.pg-class-regex-lookup-lists-own-table-until-dropped, dsql.timestamp-with-time-zone-long-form-column-reads-back-timestamptz. Emulator-side source for the fixer: services/service-com-amazonaws-dsql-dsql/src/state/cluster_data_plane.rs and services/service-com-amazonaws-dsql-dsql/src/state/cluster_addressing.rs (cluster_endpoint/announced_host, lines 60-115).

Cause 2 of 2: GetVpcEndpointServiceName answers 200 with `clusterVpcEndpoint` set to the emulator's own bare served host, carrying no label that names the cluster the reply is about. Failing check: dsql.get-vpc-endpoint-service-name-valid.
AWS: Smithy (same model; smithy_query query="operation" operation="GetVpcEndpointServiceName") — GET /clusters/{identifier}/vpc-endpoint-service-name -> 200 with required `serviceName` (ServiceName, @length 1..128, pattern ^com\.amazonaws\.[a-z0-9-]+\.dsql[a-z0-9-]*$) and `clusterVpcEndpoint` (ClusterVpcEndpoint, pattern ^[a-zA-Z0-9.-]+$), documented as "The VPC connection endpoint for the cluster." The pattern constrains only the character set, so the structural requirement is recorded behavior: the value is a per-CLUSTER DNS name whose LEADING LABEL is that cluster's 26-character identifier — AWS publishes <identifier>.dsql-<endpoint-service-suffix>.<region>.on.aws — and which a client in the VPC resolves and dials to reach that one cluster's data plane. The identifier, the suffix and the region are values taken from the request and the deployment; the fixed part of the shape is that the name is per-cluster and begins with the cluster identifier. This is a 200 success: no status, error code or message diverges.
Emulator: `clusterVpcEndpoint` is the emulator's served host verbatim — the check fails with `AssertionError: expected clusterVpcEndpoint to be a well-formed host named for identifier '01ma0n8fgtz6w8xr8nwt4n0sp1', got '127.0.0.1'` (the identifier and the literal are per-run; the invariant is that the value is the process's own listener address with no cluster label at all). `serviceName` beside it is accepted. services/service-com-amazonaws-dsql-dsql/src/state/cluster_addressing.rs lines 99-115 define `cluster_vpc_endpoint` as a straight delegation to `cluster_endpoint`, i.e. `announced_host(ctx.endpoint())`, so by construction nothing in the value is read from the cluster.
Why: a client that asks for a cluster's PrivateLink service name plus connection endpoint and then configures a connection to that endpoint gets one address shared by every cluster in the deployment, so it cannot tell clusters apart, cannot presign a DbConnect/admin auth token scoped to a particular cluster's host (the token is signed against the hostname), and any routing or connection-pool configuration keyed by this name collapses all clusters onto one entry.
Fix: the per-cluster VPC-endpoint name builder in the dsql state addressing component (and whatever registers the names this emulator answers for), so the reported host is a per-cluster name whose leading label is the cluster identifier AND is reachable at this deployment — the behavioral harness resolves an announced endpoint through ctx.endpoint_host(), so a cluster-labelled host the emulator serves satisfies both. NOTE the oscillation: 20261117T165811Z, 20261121T070609Z, 20261124T030000Z, 20261126T061639Z, 20261205T164511Z and 20261213T002746Z-dsql-getvpcendpointservicename-reports-a-clustervpcendpoint-host-the-emulator.md are all marked FIXED on this same member, the last of them by replacing the cluster-labelled form with the bare served host; that fix is what this check now rejects. The two requirements are not in conflict and must be met together — per-cluster leading label AND an address this deployment answers at — rather than alternated.
Traces: dsql.get-vpc-endpoint-service-name-valid. Emulator-side source for the fixer: services/service-com-amazonaws-dsql-dsql/src/state/cluster_addressing.rs lines 60-115 (`announced_host`, `cluster_endpoint`, `cluster_vpc_endpoint`) and services/service-com-amazonaws-dsql-dsql/src/ops/get_vpc_endpoint_service_name.rs (the 200 output that reports the member).

## Evidence
Cause 1 of 2 — seven checks killed at connect on the published endpoint (replay report, service heading `### dsql`):
  [mismatch] dsql.cast-forms-return-value-and-out-of-range-cast-rejected — Error: Check timed out after 60.0s
  [mismatch] dsql.create-stream-lifecycle-to-kinesis — Error: Check timed out after 60.0s
  [mismatch] dsql.extended-protocol-typed-parameters-round-trip — Error: Check timed out after 60.0s
  [mismatch] dsql.native-sql-round-trip-create-insert-select — Error: Check timed out after 60.0s
  [mismatch] dsql.numeric-column-pads-declared-scale-and-overflow-rejected — Error: Check timed out after 60.0s
  [mismatch] dsql.pg-class-regex-lookup-lists-own-table-until-dropped — Error: Check timed out after 60.0s
  [mismatch] dsql.timestamp-with-time-zone-long-form-column-reads-back-timestamptz — Error: Check timed out after 60.0s
Each of these checks creates a cluster, polls GetCluster to ACTIVE (which succeeds), presigns an admin auth token for the published `endpoint`, then connects with psycopg to ctx.endpoint_host(endpoint, 5432) inside a bounded retry loop; the harness kills the check inside that loop. The same connect, surfaced as a traceback by the sibling check in the same run, reads:
  AssertionError: no SQL connection within 180.0s: connection failed: connection to server at "127.0.0.1", port 5432 failed: Connection refused
  Is the server running on that host and accepting TCP/IP connections?
Expected (AWS): the connection is accepted, and then — '42'::int4 and CAST('42' AS integer) -> 42 with OID 23; '1.50'::numeric(10,2) -> 1.50 and '1.505'::numeric(10,2) -> 1.51 with OID 1700; '2147483648'::int4 and CAST('2147483648' AS integer) refused with SQLSTATE 22003 and primary message 'value "2147483648" is out of range for type integer'; '100000000.00'::numeric(10,2) refused with SQLSTATE 22003 and primary message 'numeric field overflow'; the session still usable afterwards (CAST('-7' AS int4) + 1 -> -6); and, for the CDC check, an INSERT over the wire appearing as a change record on the target Kinesis stream.
Actual (emulator): 200/ACTIVE with a non-empty `endpoint`, and nothing accepting a PostgreSQL connection on the port that host is dialled at, so no assertion past the connect is ever evaluated. No HTTP status or error code is involved.

Cause 2 of 2 — GetVpcEndpointServiceName (replay report, service heading `### dsql`):
  [mismatch] dsql.get-vpc-endpoint-service-name-valid
  File "check_dsql_get_vpc_endpoint_service_name_valid.py", line 33, in run
    assert re.fullmatch(r"[A-Za-z0-9.-]+(:\d+)?", endpoint) and endpoint.startswith(f"{identifier}.")
  AssertionError: expected clusterVpcEndpoint to be a well-formed host named for identifier '01ma0n8fgtz6w8xr8nwt4n0sp1', got '127.0.0.1'
Expected (AWS): 200 with `serviceName` matching ^com\.amazonaws\.[a-z0-9-]+\.dsql[a-z0-9-]*$ and containing the Region (this part passes), and `clusterVpcEndpoint` a per-cluster host whose leading label is the cluster identifier (AWS form <identifier>.dsql-<suffix>.<region>.on.aws) and which the answering deployment serves. The identifier, suffix and region are per-run values; the per-cluster leading label is the requirement.
Actual (emulator): 200 with `clusterVpcEndpoint` equal to the emulator's own served host ('127.0.0.1' in this run) — the same string for every cluster, with no cluster label. Status, error code and message do not diverge (200, no error).

## Steps to Reproduce
Cause 1 of 2:
1. Point an AWS DSQL client at the emulator's endpoint and call CreateCluster(deletionProtectionEnabled=false).
2. Poll GetCluster(identifier=...) until `status` == ACTIVE; read `endpoint` (non-empty).
3. Presign an admin auth token for that host (GenerateDbConnectAdminAuthToken, Region, ExpiresIn=900).
4. Connect with libpq/psycopg to that host on TCP 5432 (dbname=postgres, user=admin, password=<token>, sslmode=require): the connect is refused ('Connection refused'), and a retrying client simply burns its budget.
5. Consequently none of the SQL behavior behind it can be reached: SELECT '42'::int4 / CAST('42' AS integer) -> 42 (OID 23), SELECT '1.505'::numeric(10,2) -> 1.51 (OID 1700), SELECT '2147483648'::int4 -> SQLSTATE 22003 'value "2147483648" is out of range for type integer', SELECT '100000000.00'::numeric(10,2) -> SQLSTATE 22003 'numeric field overflow', extended-protocol typed parameters, pg_class lookups of the session's own table, timestamptz read-back, and a CDC row reaching the target Kinesis stream.
6. Re-replay the seven checks named in trace_ids to confirm.

Cause 2 of 2:
1. CreateCluster(deletionProtectionEnabled=false) and note the 26-character `identifier`.
2. Call GetVpcEndpointServiceName(identifier=<identifier>) (GET /clusters/{identifier}/vpc-endpoint-service-name).
3. Read `clusterVpcEndpoint` from the 200 body: it is the emulator's own served host, not a name whose leading label is <identifier>.
4. Create a SECOND cluster and repeat: both clusters report the identical `clusterVpcEndpoint`, so the member distinguishes no cluster.
5. Re-replay dsql.get-vpc-endpoint-service-name-valid to confirm the assertion on the leading label.
