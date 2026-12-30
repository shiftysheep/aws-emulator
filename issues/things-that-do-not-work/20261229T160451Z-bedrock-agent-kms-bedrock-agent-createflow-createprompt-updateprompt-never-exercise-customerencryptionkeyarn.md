Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agent__kms.create-flow-with-key-policy-denying-bedrock-rejected bedrock-agent__kms.create-prompt-with-disabled-key-rejected bedrock-agent__kms.create-prompt-with-key-policy-denying-bedrock-rejected bedrock-agent__kms.update-prompt-to-key-denying-bedrock-rejected
Issue-Key: bedrock-agent__kms.create-flow-with-key-policy-denying-bedrock-rejected|_refusal#16|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: bedrock-agent__kms.create-prompt-with-disabled-key-rejected|_refusal#12|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: bedrock-agent__kms.create-prompt-with-key-policy-denying-bedrock-rejected|_refusal#9|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: bedrock-agent__kms.update-prompt-to-key-denying-bedrock-rejected|_refusal#9|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.bedrockagent#AmazonBedrockAgentBuildTimeLambda com.amazonaws.kms#TrentService
Issue-Commit: 2d0c943872ea4cce8d3b40123223c13aadc09a8a

# bedrock-agent: CreateFlow/CreatePrompt/UpdatePrompt never exercise customerEncryptionKeyArn, so an unusable CMK is accepted (3 causes)

> _Note: this issue was identified against the code base at commit `2d0c943872ea4cce8d3b40123223c13aadc09a8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFlow

## Description
Bedrock Agent's flow and prompt writers store the customerEncryptionKeyArn they are given without ever asking KMS whether that key can be used, so every negative key class (disabled key, key policy that denies use through Bedrock) is accepted and a resource is created.

Cause 1 of 3: CreateFlow accepts a key whose policy denies its use through Bedrock.
AWS: recorded behavior only — before creating the flow, CreateFlow requests a data key under customerEncryptionKeyArn as the Bedrock service principal. When the key policy carries an explicit Deny on kms:GenerateDataKey/kms:Decrypt conditioned on kms:ViaService = bedrock.<region>.amazonaws.com, the call is refused with HTTP 400 AccessDeniedException and the message "You don't have access to the KMS key or the key can't be used. Check the status of the key and that the kms:GenerateDataKey permission is correctly configured in your key and role policies. Then retry your request." — this message is entirely fixed text, it has no values taken from the request — and nothing is created (the refused name never appears in ListFlows).
Emulator: HTTP 201 with a complete flow body (id, arn, status NotPrepared, version DRAFT) that echoes the denying key as customerEncryptionKeyArn.
Why: a client that relies on CreateFlow to validate the key gets a flow that AWS would never have created; on real AWS the same template is refused, so the emulator hides a misconfigured key policy until data-plane use.
Fix: the CreateFlow handler's key validation (it must resolve and exercise customerEncryptionKeyArn against the KMS key policy before any state is written).
Traces: bedrock-agent__kms.create-flow-with-key-policy-denying-bedrock-rejected

Cause 2 of 3: CreatePrompt accepts a disabled key and a key whose policy denies Bedrock.
AWS: recorded behavior only — CreatePrompt refuses both classes with the same HTTP 400 AccessDeniedException and the identical fixed message quoted in Cause 1, creating no prompt.
Emulator: HTTP 201 for both, returning a prompt id, arn, DRAFT version and the rejected key echoed back.
Why: prompts are created under keys that cannot wrap their data; a client never sees the refusal AWS gives for a Disabled key or a ViaService deny.
Fix: the CreatePrompt handler's key validation.
Traces: bedrock-agent__kms.create-prompt-with-disabled-key-rejected, bedrock-agent__kms.create-prompt-with-key-policy-denying-bedrock-rejected

Cause 3 of 3: UpdatePrompt accepts a change to a key that denies Bedrock.
AWS: recorded behavior only — UpdatePrompt re-exercises the new customerEncryptionKeyArn and refuses with HTTP 400 AccessDeniedException and the same fixed message, leaving the prompt on its previous key.
Emulator: HTTP 200, with the prompt re-pointed at the denying key and updatedAt advanced.
Why: a key rotation to an unusable key silently succeeds, so the client believes the prompt is readable under the new key.
Fix: the UpdatePrompt handler's key validation.
Traces: bedrock-agent__kms.update-prompt-to-key-denying-bedrock-rejected

## Evidence
Expected (all four checks): HTTP 400, Error.Code = "AccessDeniedException", Error.Message = "You don't have access to the KMS key or the key can't be used. Check the status of the key and that the kms:GenerateDataKey permission is correctly configured in your key and role policies. Then retry your request." (fixed text, no variable part), and no flow/prompt created.
Actual: CreateFlow -> 201 {'name': ..., 'customerEncryptionKeyArn': '<denying key arn>', 'id': 'FG4Y0LX51Q', 'status': 'NotPrepared', 'version': 'DRAFT', ...}; CreatePrompt -> 201 {'id': 'AUYDQ3DWCZ', 'customerEncryptionKeyArn': '<disabled key arn>', 'version': 'DRAFT', ...}; UpdatePrompt -> 200 with the denying key stored. Harness verdict for all four: "expected a refusal, but the call succeeded".

## Steps to Reproduce
1. kms:CreateKey with a policy whose second statement Denies kms:GenerateDataKey and kms:Decrypt for the account root when kms:ViaService equals bedrock.<region>.amazonaws.com (or simply CreateKey then DisableKey for the disabled-key case).
2. iam:CreateRole trusted by bedrock.amazonaws.com as the flow execution role.
3. bedrock-agent:CreateFlow (or CreatePrompt) naming that key as customerEncryptionKeyArn.
4. Observe 201 Created instead of 400 AccessDeniedException; ListFlows/ListPrompts shows the resource that AWS would not have created.
5. For the update path: create a prompt under an allowing key, then UpdatePrompt with customerEncryptionKeyArn set to the denying key — observe 200 instead of 400.
