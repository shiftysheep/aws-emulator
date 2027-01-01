Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.insights-diff-unknown-period-modifier-rejected logs.insights-parse-glob-with-fewer-names-than-wildcards-rejected logs.query-definition-parameters-outside-logs-insights-ql-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.insights-diff-unknown-period-modifier-rejected|run#22|AssertionError|assert got == want, f"{documented!r} was refused with {got!r}; expected {want!r}"
Issue-Key: logs.insights-parse-glob-with-fewer-names-than-wildcards-rejected|run#22|AssertionError|assert (code, message) == ("MalformedQueryException", _service_text(text, message)), (
Issue-Key: logs.query-definition-parameters-outside-logs-insights-ql-rejected|run#19|AssertionError|assert got == (code, want), (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: dbc0a8e2cc5e0a44510712b84f1cc7212df6cf52

# logs: 3 net-new causes — StartQuery rejects the documented `diff previousDay|previousWeek|previousMonth` modifiers as a syntax error, the glob-`parse` arity refusal carries no expression/span, and PutQueryDefinition's parameters-on-SQL refusal serves the model's doc sentence

> _Note: this issue was identified against the code base at commit `dbc0a8e2cc5e0a44510712b84f1cc7212df6cf52`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQuery

## Description
Three distinct, independent root causes in the CloudWatch Logs (`logs`) Insights query path. All three return HTTP 400 and a modelled error code, but one refuses a query form real AWS parses and accepts into compilation, and two carry emulator-authored refusal text instead of what CloudWatch Logs serves. Each must be closed on its own.

Related OPEN issues cover OTHER refusal paths of the same operations and do NOT cover any of these: 20261231T173947Z-logs-insights-startquery-3-net-new-causes-emulator.md (topk-by, unset saved-query parameter, undefined query definition), 20261229T170000Z-logs-reopens-pct-and-stddev-wrong-arity-startquery.md (pct()/stddev() arity wording), 20261229T170000Z-logs-filter-patterns-10-causes-regex-wildcard-bracket.md (FilterLogEvents patterns). The three below are net-new.

Cause 1 of 3: StartQuery refuses `pattern @message | diff previousDay` (and `previousWeek`, `previousMonth`) as an end-of-input syntax error, so a documented period-over-period diff query cannot be run at all.
  AWS:      Smithy: StartQuery.queryString (required, @length 0..10000); modelled errors include MalformedQueryException (client, httpError 400). The Insights `diff` command takes an optional comparison-period modifier and the only accepted values are `previousDay`, `previousWeek` and `previousMonth` (reference: https://docs.aws.amazon.com/AmazonCloudWatch/latest/logs/CWL_QuerySyntax-Diff.html). All three PARSE: the query gets past the grammar and is then rejected by the diff baseline rule when the compared baseline window falls outside the log group's lifetime/retention, with MalformedQueryException 400 and the fixed reason text `Compile Error - Diff compilation Failed : Query's baseline end time is either before the log groups creation time or exceeds the log groups log retention settings`, followed by the query backend's envelope ` (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <request id>; Proxy: null)`. Only an UNKNOWN modifier (e.g. `diff previousYear`) is a grammar error, refused with `unexpected symbol found <EOF> at line 1 and position <offset>` — and that path, plus bare `diff`, the emulator already gets right (both assertions preceding the failure held).
  Emulator: refuses `pattern @message | diff previousDay` with MalformedQueryException and the reason `unexpected symbol found <EOF> at line 1 and position 119` — i.e. the grammar does not know the documented modifiers at all and treats them exactly like the unknown `previousYear`. The same holds for `previousWeek` and `previousMonth`.
  Fixed vs variable text: the fixed text that must be reproduced is `Compile Error - Diff compilation Failed : Query's baseline end time is either before the log groups creation time or exceeds the log groups log retention settings`; the only variable part is the per-call request id in the envelope. The `position 119` in the emulator's message is a per-run offset into the rewritten query and is not itself a requirement — the defect is that an EOF grammar refusal is produced at all for a documented modifier.
  Why:      a client running a supported period-over-period diff (`| diff previousDay`) — the documented way to compare a pattern window against the equivalent earlier window — gets a syntax error it cannot act on, and can never start the query. The three documented modifiers are unusable.
  Fix:      the Insights query grammar/compiler behind StartQuery: accept `previousDay|previousWeek|previousMonth` after `diff` and route the accepted query to the diff baseline-window rule that produces the Compile Error reason above; keep the EOF grammar refusal for any other modifier token.
  Traces:   logs.insights-diff-unknown-period-modifier-rejected.

Cause 2 of 3: the MalformedQueryException for a glob `parse` naming fewer field names than the pattern has wildcards carries the generic reason `Query cannot be compiled` instead of AWS's invalid-expression reason with the offending clause and its span.
  AWS:      Smithy: StartQuery errors include MalformedQueryException (client, httpError 400). A glob `parse` binds one name per `*` (reference: https://docs.aws.amazon.com/AmazonCloudWatch/latest/logs/CWL_QuerySyntax-Parse.html), so `parse @message '<pattern with N wildcards>' as <fewer than N names>` is refused at StartQuery with MalformedQueryException whose reason is the fixed lead `Expression is invalid: ` followed by the offending clause's tokens run together with no separators (for `parse @message 'zone=* load=* ok' as zone` that is `parse@message'zone=* load=* ok'aszone`) and then ` ([<start>,<end>])`, the inclusive 0-based character span of that clause in the query as the service rewrites it behind its source and window (`SOURCE "<log group>" START=<startTime in ms> END=<endTime in ms + 999> | `), all inside the envelope ` (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <request id>; Proxy: null)`.
  Emulator: refuses with the right code, status and envelope but the reason `Query cannot be compiled` — no expression text, no span. The legal neighbour (`parse @message 'zone=* load=* ok' as zone, load`) is accepted and returns the extracted fields correctly, so only the refusal's message diverges.
  Fixed vs variable text: fixed = `Expression is invalid: ` and the envelope wording; variable = the clause's concatenated tokens and the `[start,end]` offsets, both derived from the request's queryString and the rewritten SOURCE/START/END prefix, plus the per-run request id.
  Why:      consoles, linters and clients surface the offending expression and highlight the reported character range; `Query cannot be compiled` gives them nothing to point at and is indistinguishable from any other compile failure, so a caller cannot tell a parse-arity mistake from an unrelated one.
  Fix:      the Insights compiler's semantic-validation error construction for `parse` glob arity in the StartQuery path — build the `Expression is invalid: <tokens> ([start,end])` diagnostic from the offending clause and its offset in the rewritten query instead of the generic fallback reason.
  Traces:   logs.insights-parse-glob-with-fewer-names-than-wildcards-rejected.

Cause 3 of 3: PutQueryDefinition refuses `parameters` on a non-CWLI (SQL) definition with the Smithy model's own documentation sentence instead of AWS's refusal wording.
  AWS:      Smithy: PutQueryDefinition.parameters (QueryParameterList, @length 0..20), queryLanguage (QueryLanguage enum), modelled error InvalidParameterException (client, httpError 400). Saving a definition with `queryLanguage="SQL"` and a non-empty `parameters` list is refused with InvalidParameterException 400 and the fixed reason text `Parameters are only supported for CWLI query language`, inside the envelope ` (Service: AWSLogs; Status Code: 400; Error Code: InvalidParameterException; Request ID: <request id>; Proxy: null)`, and nothing is saved (reference: https://docs.aws.amazon.com/AmazonCloudWatchLogs/latest/APIReference/API_PutQueryDefinition.html).
  Emulator: refuses with the right code, status, envelope and no-save side effect, but the reason reads `Query parameters are supported only for Logs Insights QL queries` — which is verbatim the model's own documentation prose for the `parameters` member (`smithy_query doc PutQueryDefinitionRequest.parameters`: "Query parameters are supported only for Logs Insights QL queries"), i.e. the handler emits the doc sentence as the error message rather than the service's refusal string.
  Fixed vs variable text: the whole reason `Parameters are only supported for CWLI query language` is fixed text with no variable part; only the request id in the envelope varies per call.
  Why:      a client that branches on or asserts the documented refusal text does not match, and the doc-prose wording is not interchangeable with the service's; it also masks the fact that the message is not derived from the service's validation at all.
  Fix:      PutQueryDefinition's input validation in the logs handler — the message built when `parameters` is non-empty and `queryLanguage` is not CWLI.
  Traces:   logs.query-definition-parameters-outside-logs-insights-ql-rejected.

Not diverging in any of the three: the HTTP status (400), the error codes (MalformedQueryException / InvalidParameterException), the `(Service: AWSLogs; ...; Proxy: null)` envelope, the UUID form of queryId/queryDefinitionId, and the 'nothing was started / nothing was saved' side of each check.

## Evidence
Cause 1 — logs.insights-diff-unknown-period-modifier-rejected (assert at check line 144):
  Query: 'pattern @message | diff previousDay' over a freshly created log group, window = [creationTime/1000 + 31, +30s].
  Expected: ('MalformedQueryException', "Compile Error - Diff compilation Failed : Query's baseline end time is either before the log groups creation time or exceeds the log groups log retention settings (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <request id>; Proxy: null)")
  Actual:   ('MalformedQueryException', 'unexpected symbol found <EOF> at line 1 and position 119 (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: 4a1c4797-44d6-4844-ad71-be229891f8ed; Proxy: null)')
  The preceding assertions passed: the reference refusal ('fields @message | display') and the unknown modifier ('pattern @message | diff previousYear') both produced the correct end-of-input diagnostic at the right position. 'previousWeek' and 'previousMonth' are refused the same way as 'previousDay'. The request id and the position 119 are per-run values, not requirements.

Cause 2 — logs.insights-parse-glob-with-fewer-names-than-wildcards-rejected (assert at check line 124):
  Accepted neighbour (correct): "parse @message 'zone=* load=* ok' as zone, load | sort load desc | display zone, load" returns the extracted zone/load rows in order.
  Refused query: "parse @message 'zone=* load=* ok' as zone | display zone"
  Expected: ('MalformedQueryException', "Expression is invalid: parse@message'zone=* load=* ok'aszone ([<start>,<end>]) (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <request id>; Proxy: null)") where <start> is the length of the rewritten prefix 'SOURCE "<log group>" START=<startTime*1000> END=<endTime*1000+999> | ' and <end> = <start> + len("parse @message 'zone=* load=* ok' as zone") - 1.
  Actual:   ('MalformedQueryException', 'Query cannot be compiled (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: 74d75ca5-2ccc-4085-8fb3-f186d5c4d196; Proxy: null)')

Cause 3 — logs.query-definition-parameters-outside-logs-insights-ql-rejected (assert at check line 142):
  Accepted (correct): PutQueryDefinition(queryLanguage='CWLI', queryString="fields @message | filter level = '{{level}}' | limit 10", parameters=[{name:'level', defaultValue:'ERROR', description:'severity to match'}]) and PutQueryDefinition(queryLanguage='SQL', queryString='SELECT `@message` FROM `logs` LIMIT 10') with no parameters.
  Refused call: PutQueryDefinition(queryLanguage='SQL', queryString="SELECT `@message` FROM `logs` WHERE level = '{{level}}' LIMIT 10", parameters=[{name:'level', defaultValue:'ERROR', description:'severity to match'}]).
  Expected: ('InvalidParameterException', 'Parameters are only supported for CWLI query language (Service: AWSLogs; Status Code: 400; Error Code: InvalidParameterException; Request ID: <request id>; Proxy: null)')
  Actual:   ('InvalidParameterException', 'Query parameters are supported only for Logs Insights QL queries (Service: AWSLogs; Status Code: 400; Error Code: InvalidParameterException; Request ID: da046f8f-bed0-42f5-8364-6c8ea85cf940; Proxy: null)')
  The actual text is the Smithy model's documentation prose for PutQueryDefinitionRequest.parameters, verbatim.

## Steps to Reproduce
Cause 1 (StartQuery `diff` period modifiers):
  1. CreateLogGroup(logGroupName=<g>); CreateLogStream(logGroupName=<g>, logStreamName='jobs'); read creationTime from DescribeLogGroups(logGroupNamePrefix=<g>).
  2. PutLogEvents 4 events timestamped inside a 30s window that opens one full window after creationTime; set startTime=creationTime/1000+31, endTime=startTime+30.
  3. StartQuery(logGroupNames=[<g>], startTime, endTime, queryString='fields @message | display') — note the reported end-of-input position (this already matches AWS).
  4. StartQuery(..., queryString='pattern @message | diff previousYear') — end-of-input refusal, also matches AWS.
  5. StartQuery(..., queryString='pattern @message | diff previousDay') and the same for 'previousWeek' and 'previousMonth'. Observe MalformedQueryException 'unexpected symbol found <EOF> at line 1 and position <n>' instead of the baseline Compile Error reason; the documented modifiers never reach compilation.
  6. StartQuery(..., queryString='pattern @message | diff') still runs to Complete, confirming only the modifier forms are unparsable.

Cause 2 (glob parse arity refusal text):
  1. CreateLogGroup(logGroupName=<g>); CreateLogStream(logGroupName=<g>, logStreamName='s'); PutLogEvents three events of the form 'host up zone=<z> load=<v> ok'.
  2. StartQuery(logGroupNames=[<g>], startTime=now-300, endTime=now+300, queryString="parse @message 'zone=* load=* ok' as zone, load | sort load desc | display zone, load") and GetQueryResults until Complete — rows come back correctly.
  3. StartQuery(..., queryString="parse @message 'zone=* load=* ok' as zone | display zone").
  4. Observe MalformedQueryException with the reason 'Query cannot be compiled' instead of "Expression is invalid: parse@message'zone=* load=* ok'aszone ([<start>,<end>])" spanning the clause in the rewritten SOURCE/START/END query.

Cause 3 (PutQueryDefinition parameters on SQL):
  1. PutQueryDefinition(name=<base>-cwli, queryLanguage='CWLI', queryString="fields @message | filter level = '{{level}}' | limit 10", parameters=[{name:'level', defaultValue:'ERROR', description:'severity to match'}]) — accepted.
  2. PutQueryDefinition(name=<base>-sql-plain, queryLanguage='SQL', queryString='SELECT `@message` FROM `logs` LIMIT 10') — accepted.
  3. PutQueryDefinition(name=<base>-sql, queryLanguage='SQL', queryString="SELECT `@message` FROM `logs` WHERE level = '{{level}}' LIMIT 10", parameters=[{name:'level', defaultValue:'ERROR', description:'severity to match'}]).
  4. Observe InvalidParameterException whose message is 'Query parameters are supported only for Logs Insights QL queries' instead of 'Parameters are only supported for CWLI query language'.

Replay: run_behavioral_suite and re-run logs.insights-diff-unknown-period-modifier-rejected, logs.insights-parse-glob-with-fewer-names-than-wildcards-rejected and logs.query-definition-parameters-outside-logs-insights-ql-rejected.
