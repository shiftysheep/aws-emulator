Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__bedrock-agentcore-control__kms.create-memory-asymmetric-key-rejected bedrock-agentcore__bedrock-agentcore-control__kms.create-memory-disabled-customer-key-rejected-until-enabled bedrock-agentcore__bedrock-agentcore-control__kms.customer-key-memory-events-grouped-by-session
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__kms.create-memory-asymmetric-key-rejected|run#9|AssertionError|assert refused == (
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__kms.create-memory-disabled-customer-key-rejected-until-enabled|run#11|AssertionError|assert refused == (
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__kms.customer-key-memory-events-grouped-by-session|run#31|AssertionError|assert len(own) == 1, (
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.kms#TrentService
Issue-Commit: 5cad78f432934c0934c94132b058823bbe1c5fe2

# bedrock-agentcore__bedrock-agentcore-control__kms: 2 net-new CreateMemory customer-key causes — the unusable-key refusals are emulator-worded instead of AWS's kms:CreateGrant sentence, and the memory's KMS grant is not named after the memory

> _Note: this issue was identified against the code base at commit `5cad78f432934c0934c94132b058823bbe1c5fe2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMemory

## Description
Two net-new root causes left in CreateMemory's customer-managed-key handling. They follow the fix of 20261216T200854Z-bedrock-agentcore-bedrock-agentcore-cont-bedrock-agentcore-bedrock-agentcore-control-kms-creatememory-accepts.md (that issue's Causes 1 and 2 — the keys were ACCEPTED with HTTP 202 — are resolved: both keys are now refused with ValidationException and no memory is left behind; its Cause 3 — zero grants on the key — is also resolved: a grant to the Regional service principal now exists). What still diverges is the TEXT of the two refusals and the NAME of the grant, which are different defects from the accept/no-grant ones that file described, so the replay report marks neither check as owned.

Cause 1 of 2: the refusal of an encryption key the memory cannot use is emulator-authored instead of AWS's wording.
AWS: recorded behavior only — CreateMemory resolves the customer key by trying to take the grant the memory needs, so BOTH an asymmetric SIGN_VERIFY key and a Disabled symmetric key are refused the same way: ValidationException (Smithy: CreateMemory error ValidationException, httpError 400) whose message is the fixed text 'Validation failed during CreateMemory: Provided encryption key ' + the encryptionKeyArn taken verbatim from the request + ' is missing required kms:CreateGrant permission.' The only variable part is the request's own key ARN. The same message is what the service answers until the key is enabled, and the create succeeds unchanged once DescribeKey reads the key as Enabled.
Emulator: the error code is right but the message is its own: 'Only symmetric KMS keys are supported' for the ECC_NIST_P256 / SIGN_VERIFY key, and 'The specified KMS key is in an invalid state' for the disabled symmetric key — two emulator-authored sentences in place of the one AWS sentence, and neither names the key or the kms:CreateGrant permission.
Why: a client that matches on the refusal text (or that surfaces it to an operator so they can grant kms:CreateGrant on the named key) is told something AWS never says and is pointed at the wrong remediation; a disabled-key retry loop that waits while the message equals AWS's sentence — exactly what the enable-then-retry path does — never recognises the refusal and fails hard instead.
Emulator-side note: because the two states produce different emulator texts, a caller cannot even be given one stable string to match, while AWS has one.
Fix: the KMS key validation of the CreateMemory handler — the key-spec/key-usage and key-state checks must report the service's single grant-acquisition failure message rather than their own per-check texts.
Traces: bedrock-agentcore__bedrock-agentcore-control__kms.create-memory-asymmetric-key-rejected, bedrock-agentcore__bedrock-agentcore-control__kms.create-memory-disabled-customer-key-rejected-until-enabled.

Cause 2 of 2: the grant CreateMemory takes on the customer key is not named after the memory.
AWS: recorded behavior only — a memory created with a customer managed key reaches that key through a grant that ListGrants reports with GranteePrincipal AND RetiringPrincipal equal to the Regional service principal 'bedrock-agentcore.<region>.amazonaws.com', Operations including at least Decrypt and GenerateDataKey, and a grant Name whose trailing component is the memory's own id (the name ends in '-' + the memoryId returned by CreateMemory). Exactly one such grant exists for the memory.
Emulator: ListGrants on the key reports a grant for 'bedrock-agentcore.<region>.amazonaws.com', but no grant whose Name ends in '-<memoryId>', so the memory's grant cannot be identified: 0 grant(s) matched while the grantee principal itself was present.
Why: the grant name is how an operator or an auditing client attributes a grant on a shared key to the resource that holds it, and how a retirement/cleanup flow finds the grant belonging to one memory among many on the same key; with an unnamed (or differently named) grant, the key's grants cannot be mapped back to memories and a per-memory retire cannot be targeted.
Fix: the grant creation in the CreateMemory handler's KMS integration — the CreateGrant it issues must carry a Name ending in the new memory's id (and keep the Regional service principal as both grantee and retiring principal with Decrypt/GenerateDataKey).
Traces: bedrock-agentcore__bedrock-agentcore-control__kms.customer-key-memory-events-grouped-by-session.

## Evidence
Cause 1 — AssertionError: "CreateMemory under the signing key gave 'ValidationException': 'Only symmetric KMS keys are supported'" and AssertionError: "CreateMemory under the disabled key gave 'ValidationException': 'The specified KMS key is in an invalid state'"; both checks expected ('ValidationException', 'Validation failed during CreateMemory: Provided encryption key <the request's encryptionKeyArn> is missing required kms:CreateGrant permission.'). The surrounding assertions pass — the refused create leaves no memory listed and no grant on the key — so only the message diverges.

Cause 2 — AssertionError: "0 grant(s) on the key name the memory and the Regional service principal; grantees seen: ['bedrock-agentcore.us-west-2.amazonaws.com']". The grantee principal in that list is the expected Regional principal, so the grant exists; the filter that found nothing requires Name.endswith('-' + memoryId). Everything before it passed: the memory settles ACTIVE, reports its own encryptionKeyArn, and its events group by session (named and generated sessionIds, ListSessions, ListEvents, GetEvent). The region and memory id in the quoted line are that run's values; the requirement is the name/memoryId relationship.

## Steps to Reproduce
Cause 1 (asymmetric): kms:CreateKey with KeySpec=ECC_NIST_P256, KeyUsage=SIGN_VERIFY, then CreateMemory(name=<name>, eventExpiryDuration=7, encryptionKeyArn=<that key's ARN>). Expect ValidationException with message 'Validation failed during CreateMemory: Provided encryption key <arn> is missing required kms:CreateGrant permission.'; observe 'Only symmetric KMS keys are supported'. Then ListMemories (no memory must be left) and kms:ListGrants (no grant must be left) — both already hold.
Cause 1 (disabled): kms:CreateKey (default symmetric), kms:DisableKey, wait for DescribeKey KeyState=Disabled, then the same CreateMemory. Expect the identical message; observe 'The specified KMS key is in an invalid state'. kms:EnableKey and retry — the create must then succeed (it does) and GetMemory must report the key.

Cause 2: kms:CreateKey (default symmetric), CreateMemory with it as encryptionKeyArn, poll GetMemory until ACTIVE, then kms:ListGrants on the key. Expect exactly one grant whose Name ends with '-' + the memoryId, with GranteePrincipal and RetiringPrincipal 'bedrock-agentcore.<region>.amazonaws.com' and Operations ⊇ {Decrypt, GenerateDataKey}; observe a grant for that principal but none whose Name ends with the memory id.
