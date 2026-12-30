Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__payment-cryptography.create-key-with-tags-lacking-tag-resource-permission-denied iam__payment-cryptography.request-tag-condition-deny-refuses-create-key-with-other-team-tag-denied iam__payment-cryptography.explicit-deny-on-one-alias-overrides-allow-for-delete-alias iam__payment-cryptography.role-policy-scoped-to-alias-prefix-refuses-alias-outside-prefix
Issue-Key: iam__payment-cryptography.create-key-with-tags-lacking-tag-resource-permission-denied|_refused#14|AssertionError|raise AssertionError(f"CreateKey accepted attributes it must refuse; key state {made['KeyState']!r}")
Issue-Key: iam__payment-cryptography.request-tag-condition-deny-refuses-create-key-with-other-team-tag-denied|_refused#11|AssertionError|raise AssertionError(f"CreateKey accepted attributes it must refuse; key state {made['KeyState']!r}")
Issue-Key: iam__payment-cryptography|CreateAlias|ValidationException
Issue-Finder-Service: com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane
Issue-Commit: f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6

# iam__payment-cryptography: CreateKey accepts an impossible KeyAlgorithm/KeyUsage pair, and CreateAlias refuses a keyless alias

> _Note: this issue was identified against the code base at commit `f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateKey

## Description
Two distinct root causes, grounded in the four failing checks under this service. Both must be closed before this issue is submitted.

--- Cause 1 of 2: CreateKey accepts KeyAttributes AWS refuses, creating a key instead of a ValidationException ---
AWS: Smithy CreateKey takes @required `KeyAttributes` and @required `Exportable`, returns `Key`, and refuses an attribute combination the service cannot realise with ValidationException(400). An HMAC algorithm cannot back a TDES card-verification key, so KeyAttributes {KeyUsage: TR31_C0_CARD_VERIFICATION_KEY, KeyClass: SYMMETRIC_KEY, KeyAlgorithm: HMAC_SHA256, KeyModesOfUse: {Generate: true, Verify: true}} is always rejected with message `KeyAlgorithm <KeyAlgorithm> is not valid for the KeyUsage <KeyUsage>.` — fixed text `KeyAlgorithm `, ` is not valid for the KeyUsage `, `.`, with both values taken from the request's KeyAttributes (HMAC_SHA256 and TR31_C0_CARD_VERIFICATION_KEY here). No key is created and no quota or tag is consumed.
Emulator: accepts the request, creates the key and returns `Key` with `KeyState: CREATE_COMPLETE`.
Why: a client that relies on CreateKey rejecting an unusable attribute set gets a key back that cannot perform the cryptographic operation its KeyUsage declares, and only discovers it on the data plane. It also makes the two IAM checks here unable to observe their real subject: both deliberately use an always-refused attribute set so that a request which passes IAM is still refused by attribute validation, which is how they separate an authorization refusal (AccessDeniedException naming payment-cryptography:TagResource, or an explicit Deny on a request-tag condition) from a service-side refusal. With the key created instead, the IAM decision cannot be told apart from the attribute decision at all.
Fix: the KeyAttributes compatibility validation in the CreateKey handler of the payment-cryptography control-plane crate (src/ops/create_key.rs) — reject an algorithm/usage pair the service does not support before any state is written, with ValidationException and the message above built from the request's own KeyAlgorithm and KeyUsage.
Traces: iam__payment-cryptography.create-key-with-tags-lacking-tag-resource-permission-denied, iam__payment-cryptography.request-tag-condition-deny-refuses-create-key-with-other-team-tag-denied.

--- Cause 2 of 2: CreateAlias refuses a request that carries no KeyArn ---
AWS: Smithy CreateAliasInput — only `AliasName` (len 7..256, pattern ^alias/[a-zA-Z0-9/_-]+$) is @required; `KeyArn` is optional. AWS answers HTTP 200 with `{"Alias": {"AliasName": "<name>"}}` and no KeyArn.
Emulator: HTTP 400 `ValidationException` with message `KeyArn is required: an alias cannot be created without a key`, from the guard at src/ops/create_alias.rs:209-220 that reads the doc sentence "You can't create an alias without a key" as an input constraint the model does not state.
Why: the 400 on a request AWS accepts blocks both alias-authorization checks before they can observe anything. Neither the AccessDeniedException wording for a DeleteAlias blocked by an explicit Deny, nor the refusal of a CreateAlias outside a role policy's alias-name prefix, nor the fact that a refused CreateAlias leaves the name unused (GetAlias → ResourceNotFoundException), is exercised.
Fix: the CreateAlias handler's validation (src/ops/create_alias.rs) — accept a keyless CreateAlias and store the alias unbound. Same root cause as Cause 1 of the issue filed under service `payment-cryptography`; this issue records the IAM checks it blocks, which that one does not carry.
Traces: iam__payment-cryptography.explicit-deny-on-one-alias-overrides-allow-for-delete-alias, iam__payment-cryptography.role-policy-scoped-to-alias-prefix-refuses-alias-outside-prefix.

## Evidence
Replay of suite simparity-behavioral-aws-v1: iam__payment-cryptography 0/4 passed (0%), 4 failed.

Cause 1 (2 mismatches) — `AssertionError: CreateKey accepted attributes it must refuse; key state 'CREATE_COMPLETE'`, raised from `_refused(...)` in both checks.
Request: CreateKey KeyAttributes {"KeyUsage": "TR31_C0_CARD_VERIFICATION_KEY", "KeyClass": "SYMMETRIC_KEY", "KeyAlgorithm": "HMAC_SHA256", "KeyModesOfUse": {"Generate": true, "Verify": true}}, Exportable: true.
Expected (AWS): HTTP 400, Code `ValidationException`, Message `KeyAlgorithm HMAC_SHA256 is not valid for the KeyUsage TR31_C0_CARD_VERIFICATION_KEY.` (the two values come from the request's KeyAttributes).
Actual (emulator): HTTP 200, Key returned with KeyState `CREATE_COMPLETE`.

Cause 2 (2 errors) — `botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the CreateAlias operation: KeyArn is required: an alias cannot be created without a key`.
Expected (AWS): HTTP 200 and `{"Alias": {"AliasName": "alias/<name>"}}`. Smithy marks CreateAliasInput.KeyArn optional. Emulator source: src/ops/create_alias.rs:213-220 returns the ValidationException whenever `input.key_arn` is None.

## Steps to Reproduce
Cause 1: against the emulator run
`aws payment-cryptography create-key --exportable --key-attributes '{"KeyUsage":"TR31_C0_CARD_VERIFICATION_KEY","KeyClass":"SYMMETRIC_KEY","KeyAlgorithm":"HMAC_SHA256","KeyModesOfUse":{"Generate":true,"Verify":true}}'`
Emulator: 200 with KeyState CREATE_COMPLETE. AWS: 400 ValidationException 'KeyAlgorithm HMAC_SHA256 is not valid for the KeyUsage TR31_C0_CARD_VERIFICATION_KEY.'
Repeat with Tags from a role holding only payment-cryptography:CreateKey: AWS refuses first with AccessDeniedException naming payment-cryptography:TagResource, and refuses the untagged form with the ValidationException above.

Cause 2: `aws payment-cryptography create-alias --alias-name alias/sim2real-iam-1` with no --key-arn.
Emulator: 400 ValidationException 'KeyArn is required: an alias cannot be created without a key'. AWS: 200, {"Alias":{"AliasName":"alias/sim2real-iam-1"}}.

After both fixes, re-replay the four checks in trace_ids so the AccessDeniedException wording and the alias-prefix scoping are judged for the first time.
