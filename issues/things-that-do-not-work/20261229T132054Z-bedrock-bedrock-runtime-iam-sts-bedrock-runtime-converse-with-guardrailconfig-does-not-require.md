Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock__bedrock-runtime__iam__sts.converse-with-a-guardrail-without-apply-guardrail-grant-denied
Issue-Key: bedrock__bedrock-runtime__iam__sts.converse-with-a-guardrail-without-apply-guardrail-grant-denied|_refusal#27|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService com.amazonaws.bedrockruntime#AmazonBedrockFrontendService com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 978edf67db42a95c75accdb9cdd6561e4a5029c2

# bedrock-runtime: Converse with guardrailConfig does not require bedrock:ApplyGuardrail

> _Note: this issue was identified against the code base at commit `978edf67db42a95c75accdb9cdd6561e4a5029c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Converse

## Description
1 cause.

Cause 1 of 1: A Converse request that carries guardrailConfig is served even though the caller holds no bedrock:ApplyGuardrail grant on the guardrail.

AWS: naming a guardrail in guardrailConfig makes the request authorize bedrock:ApplyGuardrail on the guardrail ARN in addition to the model action. A session granted the model action but not bedrock:ApplyGuardrail is refused with HTTP 403 AccessDeniedException and the message "User: <session-arn> is not authorized to perform: bedrock:ApplyGuardrail on resource: <guardrail-arn> because no identity-based policy allows the bedrock:ApplyGuardrail action" — fixed text as quoted, with the session ARN, the guardrail ARN from guardrailConfig and the action name supplied by the request. Smithy: Converse accepts member guardrailConfig (GuardrailConfiguration) and models AccessDeniedException (httpError 403).

Emulator: the request succeeds with HTTP 200, returning output.message.content[0].text = 'This request was withheld by policy.' and stopReason 'guardrail_intervened' — the guardrail is applied instead of the call being refused.

Why: a caller cannot verify that guardrail usage is permission-gated; a role that must not be able to invoke a guardrail appears able to, and the client sees a guardrail intervention where AWS raises an authorization failure.

Fix: the Converse handler's authorization step in the bedrock-runtime service — when guardrailConfig is present, authorize bedrock:ApplyGuardrail on the named guardrail before invoking it.

Traces: bedrock__bedrock-runtime__iam__sts.converse-with-a-guardrail-without-apply-guardrail-grant-denied

## Evidence
Expected: refusal with ('AccessDeniedException', 'User: <session-arn> is not authorized to perform: bedrock:ApplyGuardrail on resource: <guardrail-arn> because no identity-based policy allows the bedrock:ApplyGuardrail action').
Actual: HTTP 200 {'output': {'message': {'role': 'assistant', 'content': [{'text': 'This request was withheld by policy.'}]}}, 'stopReason': 'guardrail_intervened', 'usage': {...}}.

## Steps to Reproduce
1. Create a guardrail with bedrock CreateGuardrail.
2. Create a role trusted by the account root granted the Converse model action but NOT bedrock:ApplyGuardrail.
3. AssumeRole and call Converse with guardrailConfig naming that guardrail.
4. Expect AccessDeniedException naming bedrock:ApplyGuardrail; observe HTTP 200 with stopReason 'guardrail_intervened'.
