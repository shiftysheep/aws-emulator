Issue-Source: trace-sweep-divergence
Issue-Trace: ses-receipt-rule-connect-action-role-arn-length-bounds
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ses-receipt-rule-connect-action-role-arn-length-bounds
Issue-Shape-Id: com.amazonaws.ses#SimpleEmailService
Issue-Key: email|CreateReceiptRule|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Related: 20261217T173401Z-email-receipt-rule-and-event-destination-validation-refuses.md
Issue-Finder-Service: com.amazonaws.ses#SimpleEmailService
Issue-Trace-Services: com.amazonaws.ses#SimpleEmailService
Issue-Commit: e2a94c5b042b6dfddf3b18a8159883cc1c5a9a45

# email: CreateReceiptRule refuses a ConnectAction IAMRoleARN with ValidationError and the generic constraint sentence instead of InvalidParameterValue / 'Invalid Role ARN: <value>'

> _Note: this issue was identified against the code base at commit `e2a94c5b042b6dfddf3b18a8159883cc1c5a9a45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateReceiptRule

## Description
Cause 1 of 1 — CreateReceiptRule, a receipt rule carrying a ConnectAction whose IAMRoleARN is outside the member's bounds (fixture ses-receipt-rule-connect-action-role-arn-length-bounds, steps task#2, task#3, task#4 — one cluster, three affected steps).

AWS: Smithy: CreateReceiptRule.Rule -> ReceiptRule.Actions -> ReceiptAction.ConnectAction -> ConnectAction.IAMRoleARN is required, @length {min: 20, max: 2048} and @pattern ^arn:[\w-]+:iam::[0-9]+:role(/)([\!-\~]+/)?([\w+=,.@-]+)$. The operation's modeled errors are AlreadyExists, InvalidLambdaFunction, InvalidS3Configuration, InvalidSnsTopic, LimitExceeded, RuleDoesNotExist and RuleSetDoesNotExist — none of which is a generic constraint report. The recorded response shows that an IAMRoleARN SES cannot act on is refused as the query surface's sender fault: HTTP 400 with ErrorResponse/Error/Code 'InvalidParameterValue' and ErrorResponse/Error/Message 'Invalid Role ARN: <value>'. The fixed text of that message is 'Invalid Role ARN: ' and its one variable part is the IAMRoleARN exactly as the request stated it (in the recording the request's 19-character role-ARN value, which is why the recorded message tail reads as a 19-character run); the message names neither the member path nor the constraint.
Emulator: answers the same HTTP 400 but with ErrorResponse/Error/Code 'ValidationError' and the framework's generic multi-constraint sentence: "2 validation errors detected: Value at 'rule.actions.1.member.connectAction.iAMRoleARN' failed to satisfy constraint: Member must have length greater than or equal to 20; Value at 'rule.actions.1.member.connectAction.iAMRoleARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[\w-]+:iam::[0-9]+:role(/)([\!-\~]+/)?([\w+=,.@-]+)" — i.e. the modeled @length/@pattern traits are enforced by the generic pre-handler constraint reporter, which emits a shape-level ValidationError naming the member path, the two constraints and their serialized bounds, rather than by SES's own parameter check.
Why: a client branches on the error Code. It sees 'ValidationError', which SES never returns for this operation, so retry/branch logic keyed on 'InvalidParameterValue' (and on the human-readable 'Invalid Role ARN: ' text surfaced to an operator) never matches; the constraint-level wording also leaks internal member paths and the serialized regex instead of the ARN the caller supplied. All three recorded bound probes (below-minimum length, and the neighbouring length steps task#3 and task#4) diverge the same way.
Fix: the input validation for CreateReceiptRule in the SES crate — the ConnectAction IAMRoleARN check must be made by the operation's own parameter validation, which raises the query-surface InvalidParameterValue sender error with the 'Invalid Role ARN: <IAMRoleARN as given>' sentence, instead of being left to the generic Smithy constraint reporter that answers ValidationError for the whole shape.
Traces: ses-receipt-rule-connect-action-role-arn-length-bounds#task#2 (representative), with task#3 and task#4 in the same cluster.

No open issue covers this; the replay reports owned_by empty and stub_path empty for this cluster.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture ses-receipt-rule-connect-action-role-arn-length-bounds, step task#2 (affected: task#2, task#3, task#4), operation CreateReceiptRule, service email, verdict mismatch, expected_status 400, actual_status 400:

  $.ErrorResponse.Error.Code: value_mismatch (expected 'InvalidParameterValue', got 'ValidationError')
  $.ErrorResponse.Error.Message: value_mismatch (expected 'Invalid Role ARN: xxxxxxxxxxxxxxxxxxx', got "2 validation errors detected: Value at 'rule.actions.1.member.connectAction.iAMRoleARN' failed to satisfy constraint: Member must have length greater than or equal to 20; Value at 'rule.actions.1.member.connectAction.iAMRoleARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[\\w-]+:iam::[0-9]+:role(\\u002F)([\\u0021-\\u007E]+\\u002F)?([\\w+=,.@-]+)")
  divergence_key: service=email|CreateReceiptRule|status=400->400|keys=$.ErrorResponse.Error.Code,$.ErrorResponse.Error.Message

Message anatomy: fixed text 'Invalid Role ARN: ' + the request's IAMRoleARN value verbatim. The recorded tail is one run of the recording's own placeholder role-ARN value and is NOT part of the requirement.

Model evidence (services/service-com-amazonaws-ses-simpleemailservice/smithy-model/com-amazonaws-ses-simpleemailservice.json): ConnectAction.IAMRoleARN required, @length {min:20,max:2048}, @pattern ^arn:[\w-]+:iam::[0-9]+:role(/)([\!-\~]+/)?([\w+=,.@-]+)$; CreateReceiptRule errors = AlreadyExists | InvalidLambdaFunction | InvalidS3Configuration | InvalidSnsTopic | LimitExceeded | RuleDoesNotExist | RuleSetDoesNotExist (no ValidationError).

## Steps to Reproduce
1. Create a receipt rule set, then call CreateReceiptRule with a Rule whose second Action is a ConnectAction whose InstanceARN is well-formed and whose IAMRoleARN is shorter than the 20-character minimum (and therefore also fails the role-ARN pattern) — fixture ses-receipt-rule-connect-action-role-arn-length-bounds, step task#2.
2. Read the Query-protocol error body: AWS answers HTTP 400 with ErrorResponse/Error/Code 'InvalidParameterValue' and Message 'Invalid Role ARN: <the IAMRoleARN exactly as sent>'.
3. The emulator answers HTTP 400 with Code 'ValidationError' and the generic '2 validation errors detected: Value at \'rule.actions.1.member.connectAction.iAMRoleARN\' failed to satisfy constraint: ...' sentence. Steps task#3 and task#4 of the same fixture probe the neighbouring bound values and diverge identically.
