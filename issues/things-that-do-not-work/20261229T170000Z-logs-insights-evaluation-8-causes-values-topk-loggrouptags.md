Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.insights-stats-values-collects-each-groups-distinct-values logs.insights-topk-with-a-by-clause-rejected logs.insights-source-log-group-tags-wildcard-and-negation-select-tagged-groups logs.insights-parse-csv-assigns-columns-to-aliases-in-order logs.insights-pattern-on-parsed-field-ignores-text-outside-it logs.insights-bin-calendar-units-floor-to-week-month-quarter-and-year-starts logs.insights-sort-orders-symbols-digit-chunks-and-case-by-unicode logs.saved-query-invoked-by-dollar-name-substitutes-values-and-defaults logs.saved-query-parameter-without-default-left-unset-rejected logs.start-query-dollar-name-of-unsaved-query-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: cloudwatch-logs|StartQuery|MalformedQueryException
Issue-Key: logs.insights-parse-csv-assigns-columns-to-aliases-in-order|run#16|AssertionError|assert got == want, f"{query!r} extracted {got!r}, expected {want!r}"
Issue-Key: logs.insights-pattern-on-parsed-field-ignores-text-outside-it|_dynamic_values#20|KeyError|for token in json.loads(row["@tokens"]):
Issue-Key: logs.insights-bin-calendar-units-floor-to-week-month-quarter-and-year-starts|run#14|AssertionError|assert got == want, f"{text!r} gave {got!r}, expected period starts {want!r}"
Issue-Key: logs.insights-sort-orders-symbols-digit-chunks-and-case-by-unicode|run#16|AssertionError|assert ascending == _ORDER, f"sort key asc gave {ascending!r}; the documented order is {_ORDER!r}"
Issue-Key: logs.saved-query-parameter-without-default-left-unset-rejected|run#18|AssertionError|assert (code, message) == ("InvalidParameterException", expected), (
Issue-Key: logs.start-query-dollar-name-of-unsaved-query-rejected|run#19|AssertionError|assert (code, message) == ("InvalidParameterException", expected), (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# logs Insights evaluation: 8 causes — values()/topk()/logGroupTags() and $saved-query substitution are unknown to the compiler, and parse csv, pattern @tokens, bin() calendar units and sort ordering evaluate wrongly

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQuery

## Description
Eight net-new root causes in the CloudWatch Logs Insights compiler/evaluator behind StartQuery and GetQueryResults. Smithy (com.amazonaws.cloudwatchlogs#Logs_20140328): StartQuery errors include MalformedQueryException (client, httpError 400); GetQueryResults returns results rows of field/value pairs. Earlier function-coverage issues (20261127T155721Z-logs-insights-10-documented-cwli-functions-parse-but..., 20261217T032104Z-logs-3-net-new-causes-the-insights-compiler...) covered different functions and do not carry these replay keys.

Cause 1 of 8: `values()` is not a known aggregate.
AWS: `stats values(<field>) as <alias> by <key>` runs and each group's row carries that group's distinct values.
Emulator: StartQuery is refused with MalformedQueryException / HTTP 400 and `Unrecognized function name: values ([92,103]) (Service: AWSLogs; ...)`.
Fix: the Insights aggregate-function table + evaluator in the StartQuery handler.
Traces: logs.insights-stats-values-collects-each-groups-distinct-values.

Cause 2 of 8: `topk()` is not a known function.
AWS: a `topk` call with a `by` clause is refused — but with the compiler's own refusal for that misuse, not as an unknown name; the function itself exists.
Emulator: `Unrecognized function name: topk ([90,102]) (Service: AWSLogs; ...)`.
Fix: the Insights function table in the StartQuery query compiler.
Traces: logs.insights-topk-with-a-by-clause-rejected.

Cause 3 of 8: `logGroupTags(...)` inside SOURCE is not parsed.
AWS: `SOURCE logGroups(logGroupTags([{"key": ..., "value": ...}]))` with wildcard and negation selects the tagged groups and the query runs.
Emulator: StartQuery is refused MalformedQueryException with `Invalid syntax while using query definition snippets: unexpected symbol found ) logGroupTags([{"key" at line 1 and position 66 (...)`.
Fix: the SOURCE/logGroups selector grammar in the StartQuery query compiler.
Traces: logs.insights-source-log-group-tags-wildcard-and-negation-select-tagged-groups.

Cause 4 of 8: `parse @message csv as a, b, ...` extracts nothing.
AWS: the csv parser assigns columns to the aliases in order, honours quoted fields holding the delimiter, yields an empty string for an empty column, ignores trailing extra columns and assigns a single standalone value to the first alias.
Emulator: every row comes back with no extracted fields at all ({} per message).
Fix: the `parse ... csv` evaluator in the Insights result evaluation.
Traces: logs.insights-parse-csv-assigns-columns-to-aliases-in-order.

Cause 5 of 8: `pattern` over a parsed field produces no @tokens column.
AWS: `pattern <parsed field>` returns rows carrying @tokens (the token list of the clustered pattern) and ignores the text outside the parsed field.
Emulator: the result rows have no `@tokens` key (the check fails with KeyError: '@tokens').
Fix: the pattern-command output projection in the Insights evaluator.
Traces: logs.insights-pattern-on-parsed-field-ignores-text-outside-it.

Cause 6 of 8: `bin()` with calendar units does not floor to calendar period starts.
AWS: `bin(1w)`/`1mo`/`1q`/`1y` floor each timestamp to the start of the containing calendar period, so the returned keys are the period starts the events fall in.
Emulator: returns buckets on its own grid — for one week-binned query it answered {'2026-12-10': 1, '2026-12-17': 3, '2026-12-24': 3} where the period starts are {'2026-12-13': 2, '2026-12-20': 3, '2026-12-27': 2}.
Fix: the bin() calendar-unit flooring in the Insights evaluator.
Traces: logs.insights-bin-calendar-units-floor-to-week-month-quarter-and-year-starts.

Cause 7 of 8: `sort <key> asc` does not use the documented collation.
AWS orders symbols, then digit-leading chunks, then '@'-leading, then letters (case-insensitively within a chunk), then bare numbers — documented order ['!:', '#', '*%04', '0#', '5A', '111A', '2345_', '@', '@_', 'A', 'A9876fghj', 'a12345hfh', '0', '1', '2', '3'].
Emulator: ['!:', '#', '*%04', '@', '@_', 'A', 'A9876fghj', 'a12345hfh', '0#', '5A', '111A', '2345_', '0', '1', '2', '3'] — the digit-leading chunks sort after the letters.
Fix: the sort comparator in the Insights evaluator.
Traces: logs.insights-sort-orders-symbols-digit-chunks-and-case-by-unicode.

Cause 8 of 8: a saved query invoked by `$<name>` is not substituted.
AWS: StartQuery accepts `$<saved query name>(<param>=<value>)`, substitutes the saved query's text (applying parameter values and defaults), and refuses only the real faults — an unset parameter with no default, and a `$name` that names no saved query — with MalformedQueryException naming that condition.
Emulator: the `$name(...)` token is not recognised at all; every form answers `unexpected symbol found $<name>(<args>) at line 1 and position 84 (...)`, so the substitution path never runs and the two refusals carry a parse error instead of the saved-query diagnostic.
Fix: saved-query ($name) expansion in the StartQuery query compiler.
Traces: logs.saved-query-invoked-by-dollar-name-substitutes-values-and-defaults, logs.saved-query-parameter-without-default-left-unset-rejected, logs.start-query-dollar-name-of-unsaved-query-rejected.

Why (all causes): documented CWLI constructs are either refused outright — so a dashboard, saved query or alarm written against AWS cannot run at all — or they run and return values AWS would not return, which a client cannot detect.

## Evidence
Cause 1: botocore.errorfactory.MalformedQueryException ... "Unrecognized function name: values ([92,103]) (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: 18a4ecab-...; Proxy: null)".
Cause 2: "Unrecognized function name: topk ([90,102]) (...)".
Cause 3: "Invalid syntax while using query definition snippets: unexpected symbol found ) logGroupTags([{\"key\" at line 1 and position 66 (...)".
Cause 4: "'parse @message csv as yr, page, verb, status, ms | display ...' extracted {'standalone': {}, '2026,admin,PUT,500,90,trailing': {}, ...}, expected {'2026,checkout,POST,201,38': {'yr': '2026', 'page': 'checkout', ...}, ...}".
Cause 5: KeyError: '@tokens'.
Cause 6: "'stats count(*) as n by bin(1w) as period' gave {'2026-12-10 00:00:00.000': '1', '2026-12-17 ...': '3', '2026-12-24 ...': '3'}, expected period starts {'2026-12-13 ...': '2', '2026-12-20 ...': '3', '2026-12-27 ...': '2'}".
Cause 7: "sort key asc gave ['!:', '#', '*%04', '@', '@_', 'A', 'A9876fghj', 'a12345hfh', '0#', '5A', '111A', '2345_', '0', '1', '2', '3']; the documented order is ['!:', '#', '*%04', '0#', '5A', '111A', '2345_', '@', '@_', 'A', 'A9876fghj', 'a12345hfh', '0', '1', '2', '3']".
Cause 8: "unexpected symbol found $<saved-query-name>(logLevel at line 1 and position 84 (...)"; "StartQuery leaving the parameter unset gave ('MalformedQueryException', 'unexpected symbol found $<name>() at line 1 and position 84 (...)')"; "StartQuery naming an unsaved query gave ('MalformedQueryException', 'unexpected symbol found $<name>() at line 1 and position 84 (...)')".

## Steps to Reproduce
1. logs:CreateLogGroup + CreateLogStream + PutLogEvents with JSON and CSV-shaped messages; tag two log groups for cause 3.
2. StartQuery `stats values(<field>) as vals by <key>` → refused 'Unrecognized function name: values'.
3. StartQuery a `topk(...) by ...` call → refused 'Unrecognized function name: topk'.
4. StartQuery `SOURCE logGroups(logGroupTags([{"key":...,"value":...}])) | ...` → refused with a snippet-syntax error.
5. StartQuery `parse @message csv as yr, page, verb, status, ms | display ...` and read GetQueryResults — no parsed columns.
6. StartQuery `parse ... | pattern <parsed field>` → rows carry no @tokens.
7. StartQuery `stats count(*) as n by bin(1w) as period` over events spanning several weeks → bucket keys are not calendar period starts.
8. StartQuery `fields key | sort key asc` over the mixed symbol/digit/letter keys → collation differs.
9. PutQueryDefinition a parameterised saved query, then StartQuery `$<name>(param=value)`, `$<name>()` with an unset no-default parameter, and `$<name>()` for a never-saved name — all three answer the same parse error.
