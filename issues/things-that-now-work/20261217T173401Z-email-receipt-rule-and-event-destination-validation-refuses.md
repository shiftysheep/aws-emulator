Issue-Source: trace-sweep-divergence
Issue-Trace: receipt-rule-s3-action-role-arn-must-name-a-role-rejected
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: receipt-rule-s3-action-role-arn-must-name-a-role-rejected ses-receipt-rule-connect-action-role-arn-length-bounds ses-event-destination-dimension-value-source-enum
Issue-Shape-Id: com.amazonaws.ses#SimpleEmailService
Issue-Key: email|CreateReceiptRule|2xx->4xx|$.CreateReceiptRuleResponse
Issue-Key: email|CreateReceiptRule|2xx->4xx|status
Issue-Key: email|DescribeReceiptRule|2xx->4xx|$.DescribeReceiptRuleResponse
Issue-Key: email|DescribeReceiptRule|2xx->4xx|status
Issue-Key: email|CreateReceiptRule|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: email|UpdateConfigurationSetEventDestination|4xx->2xx|$.ErrorResponse
Issue-Key: email|UpdateConfigurationSetEventDestination|4xx->2xx|status
Issue-Related: 20261217T173401Z-email-validation-messages-echo-the-rejected-value-index.md
Issue-Finder-Service: com.amazonaws.ses#SimpleEmailService
Issue-Trace-Services: com.amazonaws.ses#SimpleEmailService
Issue-Commit: b49681a84b4b51157b23f41383eee6d54c2e4745

# email: receipt-rule and event-destination validation refuses legal rules and misses a modelled refusal

> _Note: this issue was identified against the code base at commit `b49681a84b4b51157b23f41383eee6d54c2e4745`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateReceiptRule

## Description
Four independent root causes in the SES Query API (endpoint prefix `email`) receipt-rule and configuration-set event-destination write paths: a legal receipt rule is refused outright, the read of that rule therefore fails too, a short role ARN is refused in the wrong error class, and a CloudWatch destination AWS refuses is accepted. Each cause below must be closed before this issue is submitted.

Cause 1 of 4: CreateReceiptRule refuses a rule whose S3Action carries a well-formed IAM role ARN.
AWS: Smithy: CreateReceiptRule takes Rule -> ReceiptRule and declares AlreadyExists, InvalidLambdaFunction, InvalidS3Configuration, InvalidSnsTopic, LimitExceeded, RuleDoesNotExist and RuleSetDoesNotExist (all HTTP 400); S3Action.IamRoleArn is constrained by @pattern `^arn:[\w-]+:iam::[0-9]+:role/...$`, which an ARN of the form `arn:aws:iam::<account>:role/<role-name>` satisfies. Recorded behavior: the same request that is refused when the ARN names a user is ACCEPTED when it names a role — HTTP 200 with an empty `CreateReceiptRuleResult` and a ResponseMetadata.RequestId.
Emulator: answers HTTP 400 and no `CreateReceiptRuleResponse` at all for the role-ARN form of the request, so a rule AWS creates cannot be created here.
Why: the S3 receipt-rule action — the normal way to deliver inbound mail to a bucket — is unusable against the emulator; a client cannot provision inbound mail handling at all, and this is a false refusal of a valid request, not a wording difference.
Fix: the CreateReceiptRule handler's S3Action validation. Hypothesis: the same bucket-writability pre-check that fires in the sibling `ses`-token bundle (which answers InvalidS3Configuration / `Could not write to bucket: <bucket>` where AWS answers a role-ARN refusal) rejects this rule; AWS performs no such check for a bucket the caller owns.
Traces: receipt-rule-s3-action-role-arn-must-name-a-role-rejected#task#7.

Cause 2 of 4: DescribeReceiptRule cannot read back the rule cause 1 refused.
AWS: Smithy: DescribeReceiptRule returns Rule -> ReceiptRule. Recorded behavior: after the accepted create of cause 1, DescribeReceiptRule answers HTTP 200 with the stored rule — Name, TlsPolicy `Optional`, Enabled `false`, ScanEnabled `false`, and Actions.member.S3Action echoing BucketName, IamRoleArn and ObjectKeyPrefix exactly as created.
Emulator: HTTP 400 with no `DescribeReceiptRuleResponse`, because nothing was stored.
Why: the read path is unverifiable and a client's create/describe round-trip fails. This is listed as its own cause because the describe assertion also pins the response shape (the defaulted `Optional`/`false`/`false` members and the verbatim S3Action echo) and must be re-replayed after cause 1 is fixed to confirm the stored rule is serialized correctly.
Fix: the receipt-rule state and the DescribeReceiptRule serializer, once cause 1 stores the rule.
Traces: receipt-rule-s3-action-role-arn-must-name-a-role-rejected#task#8.

Cause 3 of 4: the ConnectAction role-ARN refusal uses the framework constraint class instead of SES's own InvalidParameterValue refusal.
AWS: Smithy: ConnectAction.IAMRoleARN is required, targets IAMRoleARN with @length {min:20,max:2048} and the role @pattern. Recorded behavior: SES does NOT run those member constraints for this action — a 19-character value is refused with Error.Code `InvalidParameterValue` and the message `Invalid Role ARN: <value>`, whose fixed text is `Invalid Role ARN: ` and whose single variable part is the rejected IAMRoleARN taken from the request. The status is 400 either way.
Emulator: Error.Code `ValidationError` with `2 validation errors detected: Value '<value>' at 'rule.actions.1.member.connectAction.iAMRoleARN' failed to satisfy constraint: Member must have length greater than or equal to 20; Value '<value>' at 'rule.actions.1.member.connectAction.iAMRoleARN' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:...$` — the wrong error code and a two-clause constraint sentence SES never writes for this member.
Why: a client branching on `InvalidParameterValue` (the code SES documents for malformed receipt-rule action parameters) does not match, so the refusal is handled as an unexpected error class; retry/classification logic keyed on the code misroutes.
Fix: the CreateReceiptRule handler's ConnectAction validation — exempt IAMRoleARN from the generic input-constraint pass and refuse it with InvalidParameterValue and SES's sentence.
Traces: ses-receipt-rule-connect-action-role-arn-length-bounds#task#2 (cluster also covers #task#3 and #task#4).

Cause 4 of 4: UpdateConfigurationSetEventDestination accepts a linkTag CloudWatch dimension without the click event type.
AWS: Smithy: UpdateConfigurationSetEventDestination declares InvalidCloudWatchDestinationException (awsQueryError code `InvalidCloudWatchDestination`, HTTP 400), and DimensionValueSource documents `linkTag` as "put a custom tag on any link included in your email". Recorded behavior: an event destination whose CloudWatch dimension sources its value from a link tag while MatchingEventTypes omit `click` is refused with Error.Type `Sender`, Error.Code `InvalidCloudWatchDestination` and the fixed message `Click event type must be specified for a link tag dimension` (no variable part).
Emulator: answers HTTP 200 and stores the destination; no ErrorResponse is produced.
Why: a destination AWS refuses is accepted, so the client never learns its link-tag dimension can never be populated and the configuration silently diverges from what AWS would hold.
Fix: the UpdateConfigurationSetEventDestination handler's CloudWatch-destination validation — cross-check DimensionValueSource against MatchingEventTypes. Note: the open behavioral issue 20261217T090824Z-ses-9-net-new-causes-in-templates-cloudwatch.md carries this check for CreateConfigurationSetEventDestination (its cause 7); it does NOT cover the Update path replayed here, which is a separate handler and is reported unowned by the replay.
Traces: ses-event-destination-dimension-value-source-enum#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (service `email`):

Cause 1 — receipt-rule-s3-action-role-arn-must-name-a-role-rejected#task#7 (CreateReceiptRule): status expected 200, got 400; $.CreateReceiptRuleResponse missing (expected {'CreateReceiptRuleResult': '', 'ResponseMetadata': {'RequestId': <shaped>}}, got None). The request differs from the refused task#5 only in that IamRoleArn is `arn:aws:iam::<account>:role/<role-name>` rather than `.../user/<name>`.

Cause 2 — receipt-rule-s3-action-role-arn-must-name-a-role-rejected#task#8 (DescribeReceiptRule): status expected 200, got 400; $.DescribeReceiptRuleResponse missing. Expected body: DescribeReceiptRuleResult.Rule = {Name: <rule>, TlsPolicy: 'Optional', Enabled: 'false', ScanEnabled: 'false', Actions.member.S3Action = {BucketName: <bucket>, IamRoleArn: <role arn>, ObjectKeyPrefix: 'inbound/'}}.

Cause 3 — ses-receipt-rule-connect-action-role-arn-length-bounds#task#2 (CreateReceiptRule), cluster also covers #task#3 and #task#4:
  $.ErrorResponse.Error.Code: expected 'InvalidParameterValue', got 'ValidationError'
  $.ErrorResponse.Error.Message: expected 'Invalid Role ARN: xxxxxxxxxxxxxxxxxxx' (fixed text 'Invalid Role ARN: ' + the rejected value), got "2 validation errors detected: Value 'xxxxxxxxxxxxxxxxxxx' at 'rule.actions.1.member.connectAction.iAMRoleARN' failed to satisfy constraint: Member must have length greater than or equal to 20; Value 'xxxxxxxxxxxxxxxxxxx' at 'rule.actions.1.member.connectAction.iAMRoleARN' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:[\\w-]+:iam::[0-9]+:role(\\u002F)([\\u0021-\\u007E]+\\u002F)?([\\w+=,.@-]+)$"

Cause 4 — ses-event-destination-dimension-value-source-enum#task#6 (UpdateConfigurationSetEventDestination): status expected 400, got 200; $.ErrorResponse missing (expected {'Error': {'Type': 'Sender', 'Code': 'InvalidCloudWatchDestination', 'Message': 'Click event type must be specified for a link tag dimension'}, 'RequestId': <shaped>}, got None).

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 against the emulator:
1. receipt-rule-s3-action-role-arn-must-name-a-role-rejected, step task#7 — after the user-ARN form is refused at task#5, CreateReceiptRule with S3Action = {BucketName: <owned bucket>, ObjectKeyPrefix: 'inbound/', IamRoleArn: 'arn:aws:iam::<account>:role/<role-name>'}; expect HTTP 200.
2. The same fixture, step task#8 — DescribeReceiptRule for that rule; expect HTTP 200 and the stored rule with TlsPolicy 'Optional', Enabled 'false', ScanEnabled 'false' and the S3Action echoed.
3. ses-receipt-rule-connect-action-role-arn-length-bounds, steps task#2..task#4 — CreateReceiptRule whose ConnectAction.IAMRoleARN is 19 characters; expect InvalidParameterValue / 'Invalid Role ARN: <value>'.
4. ses-event-destination-dimension-value-source-enum, step task#6 — UpdateConfigurationSetEventDestination with a CloudWatchDestination dimension whose DimensionValueSource is 'linkTag' and whose MatchingEventTypes omit 'click'; expect 400 InvalidCloudWatchDestination.
