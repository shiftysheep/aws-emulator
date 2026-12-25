Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.deep-logs-1-logsql-sql-having-on-aggregate-expression-rejected logs.insights-abs-wrong-arity-rejected logs.insights-anomaly-without-preceding-pattern-rejected logs.insights-concat-without-arguments-rejected logs.insights-count-distinct-wrong-arity-rejected logs.insights-diff-without-a-preceding-pattern-rejected logs.insights-display-without-a-field-rejected logs.insights-earliest-inside-fields-rejected logs.insights-earliest-without-field-rejected logs.insights-fields-dangling-token-rejected logs.insights-filter-index-function-operand-rejected logs.insights-frommillis-wrong-arity-rejected logs.insights-greatest-without-arguments-rejected logs.insights-isempty-argument-count-rejected logs.insights-ispresent-wrong-argument-count-rejected logs.insights-jsonparse-argument-count-rejected logs.insights-latest-without-argument-or-outside-stats-rejected logs.insights-limit-above-maximum-rejected logs.insights-parse-regex-without-named-capture-rejected logs.insights-pct-percent-past-100-rejected logs.insights-replace-with-a-fourth-argument-rejected logs.insights-sort-ahead-of-last-stats-rejected logs.insights-sorts-first-malformed-use-rejected logs.insights-stats-bin-period-without-a-unit-rejected logs.insights-stddev-second-argument-rejected logs.insights-strcontains-wrong-arity-rejected logs.insights-tomillis-wrong-argument-count-rejected logs.insights-unmask-wrong-arity-rejected logs.insights-unnest-without-into-target-rejected logs.logs-insights-semantics-semantic-error-rejected-at-start logs.logs-insights-semantics-syntax-error-rejected-at-start logs.logsquery-parse-with-an-unclosed-regex-group-rejected logs.logsquery-redefining-a-parsed-field-rejected logs.malformed-query-rejected logs.start-query-without-log-group-selector-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.deep-logs-1-logsql-sql-having-on-aggregate-expression-rejected|run#13|AssertionError|assert msg == expected, (
Issue-Key: logs.insights-abs-wrong-arity-rejected|run#11|AssertionError|assert (code, message) == ("MalformedQueryException", expected), (
Issue-Key: logs.insights-anomaly-without-preceding-pattern-rejected|run#21|AssertionError|assert (code, msg) == ("MalformedQueryException", expected), (
Issue-Key: logs.insights-concat-without-arguments-rejected|_assert_arity_refusal#12|AssertionError|assert (code, message) == ("MalformedQueryException", expected), (
Issue-Key: logs.insights-count-distinct-wrong-arity-rejected|run#17|AssertionError|assert message == want, f"{empty!r} refusal was {message!r}, expected {want!r}"
Issue-Key: logs.insights-diff-without-a-preceding-pattern-rejected|run#17|AssertionError|assert got == expected, f"{_REFUSED!r} was refused with {got!r}; expected {expected!r}"
Issue-Key: logs.insights-display-without-a-field-rejected|run#11|AssertionError|assert message.startswith("unexpected symbol found <EOF> at line 1 and position ") and message.endswith(
Issue-Key: logs.insights-earliest-inside-fields-rejected|run#24|AssertionError|assert (code, message) == ("MalformedQueryException", expected), (
Issue-Key: logs.insights-earliest-without-field-rejected|run#27|AssertionError|assert (code, message) == ("MalformedQueryException", _compile_failure(message)), (
Issue-Key: logs.insights-fields-dangling-token-rejected|run#13|AssertionError|assert (code, message) == ("MalformedQueryException", want), (
Issue-Key: logs.insights-filter-index-function-operand-rejected|run#17|AssertionError|assert msg.startswith(_HEAD) and msg.endswith(_TAIL), (
Issue-Key: logs.insights-frommillis-wrong-arity-rejected|_assert_arity_refusal#12|AssertionError|assert (code, message) == ("MalformedQueryException", expected), (
Issue-Key: logs.insights-greatest-without-arguments-rejected|run#13|AssertionError|assert message == _expected_text(message), f"greatest() refusal text was {message!r}"
Issue-Key: logs.insights-isempty-argument-count-rejected|_span_of#22|AssertionError|assert outer, f"refusal message lacks the service suffix: {message!r}"
Issue-Key: logs.insights-ispresent-wrong-argument-count-rejected|run#11|AssertionError|assert message == _arity_message(kind, span, message), f"{text!r} refusal text was {message!r}"
Issue-Key: logs.insights-jsonparse-argument-count-rejected|_parts#23|AssertionError|assert tail, f"message lacks the service suffix: {message!r}"
Issue-Key: logs.insights-latest-without-argument-or-outside-stats-rejected|_envelope#20|AssertionError|assert m, f"message lacks the service suffix: {message!r}"
Issue-Key: logs.insights-limit-above-maximum-rejected|run#14|AssertionError|assert message.startswith("Row limit exceeded. Specified: 100001. Maximum: 100000 ([") and message.endswith(
Issue-Key: logs.insights-parse-regex-without-named-capture-rejected|run#18|AssertionError|assert msg.startswith(_HEAD) and msg.endswith(_TAIL), (
Issue-Key: logs.insights-pct-percent-past-100-rejected|run#27|AssertionError|assert (code, message) == ("MalformedQueryException", _malformed(text, message)), (
Issue-Key: logs.insights-replace-with-a-fourth-argument-rejected|run#13|AssertionError|assert (code, message) == ("MalformedQueryException", want), (
Issue-Key: logs.insights-sort-ahead-of-last-stats-rejected|run#23|AssertionError|assert (code, message) == ("MalformedQueryException", _with_suffix(
Issue-Key: logs.insights-sorts-first-malformed-use-rejected|run#14|AssertionError|assert (code, msg) == ("MalformedQueryException",
Issue-Key: logs.insights-stats-bin-period-without-a-unit-rejected|run#19|AssertionError|assert got == expected, f"{_REFUSED!r} was refused with {got!r}; expected {expected!r}"
Issue-Key: logs.insights-stddev-second-argument-rejected|run#29|AssertionError|assert (code, message) == ("MalformedQueryException", expected), (
Issue-Key: logs.insights-strcontains-wrong-arity-rejected|_assert_arity_refusal#12|AssertionError|assert (code, message) == ("MalformedQueryException", expected), (
Issue-Key: logs.insights-tomillis-wrong-argument-count-rejected|run#12|AssertionError|assert message == _want(prefix, expected_span, message), f"{text!r} was refused with {message!r}"
Issue-Key: logs.insights-unmask-wrong-arity-rejected|run#25|AssertionError|assert message == want, f"unmask() refusal was {message!r}, expected {want!r}"
Issue-Key: logs.insights-unnest-without-into-target-rejected|run#16|AssertionError|assert (code, msg) == ("MalformedQueryException", expected), (
Issue-Key: logs.logs-insights-semantics-semantic-error-rejected-at-start|run#18|AssertionError|assert msg == expected, f"unknown function: expected message {expected!r}, got {msg!r}"
Issue-Key: logs.logs-insights-semantics-syntax-error-rejected-at-start|run#18|AssertionError|assert msg1 == expected1, f"unknown command: expected message {expected1!r}, got {msg1!r}"
Issue-Key: logs.logsquery-parse-with-an-unclosed-regex-group-rejected|run#17|AssertionError|assert code_msg == expected, (
Issue-Key: logs.logsquery-redefining-a-parsed-field-rejected|run#18|AssertionError|assert code_msg == expected, f"expected message {expected!r}, got {code_msg!r}"
Issue-Key: logs.malformed-query-rejected|run#15|AssertionError|assert code_msg == expected, f"expected message {expected!r}, got {code_msg!r}"
Issue-Key: logs.start-query-without-log-group-selector-rejected|run#16|AssertionError|assert message == expected_message, f"expected message {expected_message!r}, got {message!r}"
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 69ec6056d6a0338ba57385b90236b7760bf660ab

# REOPENS: every MalformedQueryException from StartQuery still omits the AWSLogs refusal suffix CloudWatch Logs appends to the message (1 cause, 35 checks)

> _Note: this issue was identified against the code base at commit `69ec6056d6a0338ba57385b90236b7760bf660ab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQuery

## Description
REOPENS 20261127T024408Z-logs-every-malformedqueryexception-from-startquery-omits-the-awslogs.md: its fix left the call refused. That issue is marked fixed, but the identical divergence is still served, and this replay surfaces it on 35 checks (its own 7 replay keys are all still failing, plus 28 more). This is not a new defect — it is the same one, unfixed, with a much wider blast radius.

Cause 1 of 1: StartQuery's MalformedQueryException carries only the bare query-compiler diagnostic; the per-call suffix CloudWatch Logs appends to that message is absent entirely.

AWS: Smithy (services/service-com-amazonaws-cloudwatchlogs-logs-20140328) — StartQuery models MalformedQueryException with errorKind client and httpError 400 (defaulted); the model does not state the message text, so the message itself is recorded behavior only. In every recording the Error.Message of a StartQuery refusal is the compiler's own sentence followed, inside the same string, by the fixed suffix " (Service: AWSLogs; Status Code: <status>; Error Code: <code>; Request ID: <request id>; Proxy: null)". Fixed text in that suffix, exactly: "(Service: AWSLogs; Status Code: ", "; Error Code: ", "; Request ID: ", "; Proxy: null)". Variable parts, taken from the refusal and the call: the status code (400 for this error), the error code (MalformedQueryException), and this call's 36-character request id. The leading sentence is also variable — it is the compiler diagnostic for the specific query, e.g. "Query cannot be compiled", "Too Few Arguments ([<start>,<end>])", "Too Many Arguments ([<start>,<end>])", "Unrecognized function name: <name> ([<start>,<end>])", "unexpected symbol found <token> at line <n> and position <p>", "No aggregation function expression allowed: <expr> ([<start>,<end>])", "Ephemeral field is already defined: <field> ([<start>,<end>])", "Expression is invalid: <literal> ([<start>,<end>])", "Row limit exceeded. Specified: <n>. Maximum: <max> ([<start>,<end>])", "Compile Error - <reason>", "Invalid syntax while using query definition snippets: <diagnostic>". The spans/positions are offsets into the service's rewritten query text and are read back out of the emulator's own message by the checks, so they are NOT part of this divergence.

Emulator: the message ends at the compiler sentence. HTTP status (400) and error code (MalformedQueryException) are correct in every one of the 35 replays, the compiler sentence itself matches in 34 of them, and no refused call left a query behind — the missing suffix is the whole divergence. Examples (whole Error.Message, expected -> actual): 'Query cannot be compiled (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <uuid>; Proxy: null)' -> 'Query cannot be compiled'; 'Too Few Arguments ([81,100]) (Service: AWSLogs; ...; Proxy: null)' -> 'Too Few Arguments ([81,100])'; 'Too Many Arguments ([81,129]) (Service: AWSLogs; ...)' -> 'Too Many Arguments ([81,129])'; 'Unrecognized function name: bogusfn ([104,114]) (Service: AWSLogs; ...)' -> 'Unrecognized function name: bogusfn ([104,114])'; 'unexpected symbol found <EOF> at line 1 and position 130 (Service: AWSLogs; ...)' -> 'unexpected symbol found <EOF> at line 1 and position 130'; 'Compile Error - Diff compilation Failed : Diff operation has to be used after Pattern (Service: AWSLogs; ...)' -> the same text without the suffix. Where a check's assertion text shows a '<missing request id>', '<no request id>', '<absent>', '<no span>' or '<none>' placeholder, that is the placeholder the check substitutes when it cannot find the 36-character request id (or the span, which it also reads from the suffixed form) in the emulator's message — i.e. direct evidence the suffix was absent.

Why: the per-call request id is not exposed anywhere else on this error, which is precisely why AWS embeds it in the message. A client, CLI user or support-facing retry path that scrapes "Error Code:" / "Request ID:" out of an Insights refusal finds nothing, and any equality or regex assertion on a documented CloudWatch Logs refusal message fails against the emulator.

Fix: the single place that serializes MalformedQueryException for the CloudWatch Logs query operations — where the compiler diagnostic becomes the error `message` it must append the "(Service: AWSLogs; Status Code: <status>; Error Code: <code>; Request ID: <this call's request id>; Proxy: null)" suffix, rather than each individual query-compile site. The previous fix attempt evidently did not land in that serializer.

Traces: the 35 failing checks listed in trace_ids. Related but not covering: open issues 20261217T032104Z-logs-5-net-new-causes-malformedqueryexception-messages-for.md (messages whose compiler sentence itself is emulator-authored or names the wrong symbol/span) and 20261217T032104Z-logs-startquery-accepts-syntactically-malformed-insights-queries-unbalanced.md (queries accepted instead of refused at all) — in the 35 checks here the verdict, status and code are already right and only the suffix is missing.

## Evidence
All 35 checks assert on the complete Error.Message of a StartQuery refusal and differ from AWS only by the absent suffix. Representative replays:

1) logs.insights-abs-wrong-arity-rejected — query 'fields abs() as v'
   expected: ('MalformedQueryException', 'Query cannot be compiled (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <missing request id>; Proxy: null)')
   got:      ('MalformedQueryException', 'Query cannot be compiled')

2) logs.insights-concat-without-arguments-rejected — 'fields concat() as v'
   expected: 'Too Few Arguments ([81,100]) (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <missing request id>; Proxy: null)'
   got:      'Too Few Arguments ([81,100])'

3) logs.insights-replace-with-a-fourth-argument-rejected — "fields k, replace(word, 'o', '0', 'x') as swapped"
   expected: 'Too Many Arguments ([81,129]) (Service: AWSLogs; ...; Proxy: null)'
   got:      'Too Many Arguments ([81,129])'

4) logs.logs-insights-semantics-semantic-error-rejected-at-start
   expected: 'Unrecognized function name: bogusfn ([104,114]) (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <no request id>; Proxy: null)'
   got:      'Unrecognized function name: bogusfn ([104,114])'

5) logs.logs-insights-semantics-syntax-error-rejected-at-start
   expected: 'unexpected symbol found frobnicate at line 1 and position 142 (Service: AWSLogs; ...; Proxy: null)'
   got:      'unexpected symbol found frobnicate at line 1 and position 142'

6) logs.deep-logs-1-logsql-sql-having-on-aggregate-expression-rejected — HAVING COUNT(*) > 1
   expected: 'No aggregation function expression allowed: filtercount(*)>1 ([164,182]) (Service: AWSLogs; ...; Proxy: null)'
   got:      'No aggregation function expression allowed: filtercount(*)>1 ([164,182])'

7) logs.insights-unnest-without-into-target-rejected — 'fields jsonParse(@message) as doc | unnest doc.parts'
   expected: 'unexpected symbol found <EOF> at line 1 and position 130 (Service: AWSLogs; ...; Proxy: null)'
   got:      'unexpected symbol found <EOF> at line 1 and position 130'

8) logs.insights-limit-above-maximum-rejected — 'fields @message | sort @timestamp asc | limit 100001'
   got:      'Row limit exceeded. Specified: 100001. Maximum: 100000 ([123,134])' with no suffix

9) logs.start-query-without-log-group-selector-rejected
   expected: 'Invalid syntax while using query definition snippets: unexpected symbol found fields at line 1 and position 0 (Service: AWSLogs; ...; Proxy: null)'
   got:      the same text with the suffix absent

10) logs.logsquery-parse-with-an-unclosed-regex-group-rejected
    got:     "Compile Error - Invalid regular expression in query: 'lat=(?<capture000>(?s)\\d+' \u2014 Unclosed group near index 25\nlat=(?<capture000>(?s)\\d+" with no suffix

Several checks pin the fixed text directly, e.g. insights-filter-index-function-operand-rejected and insights-parse-regex-without-named-capture-rejected assert msg.startswith('Query cannot be compiled (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: ') and msg.endswith('; Proxy: null)') and report only 'Query cannot be compiled'.

Status 400 and code MalformedQueryException were correct in all 35 cases; the checks that also assert DescribeQueries confirm no refused query was started.

## Steps to Reproduce
1. logs.CreateLogGroup a log group and put one event into a stream in it.
2. Call logs.StartQuery against that group with a query the Insights/LogsQL compiler refuses, e.g. queryString='fields abs() as v', 'fields concat() as v', 'fields @message | stats bogusfn(@message)', 'fields @message | diff', or 'fields @message | sort @timestamp asc | limit 100001'.
3. Read the raised ClientError: Error.Code is MalformedQueryException with HTTP 400 (correct) and Error.Message is only the compiler sentence.
4. AWS's message for the same refusal ends with ' (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <this call's 36-char request id>; Proxy: null)'. The emulator's message has no such suffix, so any exact-message comparison — and any attempt to read the request id out of the refusal — fails.
5. Repeat for the other 34 check queries in trace_ids; every one diverges the same way.
