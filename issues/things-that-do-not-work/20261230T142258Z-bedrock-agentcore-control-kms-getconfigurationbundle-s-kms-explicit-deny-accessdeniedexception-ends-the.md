Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control__kms.list-configuration-bundles-keeps-bundle-while-key-denies-caller-get-rejected
Issue-Key: bedrock-agentcore-control__kms.list-configuration-bundles-keeps-bundle-while-key-denies-caller-get-rejected|run#22|AssertionError|assert (code, stated) == expected, (
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.kms#TrentService
Issue-Commit: fafbb986658609baf3362f3425358b05882afecc

# GetConfigurationBundle's KMS explicit-deny AccessDeniedException ends the relayed KMS reason with a period AWS does not write

> _Note: this issue was identified against the code base at commit `fafbb986658609baf3362f3425358b05882afecc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConfigurationBundle

## Description
Cause 1 of 1: when the configuration bundle's customer managed key denies the caller kms:Decrypt, GetConfigurationBundle relays KMS's reason sentence with a trailing '.' appended, so the message AWS serves and the message the emulator serves differ in their fixed text.

AWS: Smithy (bedrock-agentcore-control) GetConfigurationBundle models AccessDeniedException (errorKind client, httpError 403); its output member kmsKeyArn marks the bundle as components stored under a customer key, so the read must unwrap them through KMS. Recorded behavior only for the message: with the key policy denying the caller kms:Decrypt for that bundle's encryption context (kms:EncryptionContext:aws:bedrock-agentcore:configurationBundleArn), the read is refused AccessDeniedException whose message is KMS's reason relayed verbatim and then the SDK transport trailer the service's own KMS call produces. The reason is fixed text — 'The caller does not have permission to use the KMS key: <key ARN>. User: <caller principal ARN> is not authorized to perform: kms:Decrypt on resource: <key ARN> with an explicit deny in a resource-based policy' — with only <key ARN> (the bundle's kmsKeyArn, from state) and <caller principal ARN> (the calling identity) substituted; it is NOT terminated by a period, because what follows it in AWS is the ' (Service: Kms, Status Code: ..., Request ID: ...)' trailer, whose per-call ids and attempt counts are not part of the requirement and are graded away.

Emulator: the correct code AccessDeniedException, and the correct reason up to its last word, but the message ends '... with an explicit deny in a resource-based policy.' — an extra terminal '.' that AWS does not write at that position. After the trailer is stripped, the served text is '...resource-based policy.' against AWS's '...resource-based policy'.

Why: a client that matches this refusal by exact message (or by suffix, which is how the documented reason is keyed) to decide the blocker is the bundle's key policy rather than a missing bundle or a bad request never matches, so it takes the wrong branch — and an operator comparing the emulator's refusal with AWS's sees a sentence AWS never emits. The remainder of the scenario (the bundle still being listed by ListConfigurationBundles while the deny stands, and the read succeeding again once the deny is lifted) is never graded, because the check stops at this message.

Fix: the GetConfigurationBundle handler's KMS-authorization error mapping — the place where the KMS reason is relayed into AccessDeniedException's message must not append punctuation to the relayed reason (and must leave the ' (Service: Kms, ...)' trailer as the only thing following it).

Traces: bedrock-agentcore-control__kms.list-configuration-bundles-keeps-bundle-while-key-denies-caller-get-rejected. Related but NOT covering this: open issue 20261227T101851Z-bedrock-agentcore-control-kms-6-net-new-causes.md (its Cause 5 is about policy-engine reads relaying the raw KMS sentence where AWS words its own; here the relay itself is correct and only the terminal punctuation diverges) and 20261223T002948Z-bedrock-agentcore-control-kms-bedrock-agentcore-control-getconfigurationbundleversion-serves-an-earlier-version.md (GetConfigurationBundleVersion serving fenced components).

## Evidence
Replay output for bedrock-agentcore-control__kms.list-configuration-bundles-keeps-bundle-while-key-denies-caller-get-rejected (check_...py line 138, AssertionError):

  the denied get answered ('AccessDeniedException', 'The caller does not have permission to use the KMS key: <key>. User: <caller> is not authorized to perform: kms:Decrypt on resource: <key> with an explicit deny in a resource-based policy.'),
  expected ('AccessDeniedException', 'The caller does not have permission to use the KMS key: <key>. User: <caller> is not authorized to perform: kms:Decrypt on resource: <key> with an explicit deny in a resource-based policy')

(<key> and <caller> are the harness's placeholders for the bundle's key ARN and the calling principal; the check grades the message only up to the ' (Service: ' trailer, so request ids, status codes and attempt counts are excluded.)

Fixed text vs values: everything in the reason is fixed text except <key ARN> (taken from the bundle's kmsKeyArn in state / the request's key) and <caller principal ARN> (taken from the calling identity). The diverging token is the fixed text itself: the terminal '.' after 'resource-based policy', present in the emulator and absent in AWS. HTTP status (403) and error code (AccessDeniedException) match.

## Steps to Reproduce
1. kms:CreateKey a SYMMETRIC_DEFAULT / ENCRYPT_DECRYPT key with a policy allowing the account root kms:*.
2. bedrock-agentcore-control CreateConfigurationBundle with components and kmsKeyArn = that key's ARN; note bundleId and bundleArn.
3. GetConfigurationBundle(bundleId=...) — it returns the components under that key (200).
4. kms:PutKeyPolicy on the key adding Deny kms:Decrypt for the account root with Condition StringEquals on kms:EncryptionContext:aws:bedrock-agentcore:configurationBundleArn = that bundleArn.
5. GetConfigurationBundle(bundleId=...) again until it is refused; strip the ' (Service: ...' trailer from Error.Message and compare the remaining sentence with AWS's: the emulator's ends 'with an explicit deny in a resource-based policy.' where AWS ends 'with an explicit deny in a resource-based policy'.
