Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.insights-dedup-over-a-function-call-or-an-alias-rejected logs.insights-fields-without-separating-comma-rejected logs.insights-filter-index-not-equal-operator-rejected logs.insights-parse-glob-with-fewer-names-than-wildcards-rejected logs.insights-pattern-after-anomaly-rejected logs.insights-source-after-a-pipe-rejected logs.insights-diff-unknown-period-modifier-rejected logs.insights-filter-without-a-condition-rejected logs.query-definition-parameters-outside-logs-insights-ql-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.insights-dedup-over-a-function-call-or-an-alias-rejected|_refused#26|AssertionError|raise AssertionError(f"StartQuery accepted a query it must refuse: {answer!r}")
Issue-Key: logs.insights-fields-without-separating-comma-rejected|_refused_with#18|AssertionError|raise AssertionError(f"{request['queryString']!r} started as query {ok['queryId']!r}")
Issue-Key: logs.insights-filter-index-not-equal-operator-rejected|_refusal#21|AssertionError|raise AssertionError(f"StartQuery was expected to be refused but started {began!r}")
Issue-Key: logs.insights-parse-glob-with-fewer-names-than-wildcards-rejected|_refusal#18|AssertionError|raise AssertionError(f"StartQuery was expected to be refused but started {began!r}")
Issue-Key: logs.insights-pattern-after-anomaly-rejected|_refused#22|AssertionError|raise AssertionError(f"StartQuery ran {text!r}: {started!r}")
Issue-Key: logs.insights-source-after-a-pipe-rejected|_must_refuse#19|AssertionError|raise AssertionError(f"StartQuery accepted {request['queryString']!r}: {opened['queryId']}")
Issue-Key: logs.insights-diff-unknown-period-modifier-rejected|run#21|AssertionError|assert got == want, f"{_UNKNOWN!r} was refused with {got!r}; expected {want!r}"
Issue-Key: logs.insights-filter-without-a-condition-rejected|run#23|AssertionError|assert code == _MALFORMED and message.startswith(head + tail) and message.endswith(
Issue-Key: logs.query-definition-parameters-outside-logs-insights-ql-rejected|_refusal#14|AssertionError|raise AssertionError(f"expected the save to be refused, but it returned {result!r}")
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# logs Insights StartQuery: 9 causes — six malformed queries are accepted with a queryId and three refusals name the wrong symbol/position

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQuery

## Description
Nine net-new root causes in the CloudWatch Logs Insights query compiler reached through StartQuery (and one through PutQueryDefinition). Smithy (com.amazonaws.cloudwatchlogs#Logs_20140328): StartQuery errors include MalformedQueryException (client, httpError 400) and a refused StartQuery returns no queryId; PutQueryDefinition errors include InvalidParameterException (client, httpError 400). Every refusal message AWS emits here carries the service trailer `(Service: AWSLogs; Status Code: 400; Error Code: <code>; Request ID: <request id>; Proxy: null)`, whose only variable part is the request id. Open issue 20261127T155721Z-logs-startquery-performs-no-query-validation-27-malformed.md records other malformed queries; it does not carry these replay keys, so they are listed here.

Cause 1 of 9: `dedup` over a function call or an alias is accepted.
AWS: refuses with MalformedQueryException / HTTP 400 and starts nothing — dedup takes bare field names only.
Emulator: HTTP 200 with a queryId (e.g. {'queryId': '00000000-0000-4000-8000-000000000003'}).
Fix: StartQuery handler's query validation (dedup argument kind).
Traces: logs.insights-dedup-over-a-function-call-or-an-alias-rejected.

Cause 2 of 9: `fields` with two field names and no separating comma is accepted.
AWS: `fields @message @logStream` is refused with MalformedQueryException / HTTP 400.
Emulator: starts the query (queryId '00000000-0000-4000-8000-000000000002').
Fix: the fields-clause grammar in the StartQuery query compiler.
Traces: logs.insights-fields-without-separating-comma-rejected.

Cause 3 of 9: `filterIndex` with a not-equal operator is accepted.
AWS: refuses the unsupported operator with MalformedQueryException / HTTP 400 and starts nothing.
Emulator: HTTP 200 with a queryId.
Fix: the filterIndex operator table in the StartQuery query validation.
Traces: logs.insights-filter-index-not-equal-operator-rejected.

Cause 4 of 9: `parse` with a glob holding more wildcards than names is accepted.
AWS: refuses with MalformedQueryException / HTTP 400 — every wildcard needs a name.
Emulator: HTTP 200 with a queryId.
Fix: the parse-glob arity check in the StartQuery query validation.
Traces: logs.insights-parse-glob-with-fewer-names-than-wildcards-rejected.

Cause 5 of 9: `pattern` after `anomaly` is accepted.
AWS: refuses `pattern @message | anomaly | pattern @message` with MalformedQueryException / HTTP 400 — pattern may not follow anomaly.
Emulator: HTTP 200 with a queryId.
Fix: the stage-ordering rules in the StartQuery query validation.
Traces: logs.insights-pattern-after-anomaly-rejected.

Cause 6 of 9: `SOURCE` after a pipe is accepted.
AWS: SOURCE must be the first stage; `stats count(*) as n | SOURCE logGroups(namePrefix: [...])` is refused with MalformedQueryException / HTTP 400.
Emulator: starts the query (queryId 00000000-0000-4000-8000-000000000002).
Fix: the stage-position rule for SOURCE in the StartQuery query validation.
Traces: logs.insights-source-after-a-pipe-rejected.

Cause 7 of 9: an unknown `diff` period modifier is reported at the wrong symbol and position.
AWS: `pattern @message | diff previousYear` is refused with MalformedQueryException / HTTP 400 and the message `unexpected symbol found <EOF> at line 1 and position 120` + trailer — the parser consumes the modifier token and reports end-of-input. Fixed text: `unexpected symbol found`, `at line`, `and position`; variable parts: the symbol and the line/position, derived from the submitted query.
Emulator: `unexpected symbol found previousYear at line 1 and position 108`.
Fix: the diff-modifier grammar/position reporting in the StartQuery query compiler.
Traces: logs.insights-diff-unknown-period-modifier-rejected.

Cause 8 of 9: `filter` with no condition is reported at the wrong symbol and position.
AWS: `fields order | filter | sort order asc` is refused with MalformedQueryException / HTTP 400 and `unexpected symbol found order at line 1 and position 112` + trailer.
Emulator: `unexpected symbol found | at line 1 and position 105`.
Fix: the filter-clause grammar/position reporting in the StartQuery query compiler.
Traces: logs.insights-filter-without-a-condition-rejected.

Cause 9 of 9: PutQueryDefinition stores `parameters` on a definition whose queryLanguage is not Logs Insights QL.
AWS: refuses a saved query that declares parameters outside CWLI with a 400 client error and stores no definition.
Emulator: HTTP 200 with {'queryDefinitionId': '00000000-0000-4000-8000-000000000003'}.
Fix: PutQueryDefinition's validation (parameters are permitted only for the CWLI query language).
Traces: logs.query-definition-parameters-outside-logs-insights-ql-rejected.

Why (all causes): a malformed query is silently accepted, so a client polls GetQueryResults for a query AWS would never have started and cannot tell a typo from an empty window; where the query is refused, a client that locates the fault from the reported symbol/position points at the wrong token.

## Evidence
Cause 1: "StartQuery accepted a query it must refuse: {'queryId': '00000000-0000-4000-8000-000000000003', ... 'HTTPStatusCode': 200 ...}".
Cause 2: "'fields @message @logStream' started as query '00000000-0000-4000-8000-000000000002'".
Cause 3: "StartQuery was expected to be refused but started {'queryId': '00000000-0000-4000-8000-000000000003', ...}".
Cause 4: "StartQuery was expected to be refused but started {'queryId': '00000000-0000-4000-8000-000000000002', ...}".
Cause 5: "StartQuery ran 'pattern @message | anomaly | pattern @message': {'queryId': '00000000-0000-4000-8000-000000000003', ...}".
Cause 6: "StartQuery accepted \"stats count(*) as n | SOURCE logGroups(namePrefix: ['<group>'])\": 00000000-0000-4000-8000-000000000002".
Cause 7: "'pattern @message | diff previousYear' was refused with ('MalformedQueryException', 'unexpected symbol found previousYear at line 1 and position 108 (...)'); expected ('MalformedQueryException', 'unexpected symbol found <EOF> at line 1 and position 120 (...)')".
Cause 8: "'fields order | filter | sort order asc' was refused with ('MalformedQueryException', 'unexpected symbol found | at line 1 and position 105 (...)'); expected MalformedQueryException with 'unexpected symbol found order at line 1 and position 112'".
Cause 9: "expected the save to be refused, but it returned {'queryDefinitionId': '00000000-0000-4000-8000-000000000003', ... 'HTTPStatusCode': 200 ...}".

## Steps to Reproduce
1. logs:CreateLogGroup + CreateLogStream + PutLogEvents so a window exists.
2. Call logs:StartQuery with each of: a `dedup` over a function call/alias; `fields @message @logStream`; a `filterIndex` not-equal comparison; `parse` with a glob having more wildcards than names; `pattern @message | anomaly | pattern @message`; `stats count(*) as n | SOURCE logGroups(namePrefix: [...])`. Each answers HTTP 200 with a queryId instead of 400 MalformedQueryException.
3. Call logs:StartQuery with `pattern @message | diff previousYear` and with `fields order | filter | sort order asc` and compare the reported symbol and position with AWS's.
4. Call logs:PutQueryDefinition with queryLanguage other than CWLI plus a `parameters` list — it is stored instead of refused.
