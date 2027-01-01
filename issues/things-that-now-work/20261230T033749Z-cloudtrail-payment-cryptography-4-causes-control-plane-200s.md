Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__payment-cryptography.alias-create-get-delete-audited-with-each-read-only-flag cloudtrail__payment-cryptography.import-key-with-an-unknown-wrapping-key-rejected-and-audited-with-its-error-code cloudtrail__payment-cryptography.create-alias-for-absent-key-rejected-and-recorded-with-error-code cloudtrail__payment-cryptography.import-key-denied-to-a-role-without-the-permission-audited-under-the-role-session cloudtrail__payment-cryptography.import-key-naming-an-alias-without-a-key-rejected-and-audited-with-its-error-code
Issue-Key: cloudtrail__payment-cryptography.alias-create-get-delete-audited-with-each-read-only-flag|run#17|KeyError|made["ResponseMetadata"]["RequestId"]: "CreateAlias",
Issue-Key: cloudtrail__payment-cryptography.import-key-with-an-unknown-wrapping-key-rejected-and-audited-with-its-error-code|run#9|KeyError|control_id = created["ResponseMetadata"]["RequestId"]
Issue-Key: cloudtrail__payment-cryptography.create-alias-for-absent-key-rejected-and-recorded-with-error-code|_await_both#18|AssertionError|raise AssertionError(
Issue-Key: cloudtrail__payment-cryptography.import-key-denied-to-a-role-without-the-permission-audited-under-the-role-session|run#25|AssertionError|assert got == want, f"ImportKey without the permission answered {got!r}, expected {want!r}"
Issue-Key: cloudtrail__payment-cryptography.import-key-naming-an-alias-without-a-key-rejected-and-audited-with-its-error-code|run#13|AssertionError|assert got == ("ValidationException", "KeyIdentifier or KeyArn must not be null"), (
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane
Issue-Commit: 59dcbdce74ca3b862de9cba3d5b9c0fbc9b85f52

# cloudtrail__payment-cryptography: 4 causes — control-plane 200s carry no request id, Payment Cryptography calls never reach event history, AccessDenied names a wildcard resource, and ImportKey under a keyless alias answers the wrong error class

> _Note: this issue was identified against the code base at commit `59dcbdce74ca3b862de9cba3d5b9c0fbc9b85f52`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ImportKey

## Description
Four net-new root causes behind the five failing cloudtrail__payment-cryptography checks. The open issue 20261229T112458Z-cloudtrail-payment-cryptography-every-payment-cryptography-audit-check.md filed the CreateAlias keyless-alias guard that used to block all five of these checks; that guard is gone (CreateAlias now answers 200 with {"Alias": {"AliasName": "..."}} and GetAlias reads it back), so the checks now run further and expose the four causes below. None of them is the CreateAlias guard and none is covered by that issue or by any other open issue.

Cause 1 of 4: successful Payment Cryptography control-plane responses carry no request id.
Failing checks: cloudtrail__payment-cryptography.alias-create-get-delete-audited-with-each-read-only-flag, cloudtrail__payment-cryptography.import-key-with-an-unknown-wrapping-key-rejected-and-audited-with-its-error-code.
AWS: recorded behavior only — the Smithy model binds no request-id member, but every AWS response, success or failure, carries the x-amzn-RequestId response header, which botocore surfaces as ResponseMetadata.RequestId. CloudTrail's audit record for the call carries the same value in its requestID field, which is how a caller joins its own call to its audit record.
Emulator: a 200 from CreateAlias and from CreateKey carries no x-amzn-RequestId header at all, so botocore's ResponseMetadata has no RequestId key and the checks die with KeyError: 'RequestId' when they read made["ResponseMetadata"]["RequestId"] / created["ResponseMetadata"]["RequestId"]. (Refusals in the same service do carry one — the two mismatching checks below read it successfully — so this is specific to the success path.)
Why: a client cannot correlate a successful control-plane call with its CloudTrail record or quote a request id in a support case; any SDK retry/metrics layer that logs ResponseMetadata.RequestId records nothing, and generic tooling that keys on the field raises.
Fix: the response serialization / middleware that stamps x-amzn-RequestId for the payment-cryptography control-plane crate (services/service-com-amazonaws-paymentcryptography-paymentcryptographycontrolplane) — emit the header on every response, success included, and use the same id as the one recorded in the audit record's requestID.

Cause 2 of 4: no Payment Cryptography API call reaches CloudTrail event history.
Failing check: cloudtrail__payment-cryptography.create-alias-for-absent-key-rejected-and-recorded-with-error-code.
AWS: recorded behavior only (the audit behavior is not in either service's model). Payment Cryptography is a CloudTrail-integrated service: every control-plane call, accepted or refused, is delivered to event history as a management event with eventSource "payment-cryptography.amazonaws.com", eventCategory "Management", the operation name as eventName, readOnly true for a read (GetAlias) and false for a mutation (CreateAlias, DeleteAlias, ImportKey), the caller's userIdentity, and — on a refusal — errorCode set to the refusal's error code with responseElements null.
Emulator: LookupEvents returns no CreateAlias records at all for the account after both an accepted and a refused CreateAlias; the check polled for 30 s and found "0 refused and 0 accepted CreateAlias records". Payment Cryptography never writes to the shared management-event log that CloudTrail's LookupEvents reads.
Why: anything that audits key-management activity — compliance reporting, alerting on refused key operations, joining a request id to its record — sees an empty history, and a client cannot tell a call that was never made from one that was made and refused.
Fix: the payment-cryptography control-plane service's audit leg — record each operation into the shared management-event log (the same service_common::management_events path CloudTrail's LookupEvents reads, as other audited services in this repo do), on every path out of the handler including the refusals, with eventSource payment-cryptography.amazonaws.com and the readOnly flag of the operation.

Cause 3 of 4: the ImportKey AccessDeniedException message names a wildcard key ARN instead of the resource the request named.
Failing check: cloudtrail__payment-cryptography.import-key-denied-to-a-role-without-the-permission-audited-under-the-role-session.
AWS: recorded behavior only (the denial sentence is not modeled; ImportKey models AccessDeniedException at httpError 403). The message is AWS's standard identity-policy denial: "User: <callerArn> is not authorized to perform: <action> on resource: <resource> because no identity-based policy allows the <action> action". The fixed text is "User: ", " is not authorized to perform: ", " on resource: " and " because no identity-based policy allows the " / " action"; <callerArn> is the calling session's ARN, <action> is payment-cryptography:ImportKey, and <resource> is the resource the REQUEST named — for ImportKey under a Tr31KeyBlock, the resource portion of the request's WrappingKeyIdentifier, i.e. "key/<keyId>" when the request passes arn:aws:payment-cryptography:<region>:<account>:key/<keyId>.
Emulator: the <resource> slot is filled with a wildcard ARN, "arn:aws:payment-cryptography:<region>:<account>:key/*", rather than the key the request named. Everything else in the sentence matches.
Why: a client or an operator reading the denial cannot tell WHICH key was denied — the wildcard looks like the policy's resource pattern rather than the request's subject — so a policy fix derived from the message grants the wrong scope, and denial-parsing tooling that extracts the resource gets a pattern instead of an identifier.
Fix: the authorization/denial-message construction for ImportKey in the payment-cryptography control-plane crate — render <resource> from the request's own key identifier (the resource portion of WrappingKeyIdentifier / KeyIdentifier), not from the policy's resource pattern.

Cause 4 of 4: ImportKey naming an alias that resolves to no key answers ResourceNotFoundException with an empty message instead of ValidationException.
Failing check: cloudtrail__payment-cryptography.import-key-naming-an-alias-without-a-key-rejected-and-audited-with-its-error-code.
AWS: ImportKey models both ValidationException (httpError 400) and ResourceNotFoundException (httpError 404; this service answers its not-found refusals with HTTP 400). Recorded behavior: when Tr31KeyBlock.WrappingKeyIdentifier names an alias that EXISTS but points at no key, the alias resolves and the key it resolves to is null, so the refusal is ValidationException with the message "KeyIdentifier or KeyArn must not be null" — the whole sentence is fixed text, with no value from the request in it. ResourceNotFoundException is the answer for an identifier that resolves to nothing at all (an absent key ARN), and that refusal carries an empty message with the ResourceId field naming the subject.
Emulator: the keyless alias is treated as a missing resource — ('ResourceNotFoundException', '') — so the caller gets the not-found class and no message at all where AWS states a validation failure and names the null key.
Why: the two cases are distinguished in client code — a keyless alias is a configuration mistake the caller must fix by binding the alias, while a missing key is a retry/provision path — and an empty message gives the caller nothing to act on. A client branching on ResourceNotFoundException will retry or re-provision instead of surfacing the unbound alias.
Fix: the ImportKey handler's wrapping-key resolution in the payment-cryptography control-plane crate (src/ops/import_key.rs) — when WrappingKeyIdentifier names an existing alias whose KeyArn is unset, refuse with ValidationException and the message "KeyIdentifier or KeyArn must not be null", keeping ResourceNotFoundException (empty message, ResourceId naming the subject) for an identifier that resolves to no alias and no key. The check also asserts that nothing is bound to the alias by the refused import and that the audit record redacts the wrapped key block — both become judgeable once Cause 2 is fixed.

Traces: the five failing check ids in trace_ids; Causes 1 covers two of them, Causes 2, 3 and 4 one each.

## Evidence
Replay of suite simparity-behavioral-aws-v1: cloudtrail__payment-cryptography 0/5 passed (0%), 5 failed. None marked ALREADY FILED or OWNED.

Cause 1 — [error] alias-create-get-delete-audited-with-each-read-only-flag:
  File check_cloudtrail__payment_cryptography_alias_create_get_delete_audited_with_each_read_only_flag.py, line 105, in run
    made["ResponseMetadata"]["RequestId"]: "CreateAlias",
  KeyError: 'RequestId'
  [error] import-key-with-an-unknown-wrapping-key-rejected-and-audited-with-its-error-code:
  File check_...import_key_with_an_unknown_wrapping_key_rejected_and_audited_with_its_error_code.py, line 106, in run
    control_id = created["ResponseMetadata"]["RequestId"]
  KeyError: 'RequestId'
  Expected (AWS): the 200 carries the x-amzn-RequestId header, so ResponseMetadata.RequestId is present and equals the audit record's requestID.

Cause 2 — [mismatch] create-alias-for-absent-key-rejected-and-recorded-with-error-code:
  AssertionError: within 30s event history held 0 refused and 0 accepted CreateAlias records for the alias, expected at least one of each
  Expected (AWS): two LookupEvents records with eventSource 'payment-cryptography.amazonaws.com', eventName 'CreateAlias', eventCategory 'Management', readOnly false — one with errorCode set and responseElements null for the refused call, one without errorCode for the accepted one.

Cause 3 — [mismatch] import-key-denied-to-a-role-without-the-permission-audited-under-the-role-session:
  AssertionError: ImportKey without the permission answered ('AccessDeniedException', 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: payment-cryptography:ImportKey on resource: arn:aws:payment-cryptography:<region>:<account>:key/* because no identity-based policy allows the payment-cryptography:ImportKey action'), expected ('AccessDeniedException', 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: payment-cryptography:ImportKey on resource: key/<keyId> because no identity-based policy allows the payment-cryptography:ImportKey action')
  The request passed WrappingKeyIdentifier = 'arn:aws:payment-cryptography:<region>:<account>:key/<keyId>' (check source line 21733-21735 of the report). The account, region, role, session and keyId are per-run values filling the template; the divergence is the literal 'key/*' where the request's own 'key/<keyId>' belongs.

Cause 4 — [mismatch] import-key-naming-an-alias-without-a-key-rejected-and-audited-with-its-error-code:
  AssertionError: ImportKey under a key-less alias answered ('ResourceNotFoundException', '')
  Expected (AWS): ('ValidationException', 'KeyIdentifier or KeyArn must not be null').
  Smithy (com-amazonaws-paymentcryptography-paymentcryptographycontrolplane.json): ImportKey errors include ValidationException (400) and ResourceNotFoundException (404, answered as 400 by this service); CreateAlias/GetAlias confirm KeyArn is optional on an alias, so a keyless alias is a reachable state.

## Steps to Reproduce
Setup (all against the emulator, region us-west-2):
1. `aws payment-cryptography create-alias --alias-name alias/sim2real-wrap-1` (no --key-arn) -> 200 {"Alias":{"AliasName":"alias/sim2real-wrap-1"}}.

Cause 1:
2. Inspect the raw response headers of that CreateAlias 200 (and of a CreateKey 200).
   Emulator: no x-amzn-RequestId header; botocore's ResponseMetadata has no 'RequestId' key.
   AWS: x-amzn-RequestId present on the 200, and equal to the requestID of the call's CloudTrail record.

Cause 2:
3. Call CreateAlias once successfully and once so it is refused, then `aws cloudtrail lookup-events --lookup-attributes AttributeKey=EventName,AttributeValue=CreateAlias --start-time <5 minutes ago>`.
   Emulator: Events is empty.
   AWS: both calls are listed with eventSource payment-cryptography.amazonaws.com, eventCategory Management, readOnly false, and errorCode set on the refused one with responseElements null.

Cause 3:
4. Create an IAM role whose only policy allows payment-cryptography:CreateAlias/DeleteAlias, assume it, and call ImportKey with KeyMaterial.Tr31KeyBlock.WrappingKeyIdentifier = arn:aws:payment-cryptography:us-west-2:<account>:key/<keyId>.
   Emulator message names '... on resource: arn:aws:payment-cryptography:us-west-2:<account>:key/* ...'.
   AWS message names '... on resource: key/<keyId> ...'.

Cause 4:
5. With the keyless alias from step 1, call ImportKey with KeyMaterial.Tr31KeyBlock = {WrappingKeyIdentifier: 'alias/sim2real-wrap-1', WrappedKeyBlock: 'D0144D0AB00E0000' + 'FEDCBA9876543210'*8}.
   Emulator: ResourceNotFoundException with an empty message.
   AWS: ValidationException 'KeyIdentifier or KeyArn must not be null'.
6. GetAlias on the alias must still read {"AliasName": "alias/sim2real-wrap-1"} with no KeyArn after the refusal.
7. Re-replay the five checks in trace_ids.
