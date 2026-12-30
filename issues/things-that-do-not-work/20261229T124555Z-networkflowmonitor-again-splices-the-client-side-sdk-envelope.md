Issue-Source: trace-sweep-divergence
Issue-Trace: networkflowmonitor-get-scope-invalid-scope-id
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkflowmonitor-get-scope-invalid-scope-id networkflowmonitor-create-monitor-client-token-length-rejected networkflowmonitor-update-monitor-remote-type-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Key: networkflowmonitor|GetScope|4xx->4xx|$.message
Issue-Related: 20261229T124555Z-networkflowmonitor-validationexception-messages-omit-the-rejected-value-and.md
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Trace-Services: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 6ae2b944d6d0258fb17a91070192332d40dd3aa9

# networkflowmonitor again splices the client-side SDK envelope into wire error messages (3 causes)

> _Note: this issue was identified against the code base at commit `6ae2b944d6d0258fb17a91070192332d40dd3aa9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetScope

## Description
Three refusal paths put a Java-SDK client-side envelope — " (Service: NetworkFlowMonitor, Status Code: <status>, Request ID: <uuid>) (SDK Attempt Count: 1)" — inside the JSON body's `message` member. That suffix is assembled by the AWS SDK for Java on the CLIENT from the response's status and request-id header when it builds the exception string; it is never part of the wire message AWS serializes, which is why the recorded bodies carry only the bare sentence. Emitting it means a client that re-renders the exception prints the envelope twice, and any client matching the message text fails.

Cause 1 of 3 — GetScope with an invalid scope id.
AWS: Smithy: GetScope.scopeId @httpLabel, @required, @length min 1; errors ValidationException (400), ResourceNotFoundException (404). Recorded refusal: HTTP 400, body message exactly "The provided Scope ARN is not valid" — wholly fixed text.
Emulator: HTTP 400 with message "The provided Scope ARN is not valid (Service: NetworkFlowMonitor, Status Code: 400, Request ID: <uuid>) (SDK Attempt Count: 1)". The appended parenthetical carries this run's status and a per-run request id, neither of which belongs in the serialized message.
Why: the message no longer equals AWS's sentence, and the embedded request id makes the body non-deterministic for any consumer comparing or de-duplicating messages.
Fix: the error serializer — the wire body's `message` must be the raw service sentence; the service name / status / request-id envelope is the client's to add.
Traces: networkflowmonitor-get-scope-invalid-scope-id#task#1.

Cause 2 of 3 — CreateMonitor naming a scope that does not exist.
AWS: Smithy: CreateMonitor.scopeArn @required; errors include AccessDeniedException (403). Recorded: HTTP 403, message exactly "scope supplied doesn't exist" — fixed text.
Emulator: HTTP 403 with the same sentence plus " (Service: NetworkFlowMonitor, Status Code: 403, Request ID: <uuid>) (SDK Attempt Count: 1)".
Why: same as cause 1, on a different error class and status, which shows the suffix is applied by the shared serializer rather than by one handler.
Fix: same serializer.
Traces: networkflowmonitor-create-monitor-client-token-length-rejected#task#4.

Cause 3 of 3 — UpdateMonitor on a monitor that does not exist: wrong sentence AND the envelope.
AWS: Smithy: UpdateMonitor.monitorName @httpLabel @required; error ResourceNotFoundException (404). Recorded: HTTP 404, message exactly "monitor doesn't exist" — fixed text, no ARN and no envelope.
Emulator: HTTP 404 with "Monitor [<monitor arn>] doesn't exist (Service: NetworkFlowMonitor, Status Code: 404, Request ID: <uuid>) (SDK Attempt Count: 1)" — it both substitutes the ARN-qualified not-found sentence (the ARN here is state-derived, not a requirement of the message) and appends the client envelope.
Why: a client branching on the not-found text for UpdateMonitor sees neither AWS's sentence nor a stable one.
Fix: the UpdateMonitor not-found path must emit the bare "monitor doesn't exist" sentence, and the serializer must stop appending the envelope.
Traces: networkflowmonitor-update-monitor-remote-type-outside-enum-rejected#task#3.

This fault was filed and resolved twice before ("networkflowmonitor writes the Java-SDK client-side envelope into the wire error message...", "networkflowmonitor splices the Java-SDK exception envelope into the wire error message of every client-error refusal"), and a later resolved issue ("networkflowmonitor error responses omit the AWS error-metadata trailer from message") pushed it back the other way. Both are resolved, so neither covers these live failures; the recorded corpus is unambiguous that the wire body carries no envelope.

## Evidence
Replay of trace set simparity-wire-aws-v1 (status matches in all three; only $.message diverges):

1) networkflowmonitor-get-scope-invalid-scope-id#task#1 (GetScope), 400 vs 400:
   expected 'The provided Scope ARN is not valid'
   actual   'The provided Scope ARN is not valid (Service: NetworkFlowMonitor, Status Code: 400, Request ID: 001a4bc2-8f66-44e3-b1fd-7ed05cdb43ce) (SDK Attempt Count: 1)'
2) networkflowmonitor-create-monitor-client-token-length-rejected#task#4 (CreateMonitor), 403 vs 403:
   expected "scope supplied doesn't exist"
   actual   "scope supplied doesn't exist (Service: NetworkFlowMonitor, Status Code: 403, Request ID: f4215243-66e4-4bbe-ab40-4d089958fbdb) (SDK Attempt Count: 1)"
3) networkflowmonitor-update-monitor-remote-type-outside-enum-rejected#task#3 (UpdateMonitor), 404 vs 404:
   expected "monitor doesn't exist"
   actual   "Monitor [arn:aws:networkflowmonitor:<region>:<account>:monitor/<name>] doesn't exist (Service: NetworkFlowMonitor, Status Code: 404, Request ID: c422125d-c0d7-4375-8235-1bdc5580f57f) (SDK Attempt Count: 1)"

The request ids and ARNs above are this run's values; the requirement is that the message is the bare sentence with no parenthetical envelope at all.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: GET /scopes/{scopeId} with a scopeId that is not a valid scope handle -> body message must be exactly 'The provided Scope ARN is not valid'.
3. Cause 2: POST /monitors with a scopeArn naming no existing scope -> 403 with message exactly "scope supplied doesn't exist".
4. Cause 3: PATCH /monitors/{monitorName} for a monitor that does not exist -> 404 with message exactly "monitor doesn't exist".
5. In each case assert the message contains no "(Service: ..." or "(SDK Attempt Count: ..." text.
