Issue-Source: trace-sweep-divergence
Issue-Trace: networkflowmonitor-monitor-scope-suggestions-max-results-outside-range-rejected
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkflowmonitor-monitor-scope-suggestions-max-results-outside-range-rejected networkflowmonitor-performance-monitor-query-results-max-results-range networkflowmonitor-update-scope-resources-to-add-count-bounds
Issue-Shape-Id: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Key: networkflowmonitor|GetMonitorScopeSuggestions|4xx->4xx|$.message
Issue-Key: networkflowmonitor|GetMonitorScopeSuggestions|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: networkflowmonitor|GetMonitorScopeSuggestions|4xx->4xx|status
Issue-Key: networkflowmonitor|GetQueryResultsPerformanceMonitor|4xx->4xx|$.message
Issue-Key: networkflowmonitor|GetQueryResultsPerformanceMonitor|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: networkflowmonitor|GetQueryResultsPerformanceMonitor|4xx->4xx|status
Issue-Key: networkflowmonitor|UpdateScope|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: networkflowmonitor|UpdateScope|4xx->4xx|status
Issue-Related: 20261229T124555Z-networkflowmonitor-validationexception-messages-omit-the-rejected-value-and.md
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Trace-Services: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 6ae2b944d6d0258fb17a91070192332d40dd3aa9

# networkflowmonitor query and scope handles are resolved against the store before being validated, so three refusals carry the wrong status and error class (3 causes)

> _Note: this issue was identified against the code base at commit `6ae2b944d6d0258fb17a91070192332d40dd3aa9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMonitorScopeSuggestions

## Description
Three paths decide the refusal by looking the handle up in the emulator's store first, so the status code and error class differ from AWS's — which validates the handle's form (400 ValidationException) on two of them and reports absence (404 ResourceNotFoundException) on the third. Status and error code are contract, so each of these sends a client down the wrong branch.

Cause 1 of 3 — GetMonitorScopeSuggestions with a monitorArn that names no monitor in the Region.
AWS: Smithy: GetMonitorScopeSuggestions.monitorArn @httpQuery, @required, targets MonitorArn (@length 20..512, @pattern ^arn:.*$); errors ValidationException (400) and ResourceNotFoundException (404). Recorded refusal: HTTP 400 ValidationException, message exactly "MonitorArn provided isn't a valid monitor ARN for this region." — fixed text (note the trailing period), with no variable part: AWS treats an ARN that does not name a monitor of this Region as a malformed input, not as a missing resource.
Emulator: HTTP 404 ResourceNotFoundException with "Monitor [<monitor arn>] doesn't exist" (plus the SDK envelope filed separately), i.e. it resolves the ARN in the monitor store and reports absence.
Why: a client distinguishing a bad request (400, fix the ARN) from a deleted monitor (404, stop polling) gets the opposite answer, and retry policies keyed on the modelled error class behave differently.
Fix: the GetMonitorScopeSuggestions handler must validate the monitorArn against the Region/resource-type form and refuse with ValidationException before consulting the monitor store.
Traces: networkflowmonitor-monitor-scope-suggestions-max-results-outside-range-rejected#task#3 (also task#4).

Cause 2 of 3 — GetQueryResultsPerformanceMonitor for a query whose owner the emulator cannot resolve.
AWS: Smithy: GetQueryResultsPerformanceMonitor.monitorName and .queryId are @httpLabel @required; errors ValidationException (400), ResourceNotFoundException (404). Recorded refusal: HTTP 400 ValidationException, message exactly "The provided queryId is invalid or has expired. Please start a new query." — wholly fixed text. AWS answers for the QUERY handle on this path, whatever the state of the named monitor.
Emulator: HTTP 404 ResourceNotFoundException "Monitor [<performance monitor arn>] does not exist" — it reports the owner lookup instead of the query handle.
Why: a results poller is told the monitor is gone rather than that the query id is invalid/expired, so it abandons the monitor instead of starting a new query; the status class also differs.
Fix: the performance-monitor query-results handler must report an unresolvable query id as the modelled 400 ValidationException with AWS's sentence, in precedence over the owner-absence report.
Traces: networkflowmonitor-performance-monitor-query-results-max-results-range#task#1 (also task#3).

Cause 3 of 3 — UpdateScope against a scope that does not exist.
AWS: Smithy: UpdateScope.scopeId @httpLabel @required; errors ValidationException (400) and ResourceNotFoundException (404). Recorded refusal: HTTP 404 ResourceNotFoundException, message "There's no scope with ARN: [<scopeArn>]" — fixed text "There's no scope with ARN: [" + the scope ARN derived from the requested scope id + "]".
Emulator: HTTP 400 ValidationException 'The provided Scope ARN is not valid' (plus the SDK envelope filed separately) — the inverse of causes 1 and 2: here it refuses the handle's form where AWS reports absence.
Why: a caller updating a scope that was deleted sees a non-retryable validation error naming a formatting problem that does not exist, instead of the 404 that says the scope is gone.
Fix: the UpdateScope handler must distinguish a well-formed scope id that resolves to nothing (404 ResourceNotFoundException with the ARN-qualified sentence) from a malformed one (400).
Traces: networkflowmonitor-update-scope-resources-to-add-count-bounds#task#2 (also task#3).

Related but NOT covering these: the open issue "monitor_not_found's census claims every name-resolving operation reports a missing monitor through it..." (20261229T015029Z-networkflowmonitor-getmonitor-error-response.md) is a code-census finding about the monitor not-found helper and carries none of these replay keys; it does not cover the three wire divergences above.

## Evidence
Replay of trace set simparity-wire-aws-v1:

1) networkflowmonitor-monitor-scope-suggestions-max-results-outside-range-rejected#task#3 (GetMonitorScopeSuggestions): status expected 400, got 404; $.message expected "MonitorArn provided isn't a valid monitor ARN for this region.", got "Monitor [arn:aws:networkflowmonitor:<region>:<account>:monitor/<name>] doesn't exist (Service: NetworkFlowMonitor, Status Code: 404, Request ID: <uuid>) (SDK Attempt Count: 1)"; x-amzn-errortype 'ResourceNotFoundException'.
2) networkflowmonitor-performance-monitor-query-results-max-results-range#task#1 (GetQueryResultsPerformanceMonitor): status expected 400, got 404; $.message expected 'The provided queryId is invalid or has expired. Please start a new query.', got 'Monitor [arn:aws:networkflowmonitor:<region>:<account>:performancemonitor/<name>] does not exist'; x-amzn-errortype 'ResourceNotFoundException'.
3) networkflowmonitor-update-scope-resources-to-add-count-bounds#task#2 (UpdateScope): status expected 404, got 400; $.message expected "There's no scope with ARN: [arn:aws:networkflowmonitor:<region>:<account>:scope/<scope id>]", got 'The provided Scope ARN is not valid (Service: NetworkFlowMonitor, Status Code: 400, Request ID: <uuid>) (SDK Attempt Count: 1)'; x-amzn-errortype 'ValidationException'.

ARNs, ids and request ids above are this run's values; the requirements are the statuses, the error classes and the message templates.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: GET /monitor-scope-suggestions?monitorArn=<well-formed monitor ARN naming no monitor> -> expect 400 ValidationException "MonitorArn provided isn't a valid monitor ARN for this region.".
3. Cause 2: GET /performance-monitors/{monitorName}/queries/{queryId}/results where the query id does not resolve -> expect 400 ValidationException 'The provided queryId is invalid or has expired. Please start a new query.'.
4. Cause 3: PATCH /scopes/{scopeId} for a scope id that does not exist -> expect 404 ResourceNotFoundException "There's no scope with ARN: [<scope arn>]".
5. Assert the HTTP status, the x-amzn-errortype error class and the message sentence on each.
