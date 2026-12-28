Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.insights-frommillis-truncates-toward-zero-and-floors-negative-epochs logs.logs-insights-semantics-parse-glob-and-named-capture-extract-planted-values
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.insights-frommillis-truncates-toward-zero-and-floors-negative-epochs|run#17|AssertionError|assert rows["m10"] == {"k": "m10"}, f"fromMillis of a text field must yield nothing, got {rows['m10']!r}"
Issue-Key: logs.logs-insights-semantics-parse-glob-and-named-capture-extract-planted-values|run#29|AssertionError|assert rows == want, f"partial glob bound {rows!r}; hand evaluation gives {want!r}"
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 854e795800d59204974f83fe0339ca1339833c9d

# logs: 2 net-new Insights evaluation causes — fromMillis() coerces a string-typed field instead of yielding no value, and a trailing glob wildcard in `parse` stops short of the end of the line

> _Note: this issue was identified against the code base at commit `854e795800d59204974f83fe0339ca1339833c9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQuery

## Description
Two net-new behavioral root causes in the CloudWatch Logs Insights query engine, grounded in the simparity-behavioral-aws-v1 replay against this checkout. Both must be closed before submitting. Neither failing check is marked OWNED/ALREADY FILED by the replay; the open Insights issues 20261217T032104Z-logs-7-net-new-causes-startquery-accepts-semantically.md, 20261217T032104Z-logs-5-net-new-causes-in-insights-sorting.md and 20261214T211310Z-logs-5-net-new-causes-in-the-insights.md cover other Insights causes and carry no replay key for these two, so they are filed here.

Cause 1 of 2 — fromMillis() applied to a STRING-typed field produces a timestamp instead of no value, so every function derived from it also produces a value.
AWS: recorded behavior only (the Insights function surface is documented, not modelled: https://docs.aws.amazon.com/AmazonCloudWatch/latest/logs/CWL_QuerySyntax-operations-functions.html — fromMillis(number) converts an epoch-millisecond NUMBER to a timestamp). An Insights function whose operand is of the wrong type yields NO value for that row: the derived field is simply absent from the row's field list, so a row that only carries the discriminator field comes back with that field alone. For a JSON event whose member is the quoted string "1700000000000", fromMillis(t) and therefore toMillis(fromMillis(t)), datefloor(fromMillis(t),1d) and dateceil(fromMillis(t),1h) are all absent from the result row. The same check's NUMERIC operands (0, -1, -1000, -1.5, 1.5, 86399999, -86400001, 1700000000123.7, 253402300800000) are evaluated correctly by the emulator — the divergence is confined to the string operand.
Emulator: the string operand is coerced to a number and evaluated as if it were numeric. The row for the event {"k":"m10","t":"1700000000000"} comes back as {'k': 'm10', 'ts': '2023-11-14 22:13:20.000', 'back': '1700000000000', 'day_floor': '1699920000000', 'hour_ceil': '1700002800000'} where AWS returns {'k': 'm10'} only.
Why: a client cannot distinguish a field that genuinely holds an epoch from one that holds text that merely looks like one. Queries that use `fields fromMillis(x)` / `filter ispresent(...)` to separate well-typed events from mis-typed ones silently classify string-typed events as timestamped, and dashboards built on that split are wrong in a way nothing in the result signals.
Fix: operand type resolution in the Insights expression evaluator of the CloudWatch Logs crate — fromMillis (and the date functions composed over it) must return no value for a non-numeric operand rather than parse the string.
Traces: logs.insights-frommillis-truncates-toward-zero-and-floors-negative-epochs.

Cause 2 of 2 — the trailing `*` of a glob `parse` pattern is bound to one token instead of the remainder of the line.
AWS: recorded behavior only (glob `parse` is documented, not modelled: `parse @message '<glob>' as f1, f2, ...`). Each `*` in the glob is bound positionally, and a `*` with no literal text after it extends to the END of the line. For the pattern 'GET * status=*' as path, code against the line 'GET /orders/17 status=200 user=alice took=35ms', path is '/orders/17' and code is '200 user=alice took=35ms'; for 'GET /health status=500 user=carol took=7ms', path is '/health' and code is '500 user=carol took=7ms'. A line the pattern does not match ('POST /orders ...', 'heartbeat ok') is returned with NO parsed fields at all — which the emulator does get right.
Emulator: the trailing wildcard is cut at the first whitespace, so code is bound to '200' and '500' instead of the rest of the line. Rows returned: [{'@message': 'GET /orders/17 status=200 user=alice took=35ms', 'path': '/orders/17', 'code': '200'}, {'@message': 'POST /orders status=201 user=bob took=120ms'}, {'@message': 'GET /health status=500 user=carol took=7ms', 'path': '/health', 'code': '500'}, {'@message': 'heartbeat ok'}]. The same check's five-wildcard glob with literal text between every wildcard, and the named-capture regex form, are both evaluated correctly — the divergence is specific to a wildcard at the end of the pattern.
Why: the very common 'prefix then rest-of-line' extraction (a message, a stack trace tail, a query string) returns a truncated value, so any downstream filter, stats or display over that field is computed from a fragment, with no indication that the capture was cut.
Fix: glob-pattern compilation in the Insights `parse` implementation of the CloudWatch Logs crate — a wildcard with no following literal must be greedy to end-of-line.
Traces: logs.logs-insights-semantics-parse-glob-and-named-capture-extract-planted-values.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) against this checkout, service heading `logs`.

Cause 1 — logs.insights-frommillis-truncates-toward-zero-and-floors-negative-epochs [mismatch]:
AssertionError: fromMillis of a text field must yield nothing, got {'k': 'm10', 'ts': '2023-11-14 22:13:20.000', 'back': '1700000000000', 'day_floor': '1699920000000', 'hour_ceil': '1700002800000'}
Query: "fields k, fromMillis(t) as ts, toMillis(fromMillis(t)) as back, toMillis(datefloor(fromMillis(t), 1d)) as day_floor, toMillis(dateceil(fromMillis(t), 1h)) as hour_ceil | sort k asc" over events {"k":"m01","t":0} ... {"k":"m10","t":"1700000000000"} (the last one a STRING).
Expected (AWS): the m10 row is {'k': 'm10'} — no ts/back/day_floor/hour_ceil at all. Every numeric row matched.

Cause 2 — logs.logs-insights-semantics-parse-glob-and-named-capture-extract-planted-values [mismatch]:
AssertionError: partial glob bound [{'@message': 'GET /orders/17 status=200 user=alice took=35ms', 'path': '/orders/17', 'code': '200'}, ...]; hand evaluation gives [{'@message': 'GET /orders/17 status=200 user=alice took=35ms', 'path': '/orders/17', 'code': '200 user=alice took=35ms'}, ...]
Query: "parse @message 'GET * status=*' as path, code | sort @timestamp asc | display @message, path, code".
Expected (AWS): code = '200 user=alice took=35ms' and '500 user=carol took=7ms'; the two non-matching lines carry @message only (the emulator matches on those two).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateLogGroup + CreateLogStream, then PutLogEvents with JSON messages {"k":"m01","t":0} ... {"k":"m09","t":253402300800000} plus {"k":"m10","t":"1700000000000"} (t quoted as a string in the last one).
3. StartQuery with "fields k, fromMillis(t) as ts, toMillis(fromMillis(t)) as back | sort k asc" and poll GetQueryResults to Complete. Observed: the m10 row carries ts and back; AWS returns only k for that row.
4. In a second group, PutLogEvents the lines 'GET /orders/17 status=200 user=alice took=35ms', 'POST /orders status=201 user=bob took=120ms', 'GET /health status=500 user=carol took=7ms', 'heartbeat ok'.
5. StartQuery with "parse @message 'GET * status=*' as path, code | sort @timestamp asc | display @message, path, code". Observed: code='200' / '500'; AWS binds the rest of the line ('200 user=alice took=35ms' / '500 user=carol took=7ms').
6. Re-replay the check ids in trace_ids.
