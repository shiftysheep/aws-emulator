Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-sap-sub-check-results-unknown-operation-id
Issue-Step: task#1
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-sap-sub-check-results-unknown-operation-id ssm-sap-sub-check-rule-results-unknown-result-id
Issue-Shape-Id: com.amazonaws.ssmsap#SsmSap
Issue-Key: ssm-sap|ListSubCheckResults|4xx->4xx|$.Message
Issue-Key: ssm-sap|ListSubCheckRuleResults|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Trace-Services: com.amazonaws.ssmsap#SsmSap
Issue-Commit: 978edf67db42a95c75accdb9cdd6561e4a5029c2

# Unknown-identifier ValidationException messages use invented prose instead of AWS's "<Thing> Not Found: <id>" form

> _Note: this issue was identified against the code base at commit `978edf67db42a95c75accdb9cdd6561e4a5029c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSubCheckResults

## Description
Shared fault: the ssm-sap configuration-check read operations reject a syntactically valid but unknown identifier with the right HTTP status and the right error shape, but the ValidationException message body is emulator-invented prose rather than the terse "<Thing> Not Found: <id>" form AWS emits for this error class. Status (400) and error type (ValidationException) match on every cause; only $.Message diverges, and an error message is a requirement, so the divergence is real. Two causes.

Cause 1 of 2: ListSubCheckResults with an OperationId that matches the UUID pattern but names no configuration-check operation.
AWS: Smithy (services/service-com-amazonaws-ssmsap-ssmsap/smithy-model/com-amazonaws-ssmsap-ssmsap.json) — ListSubCheckResults.OperationId is @required with @pattern "^[{]?[0-9a-fA-F]{8}-([0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}[}]?$"; the operation models ValidationException (client, httpError 400) and InternalServerException only, so an unknown-but-well-formed operation id must surface as ValidationException/400. The message template is recorded behavior only: fixed text "Operation Not Found: " followed by one variable part, the OperationId exactly as supplied in the request. In the recording the request carried 32bbca0b-59b0-4db1-b47f-28cb94931155 and AWS answered "Operation Not Found: 32bbca0b-59b0-4db1-b47f-28cb94931155" — that UUID is the request's value filling the template, not part of it.
Emulator: 400, ValidationException, but $.Message = "No configuration check operation with ID <OperationId> exists in this account and Region" (recorded instance: "No configuration check operation with ID 32bbca0b-59b0-4db1-b47f-28cb94931155 exists in this account and Region"). Neither the fixed text nor the shape of the sentence matches AWS.
Why: a client that branches on the error text — matching the "Operation Not Found" prefix to distinguish a vanished/expired operation from a malformed id, or parsing the trailing identifier out of the message to retry or log it — never sees the prefix and cannot extract the id from the emulator's sentence, so an unknown operation id is misclassified as a generic validation failure.
Fix: the ListSubCheckResults handler's unknown-operation lookup path in the ssm-sap crate (the place that turns a store miss into ValidationException) must render the AWS message template rather than its own sentence.
Traces: ssm-sap-sub-check-results-unknown-operation-id#task#1 (cluster also covers #task#2).

Cause 2 of 2: ListSubCheckRuleResults with a SubCheckResultId that matches the UUID pattern but names no sub-check result.
AWS: Smithy — ListSubCheckRuleResults.SubCheckResultId is @required with the same UUID @pattern; the operation models ValidationException (client, httpError 400) and InternalServerException only, so an unknown-but-well-formed sub-check result id must surface as ValidationException/400. Message template is recorded behavior only: fixed text "SubCheckResult Not Found: " followed by the SubCheckResultId from the request. The recording shows "SubCheckResult Not Found: 5d243780-c089-41b7-b166-9bc58a2a20f4"; that UUID is the request value, not part of the template.
Emulator: 400, ValidationException, but $.Message = "No sub-check result with ID <SubCheckResultId> exists in this account and Region" (recorded instance names 5d243780-c089-41b7-b166-9bc58a2a20f4).
Why: same client consequence as cause 1 — the "SubCheckResult Not Found" prefix a caller keys on is absent, so a stale sub-check result id is indistinguishable from any other 400.
Fix: the ListSubCheckRuleResults handler's unknown-result lookup path in the ssm-sap crate; both causes share one message-rendering helper for not-found identifiers, so one correction covers them.
Traces: ssm-sap-sub-check-rule-results-unknown-result-id#task#1 (cluster also covers #task#2).

Not covered by any open issue: the existing open issue "UUID operationId and subCheckResultId pattern messages echo anchored regex" (20261022T232637Z-ssm-sap-uuid-operationid-and-subcheckresultid-pattern-messages-echo-anchored.md) is about $.message for @pattern *syntax* failures on malformed ids and echoes the model regex; these causes are the $.Message of the *not-found* path for well-formed ids, a different code path and a different template. Both replay clusters report owned_by [] and no stub_path.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 40 steps, 36 passed, 4 mismatched, 0 errored/blocked, score 90.0%, bootstrap_signal false, emulator_up true. Two mismatch clusters, both service ssm-sap, both with expected_status 400 == actual_status 400 and the only diverging key $.Message:

1. divergence_key "service=ssm-sap|ListSubCheckResults|status=400->400|keys=$.Message", fixture ssm-sap-sub-check-results-unknown-operation-id, step task#1, affected_count 2 (task#1, task#2).
   detail: $.Message: value_mismatch (expected 'Operation Not Found: 32bbca0b-59b0-4db1-b47f-28cb94931155', got 'No configuration check operation with ID 32bbca0b-59b0-4db1-b47f-28cb94931155 exists in this account and Region')
   Fixed text expected: "Operation Not Found: ". Variable part: the OperationId from the request.

2. divergence_key "service=ssm-sap|ListSubCheckRuleResults|status=400->400|keys=$.Message", fixture ssm-sap-sub-check-rule-results-unknown-result-id, step task#1, affected_count 2 (task#1, task#2).
   detail: $.Message: value_mismatch (expected 'SubCheckResult Not Found: 5d243780-c089-41b7-b166-9bc58a2a20f4', got 'No sub-check result with ID 5d243780-c089-41b7-b166-9bc58a2a20f4 exists in this account and Region')
   Fixed text expected: "SubCheckResult Not Found: ". Variable part: the SubCheckResultId from the request.

Model cited (smithy_query query=operation, model_path services/service-com-amazonaws-ssmsap-ssmsap/smithy-model/com-amazonaws-ssmsap-ssmsap.json): ListSubCheckResults -> input OperationId required, pattern ^[{]?[0-9a-fA-F]{8}-([0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}[}]?$, errors [InternalServerException(500), ValidationException(400)], http POST /list-sub-check-results; ListSubCheckRuleResults -> input SubCheckResultId required, same pattern, same errors, http POST /list-sub-check-rule-results. Neither operation models a dedicated not-found error, confirming 400/ValidationException is the correct carrier and that only the message text is wrong.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout; replay simparity-wire-aws-v1.
2. Cause 1 (representative): fixture ssm-sap-sub-check-results-unknown-operation-id, step task#1 — POST /list-sub-check-results with an OperationId that satisfies the UUID pattern but names no configuration-check operation. Observe HTTP 400 ValidationException whose $.Message is "No configuration check operation with ID <id> exists in this account and Region" instead of "Operation Not Found: <id>". Step task#2 of the same fixture is the other member of the cluster.
3. Cause 2: fixture ssm-sap-sub-check-rule-results-unknown-result-id, step task#1 — POST /list-sub-check-rule-results with a well-formed but unknown SubCheckResultId. Observe HTTP 400 whose $.Message is "No sub-check result with ID <id> exists in this account and Region" instead of "SubCheckResult Not Found: <id>". Step task#2 is the other cluster member.
4. Both causes must be closed: re-replay both fixtures and confirm $.Message matches the AWS template with the identifier taken from the request.
