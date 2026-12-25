Issue-Source: trace-sweep-divergence
Issue-Trace: securityhub-automation-rule-v2-delete-refusals
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityhub-automation-rule-v2-delete-refusals securityhub-automation-rule-v2-identifier-format securityhub-automation-rule-v2-get-refusals
Issue-Shape-Id: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Key: securityhub|DeleteAutomationRuleV2|4xx->4xx|$.Code
Issue-Key: securityhub|DeleteAutomationRuleV2|4xx->4xx|$.Message
Issue-Key: securityhub|DeleteAutomationRuleV2|4xx->4xx|$.Type
Issue-Key: securityhub|DeleteAutomationRuleV2|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: securityhub|DeleteAutomationRuleV2|4xx->4xx|status
Issue-Key: securityhub|GetAutomationRuleV2|4xx->4xx|$.Code
Issue-Key: securityhub|GetAutomationRuleV2|4xx->4xx|$.Message
Issue-Key: securityhub|GetAutomationRuleV2|4xx->4xx|$.Type
Issue-Key: securityhub|GetAutomationRuleV2|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: securityhub|GetAutomationRuleV2|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Trace-Services: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Commit: 3622d3dbd60a55e5fe8b9696d6f352617f7386df

# securityhub AutomationRuleV2 refusals return 404 ResourceNotFoundException instead of ValidationException and ConflictException

> _Note: this issue was identified against the code base at commit `3622d3dbd60a55e5fe8b9696d6f352617f7386df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteAutomationRuleV2

## Description
The emulator collapses EVERY refusal path of the Security Hub V2 automation-rule operations (GetAutomationRuleV2, DeleteAutomationRuleV2) into one blanket 404 ResourceNotFoundException whose message is 'You are not subscribed to HubV2'. Two distinct, separately modeled refusals are lost by this: the @pattern/format validation of the Identifier path label (AWS: 400 ValidationException) and the 'V2 not enabled for this account' refusal (AWS: 409 ConflictException). This bundle carries 4 causes; all 4 must be closed.

Cause 1 of 4: DeleteAutomationRuleV2 with a malformed Identifier.
AWS: Smithy (services/service-com-amazonaws-securityhub-securityhubapiservice): DeleteAutomationRuleV2 input Identifier -> NonEmptyString, @required, @httpLabel, @pattern "\\S", http DELETE /automationrulesv2/{Identifier}; modeled errors include ValidationException (httpError 400) and ConflictException (409). The recording shows an Identifier that is not a well-formed rule identifier refused with HTTP 400, Code/Type 'ValidationException' and message 'Invalid format in Identifier'. That message is entirely fixed text for this error class — it names the offending member ('Identifier'), which is taken from the request shape's member name, and carries no request- or state-derived value.
Emulator: HTTP 404, Code/Type 'ResourceNotFoundException', message 'You are not subscribed to HubV2', x-amzn-errortype: ResourceNotFoundException.
Why: a client that sent a syntactically invalid identifier is told the resource does not exist / the account is not subscribed. SDK retry and error-handling logic branches on the error shape: ValidationException is a non-retryable caller-input bug to surface to the user, whereas ResourceNotFoundException is routinely swallowed as "already gone" by delete-if-exists code, so a malformed identifier is silently treated as a successful no-op. The subscription-sounding message also sends operators to enable Security Hub V2 when nothing is wrong with the account.
Fix: DeleteAutomationRuleV2's input validation in the securityhub handler — validate the Identifier path label and raise ValidationException BEFORE any hub-subscription/state lookup, so format errors are not masked by the state check.
Traces: securityhub-automation-rule-v2-delete-refusals#task#1 (representative), securityhub-automation-rule-v2-identifier-format#task#2.

Cause 2 of 4: DeleteAutomationRuleV2 when Security Hub V2 is not enabled for the account.
AWS: Smithy: DeleteAutomationRuleV2 errors include ConflictException (httpError 409) and ResourceNotFoundException (404). The recording shows HTTP 409 with Code/Type 'ConflictException' and message 'Security Hub V2 is not enabled for <accountId>'. Fixed text: 'Security Hub V2 is not enabled for '; the trailing value is the caller's 12-digit AWS account id taken from the request's credentials/state (the recording happens to show the emulator's 000000000000 account, which fills the template and is not part of it).
Emulator: HTTP 404, Code/Type 'ResourceNotFoundException', message 'You are not subscribed to HubV2', x-amzn-errortype: ResourceNotFoundException.
Why: the 'V2 not enabled' condition is a service-state conflict, not a missing resource. Callers that distinguish "enable V2 first" (409, remediable by EnableSecurityHubV2) from "this rule id does not exist" (404, terminal for that id) take the wrong branch, and the account id — the one piece of information that tells an operator WHICH account to enable — is absent from the emulator's message.
Fix: DeleteAutomationRuleV2's handler in the securityhub crate — map the not-enabled hub state to ConflictException/409 and render the documented message with the caller's account id, instead of the generic not-subscribed ResourceNotFoundException.
Traces: securityhub-automation-rule-v2-delete-refusals#task#2.

Cause 3 of 4: GetAutomationRuleV2 with a malformed Identifier.
AWS: Smithy: GetAutomationRuleV2 input Identifier -> NonEmptyString, @required, @httpLabel, @pattern "\\S", http GET /automationrulesv2/{Identifier}; modeled errors include ValidationException (400). Recording: HTTP 400, Code/Type 'ValidationException', message 'Invalid format in Identifier' (all fixed text, member name 'Identifier' from the input shape).
Emulator: HTTP 404, Code/Type 'ResourceNotFoundException', message 'You are not subscribed to HubV2', x-amzn-errortype: ResourceNotFoundException.
Why: same as Cause 1 on the read path — a caller-input defect is reported as a missing resource, so clients that treat 404 as "no such rule" cache or branch on a nonexistent rule rather than fixing the identifier they sent.
Fix: GetAutomationRuleV2's input validation in the securityhub handler — validate the Identifier path label ahead of the hub-subscription/state lookup.
Traces: securityhub-automation-rule-v2-get-refusals#task#1, securityhub-automation-rule-v2-identifier-format#task#1.

Cause 4 of 4: GetAutomationRuleV2 when Security Hub V2 is not enabled for the account.
AWS: Smithy: GetAutomationRuleV2 errors include ConflictException (409). Recording: HTTP 409, Code/Type 'ConflictException', message 'Security Hub V2 is not enabled for <accountId>' — fixed prefix 'Security Hub V2 is not enabled for ' plus the caller's account id from credentials/state.
Emulator: HTTP 404, Code/Type 'ResourceNotFoundException', message 'You are not subscribed to HubV2', x-amzn-errortype: ResourceNotFoundException.
Why: same as Cause 2 on the read path — a remediable service-enablement conflict is indistinguishable from a missing rule.
Fix: GetAutomationRuleV2's handler in the securityhub crate — raise ConflictException/409 with the documented message for the not-enabled state.
Traces: securityhub-automation-rule-v2-get-refusals#task#2.

Related but NOT covering this: open issue 20261209T214731Z-securityhub-v1-refusals-use-validationexception-instead-of-invalidinputexception.md concerns the V1 (InvalidInputException) refusal family and carries no replay key for any AutomationRuleV2 step; none of these four causes is owned by it or by any other open issue.

## Evidence
Replay of trace set simparity-wire-aws-v1 (31 fixtures, 95 steps, score 65.3%), 4 net-new securityhub clusters:

1) fixture securityhub-automation-rule-v2-delete-refusals step task#1 (DeleteAutomationRuleV2; also affects securityhub-automation-rule-v2-identifier-format#task#2)
   expected: status 400, $.Code = 'ValidationException', $.Type = 'ValidationException', $.Message = 'Invalid format in Identifier'
   actual:   status 404, $.Code = 'ResourceNotFoundException', $.Type = 'ResourceNotFoundException', $.Message = 'You are not subscribed to HubV2', headers.x-amzn-errortype = 'ResourceNotFoundException'

2) fixture securityhub-automation-rule-v2-delete-refusals step task#2 (DeleteAutomationRuleV2)
   expected: status 409, $.Code = 'ConflictException', $.Type = 'ConflictException', $.Message = 'Security Hub V2 is not enabled for <accountId>'
   actual:   status 404, $.Code/$.Type = 'ResourceNotFoundException', $.Message = 'You are not subscribed to HubV2'

3) fixture securityhub-automation-rule-v2-get-refusals step task#1 (GetAutomationRuleV2; also affects securityhub-automation-rule-v2-identifier-format#task#1)
   expected: status 400, $.Code/$.Type = 'ValidationException', $.Message = 'Invalid format in Identifier'
   actual:   status 404, $.Code/$.Type = 'ResourceNotFoundException', $.Message = 'You are not subscribed to HubV2'

4) fixture securityhub-automation-rule-v2-get-refusals step task#2 (GetAutomationRuleV2)
   expected: status 409, $.Code/$.Type = 'ConflictException', $.Message = 'Security Hub V2 is not enabled for <accountId>'
   actual:   status 404, $.Code/$.Type = 'ResourceNotFoundException', $.Message = 'You are not subscribed to HubV2'

In every cluster the x-amzn-errortype header also reports ResourceNotFoundException, so the divergence is in the error selected, not only in the serialized body.

Model evidence (smithy_query, services/service-com-amazonaws-securityhub-securityhubapiservice/smithy-model/com-amazonaws-securityhub-securityhubapiservice.json): GetAutomationRuleV2 GET /automationrulesv2/{Identifier} and DeleteAutomationRuleV2 DELETE /automationrulesv2/{Identifier}; both take Identifier (NonEmptyString, @required, @httpLabel, @pattern "\\S") and both model ValidationException (400), ConflictException (409) and ResourceNotFoundException (404) as distinct errors.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus on trace set simparity-wire-aws-v1).
2. Cause 1: DELETE /automationrulesv2/<malformed-identifier> (fixture securityhub-automation-rule-v2-delete-refusals, step task#1; same shape in securityhub-automation-rule-v2-identifier-format step task#2). Expect 400 ValidationException 'Invalid format in Identifier'; observe 404 ResourceNotFoundException 'You are not subscribed to HubV2'.
3. Cause 2: DELETE /automationrulesv2/<well-formed-identifier> against an account with Security Hub V2 not enabled (fixture securityhub-automation-rule-v2-delete-refusals, step task#2). Expect 409 ConflictException 'Security Hub V2 is not enabled for <accountId>'; observe 404 ResourceNotFoundException 'You are not subscribed to HubV2'.
4. Cause 3: GET /automationrulesv2/<malformed-identifier> (fixture securityhub-automation-rule-v2-get-refusals, step task#1; same shape in securityhub-automation-rule-v2-identifier-format step task#1). Expect 400 ValidationException 'Invalid format in Identifier'; observe 404 ResourceNotFoundException.
5. Cause 4: GET /automationrulesv2/<well-formed-identifier> with Security Hub V2 not enabled (fixture securityhub-automation-rule-v2-get-refusals, step task#2). Expect 409 ConflictException 'Security Hub V2 is not enabled for <accountId>'; observe 404 ResourceNotFoundException.
6. Re-replay all four fixture#step bindings to confirm a fix: securityhub-automation-rule-v2-delete-refusals#task#1, securityhub-automation-rule-v2-delete-refusals#task#2, securityhub-automation-rule-v2-get-refusals#task#1, securityhub-automation-rule-v2-get-refusals#task#2.
