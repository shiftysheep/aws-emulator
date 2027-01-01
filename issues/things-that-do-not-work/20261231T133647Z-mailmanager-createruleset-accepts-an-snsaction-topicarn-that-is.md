Issue-Source: trace-sweep-divergence
Issue-Trace: mailmanager-rule-set-sns-topic-arn-length-bound
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mailmanager-rule-set-sns-topic-arn-length-bound
Issue-Shape-Id: com.amazonaws.mailmanager#MailManagerSvc
Issue-Key: mailmanager|CreateRuleSet|4xx->2xx|$.Message
Issue-Key: mailmanager|CreateRuleSet|4xx->2xx|$.__type
Issue-Key: mailmanager|CreateRuleSet|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.mailmanager#MailManagerSvc
Issue-Trace-Services: com.amazonaws.mailmanager#MailManagerSvc
Issue-Commit: bf649ecabc0fe2f89ad3b5ecea135d29aa9e8029

# mailmanager CreateRuleSet accepts an SnsAction TopicArn that is not a valid SNS topic ARN instead of refusing it with ValidationException

> _Note: this issue was identified against the code base at commit `bf649ecabc0fe2f89ad3b5ecea135d29aa9e8029`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRuleSet

## Description
One net-new cause in the Mail Manager emulator.

Cause 1 of 1: CreateRuleSet does not validate the SNS-topic ARN of an `Sns` rule action beyond its modeled @length bounds, so a rule set naming a malformed SNS topic ARN is created and answered 200 where AWS refuses the request.

AWS: the SnsAction.TopicArn member is `com.amazonaws.mailmanager#SnsTopicArn`, required, with @length min 20 max 2048 AND @pattern `^arn:(aws|aws-cn|aws-us-gov|aws-eusc):sns:[a-z0-9-]+:\d{12}:[\w\-]{1,256}$` (Smithy: SnsAction.TopicArn; CreateRuleSet errors ValidationException httpError 400, ConflictException 409, ServiceQuotaExceededException 402). For a TopicArn that satisfies the length bounds but is not a well-formed SNS topic ARN, the recording shows the service does NOT emit the generic `N validation error(s) detected: ...` sentence; it refuses the create with HTTP 400, `__type` `com.amazon.pancetta#ValidationException` and the body member `Message` (capital M) holding the fixed sentence `Invalid SNS topic ARN`. The whole message is fixed text: it has no variable part, carries no member path and does not echo the offending ARN. No rule set is created.

Emulator: the same CreateRuleSet request is accepted. The replayed step answered HTTP 200 with a CreateRuleSet success body (a RuleSetId) and no error members at all — `$.__type` and `$.Message` are both absent where the recording carries `com.amazon.pancetta#ValidationException` / `Invalid SNS topic ARN`. The emulator only enforces the member's length bound (the companion step of the same fixture does produce a length-constraint refusal), so any ARN inside 20..2048 characters passes, whatever its shape.

Why: a client that relies on AWS rejecting a malformed SNS topic ARN at create time instead gets a successfully created rule set whose Sns action can never publish, and the failure surfaces much later (or never, against the emulator) rather than as a 400 ValidationException on the create call. Error-handling paths that catch ValidationException and re-prompt for a correct ARN are never exercised, and the emulator's state accumulates rule sets AWS would never have accepted.

Fix: the input validation of CreateRuleSet in the mailmanager crate — the rule-action validation path for `Sns` must check SnsAction.TopicArn against the SnsTopicArn ARN form (partition / `sns` service / region / 12-digit account / topic name) in addition to its length bound, and on failure return ValidationException (400) with the message `Invalid SNS topic ARN`; the same check belongs on UpdateRuleSet, which shares the rule validator.

Traces: mailmanager-rule-set-sns-topic-arn-length-bound#task#4.

Related: open issue 20261229T163756Z-mailmanager-validation-error-messages-are-emulator-formatted-value.md covers the WORDING of mailmanager's generic constraint-violation sentences (including the companion length-bound step task#5 of this same fixture) but not this missing refusal, which is a validation the emulator does not perform at all; this step's replay key is not carried by that issue.

## Evidence
Fixture mailmanager-rule-set-sns-topic-arn-length-bound, step task#4 (CreateRuleSet).
Expected (recorded AWS): HTTP 400, body `{"__type": "com.amazon.pancetta#ValidationException", "Message": "Invalid SNS topic ARN"}` — `Invalid SNS topic ARN` is entirely fixed text; nothing in it comes from the request or from state.
Actual (emulator): HTTP 200 with a CreateRuleSet success body; `$.__type` missing (expected 'com.amazon.pancetta#ValidationException'), `$.Message` missing (expected 'Invalid SNS topic ARN').
Replay verdict: mismatch, divergence_key `service=mailmanager|CreateRuleSet|status=400->200|keys=$.Message,$.__type,status`.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point a botocore `mailmanager` client at it.
2. Call `create_rule_set(RuleSetName=<name>, Rules=[{'Name': 'sns-rule', 'Actions': [{'Sns': {'TopicArn': <an ARN between 20 and 2048 characters that does not match ^arn:(aws|aws-cn|aws-us-gov|aws-eusc):sns:[a-z0-9-]+:\\d{12}:[\\w\\-]{1,256}$ — e.g. one whose topic-name segment is longer than 256 characters>, 'RoleArn': <a valid IAM role ARN>}}]}])`.
3. Observe HTTP 200 and a returned RuleSetId; AWS answers HTTP 400 with __type com.amazon.pancetta#ValidationException and Message 'Invalid SNS topic ARN' and creates nothing.
4. Re-replay fixture mailmanager-rule-set-sns-topic-arn-length-bound step task#4 to confirm the fix.
