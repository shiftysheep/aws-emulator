Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.cluster-rename-moves-endpoint-and-arn-keeps-resource-id rds.cluster-iam-auth-enabled-live-keeps-open-session-serving rds.rename-db-instance-moves-identifier-and-endpoint-keeps-resource rds.cluster-port-change-restarts-the-writer-and-moves-its-endpoint
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.cluster-rename-moves-endpoint-and-arn-keeps-resource-id|run#19|AssertionError|assert old_host.split(".", 1)[0] == old, f"writer endpoint does not lead with the identifier: {old_host!r}"
Issue-Key: rds.cluster-iam-auth-enabled-live-keeps-open-session-serving|token#32|ValueError|return rds.generate_db_auth_token(DBHostname=address, Port=port, DBUsername=_TOKEN_USER, Region=ctx.region)
Issue-Key: rds.rename-db-instance-moves-identifier-and-endpoint-keeps-resource|run#14|AssertionError|assert old_address.split(".")[0] == old_id, (
Issue-Key: rds.cluster-port-change-restarts-the-writer-and-moves-its-endpoint|run#22|AssertionError|assert up["Endpoint"]["Port"] == _OLD_PORT, f"writer port before the change: {up['Endpoint']!r}"
Issue-Related: 20261216T000000Z-rds-a-served-engines-published-port-is-the-core-listeners.md
Issue-Related: 20261118T181500Z-rds-the-published-endpoint-of-a-served-engine-is-the-core-listeners.md
Issue-Related: 20261221T111018Z-rds-db-instance-endpoint-address-and-endpoint-port.md
Issue-Related: 20261224T061500Z-rds-2-causes-the-db-instance-endpoint-is-one-loopback-address.md
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: f4940c32886d758e921d6233495eb405705331a1

# rds: a served engine's published endpoint is the core listener's address and port, so no endpoint leads with the resource's identifier and a member's Endpoint.Port is not the cluster's

> _Provenance: this was causes 2 and 3 of
> `20261230T023241Z-rds-10-causes-cluster-group-membership-refusals-missing.md`. The other eight
> causes of that issue are fixed and that report now sits under `issues/things-that-now-work/`;
> these two are unfixed and are re-filed here so they are not recorded as working. Their four
> behavioural `Issue-Key`s moved with them._

## Operation
DescribeDBClusters (and every other operation that publishes a `DBCluster.Endpoint`,
`DBCluster.ReaderEndpoint` or `DBInstance.Endpoint` of an engine whose wire this emulator serves)

## Description
AWS: `DBCluster$Endpoint` is "the connection endpoint for the primary instance of the DB cluster" —
a DNS NAME, with the port carried separately in `DBCluster$Port` / `Endpoint$Port`. An Aurora
writer endpoint has the form `<cluster-identifier>.cluster-<label>.<region>.rds.amazonaws.com` and a
DB instance endpoint `<instance-identifier>.<label>.<region>.rds.amazonaws.com`: its FIRST DNS label
is the resource's identifier, and a rename moves that label while the suffix stays.
`DBInstance$Endpoint$Port` of a cluster member is the port the CLUSTER is configured on
(`CreateDBCluster$Port` / `ModifyDBCluster$Port`), and a port change moves both.

Emulator: a cluster whose engine wire this emulator serves publishes the AUTHORITY of the listener
the core opened for it (`DbClusterRecord::endpoint` / `reader_endpoint` in
`services/service-com-amazonaws-rds-amazonrdsv19/src/state/clusters.rs`, which prefer
`served_endpoint.authority()`), so `Endpoint` is `127.0.0.1:<listener port>`; a DB instance
publishes `Endpoint.Address` `127.0.0.1` with the listener's port in `Endpoint.Port`
(`DbInstanceRecord::endpoint_published_port` in `.../src/state/instances.rs`). No published value
leads with the resource's identifier, so a rename is unobservable, and botocore's
`generate_db_auth_token` raises `ValueError: Port could not be cast to integer value as
'<port>:5432'` on the spliced authority.

The ONE blocker, for whoever picks this up: an endpoint member is a value a client RESOLVES and
then DIALS. Nothing outside this process resolves a name this emulator mints — the core answers no
name service — and the core will not bind a resource's listener on a port the service asks for:
`Listeners::tcp_plaintext` (`vendor/server/src/listeners.rs:230`) takes only a protocol handler, and
the bind itself is `bind_ip_from_env()` with `bind_std` / `bind_tokio`
(`vendor/server/src/listeners.rs:67` and `:88`), which take an EPHEMERAL port unless the operator
set a range and then walk that range. So publishing `<identifier>.cluster-<label>.…` beside the
configured port would hand every client — this crate's data-plane suites and the behavioural corpus
dial exactly `Endpoint` + `Port` — an address nothing answers on, which is worse than the form being
wrong. The cause is therefore gated on a core change: a `ResourceListener` that accepts a REQUESTED
port, or one loopback address per resource together with a resolver the emulator's own clients go
through, so a minted name can be dialled. Once the core offers either, the work left in THIS crate
is small and local: `DbClusterRecord::endpoint`/`reader_endpoint` and
`DbInstanceRecord::endpoint_address` publish the minted name
(`cluster_endpoint_names.rs`/`published_instance_names.rs` already compose it),
`endpoint_published_port` returns the configured port, the listener is opened on it, and the
endpoint suites that assert the listener's address today follow.

Traces: rds.cluster-rename-moves-endpoint-and-arn-keeps-resource-id,
rds.cluster-iam-auth-enabled-live-keeps-open-session-serving,
rds.rename-db-instance-moves-identifier-and-endpoint-keeps-resource,
rds.cluster-port-change-restarts-the-writer-and-moves-its-endpoint.

## Evidence
Behavioural replay against the emulator built from this checkout, after the other eight causes of
the parent issue were fixed:

* cluster-rename-moves-endpoint-and-arn-keeps-resource-id — "AssertionError: writer endpoint does
  not lead with the identifier: '127.0.0.1:40521'".
* rename-db-instance-moves-identifier-and-endpoint-keeps-resource — "AssertionError: the endpoint's
  first label is '127', not the instance name".
* cluster-iam-auth-enabled-live-keeps-open-session-serving — "ValueError: Port could not be cast to
  integer value as '46481:5432'", raised inside botocore's `auth._host_from_url` while generating a
  DB auth token from the published endpoint.
* cluster-port-change-restarts-the-writer-and-moves-its-endpoint — "AssertionError: writer port
  before the change: {'Address': '127.0.0.1', 'Port': 37951, …}" for a cluster created on an
  explicit `Port`.

The port numbers in any one run are per-run values; the requirement is that the published host lead
with the resource's identifier and that the published port be the one the request configured.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. `CreateDBCluster` for an `aurora-postgresql` cluster with an explicit `Port`, then
   `CreateDBInstance` into it: `DBCluster.Endpoint` is `127.0.0.1:<listener port>` and the member's
   `Endpoint` is `{'Address': '127.0.0.1', 'Port': <listener port>}`.
3. `ModifyDBCluster` with a `NewDBClusterIdentifier`, and `ModifyDBInstance` with a
   `NewDBInstanceIdentifier`: neither published endpoint's first label moves, because neither is a
   name.
4. Call botocore's `generate_db_auth_token(DBHostname=<the cluster endpoint>, Port=<DBCluster.Port>)`
   and observe the `ValueError`.
