Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connecthealth__kms.create-domain-pending-deletion-key-rejected connecthealth__kms.create-domain-sign-verify-key-rejected connecthealth__kms.create-domain-with-key-alias-arn-rejected
Issue-Key: connecthealth__kms.create-domain-pending-deletion-key-rejected|_rejection#14|AssertionError|raise AssertionError(f"expected a refusal, the call returned {got!r}")
Issue-Key: connecthealth__kms.create-domain-sign-verify-key-rejected|_denied#10|AssertionError|raise AssertionError(f"the call was expected to fail and returned {response!r}")
Issue-Key: connecthealth__kms.create-domain-with-key-alias-arn-rejected|run#14|AssertionError|assert message == "Request validation failed", f"refusal message {message!r}"
Issue-Finder-Service: com.amazonaws.connecthealth#ConnectHealth
Issue-Trace-Services: com.amazonaws.connecthealth#ConnectHealth com.amazonaws.kms#TrentService
Issue-Commit: 211a6fe179b06df9efcc60435564116012632338

# connecthealth CreateDomain: 3 net-new causes — a KMS key that is pending deletion or disabled is accepted, a SIGN_VERIFY key is accepted, and the alias-ARN refusal echoes the value instead of 'Request validation failed'

> _Note: this issue was identified against the code base at commit `211a6fe179b06df9efcc60435564116012632338`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
Three independent root causes in how CreateDomain validates the customer managed key it is handed. Each is a separate defect and EACH must be closed before this issue is submitted.

Cause 1 of 3: CreateDomain accepts a KMS key that is not usable — one that is PendingDeletion, and one that is Disabled after CancelKeyDeletion — and creates an ACTIVE domain under it.
AWS: Smithy: CreateDomain input kmsKeyArn -> KmsKeyArn, pattern ^arn:aws:kms:[a-z0-9-]+:[0-9]{12}:key/[a-f0-9-]+$; the model declares no key-state rule, so this is recorded behavior only. Recorded: the request is refused with HTTP 400, error code ValidationException and the message "KMS key '<keyArn>' is not enabled" — fixed text "KMS key '" and "' is not enabled", the one variable part being the key ARN taken from the request's kmsKeyArn. No domain is created (ListDomains shows none under that name). The same key, once EnableKey leaves it Enabled, makes the identical request succeed.
Emulator: answers HTTP 201 with a created domain (status ACTIVE, encryptionContext {encryptionType: CUSTOMER_MANAGED_KEY, kmsKeyArn: <the unusable key>}) for both the PendingDeletion key and the Disabled key — the key's state is never read.
Why: a domain is durably created on a key that cannot wrap a data key, so every later encrypt/decrypt of that domain's data would fail in production while the emulator reports a healthy domain; a client that depends on the synchronous refusal to drive key-state remediation never sees it, and the refusal-then-enable-then-succeed sequence real callers implement cannot be exercised.
Fix: CreateDomain's validation (services/service-com-amazonaws-connecthealth-connecthealth/src/ops/create_domain.rs) must resolve the named kmsKeyArn against KMS and refuse any key whose state is not Enabled with the modelled ValidationException and that fixed sentence, before any domain is persisted.
Traces: connecthealth__kms.create-domain-pending-deletion-key-rejected.

Cause 2 of 3: CreateDomain accepts an enabled ASYMMETRIC SIGN_VERIFY key, which cannot encrypt.
AWS: recorded behavior only (the model states only the key-ARN pattern above). A key whose KeyUsage is SIGN_VERIFY is refused with HTTP 400 ValidationException and the message "KMS key '<keyArn>' does not support ENCRYPT_DECRYPT operations" — fixed text "KMS key '" and "' does not support ENCRYPT_DECRYPT operations", the variable part being the key ARN from the request. No domain is created; the identical request with a symmetric ENCRYPT_DECRYPT key creates one naming that key.
Emulator: answers HTTP 201 and creates an ACTIVE domain whose encryptionContext names the signing key.
Why: same class as cause 1 and strictly worse — the key can never be used for data-key generation, so a client is told its PHI-bearing domain is encrypted under a key that cannot encrypt. It is a distinct cause: it is the key's USAGE, not its state, so a key-state check alone leaves it diverging.
Fix: the same validation seam in create_domain.rs must also read the key's KeyUsage/KeySpec and refuse anything other than a symmetric ENCRYPT_DECRYPT key with that fixed sentence.
Traces: connecthealth__kms.create-domain-sign-verify-key-rejected.

Cause 3 of 3: the refusal of a key ALIAS ARN carries the framework's per-member, value-echoing constraint clause instead of this service's fixed body-refusal sentence.
AWS: Smithy: CreateDomain input kmsKeyArn pattern ^arn:aws:kms:[a-z0-9-]+:[0-9]{12}:key/[a-f0-9-]+$ — an alias ARN (arn:aws:kms:<region>:<account>:alias/<name>) is outside that pattern. Recorded: the request is refused HTTP 400 ValidationException with the one fixed sentence "Request validation failed" — no variable parts; it names neither the member nor the submitted value. No domain appears for the refused name, while the same key's KEY ARN creates one whose encryptionContext names it.
Emulator: answers the right code but the wrong text: "1 validation error detected: Value 'arn:aws:kms:<region>:<account>:alias/<alias>' at 'kmsKeyArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws:kms:[a-z0-9-]+:[0-9]{12}:key/[a-f0-9-]+$" — it echoes the caller's value, names the body member and prints the pattern with the model's ^ and $ anchors.
Why: a client or test keyed to the documented refusal text does not match, and the emulator discloses a request value in a response body where the service deliberately does not. The error code is correct, so code branching on the code is unaffected.
Fix: the control-plane body-refusal wording for CreateDomain — the same collapse to crate::service::error_detail::REQUEST_VALIDATION_FAILED_MESSAGE that the runtime host's body_refusal already applies — must cover CreateDomain's body members instead of letting the framework's per-member clause out.
Traces: connecthealth__kms.create-domain-with-key-alias-arn-rejected.

Related open issues, none of which covers the above: 20261114T103624Z-connecthealth-3-net-new-causes-in-startpatientinsightsjob-clienttoken.md, 20261127T230030Z-connecthealth-3-net-new-causes-the-scribe-streaming.md, 20261130T123332Z-connecthealth-deletedomain-a-never-allocated-domainid-is-refused.md. The resolved issue 20261217T113858Z-connecthealth-8-net-new-causes-refusals-of-invalid.md fixed the equivalent body-refusal wording for the DATASET plane (its Cause 5); CreateDomain is a different handler and still emits the echoing clause.

Note on service attribution: the suite lists these checks under the cross-service heading `connecthealth__kms`; the defects are all in the connecthealth CreateDomain path (both connecthealth and kms are bootstrapped).

## Evidence
Behavioral replay of the connecthealth__kms group (0/3 passed).

Cause 1 — connecthealth__kms.create-domain-pending-deletion-key-rejected:
  Expected: ClientError ("ValidationException", "KMS key '<keyArn>' is not enabled") for the PendingDeletion key, and again after CancelKeyDeletion while it reads Disabled.
  Actual: AssertionError: expected a refusal, the call returned {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'domainId': '<domainId>', 'arn': 'arn:aws:health-agent:<region>:<account>:domain/<domainId>', 'name': '<name>', 'kmsKeyArn': '<keyArn>', 'encryptionContext': {'encryptionType': 'CUSTOMER_MANAGED_KEY', 'kmsKeyArn': '<keyArn>'}, 'status': 'ACTIVE', 'createdAt': <ts>}

Cause 2 — connecthealth__kms.create-domain-sign-verify-key-rejected (key created with KeySpec=ECC_NIST_P256, KeyUsage=SIGN_VERIFY, DescribeKey confirming Enabled/SIGN_VERIFY):
  Expected: ("ValidationException", "KMS key '<signingKeyArn>' does not support ENCRYPT_DECRYPT operations").
  Actual: AssertionError: the call was expected to fail and returned {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'domainId': '<domainId>', ..., 'encryptionContext': {'encryptionType': 'CUSTOMER_MANAGED_KEY', 'kmsKeyArn': '<signingKeyArn>'}, 'status': 'ACTIVE', ...}

Cause 3 — connecthealth__kms.create-domain-with-key-alias-arn-rejected:
  Expected code "ValidationException", message "Request validation failed".
  Actual code "ValidationException", message "1 validation error detected: Value 'arn:aws:kms:<region>:<account>:alias/<alias>' at 'kmsKeyArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws:kms:[a-z0-9-]+:[0-9]{12}:key/[a-f0-9-]+$"

(key ARNs, aliases, domain ids, names and timestamps are per-run values; only the fixed text and the request-derived variable parts are the requirement.)

## Steps to Reproduce
Cause 1: kms CreateKey; ScheduleKeyDeletion(PendingWindowInDays=7); wait for KeyState PendingDeletion; call connecthealth CreateDomain(name=..., kmsKeyArn=<that key ARN>). Observe HTTP 201 and an ACTIVE domain; expect 400 ValidationException "KMS key '<arn>' is not enabled" and no domain in ListDomains. Then CancelKeyDeletion, wait for Disabled, repeat — same expectation. Then EnableKey and repeat: the create must succeed and GetDomain must report encryptionContext {CUSTOMER_MANAGED_KEY, that key}.
Cause 2: kms CreateKey(KeySpec=ECC_NIST_P256, KeyUsage=SIGN_VERIFY); confirm DescribeKey reads Enabled/SIGN_VERIFY; CreateDomain with that key ARN. Observe HTTP 201; expect 400 ValidationException "KMS key '<arn>' does not support ENCRYPT_DECRYPT operations" and no domain. A symmetric key must still create one.
Cause 3: kms CreateKey, CreateAlias(AliasName='alias/<x>', TargetKeyId=<key>); CreateDomain(kmsKeyArn='arn:aws:kms:<region>:<account>:alias/<x>'). Observe the echoing per-member clause; expect exactly "Request validation failed".
