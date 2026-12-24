Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control__iam.create-browser-execution-role-missing-rejected
Issue-Key: bedrock-agentcore-control__iam.create-browser-execution-role-missing-rejected|run#11|AssertionError|assert got == ("ValidationException", not_assumable), (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: f837b5fb4f05511f5c5232286eaee7d79e22e997

# CreateBrowser's execution-role ValidationException message says "Execution role validation failed" instead of AWS's "Browser role validation failed"

> _Note: this issue was identified against the code base at commit `f837b5fb4f05511f5c5232286eaee7d79e22e997`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBrowser

## Description
One cause (Cause 1 of 1). Net-new: the emulator now DOES refuse CreateBrowser when `executionRoleArn` names a role that does not exist (so the acceptance defect is gone), but it refuses with the wrong message text. Note: the open issue 20261217T010516Z-bedrock-agentcore-control-iam-bedrock-agentcore-control-plane-accepts-create-calls-aws.md lists this same check under its Cause 1, but its recorded replay key for the check is the `_refused` acceptance assertion ("CreateBrowser was expected to be refused but returned 'READY'"); the check now fails further on, at the message-equality assertion in `run`, so that issue does not cover this cause.

Cause 1 of 1: the refusal message for an unresolvable/untrusting browser execution role uses the wrong leading noun phrase.
AWS: CreateBrowser validates `executionRoleArn` synchronously and refuses with HTTP 400 and error code `ValidationException` (Smithy: CreateBrowser errors include ValidationException with httpError 400; `executionRoleArn` targets RoleArn, @length 1..2048, @pattern ^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$; http { method: PUT, uri: /browsers, code: 202 }). The message wording is recorded behavior only: the recording shows the fixed text `Browser role validation failed for '<executionRoleArn>'. Please verify that the role exists and its trust policy allows assumption by this service` — the only variable part is `<executionRoleArn>`, taken verbatim from the request; everything else is fixed text, including the leading words "Browser role validation failed for".
Emulator: same error code `ValidationException`, but the message is `Execution role validation failed for '<executionRoleArn>'. Please verify that the role exists and its trust policy allows assumption by this service` — "Execution role" where AWS writes "Browser role". The rest of the sentence matches.
Why: the check asserts on the exact refusal message and also uses it to recognise the transient "role not yet assumable" refusal while retrying after the role is created; a client (or a retry/classification helper) that matches AWS's wording sees an unrecognised message, so it either fails the equality check or stops treating the transient refusal as retryable and surfaces a hard error for a request AWS would have accepted on retry. More generally, any log scraping or error-mapping keyed on AWS's text diverges.
Fix: the error-message construction in the agentcore-control CreateBrowser handler's execution-role validation (the resource noun used to build the ValidationException message must be the browser-specific "Browser role", not the generic "Execution role"; sibling Create* operations each have their own noun, so a shared helper must be parameterised per resource rather than hard-coded).
Traces: bedrock-agentcore-control__iam.create-browser-execution-role-missing-rejected.

## Evidence
Failing check: bedrock-agentcore-control__iam.create-browser-execution-role-missing-rejected [mismatch].

Expected (AWS): error code `ValidationException`, HTTP 400, message
  Browser role validation failed for '<role-arn>'. Please verify that the role exists and its trust policy allows assumption by this service
Fixed text: everything except `<role-arn>`, which is the `executionRoleArn` from the request.

Actual (emulator): error code `ValidationException` with message
  Execution role validation failed for '<role-arn>'. Please verify that the role exists and its trust policy allows assumption by this service

Replay output:
  AssertionError: CreateBrowser naming a role that does not exist returned ('ValidationException', "Execution role validation failed for 'arn:aws:iam::000000000000:role/sim2real-xsvc-brrole-4f069ba4c841'. Please verify that the role exists and its trust policy allows assumption by this service"), expected ValidationException with the role validation message

The account id and the generated role name in that body are this run's values only; the requirement is the fixed text plus the request's executionRoleArn.

## Steps to Reproduce
1. Pick a role name that does not exist in IAM and build its ARN: arn:aws:iam::<account>:role/<name>.
2. Call bedrock-agentcore-control CreateBrowser with name=<valid 1-48 char name>, executionRoleArn=<that ARN>, networkConfiguration={"networkMode":"PUBLIC"}.
3. Observe the refusal: the error code is ValidationException (correct), but the message begins "Execution role validation failed for ..." where AWS writes "Browser role validation failed for ...".
4. (The remainder of the check — create the role trusting bedrock-agentcore.amazonaws.com, retry until CreateBrowser succeeds, and read the browser back READY with the given executionRoleArn — depends on recognising that exact message as the retryable refusal.)
