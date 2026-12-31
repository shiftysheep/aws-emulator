Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__kms.sep-kms-key-scope-key-policy-deny-beats-identity-allow-on-that-key-only-denied
Issue-Key: iam__kms.sep-kms-key-scope-key-policy-deny-beats-identity-allow-on-that-key-only-denied|run#29|AssertionError|assert refused == expected, (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.kms#TrentService
Issue-Commit: 9efc11dd27ae64b049d24029239f7e728b765944

# KMS: the explicit-deny AccessDeniedException message ends in a full stop AWS does not send

> _Note: this issue was identified against the code base at commit `9efc11dd27ae64b049d24029239f7e728b765944`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Decrypt

## Description
Cause 1 of 1 — the AccessDeniedException a key-policy Deny produces carries a trailing period.
AWS: Smithy: Decrypt declares AccessDeniedException (code AccessDeniedException, HTTP 400). Recorded behavior: when a key policy explicitly denies kms:Decrypt to a principal that an identity policy allows, KMS refuses with AccessDeniedException whose message is "User: <principal ARN> is not authorized to perform: <action> on resource: <key ARN> with an explicit deny in a resource-based policy" — fixed text apart from the principal ARN, the action and the key ARN, which come from the request and the emulator's state, and with NO terminating full stop. (A period appears only where the sentence continues into the published authorization-details clause; it is not part of the bare sentence.)
Emulator: emits the same sentence with a terminating '.' — "... with an explicit deny in a resource-based policy." The stop is written unconditionally by fn explicit_deny_message in services/service-com-amazonaws-kms-trentservice/src/state/authorization.rs (the format string ends "with an explicit deny in {document}."), so every explicit-deny refusal of this service — key policy, identity policy and session policy alike — carries it.
Why: a client or test that matches the denial message exactly (the documented AWS wording is the contract for these refusals) fails against the emulator, and log/alert rules keyed on the sentence do not match. Everything else in the recorded scenario is right: the Deny does beat the identity Allow on that key only, key B still decrypts and Encrypt under key A still works, so the single difference is the punctuation of a requirement-bearing message.
Fix: the KMS crate's denial-message builder (explicit_deny_message in src/state/authorization.rs) — do not terminate the sentence with a full stop; add the stop only where a following clause requires it, so the bare message matches AWS.
Note: the open issue 20261229T143122Z-iam-kms-kms-accessdeniedexception-messages-omit-the-per-request-authorization.md covers a DIFFERENT cause of these messages (the missing per-request authorization-details trailer) and does not carry this check's replay key; this trailing-stop defect is net-new.
Traces: check iam__kms.sep-kms-key-scope-key-policy-deny-beats-identity-allow-on-that-key-only-denied.

## Evidence
Expected (AWS): ('AccessDeniedException', 'User: arn:aws:iam::<account>:user/<user> is not authorized to perform: kms:Decrypt on resource: arn:aws:kms:<region>:<account>:key/<key-id> with an explicit deny in a resource-based policy')
Actual (emulator): ('AccessDeniedException', 'User: arn:aws:iam::<account>:user/<user> is not authorized to perform: kms:Decrypt on resource: arn:aws:kms:<region>:<account>:key/<key-id> with an explicit deny in a resource-based policy.')
The only difference is the terminating '.'. Fixed text: "User: … is not authorized to perform: … on resource: … with an explicit deny in a resource-based policy"; variable parts: the principal ARN, the action name and the key ARN (from the request and state). Source of the stop: services/service-com-amazonaws-kms-trentservice/src/state/authorization.rs, fn explicit_deny_message.

## Steps to Reproduce
Replay iam__kms.sep-kms-key-scope-key-policy-deny-beats-identity-allow-on-that-key-only-denied: create an IAM user, create key A with a key policy that allows the account root and explicitly denies kms:Decrypt to that user's ARN, create key B without the Deny, attach an inline user policy allowing kms:Encrypt and kms:Decrypt on both keys, mint an access key for the user, Encrypt under key A, then Decrypt under key A signed as that user and compare Error.Message with AWS's sentence.
