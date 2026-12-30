Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatchomni.https-endpoint-base-url-with-query-userinfo-or-fragment-is-rejected cloudwatchomni.query-naming-a-column-its-subquery-lacks-is-refused-at-planning cloudwatchomni.query-stopped-while-running-reports-cancelled-and-no-rows
Issue-Shape-Id: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Key: cloudwatchomni.https-endpoint-base-url-with-query-userinfo-or-fragment-is-rejected|_refusal#16|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: cloudwatchomni.query-naming-a-column-its-subquery-lacks-is-refused-at-planning|run#7|AssertionError|assert (control["status"], control["rows"]) == ("Complete", expected), (
Issue-Key: cloudwatchomni.query-stopped-while-running-reports-cancelled-and-no-rows|run#8|AssertionError|assert (control["status"], control["rows"]) == ("Complete", expected), (
Issue-Finder-Service: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Commit: d95cdeb24cda3ce896cc2b3570a11e56d1c955e9

# cloudwatchomni: CreateExperiment skips httpsEndpoint baseUrl validation, and telemetry queries over derived unnest/range tables end Failed with no rows

> _Note: this issue was identified against the code base at commit `d95cdeb24cda3ce896cc2b3570a11e56d1c955e9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateExperiment, StartTelemetryQuery, GetTelemetryQueryResults

## Description
Two distinct root causes in the cloudwatchomni emulator, both grounded in failing behavioral checks. The service IS bootstrapped (service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend) and answers; these are fidelity defects, not bootstrap gaps.

Cause 1 of 2 — CreateExperiment accepts an httpsEndpoint target whose baseUrl is not a bare https:// URL (failing check: cloudwatchomni.https-endpoint-base-url-with-query-userinfo-or-fragment-is-rejected).
AWS: Smithy model, HttpsEndpointDefinition.baseUrl (String, @length min 1 max 2048, required): "The base URL of the service. Must use https:// and cannot include userinfo, a query, or a fragment." A request violating that rule is refused with the operation's modeled ValidationException (HTTP 400) and creates nothing. Recorded refusal: error code "ValidationException", message "TARGET_DEFINITION_INVALID: target.definition.httpsEndpoint.baseUrl must be an https:// URL with a host and no userinfo, query or fragment". That whole message is FIXED text for this error class — it embeds no request value; the only request-derived part of the contract is which member path it names (target.definition.httpsEndpoint.baseUrl).
Emulator: CreateExperiment returns 200 and creates the experiment for every one of the four invalid URL classes — plain http (http://example.com/orders), query (https://example.com/orders?stage=beta), userinfo (https://reviewer@example.com/orders), fragment (https://example.com/orders#latest). The replay shows the plain-http case answered with a full experiment body (experimentId exp-…, target.definition.httpsEndpoint.baseUrl echoed back as the http:// URL) where a ValidationException was required, and the stray experiment is then listed by ListExperiments(targetServiceName=…).
Why: a client that relies on AWS rejecting an unreachable or ambiguous target URL gets a silently created experiment pointing at a URL the real service would never accept, so a config typo (http:// instead of https://, a stray ?query or #fragment) surfaces only as runs against the wrong endpoint, and negative-path tests that assert the refusal pass against AWS and fail against the emulator.
Fix: the CreateExperiment handler's input validation — it validates experimentConfig via crate::state::experiment_config_rejection but never validates the target.definition union; a target_definition_rejection check belongs beside it in crate::state and must run before anything is inserted (see Traces for file/line).

Cause 2 of 2 — telemetry queries that read a derived table built from unnest(range(...)) end with status "Failed" and no rows instead of completing (failing checks: cloudwatchomni.query-naming-a-column-its-subquery-lacks-is-refused-at-planning, cloudwatchomni.query-stopped-while-running-reports-cancelled-and-no-rows).
AWS: recorded behavior only (the model types queryString as an opaque String and declares only AccessDenied/InternalServer/Throttling/ValidationException for StartTelemetryQuery; it says nothing about SQL dialect). The recordings show StartTelemetryQuery admitting these statements and GetTelemetryQueryResults reporting status "Complete" with the computed aggregate row: a SELECT sum(picks.slot) over (SELECT unnest(range(0, N)) AS slot FROM (SELECT count(*) AS k FROM default WHERE `@timestamp` BETWEEN …)) picks completes with one row holding the sum of 0..N-1, and the same shape CROSS JOINed with a second unnest table completes with the summed residue total. A column the derived table does not produce is refused at planning instead, as ValidationException with message "Schema error: No field named picks.<column>. Valid fields are picks.slot." — fixed text "Schema error: No field named " / ". Valid fields are " / ".", with the qualified column name taken from the request's query string and the valid-field list taken from the derived table's actual schema.
Emulator: both statements are ADMITTED (StartTelemetryQuery returns a queryId, so the refusal path was not taken) and then the run ends with status 'Failed' and rows [] — GetTelemetryQueryResults reports ('Failed', []) where ('Complete', [{'s': '15'}]) and ('Complete', [{'total': '24000006'}]) were recorded. The run is executed inline in StartTelemetryQuery and its status is whatever the embedded SQL engine reached, so the engine cannot evaluate unnest(range(...)) / the derived-table-over-default scan at all.
Why: a client gets Failed with no rows and no diagnosis for a statement AWS answers with a result set, so every downstream read of the aggregate is empty; and because the statement is admitted rather than refused, a caller cannot distinguish an unsupported dialect from a genuine query failure. Both dependent behaviors the recordings cover are unreachable behind this: the planning-time "Schema error: No field named …" ValidationException for a column the derived table lacks, and (Hypothesis: the run being synchronous means no query is ever observable as Running) the Cancelled-with-no-rows outcome a StopTelemetryQuery on an in-flight query must produce.
Fix: the telemetry query engine in crate::state's telemetry query module — statement planning/execution (admit_telemetry_query and the run it hands back) must support unnest/range over a derived table and the CROSS JOIN of two such tables, and must raise the planning-time schema refusal through StartTelemetryQuery's ValidationException rather than admitting the query and returning a Failed run.
Traces: services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/src/ops/create_experiment.rs lines 150-165 (only experimentConfig is validated) and 256-288 (insert with input.target taken unchecked); services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/src/ops/start_telemetry_query.rs lines 201-214 (admission) and 240-288 (run, and the status recorded from it); services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/src/state/telemetry_query.rs.

## Evidence
Cause 1 — check cloudwatchomni.https-endpoint-base-url-with-query-userinfo-or-fragment-is-rejected:
Expected: ClientError ("ValidationException", "TARGET_DEFINITION_INVALID: target.definition.httpsEndpoint.baseUrl must be an https:// URL with a host and no userinfo, query or fragment") for each of baseUrl=http://example.com/orders, https://example.com/orders?stage=beta, https://reviewer@example.com/orders, https://example.com/orders#latest, with nothing created.
Actual: HTTP 200 and a created experiment. Replay output:
  AssertionError: the call was expected to be refused but returned {'experimentId': 'exp-0Y3YVMXMHK88ZR9WQSC3056DCG', 'experimentArn': 'arn:aws:cloudwatch:…:experiment/exp-…', 'name': 'sim2real-behav-cwo-url-…', 'target': {'name': 'orders api', 'serviceName': 'sim2real-orders-plain-http-…', 'environment': 'beta', 'definition': {'httpsEndpoint': {'baseUrl': 'http://example.com/orders'}}}, 'experimentType': 'DATASET', …, 'runCount': 0, 'targetRunCount': 0, …}
(the ids, names and timestamps above are per-run values; the requirement is the 400/ValidationException and the quoted message text).

Cause 2 — check cloudwatchomni.query-naming-a-column-its-subquery-lacks-is-refused-at-planning:
Query: SELECT sum(picks.slot) AS s FROM (SELECT unnest(range(0, 6)) AS slot FROM (SELECT count(*) AS k FROM default WHERE `@timestamp` BETWEEN to_timestamp(<lo>) AND to_timestamp(<hi>))) picks
Expected: GetTelemetryQueryResults -> status 'Complete', rows [{'s': '15'}]
Actual:   status 'Failed', rows []
  AssertionError: summing the derived column should complete with [{'s': '15'}], got 'Failed' []

Cause 2 — check cloudwatchomni.query-stopped-while-running-reports-cancelled-and-no-rows:
Query: SELECT sum((a * 7 + b) % 13) AS total FROM (SELECT unnest(range(0, 2000)) AS a FROM <bounded default scan>) left_side CROSS JOIN (SELECT unnest(range(0, 2000)) AS b FROM <bounded default scan>) right_side
Expected: status 'Complete', rows [{'total': '24000006'}]
Actual:   status 'Failed', rows []
  AssertionError: the small grid query should complete with [{'total': '24000006'}], got 'Failed' []
In both cases StartTelemetryQuery returned 200 with a queryId (the statement was admitted), so the Failed status comes from the run, not from a refusal.

## Steps to Reproduce
Cause 1:
1. logs.CreateLogGroup(logGroupName="/aws/cloudwatch/experiments/<name>").
2. iam.CreateRole trusted by cloudwatch.amazonaws.com with logs:CreateLogStream/PutLogEvents on that group and logs:DescribeLogGroups.
3. cloudwatchomni.CreateExperiment(name=<n>, clientToken=<uuid>, experimentType="DATASET", experimentConfig={dataset:{executionRoleArn:<role>, resultsLogGroup:<group>}}, target={name:"orders api", serviceName:<svc>, environment:"beta", definition:{httpsEndpoint:{baseUrl:"http://example.com/orders"}}}). Repeat with baseUrl "https://example.com/orders?stage=beta", "https://reviewer@example.com/orders", "https://example.com/orders#latest".
4. Observe each returns 200 with an experiment instead of ValidationException "TARGET_DEFINITION_INVALID: …"; ListExperiments(targetServiceName=<svc>) then lists the stray experiment (AWS lists none).
5. The control baseUrl "https://example.com/orders" must still be accepted and read back unchanged by GetExperiment.

Cause 2:
1. cloudwatchomni.StartTelemetryQuerySession(sessionName=<n>) -> sessionId.
2. StartTelemetryQuery(sessionId, queryString="SELECT sum(picks.slot) AS s FROM (SELECT unnest(range(0, 6)) AS slot FROM (SELECT count(*) AS k FROM default WHERE `@timestamp` BETWEEN to_timestamp('<now-2h>') AND to_timestamp('<now+5m>'))) picks") -> queryId.
3. Poll GetTelemetryQueryResults(queryId) until status != "Running": observe status "Failed" with rows [] instead of "Complete" with [{'s': '15'}].
4. StartTelemetryQuery with the same shape naming a column the derived table lacks (picks.lane): observe it is admitted instead of being refused with ValidationException "Schema error: No field named picks.lane. Valid fields are picks.slot."
5. StartTelemetryQuery with the 2000x2000 CROSS JOIN grid statement: observe status "Failed" with rows [] instead of "Complete" with [{'total': '24000006'}].
