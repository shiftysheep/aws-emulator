Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: payment-cryptography.data-plane-calls-through-keyless-alias-rejected payment-cryptography.deleted-alias-unusable-on-data-plane
Issue-Key: payment-cryptography.data-plane-calls-through-keyless-alias-rejected|run#13|AssertionError|assert enc == ("ValidationException", text, {"message": text}), (
Issue-Key: payment-cryptography.deleted-alias-unusable-on-data-plane|run#8|AssertionError|assert before == ("ValidationException", text, {"message": text}), (
Issue-Finder-Service: com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane
Issue-Trace-Services: com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane com.amazonaws.paymentcryptographydata#PaymentCryptographyDataPlane
Issue-Commit: 87f82773b636815e4edb200cee43915ec655df1d

# payment-cryptography data plane: a request through an EXISTING keyless alias is refused as not found instead of ValidationException

> _Note: this issue was identified against the code base at commit `87f82773b636815e4edb200cee43915ec655df1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
EncryptData

## Description
One root cause, grounded in 2 failing behavioral checks. (Both checks are listed in the Issue-Trace-Ids of the open issue 20261229T112458Z-payment-cryptography-eight-control-plane-divergences-createalias-refuses.md, but its Cause 1 — CreateAlias refusing a keyless alias — no longer reproduces: CreateAlias/GetAlias of a keyless alias now answer as AWS does, and the checks now fail one step later, on the data plane. That cause's replay key does not cover this divergence, hence this issue.)

--- Cause 1 of 1: the data plane does not distinguish an alias that EXISTS but is bound to no key from a name that was never created ---

AWS: Smithy (data plane model com-amazonaws-paymentcryptographydata-paymentcryptographydataplane.json) — EncryptData.KeyIdentifier and GenerateMac.KeyIdentifier target KeyArnOrKeyAliasType (len 7..322) whose pattern admits both the key/alias ARN forms and the bare `alias/<name>` form; both operations model ResourceNotFoundException (404) AND ValidationException (400, httpError defaulted). Recorded behavior: AWS separates the two cases. A `alias/<name>` that was never created is refused with ResourceNotFoundException, empty Message, and the top-level member `ResourceId` set to the ACCOUNT-QUALIFIED name `<account-id>/alias/<name>`. An alias that exists in the account but carries no KeyArn resolves — the name is found — and the call is instead refused with HTTP 400 ValidationException whose Message is `Invalid request for operation <OperationName>` (fixed text `Invalid request for operation ` plus the operation the request addressed: `EncryptData`, `GenerateMac`), serialized both as `Error.Message` and as the top-level `message` member. This holds for the bare `alias/<name>` identifier and for the alias ARN form `arn:aws:payment-cryptography:<region>:<account>:alias/<name>` alike. After DeleteAlias the name reverts to the not-found case (ResourceNotFoundException, ResourceId `<account-id>/alias/<name>`), so the two codes are how a caller tells "alias is unbound" from "alias is gone".

Emulator: for an alias that exists with no key bound, EncryptData (and, by the same path, GenerateMac) answers the not-found refusal: code `ResourceNotFoundException`, empty message, `ResourceId` = `<account-id>/alias/<name>` — identical to the response it correctly gives for a name that was never created. The resolution path is the data-plane crate's shared-store read: `with_key` treats a miss from the control plane's `key_store::key(identifier)` as absent and returns `KeyRefusal::NotFound(missing_resource(identifier))`, and an alias row with no KeyArn is such a miss. No ValidationException branch for a resolvable-but-unbound alias exists.

Why: a client cannot tell an alias it created and has not yet pointed at a key (a normal step of the create-alias → UpdateAlias bind flow) from an alias that does not exist, so it retries or re-creates a name that is already taken instead of binding it; it also receives HTTP 404 where AWS sends 400, which botocore/retry layers classify differently, and the lifecycle assertion that a DELETED alias changes its data-plane refusal can never be observed because the live keyless alias already answers with the deleted-alias refusal.

Fix: the data-plane key resolution and its refusal mapping — `with_key`/`resolve_key` in services/service-com-amazonaws-paymentcryptographydata-paymentcryptographydataplane/src/state.rs (the `keys.key(identifier)` miss at the `KeyRefusal::NotFound` return) must consult the control plane's ALIAS registry before declaring the identifier absent: when the identifier is an alias (bare or ARN form) that the registry holds with no KeyArn, refuse with the ValidationException variant worded `Invalid request for operation <OperationName>`, which requires the resolver to be told (or each handler to supply) the addressed operation's name; a name absent from the alias registry keeps today's ResourceNotFoundException with the account-qualified ResourceId.

Traces: payment-cryptography.data-plane-calls-through-keyless-alias-rejected, payment-cryptography.deleted-alias-unusable-on-data-plane.

## Evidence
Replay of suite simparity-behavioral-aws-v1 (payment-cryptography 29/46 passed, 17 failed).

[mismatch] payment-cryptography.data-plane-calls-through-keyless-alias-rejected:
  AssertionError: EncryptData via the keyless alias 'alias/sim2real-pcdp-<suffix>' was refused with ('ResourceNotFoundException', '', {'ResourceId': '<account-id>/alias/sim2real-pcdp-<suffix>'})
  Expected (AWS): ('ValidationException', 'Invalid request for operation EncryptData', {'message': 'Invalid request for operation EncryptData'}) — and for GenerateMac through the same alias, 'Invalid request for operation GenerateMac'.
  The same check's earlier assertion PASSED: a name that was never created is correctly refused ('ResourceNotFoundException', '', {'ResourceId': '<account-id>/alias/<name>-absent'}), and CreateAlias/GetAlias of the keyless alias both answered {'AliasName': 'alias/...'} as AWS does. Only the existing-but-unbound case is wrong, which is what shows the two cases are collapsed.

[mismatch] payment-cryptography.deleted-alias-unusable-on-data-plane:
  AssertionError: EncryptData via the live keyless alias was refused with ('ResourceNotFoundException', '', {'ResourceId': '<account-id>/alias/sim2real-pcdl-<suffix>'})
  Expected (AWS): ('ValidationException', 'Invalid request for operation EncryptData', {'message': 'Invalid request for operation EncryptData'}) while the alias exists, and only AFTER DeleteAlias the ResourceNotFoundException with ResourceId '<account-id>/alias/<name>'.

In the quoted messages the fixed text is `Invalid request for operation ` and the operation name; the alias name, account id and name suffix are per-run request/state values, not part of the requirement. The HTTP status (400 vs the emulator's 404), the error code and that message text are the requirement.

Smithy: EncryptData POST /keys/{KeyIdentifier}/encrypt, errors AccessDeniedException(403) InternalServerException(500) ResourceNotFoundException(404) ThrottlingException(429) ValidationException(400, defaulted); GenerateMac POST /mac/generate with the same error set. KeyIdentifier target KeyArnOrKeyAliasType pattern `^arn:aws:payment-cryptography:[a-z]{2}-[a-z]{1,16}-[0-9]+:[0-9]{12}:(key/[0-9a-zA-Z]{16,64}|alias/[a-zA-Z0-9/_-]+)$|^alias/[a-zA-Z0-9/_-]+$`.

## Steps to Reproduce
Against the emulator's payment-cryptography control-plane and data-plane endpoints:
1. `aws payment-cryptography create-alias --alias-name alias/sim2real-keyless` (no --key-arn) -> 200 {"Alias":{"AliasName":"alias/sim2real-keyless"}}.
2. `aws payment-cryptography get-alias --alias-name alias/sim2real-keyless` -> 200 {"Alias":{"AliasName":"alias/sim2real-keyless"}} (the alias exists and carries no key).
3. `aws payment-cryptography-data encrypt-data --key-identifier alias/sim2real-keyless --plain-text 00112233445566778899AABBCCDDEEFF --encryption-attributes '{"Symmetric":{"Mode":"ECB"}}'`
   Emulator: 404 ResourceNotFoundException, empty Message, ResourceId `<account-id>/alias/sim2real-keyless`.
   AWS: 400 ValidationException, Message `Invalid request for operation EncryptData` (also as top-level `message`).
4. Repeat step 3 with the alias ARN form `arn:aws:payment-cryptography:<region>:<account>:alias/sim2real-keyless` — same expected ValidationException.
5. `aws payment-cryptography-data generate-mac --key-identifier alias/sim2real-keyless --message-data 00112233445566778899AABBCCDDEEFF --generation-attributes '{"Algorithm":"CMAC"}'` -> AWS: 400 ValidationException `Invalid request for operation GenerateMac`.
6. `aws payment-cryptography delete-alias --alias-name alias/sim2real-keyless`, then repeat step 3: only NOW must the answer be ResourceNotFoundException with ResourceId `<account-id>/alias/sim2real-keyless`. The emulator gives the identical answer before and after the delete.
7. Control: `aws payment-cryptography-data encrypt-data --key-identifier alias/never-created-name ...` -> ResourceNotFoundException with the account-qualified ResourceId (already correct; must stay).
