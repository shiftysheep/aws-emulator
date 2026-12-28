Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.insights-parse-of-an-extracted-field-keeps-unmatched-events
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.insights-parse-of-an-extracted-field-keeps-unmatched-events|run#14|AssertionError|assert got == expected, f"chained parse returned {got!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: cdacd9b4aca7c8c02b7962ae8beef94afe3db2be

# logs: Insights `parse` ignores the literal text after the final wildcard, so the last extracted field swallows the rest of the message

> _Note: this issue was identified against the code base at commit `cdacd9b4aca7c8c02b7962ae8beef94afe3db2be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQuery

## Description
Cause 1 of 1: a CloudWatch Logs Insights `parse` command using a glob pattern whose last `*` is followed by literal text extracts the wrong value — the final wildcard runs to the end of the message instead of stopping where the pattern's trailing literal matches. Failing check id: logs.insights-parse-of-an-extracted-field-keeps-unmatched-events.

AWS: documented behavior only — the query language is not described by the Smithy model (Smithy: logs StartQuery.queryString, required, @length 0..10000; the only query-syntax error modelled is MalformedQueryException/400). Per https://docs.aws.amazon.com/AmazonCloudWatch/latest/logs/CWL_QuerySyntax-Parse.html, in glob mode each `*` matches the shortest run of characters such that the REST of the pattern still matches, and every literal in the pattern — including the one after the last `*` — must be present. So for the pattern `'seq=* path=* '` applied to a message of the form `GET seq=<seq> path=<path> served`, the second capture ends at the space demanded by the pattern's trailing literal: `path` is exactly `<path>` and the trailing ` served` is not part of any field. Chaining a second `parse <field> '/api/*/users/*' as version, user` over that field then yields `version=<version>` and `user=<user>` for the paths that match and leaves events that do not match in the result set carrying only the first parse's fields.

Emulator: the trailing literal after the final `*` is not required, so that wildcard is matched greedily to end-of-message. GetQueryResults returns `path` values with the message's trailing text appended (e.g. `/api/v1/users/ana served`, `/static/logo.png served`), and because the chained parse then runs over that polluted value its last capture inherits the same tail (`user` = `ana served` instead of `ana`). Status is 200 and the query reaches Complete with the correct NUMBER of rows and the correct matched/unmatched split — only the field VALUES diverge, so nothing signals the error to the client.

Why: a client relying on AWS's parse semantics gets field values that carry arbitrary trailing message text. Any downstream `filter`, `stats ... by`, `sort` or dedup on a parsed field silently fails to match (e.g. `filter user = 'ana'` returns nothing), and chained parses that read a previously parsed field propagate the corruption. The only fixed text in the request is the pattern itself; the values (`seq`, `path`, `version`, `user`, the trailing literal) come from the seeded log events, so this is a general glob-matching rule, not one recording's data.

Fix: the Logs Insights query engine's `parse` glob evaluation in the cloudwatchlogs service crate (the query-command evaluation that compiles a glob pattern into a matcher). Each `*` must be non-greedy — matching the shortest span that lets the remaining pattern match — and the pattern segment following the final `*` must be required and must terminate the last capture rather than being dropped.

Traces: logs.insights-parse-of-an-extracted-field-keeps-unmatched-events.

## Evidence
Check logs.insights-parse-of-an-extracted-field-keeps-unmatched-events [mismatch]:

Seeded events in one stream: `GET seq=<n> path=<p> served` for (1, /api/v1/users/ana), (2, /static/logo.png), (3, /api/v2/users/bo), (4, /api/v2/orders/77), (5, /api/v3/users/cy).

Query: `parse @message 'seq=* path=* ' as seq, path | parse path '/api/*/users/*' as version, user | display seq, path, version, user`

Expected (AWS):
[{'seq': '1', 'path': '/api/v1/users/ana', 'version': 'v1', 'user': 'ana'}, {'seq': '2', 'path': '/static/logo.png'}, {'seq': '3', 'path': '/api/v2/users/bo', 'version': 'v2', 'user': 'bo'}, {'seq': '4', 'path': '/api/v2/orders/77'}, {'seq': '5', 'path': '/api/v3/users/cy', 'version': 'v3', 'user': 'cy'}]

Actual (emulator):
[{'seq': '1', 'path': '/api/v1/users/ana served', 'version': 'v1', 'user': 'ana served'}, {'seq': '2', 'path': '/static/logo.png served'}, {'seq': '3', 'path': '/api/v2/users/bo served', 'version': 'v2', 'user': 'bo served'}, {'seq': '4', 'path': '/api/v2/orders/77 served'}, {'seq': '5', 'path': '/api/v3/users/cy served', 'version': 'v3', 'user': 'cy served'}]

AssertionError: chained parse returned [...], expected [...] (check_logs_insights_parse_of_an_extracted_field_keeps_unmatched_events.py line 98). Row count, row order and the matched/unmatched split (3 matched, 2 unmatched) are all correct; every field produced by a trailing wildcard carries the message's remaining text (` served`).

## Steps to Reproduce
1. logs.CreateLogGroup(logGroupName=<group>) and logs.CreateLogStream(logGroupName=<group>, logStreamName='edge').
2. logs.PutLogEvents with five events whose messages are `GET seq=<n> path=<path> served` for paths /api/v1/users/ana, /static/logo.png, /api/v2/users/bo, /api/v2/orders/77, /api/v3/users/cy.
3. logs.StartQuery(logGroupName=<group>, startTime=<now-300s>, endTime=<now+300s>, queryString="parse @message 'seq=* path=* ' as seq, path | parse path '/api/*/users/*' as version, user | display seq, path, version, user").
4. Poll logs.GetQueryResults(queryId=...) until status == 'Complete'.
5. Observe each row's `path` (and the chained `user`) ends with ` served`; AWS stops the capture at the space required by the pattern's trailing literal, yielding `/api/v1/users/ana` and `ana`.
