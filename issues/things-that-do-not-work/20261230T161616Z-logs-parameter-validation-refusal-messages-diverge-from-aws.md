Issue-Source: trace-sweep-divergence
Issue-Trace: get-query-results-query-id-length-bound
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: get-query-results-query-id-length-bound logs-filter-log-events-stream-name-element-length-bounds
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs|GetQueryResults|4xx->4xx|$.message
Issue-Key: logs|FilterLogEvents|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: a54f3277e71fae063589be7edc24696f02eca252

# logs parameter-validation refusal messages diverge from AWS wording

> _Note: this issue was identified against the code base at commit `a54f3277e71fae063589be7edc24696f02eca252`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetQueryResults

## Description
Two net-new root causes: the emulator refuses out-of-bound string parameters with its own invented sentences instead of the refusal text CloudWatch Logs produces for that error class. The status (400) and the error class match in both cases; only the message text diverges, and the message is part of the contract.

Cause 1 of 2: the empty-queryId refusal on GetQueryResults is reworded and conflates two distinct bounds.
AWS: GetQueryResults with an empty queryId is refused with HTTP 400 and the message "The provided queryId= is empty." — fixed text in which the only variable part is the echoed queryId value from the request (empty here, hence nothing after `queryId=`). Smithy: GetQueryResults.queryId -> QueryId, @required, @length min 1 max 256; the operation models InvalidParameterException (client, httpError 400). The exact sentence is recorded behavior only; the recorded response supplies the status and the wording.
Emulator: HTTP 400 with "Query id is blank or exceeded max length 256" — a single sentence that merges the empty case and the over-256 case, names no queryId value, and matches no AWS wording.
Why: a client (or an SDK test) that matches on the refusal text to distinguish an empty id from an over-long one cannot, and the id it supplied is never echoed back for diagnosis.
Fix: the queryId validation in the GetQueryResults handler — separate the min-length and max-length refusals and emit AWS's sentence with the request's queryId interpolated.
Traces: get-query-results-query-id-length-bound#task#6.

Cause 2 of 2: FilterLogEvents rejects an out-of-bound logStreamNames element with a log-group message instead of the constraint-violation report.
AWS: an element of logStreamNames that violates its member constraints is refused with HTTP 400 and the standard constraint-violation report naming the offending member path and every constraint on it: "1 validation error detected: Value at 'logStreamNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 512, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [^:*]*]". Smithy: FilterLogEvents.logStreamNames -> InputLogStreamNames (@length 1..100) whose member is LogStreamName (@length 1..512, @pattern ^[^:*]*$) — the three bracketed clauses are exactly those modeled constraints; the error count and the member path are the variable parts, taken from the request.
Emulator: HTTP 400 with "Invalid LogGroup or LogStream, both must have length less than or equal to 512." — it names a member that was not at fault (logGroupName), reports only the max-length clause, and drops the validation-error framing entirely.
Why: a client cannot tell which member of its request was rejected or which constraint it broke; tooling that parses the "N validation error(s) detected: Value at '<member>'..." form sees nothing it recognises.
Fix: the input validation layer for FilterLogEvents — validate logStreamNames elements against their own member constraints and render the standard constraint-violation report rather than a hand-written log-group sentence.
Traces: logs-filter-log-events-stream-name-element-length-bounds#task#10.

## Evidence
Cause 1 (GetQueryResults, get-query-results-query-id-length-bound#task#6): $.message: value_mismatch (expected 'The provided queryId= is empty.', got 'Query id is blank or exceeded max length 256'); both sides HTTP 400. Fixed text: "The provided queryId=" ... " is empty."; variable part: the queryId value from the request.
Cause 2 (FilterLogEvents, logs-filter-log-events-stream-name-element-length-bounds#task#10): $.message: value_mismatch (expected "1 validation error detected: Value at 'logStreamNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 512, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [^:*]*]", got 'Invalid LogGroup or LogStream, both must have length less than or equal to 512.'); both sides HTTP 400. Fixed text: the "<N> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must satisfy constraint: [...]" frame plus the modeled constraint clauses; variable parts: the error count and the member path, from the request.

## Steps to Reproduce
1. Replay fixture get-query-results-query-id-length-bound, step task#6: call GetQueryResults with an empty queryId — the emulator answers 400 with 'Query id is blank or exceeded max length 256' instead of 'The provided queryId= is empty.'.
2. Replay fixture logs-filter-log-events-stream-name-element-length-bounds, step task#10: call FilterLogEvents with a logStreamNames element outside LogStreamName's 1..512 / ^[^:*]*$ constraints — the emulator answers 400 with 'Invalid LogGroup or LogStream, both must have length less than or equal to 512.' instead of the "1 validation error detected: Value at 'logStreamNames' ..." constraint report.
