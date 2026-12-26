Issue-Severity: HIGH
Issue-Finder-Service: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Commit: 5c65582d01ce25b48fc8c589a8ee633194e6f389

# pi: the PI source DB instance publishes Endpoint.Address as an unserved *.rds.amazonaws.com host, so neither remaining pi data-plane check can open a session against the instance it must load

> _Note: this issue was identified against the code base at commit `5c65582d01ce25b48fc8c589a8ee633194e6f389`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBInstances

## Description
Cause 1 of 1 (failing checks: pi.describe-dimension-keys-sorted-by-load-descending, pi.get-resource-metrics-unknown-group-by-group-rejected): the two pi checks that must drive real database load against their own Performance-Insights-enabled DB instance before they can grade a PI answer never get a connection, because the DB instance the emulator stands up publishes `Endpoint.Address` as a synthesized real-AWS hostname of the form `<db-instance-identifier>.<12-char-label>.<region>.rds.amazonaws.com` — a host the emulator does not serve. Both checks are stopped at `ctx.endpoint_host(inst["Endpoint"]["Address"], <port>)` with `PublishedUrlRejected`, before any TCP traffic and before any pi call under test is made. Note these are the two checks that get PAST the bring-up wait, so this is the next divergence behind the already-filed bring-up issue 20261215T180538Z-pi-a-pi-enabled-rds-db-instance-is.md, which covers the other three pi failures (its own note records that describe-dimension-keys reached the MySQL connect).

AWS: Smithy (rds model, shape com.amazonaws.rds#Endpoint) — the shape "represents the information you need to connect to an Amazon RDS DB instance" and is returned by CreateDBInstance/DescribeDBInstances/DeleteDBInstance; member `Address` is "Specifies the DNS address of the DB instance" and member `Port` is "Specifies the port that the database engine is listening on". The pi model itself says nothing about connectivity (recorded behavior only for the load-generation step): the recordings show a client reading Endpoint.Address/Endpoint.Port out of DescribeDBInstances, opening a MySQL session (describe-dimension-keys, port 3306) or a PostgreSQL session (get-resource-metrics-unknown-group-by-group, port 5432) as the master user, driving a row-lock wait / BENCHMARK() or a pg_sleep, and only then calling pi.DescribeDimensionKeys or pi.GetResourceMetrics. The requirement is that Endpoint.Address name an address the emulator is actually reached on and that an engine listener answer there on Endpoint.Port; the identifier, the random label, the region and the port are per-run values from the request and the emulator's state, not part of the requirement.

Emulator: DescribeDBInstances answers 200 with an AWS-shaped public RDS hostname in Endpoint.Address paired with an emulator-side port, so the harness refuses the published target:

  File "context.py", line 804, in endpoint_host
    self._published_target(f"{published_host}:{port}", "endpoint_host")
  simparity.published.PublishedUrlRejected: endpoint_host was given <identifier>.<label>.<region>.rds.amazonaws.com:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address

The fixed text of that diagnosis is the requirement being violated; the host, label, region and port inside it are per-run values. No HTTP status or error code diverges — every control-plane call is answered 200.

Why: a client doing exactly what the Endpoint shape documents — read Address/Port off a DB instance and connect — is handed a name that does not resolve to the emulator at all (and on a host with public DNS resolves toward real AWS). For Performance Insights specifically, the instance's own load is the only way to produce the db.wait_event dimension keys and the db.load metric PI is expected to report, so the emulator reports an `available`, PI-enabled instance that no workload can ever be driven against: DescribeDimensionKeys's top-N ordering by Total descending and GetResourceMetrics's InvalidArgumentException "The specified group is not a known group" refusal are both unverifiable.

Fix: the DB-instance endpoint projection in the rds service — the component that mints Endpoint.Address at CreateDBInstance and answers it from DescribeDBInstances — must publish an own host of the emulator with the port its engine listener is bound to, and an engine-protocol listener must answer there. This is the rds crate even though the failing checks are reported under the pi service heading.

Related open issues, named rather than assumed to cover these checks: 20261221T125233Z-rds-every-db-instance-and-db-proxy-endpoint.md (the same projection, carrying the 86 rds-headed check ids), 20261217T020504Z-rds-4-net-new-causes-the-db-instance.md, 20261221T111018Z-rds-db-instance-endpoint-address-and-endpoint-port.md and 20261216T000000Z-rds-a-served-engines-published-port-is-the-core-listeners.md. The suite marks neither pi check below as ALREADY FILED or OWNED, so their replay keys are carried here.

Traces: pi.describe-dimension-keys-sorted-by-load-descending, pi.get-resource-metrics-unknown-group-by-group-rejected.

## Evidence
Expected (AWS): DescribeDBInstances returns Endpoint.Address = a DNS name resolving to the instance's live engine listener and Endpoint.Port = the engine's port; a MySQL/PostgreSQL driver connects there as the master user, the check drives load, and pi.DescribeDimensionKeys / pi.GetResourceMetrics are then exercised.

Actual (emulator), identical diagnosis in both checks:

pi.describe-dimension-keys-sorted-by-load-descending (MySQL, requested port 3306):
  File "context.py", line 804, in endpoint_host
    self._published_target(f"{published_host}:{port}", "endpoint_host")
  File "context.py", line 756, in _published_target
    raise PublishedUrlRejected(f"{message}: {problem[1]}", problem[0], value_class(value))
  simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-behav-pi-loaded-10ad32d61d41.k6uq4nrnufjq.us-west-2.rds.amazonaws.com:3306 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address
raised at `host, db_port = ctx.endpoint_host(endpoint["Address"], port)` right after `desc = rds.describe_db_instances(DBInstanceIdentifier=db_id)["DBInstances"][0]`.

pi.get-resource-metrics-unknown-group-by-group-rejected (PostgreSQL, _PORT = 5432):
  simparity.published.PublishedUrlRejected: endpoint_host was given pigroup-6e59aec251e2.6ljowi5eeoqx.us-west-2.rds.amazonaws.com:42123 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; ...
raised at `host, port = ctx.endpoint_host(inst["Endpoint"]["Address"], int(inst["Endpoint"]["Port"]))` in the check's `_session` helper.

Message anatomy: the fixed text is the whole diagnosis ("endpoint_host was given ... its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address"). The variable parts — `sim2real-behav-pi-loaded-10ad32d61d41` / `pigroup-6e59aec251e2` (the identifier from the request), `k6uq4nrnufjq` / `6ljowi5eeoqx` (a minted label), `us-west-2` (the region) and `3306` / `42123` (the port) — come from the request and the emulator's state and are not part of the requirement. The requirement is that the published host be one the emulator serves.

Secondary observation visible in the second trace: the published port 42123 is not the 5432 the instance was created on, which is the separately open rds port issue 20261216T000000Z-rds-a-served-engines-published-port-is-the-core-listeners.md; it is named here, not claimed as this cause.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateSecurityGroup + CreateDBSubnetGroup over the run's private subnets.
3. rds.CreateDBInstance(DBInstanceIdentifier=<name>, Engine="mysql" (or "postgres"), DBInstanceClass="db.t3.medium", AllocatedStorage=20, MasterUsername/MasterUserPassword, Port=3306 (or 5432), EnablePerformanceInsights=True, PerformanceInsightsRetentionPeriod=7, DBSubnetGroupName=<sng>, VpcSecurityGroupIds=[<sg>]); wait for DBInstanceStatus "available".
4. DescribeDBInstances(DBInstanceIdentifier=<name>) and read DBInstances[0].Endpoint.Address / .Port.
5. Observe Address is <identifier>.<random-label>.<region>.rds.amazonaws.com — not an address the emulator listens on.
6. Attempt a MySQL/PostgreSQL driver connection to Address:Port as the master user: the name does not resolve to the emulator, so no session opens and no load can be driven.
7. Replay pi.describe-dimension-keys-sorted-by-load-descending and pi.get-resource-metrics-unknown-group-by-group-rejected to confirm the PublishedUrlRejected failure in context.py endpoint_host, before any pi.DescribeDimensionKeys / pi.GetResourceMetrics call is issued.
8. Expected: Endpoint.Address is an own host of the emulator with an engine listener answering on Endpoint.Port, the session opens, the load runs, and DescribeDimensionKeys reports db.wait_event keys ordered by Total descending while GetResourceMetrics refuses an unknown GroupBy.Group with InvalidArgumentException "The specified group is not a known group".
