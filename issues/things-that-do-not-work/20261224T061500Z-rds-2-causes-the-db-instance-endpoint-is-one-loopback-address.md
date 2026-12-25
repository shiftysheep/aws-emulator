Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.publicly-accessible-instance-endpoint-resolves-private-in-vpc-public-outside-and-has-no-aaaa-answer rds.point-in-time-restore-data-query-round-trip rds.cloudwatch-logs-export-delivers-only-while-enabled
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.publicly-accessible-instance-endpoint-resolves-private-in-vpc-public-outside-and-has-no-aaaa-answer|run#24|AssertionError|assert host.startswith(f"{ident}."), f"endpoint name {host!r} does not begin with the identifier label"
Issue-Key: rds.point-in-time-restore-data-query-round-trip|run#44|AssertionError|assert dst["Endpoint"]["Address"] != src_addr, (
Issue-Key: rds.cloudwatch-logs-export-delivers-only-while-enabled|run#27|Timeout|conn.close()
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: c13089d529874c7123df5b0c05f82b8b0dca3f6c

# rds: 2 causes still open from 20261217T020504Z — every DB instance publishes the same loopback address as its endpoint, and the CloudWatch log-export flow never settles

> _Split out of `issues/things-that-now-work/20261217T020504Z-rds-4-net-new-causes-the-db-instance.md`, whose cause 2 (the point-in-time-restore window's lower bound) and cause 3 (a MySQL `ROLLBACK` undoing an autocommitted `UPDATE`) are fixed and whose cross-Region automated-backups flow replays green. These are the causes of that report that are NOT fixed, re-filed here so they are not recorded as working. Everything below is what that fix established about them; a later fixer starts from here rather than from scratch._

## Operation
DescribeDBInstances

## Description

Cause 1 of 2: `DBInstance.Endpoint.Address` is the one loopback address this emulator's listeners
are bound on, so it is not a name at all and every instance publishes the same host.

AWS: recorded behavior only — the address is a DNS name whose leading label is the
`DBInstanceIdentifier`, followed by an account-scoped label, the Region and the `rds` domain, and
two instances therefore publish two different names. `rds.publicly-accessible-instance-endpoint-…`
asserts the leading label; `rds.point-in-time-restore-data-query-round-trip` asserts, at `run#44`,
that a restored instance publishes an address of its own rather than the source's.

Emulator: `Endpoint.Address` is `127.0.0.1` for every instance whose engine wire this emulator
serves, so it has no identifier label and two instances differ only in the port the core assigned
them.

What the fix of the parent report established, and what a later fixer should NOT redo:

* The published value cannot simply become the minted name
  (`DbInstanceRecord::endpoint_name`, which the record already mints and which the service already
  answers in its two name registers, `state/vpc_instance_names.rs` and
  `state/published_instance_names.rs`). A published endpoint has to be an address the CALLER can
  route to — the rule established in
  `issues/things-that-now-work/20261206T000000Z-rds-the-published-db-instance-endpoint-is-unreachable-from-the-replay-clients-sql-session.md`
  — and publishing the name instead is exactly the state recorded in
  `issues/things-that-do-not-work/20261221T125233Z-rds-every-db-instance-and-db-proxy-endpoint.md`,
  where 86 recorded data-plane units are refused before any traffic because the published host is
  not one of the emulator's own hosts, and in
  `issues/things-that-do-not-work/20261221T111018Z-rds-db-instance-endpoint-address-and-endpoint-port.md`
  from the wire corpus (`host_not_own`). Both checks of this report and those 86 cannot be served
  by the same published value as the emulator stands.
* The distinctness half has the same single cause: the core binds every resource listener on the
  ONE operator-chosen interface and reports only that address back
  (`vendor/server/src/listeners.rs`, `ResourceListener::host`/`port`/`authority`), so there is
  exactly one dialable host for every instance's plane. A service crate cannot bind a per-resource
  address and must not announce an authority the core did not bind.

REQUIRED CORE CHANGE: let a service open a resource listener on a PER-RESOURCE address a client
outside this process can dial — a loopback alias, or a name the emulator itself answers for — and
report that address back through `ResourceListener`. Then the control plane can publish one name
per instance that resolves to it, and both checks above, and the 86 data-plane ones, hold at once.

Cause 2 of 2: the CloudWatch log-export flow never reaches a verdict.

AWS: recorded behavior only — an instance whose log export is enabled writes a marker to
`/aws/rds/instance/<id>/postgresql`, and disabling the export stops the delivery.

Emulator: the check is killed at its 60 s budget with no assertion having fired, at the client's own
`conn.close()` (`run#27`, two steps after `ctx.endpoint_host`), so the session is where it stalls
rather than the polling of the group.

What the fix of the parent report established:

* The delivery path itself works end to end, in process, for an instance whose export is moved
  under a live client: the engine's lines reach
  `/aws/rds/instance/<DBInstanceIdentifier>/<log type>` in a stream named after the instance, stop
  the moment `ModifyDBInstance` disables the type, and resume when it is enabled again — and a
  client's search for one line's marker finds it through `FilterLogEvents$filterPattern`
  (`core/router/tests/all/rds_instance_log_export_starts_and_stops_with_the_log_type.rs`, which
  passes).
* A closing client is answered with the orderly end of its connection, the TLS `close_notify`
  included, on both wires and with a transaction left open
  (`services/service-com-amazonaws-rds-amazonrdsv19/tests/all/engine_session_close.rs`).
* So no divergence could be reproduced from inside the emulator, and nothing was changed for it.
  What a later fixer needs first is WHICH statement the check sends and what it polls for: the
  marker a default DB parameter group logs at all (the engine writes only `WARNING` and above
  unless `log_statement` is raised, which no default group sets), and whether the close that hangs
  is waiting on a server answer or on something of the client's own.

## Evidence
rds.publicly-accessible-instance-endpoint-resolves-private-in-vpc-public-outside-and-has-no-aaaa-answer
— AssertionError: endpoint name '127.0.0.1' does not begin with the identifier label.

rds.point-in-time-restore-data-query-round-trip — AssertionError: a PITR restore is a separate
instance and must get its own endpoint address, not the source's (127.0.0.1). (Its earlier key, the
restore window's lower bound, is fixed: the refusal now names `LatestRestorableTime` minus the
retention period.)

rds.cloudwatch-logs-export-delivers-only-while-enabled — Error: Check timed out after 60.0s, at
`conn.close()`.

## Steps to Reproduce
1. Create two DB instances of a served engine (or create one and restore it to a point in time) and
   read `DescribeDBInstances`: both publish `Endpoint.Address` = `127.0.0.1`, which begins with no
   identifier label and is the same host for both.
2. Create a postgres DB instance with `EnableCloudwatchLogsExports=["postgresql"]`, open a session
   on the published endpoint, run the statement whose line the client looks for, and close the
   connection: the close does not return inside the check's budget.
