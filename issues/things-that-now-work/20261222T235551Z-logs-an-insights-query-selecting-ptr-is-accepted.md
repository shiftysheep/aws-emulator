Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.get-log-object-record-pointer-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.get-log-object-record-pointer-rejected|_query_pointer#10|AssertionError|assert time.monotonic() < deadline, f"query never finished: {result['status']!r}"
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 66a425451d137a215710b29f1528f745a9445eb1

# logs: an Insights query selecting @ptr is accepted but never settles — GetQueryResults reports 'Scheduled' forever, so no @ptr is ever produced and GetLogObject's malformed-pointer refusal is unreachable

> _Note: this issue was identified against the code base at commit `66a425451d137a215710b29f1528f745a9445eb1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetQueryResults

## Description
One net-new root cause in the CloudWatch Logs Insights query engine, grounded in a failing behavioral check that the replay report marks neither ALREADY FILED nor OWNED.

This bundle carries ONE cause. A fixer must close it.

----------------------------------------------------------------
Cause 1 of 1: a StartQuery whose field list names @ptr is accepted, but the query it creates never advances out of the 'Scheduled' state, so GetQueryResults never reaches a terminal status and never returns rows.
Failing check: logs.get-log-object-record-pointer-rejected

AWS: Smithy services/service-com-amazonaws-cloudwatchlogs-logs-20140328 — StartQuery(startTime @required, endTime @required, queryString @required @length(0..10000), logGroupName @length(1..512) @pattern ^[\.\-_/#A-Za-z0-9]+$) -> StartQueryResponse{queryId}; GetQueryResults(queryId @required) -> GetQueryResultsResponse{queryLanguage, results: QueryResults, statistics, status: QueryStatus, encryptionKey, nextToken}. QueryStatus enumerates exactly Scheduled | Running | Complete | Failed | Cancelled | Timeout | Unknown — 'Scheduled' and 'Running' are the two TRANSIENT states, and every accepted query must leave them for one of the terminal states. The model does not state how long that takes, so the settling time itself is recorded behavior only; the recording shows a query over a log group holding one event reaching status 'Complete' on the first or an early GetQueryResults poll, with `results` holding one row whose ResultField entries include a non-empty '@ptr' alongside '@message'. @ptr is a CloudWatch Logs generated field (Smithy ResultField doc: "Contains one field from one log event returned by a CloudWatch Logs Insights query"), and it is the only way a client obtains the LogRecordPointer that GetLogRecord consumes and the 512-char LogObjectPointer that GetLogObject validates.
Emulator: the query is accepted (StartQuery returns a queryId, HTTP 200), but every GetQueryResults poll on that queryId answers status 'Scheduled'. The check's poll loop, which breaks as soon as the status is anything outside ('Scheduled','Running'), never breaks and never obtains a row: `AssertionError: query never finished: 'Scheduled'`. The status is stuck in the FIRST transient state — the query is never even promoted to 'Running', so nothing ever ran it. Note that this is specific: sibling logs checks in the same replay run Insights queries over seeded groups and their poll loops DO break promptly with 'Complete' (their failures are about message wording, not a stuck status), so the engine settles queries in general; it is this query that does not. Hypothesis (neither the model nor the recording states it): the distinguishing feature of the refused query is that its field list names the generated field @ptr — `fields @ptr, @message | limit 5` — and the planner/executor either refuses to produce @ptr or faults on it and leaves the query parked in 'Scheduled' instead of advancing it to 'Complete' (or to 'Failed', which would at least be a terminal status the model binds).
Why: Logs Insights becomes a write-only API for pointer-bearing queries. A client that starts such a query and polls GetQueryResults — the only way AWS exposes query progress — waits forever with no terminal status and no error, and cannot distinguish a stuck query from a slow one. Because @ptr is never handed back, the whole pointer chain downstream is unreachable: GetLogRecord cannot be called with a real pointer, and GetLogObject's contract that a LOG RECORD pointer is not a valid LOG OBJECT pointer — HTTP 400 InvalidParameterException with the fixed message `Invalid log object pointer format.` (entirely fixed text; the message has no variable parts) — can never be observed, nor can the follow-on requirement that the pointer still resolves through GetLogRecord after that refusal. A stuck transient status is also strictly worse than a modeled failure: 'Failed' or 'Timeout' are states an SDK caller can branch on, 'Scheduled' forever is not.
Fix: the Insights query state machine in the cloudwatch-logs crate — the component that StartQuery enqueues into and GetQueryResults projects `status`/`results` out of. An accepted query must be driven to a terminal QueryStatus for every query it accepts: either run it and report 'Complete' with a row per matched event, including a @ptr value in the LogObjectPointer/@length(1..512) form that GetLogRecord and GetLogObject accept, or, if the engine genuinely cannot evaluate a requested generated field, refuse it at StartQuery with one of StartQuery's modeled errors (InvalidParameterException / MalformedQueryException) rather than accepting it and parking it. No accepted query may remain in 'Scheduled' indefinitely. Related open issues that do NOT cover this and do NOT carry this check's replay key: 20261220T141902Z-logs-4-net-new-causes-across-associatekmskey-getlogrecord.md (its Cause 2 is the @logStreamId value GetLogRecord projects AFTER a pointer has already been obtained, and its Cause 3 is a MalformedQueryException message suffix — both presuppose queries that settle), and 20261025T181311Z-logs-s3-cloudwatch-logs-export-tasks-never-run.md (its Cause 4 was GetQueryResults answering NotImplemented as a scaffold stub; GetQueryResults now answers 200, so that is a different defect and a resolved stub does not cover a stuck status).
Traces: logs.get-log-object-record-pointer-rejected.

## Evidence
Replay report, suite simparity-behavioral-aws-v1 (1464/1613 passed), service `logs` 753/780 (27 failed). This check is the only `logs` failure marked neither ALREADY FILED nor OWNED.

  [mismatch] logs.get-log-object-record-pointer-rejected
    File "check_logs_get_log_object_record_pointer_rejected.py", line 85, in run
      pointer = _query_pointer(ctx, logs, group, now_ms // 1000 - 300, now_ms // 1000 + 300)
    File "check_logs_get_log_object_record_pointer_rejected.py", line 53, in _query_pointer
      assert time.monotonic() < deadline, f"query never finished: {result['status']!r}"
    AssertionError: query never finished: 'Scheduled'

Setup performed by the check before the failure (all succeeded):
  logs.CreateLogGroup(logGroupName=<group>, tags={sim2real: ...})            -> 200
  logs.CreateLogStream(logGroupName=<group>, logStreamName='pointer-source') -> 200
  logs.PutLogEvents(logGroupName=<group>, logStreamName='pointer-source',
                    logEvents=[{timestamp: <now_ms>, message: '{"marker": "<marker>", "size": 3}'}]) -> 200

The diverging call pair (check lines 44-53):
  logs.StartQuery(logGroupName=<group>, startTime=<now_s-300>, endTime=<now_s+300>,
                  queryString='fields @ptr, @message | limit 5')
    expected: 200 + queryId                       actual: 200 + queryId   (matches)
  logs.GetQueryResults(queryId=<queryId>), polled
    expected: $.status leaves the transient set ('Scheduled','Running') and becomes 'Complete',
              with $.results holding exactly one row whose ResultField list carries a non-empty
              '@ptr' and '@message' == the message put above.
    actual:   $.status == 'Scheduled' on every poll; the loop's break condition
              (status not in ('Scheduled','Running')) is never met and $.results is never read.
              The query is never even promoted to 'Running'.

Everything the check asserts after that point is therefore unreached, i.e. blocked by this same cause:
  logs.GetLogRecord(logRecordPointer=<@ptr>)   -> expected 200, logRecord['@message'] == the message
                                                   and logRecord['marker'] == <marker>
  logs.GetLogObject(logObjectPointer=<@ptr>)   -> expected HTTP 400, Error.Code
                                                   'InvalidParameterException', Error.Message exactly
                                                   'Invalid log object pointer format.' (fixed text, no
                                                   variable parts)
  logs.GetLogRecord(logRecordPointer=<@ptr>)   -> expected 200 again; the refused GetLogObject must not
                                                   invalidate the pointer

Contrast establishing that this is not a general settling delay: other `logs` checks in this same replay poll GetQueryResults in the identical shape (break when status leaves ('Scheduled','Running'), then assert status == 'Complete') and their loops break — their recorded failures are MalformedQueryException wording and row-content divergences, never 'still Scheduled'. The emulator settles ordinary Insights queries; the query selecting @ptr is the one left parked.

Model facts cited: QueryStatus = [Scheduled, Running, Complete, Failed, Cancelled, Timeout, Unknown]; GetQueryResults errors = InvalidParameterException(400), ResourceNotFoundException(400), ServiceUnavailableException(500) — there is no modeled way to report a permanently-stuck query, which is why settling is mandatory. LogObjectPointer = string @length(1..512). GetLogObject errors include InvalidParameterException(400).

## Steps to Reproduce
Boot the emulator from this checkout and replay the check in trace_ids.

1. logs.CreateLogGroup(logGroupName=<g>).
2. logs.CreateLogStream(logGroupName=<g>, logStreamName='pointer-source').
3. logs.PutLogEvents(logGroupName=<g>, logStreamName='pointer-source',
                     logEvents=[{timestamp: <now_ms>, message: '{"marker":"<marker>","size":3}'}]).
4. qid = logs.StartQuery(logGroupName=<g>, startTime=<now_s-300>, endTime=<now_s+300>,
                         queryString='fields @ptr, @message | limit 5')['queryId']
   -> accepted, HTTP 200 (matches AWS).
5. Poll logs.GetQueryResults(queryId=qid) once per second.
   -> expect the status to leave the transient set and become 'Complete' (promptly, as it does for an
      Insights query that does not select @ptr), with results == one row carrying a non-empty '@ptr'
      and the '@message' put in step 3.
   -> observe status == 'Scheduled' on every poll, indefinitely; the query is never promoted to
      'Running' and never reaches any terminal QueryStatus.
6. Control, to show the stall is tied to the requested generated field: repeat steps 4-5 with
   queryString='fields @message | limit 5' against the same group -> that query does settle to
   'Complete', so the group, window and ingestion are not the blocker.
7. With a real @ptr from step 5 (unreachable today), the rest of the contract follows:
   a. logs.GetLogRecord(logRecordPointer=<@ptr>) -> 200, logRecord['@message'] == the message in
      step 3 and logRecord['marker'] == <marker>.
   b. logs.GetLogObject(logObjectPointer=<@ptr>) -> HTTP 400, Code 'InvalidParameterException',
      Message exactly 'Invalid log object pointer format.' (a LOG RECORD pointer is not a valid LOG
      OBJECT pointer).
   c. logs.GetLogRecord(logRecordPointer=<@ptr>) again -> 200 with the same logRecord; the refusal in
      (b) must leave the pointer resolvable.

Re-replay logs.get-log-object-record-pointer-rejected to confirm.
