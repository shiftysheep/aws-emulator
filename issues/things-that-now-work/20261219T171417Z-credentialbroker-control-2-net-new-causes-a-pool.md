Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: credentialbroker-control.pool-delete-rejected-while-it-holds-a-provider credentialbroker-control.list-tags-resource-arn-bounds-rejected
Issue-Shape-Id: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Key: credentialbroker-control.pool-delete-rejected-while-it-holds-a-provider|_refusal#33|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: credentialbroker-control.list-tags-resource-arn-bounds-rejected|run#30|AssertionError|assert got == want, f"a {_ARN_MAX + 1}-character ARN gave {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Trace-Services: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Commit: 0dee1eab9160ca8c1181a4c962f8cd733f45093a

# credentialbroker-control: 2 net-new causes — a pool holding providers is still deleted instead of refused with ConflictException, and the resourceArn length refusal interpolates the rejected ARN

> _Note: this issue was identified against the code base at commit `0dee1eab9160ca8c1181a4c962f8cd733f45093a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteCredentialProviderPool, ListTagsForResource

## Description
TWO net-new root causes in the CredentialBroker Control emulator (sdkId 'CredentialBroker Control', com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane, restJson1), grounded in the two failing behavioral checks of suite simparity-behavioral-aws-v1 that are not already owned or already filed. BOTH causes must be closed before this issue is submitted.

Note on related open issues, none of which carries these behavioral check ids as replay keys: 20261217T142433Z-credentialbroker-control-delete-lifecycle-diverges-a-pool-holding.md describes the same delete-cascade family from the WIRE corpus, and 20261217T142433Z-credentialbroker-control-refusal-bodies-diverge-validation-messages-echo.md describes the value-interpolating validation renderer from the WIRE corpus; 20261217T110308Z-credentialbroker-control-8-net-new-causes-every-shared.md owns the other behavioral checks in this service. Those issues do not cover the two checks below, so these bindings are net-new and must be re-replayed here.

=== Cause 1 of 2: DeleteCredentialProviderPool still accepts a pool that holds a live credential provider, instead of refusing it with ConflictException ===
AWS: Smithy: DeleteCredentialProviderPool, POST /DeleteCredentialProviderPool, success HTTP 202 (output credentialProviderPoolArn/credentialProviderPoolId/status, all @required); modeled errors include ConflictException (httpError 409) alongside ResourceNotFoundException (404) and ValidationException (400). ConflictException is documented as 'The request conflicts with the current state of the resource. Nothing was changed.' Recorded behavior: deleting a pool that still holds at least one credential provider is refused with HTTP 409, code ConflictException, message 'Cannot delete CredentialProviderPool [<poolId>]: child providers exist' and NOTHING changes — the pool stays READY and the provider stays READY. The message's fixed text is 'Cannot delete CredentialProviderPool [' ... ']: child providers exist'; its single variable part is the pool identifier, taken from the request (the check masks only that identifier before comparing, so the rest of the sentence is the requirement). Only after the provider is deleted and reads as not-found is the identical pool delete accepted with 202 and status 'DELETING'.
Emulator: the delete is accepted unconditionally while the provider is still present and READY: HTTP 202 with body {credentialProviderPoolArn, credentialProviderPoolId, status: 'DELETING'} and no error at all, so the check's expected refusal never arrives.
Why: a client that relies on AWS's guard destroys a pool and every credential provider inside it on a request AWS would have refused, with no error to react to and nothing to roll back — the credential material bound to those providers is unrecoverable, and every later call in the workflow fails with a not-found that misattributes the fault to the caller's identifier.
Fix: the pool-deletion acceptance path reached from the DeleteCredentialProviderPool handler, in the service's state module: before any status is written or any removal is scheduled, refuse with the modeled ConflictException when the pool's provider map is non-empty.
Traces: credentialbroker-control.pool-delete-rejected-while-it-holds-a-provider.

=== Cause 2 of 2: the resourceArn @length refusal interpolates the rejected ARN (and a byte count) into the validation clause ===
AWS: Smithy: ListTagsForResource.resourceArn -> ResourceArn, @required, @length min 1 max 1010, @pattern ^arn:(aws|aws-cn|aws-us-gov|aws-iso|aws-iso-b):credentialbroker:[a-z0-9-]*:[0-9]{12}:credentialproviderpool/[a-z0-9]+((/credentialprovider/[a-z0-9]+)?)$; modeled error ValidationException (httpError 400). Recorded behavior for a resourceArn one character past the bound: HTTP 400, code ValidationException, message '1 validation error detected: Value at \'resourceArn\' failed to satisfy constraint: Member must have length less than or equal to 1010'. Fixed text: the '<N> validation error(s) detected: ' prefix, the clause form "Value at '<memberPath>' failed to satisfy constraint: Member must have length less than or equal to <max>", and the '; ' join between clauses. Variable parts: N, the member path taken from the request, and the declared bound. AWS does NOT quote the offending value for this member, and emits no size or byte-count annotation.
Emulator: "1 validation error detected: Value 'arn:aws:credentialbroker:<region>:<account>:credentialproviderpool/aaaa…' at 'resourceArn' failed to satisfy constraint: Member must have length less than or equal to 1010" — it interpolates the whole rejected ARN into a quoted-value slot AWS leaves out, and appends an emulator-authored truncation annotation of the form '… [<n> bytes]' inside those quotes.
Why: a client that matches or displays the refusal text sees a sentence AWS never emits, padded with up to a kilobyte of the caller's own input; a client that parses the quoted segment or the byte annotation is reading emulator-authored prose that disappears the moment the defect is fixed.
Fix: the shared constraint-violation message renderer this service's refusal path uses for @length violations (the framework refusal/validation component, not the ListTagsForResource handler): a string-length violation reports no value and no byte count.
Traces: credentialbroker-control.list-tags-resource-arn-bounds-rejected.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout (2/25 checks passed; credentialbroker-control 2/25, 23 failed). The two checks below are the only failures the report marks neither 'ALREADY FILED' nor 'OWNED by'.

Cause 1 — [mismatch] credentialbroker-control.pool-delete-rejected-while-it-holds-a-provider:
  check_credentialbroker_control_pool_delete_rejected_while_it_holds_a_provider.py line 216:
    got = _refusal(lambda: cb.delete_credential_provider_pool(credentialProviderPoolIdentifier=pool_id))
  AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 202, ...}, 'credentialProviderPoolArn': 'arn:aws:credentialbroker:<region>:<account>:credentialproviderpool/<poolId>', 'credentialProviderPoolId': '<poolId>', 'status': 'DELETING'}
  expected (line 2354-2358 of the check): ('ConflictException', 'Cannot delete CredentialProviderPool [<pool>]: child providers exist'), with the pool READY and the provider READY afterwards.
    status:  expected 409, got 202
    code:    expected ConflictException, got none (success body)
    message: expected 'Cannot delete CredentialProviderPool [<poolId>]: child providers exist', got no message at all
  Context: the delete is issued after create_credential_provider_pool -> READY, create_credential_provider (API_KEY, apiKeySecretReference) -> READY, and after ListCredentialProviders confirms the provider is in the pool.

Cause 2 — [mismatch] credentialbroker-control.list-tags-resource-arn-bounds-rejected:
  check_credentialbroker_control_list_tags_resource_arn_bounds_rejected.py line 127:
    assert got == want, f"a {_ARN_MAX + 1}-character ARN gave {got!r}, expected {want!r}"
  expected $.message: "1 validation error detected: Value at 'resourceArn' failed to satisfy constraint: Member must have length less than or equal to 1010"
  actual   $.message: "1 validation error detected: Value 'arn:aws:credentialbroker:<region>:<account>:credentialproviderpool/aaaaaaaa…... [1011 bytes]' at 'resourceArn' failed to satisfy constraint: Member must have length less than or equal to 1010"
  (status 400 and code ValidationException already match; the differences are the interpolated value and the '... [1011 bytes]' annotation.)

## Steps to Reproduce
Cause 1 — replay behavioral check credentialbroker-control.pool-delete-rejected-while-it-holds-a-provider:
1. CreateCredentialProviderPool(name=<unique>); poll GetCredentialProviderPool until status READY.
2. CreateCredentialProvider(credentialProviderPoolIdentifier=<poolId>, name=<unique>, providerConfigurationInput={apiKeyConfiguration:{apiKeySecretInput:{apiKeySecretReference:{secretId:<secret arn>, jsonKey:'token'}}}}); poll GetCredentialProvider until READY.
3. POST /DeleteCredentialProviderPool for that pool. It must answer HTTP 409, code ConflictException, message 'Cannot delete CredentialProviderPool [<poolId>]: child providers exist', and leave GetCredentialProviderPool at READY and GetCredentialProvider at READY. Today it answers 202 with status DELETING.
4. Then DeleteCredentialProvider and wait for it to read not-found; the identical pool delete must now answer 202 with status DELETING and the pool must settle to not-found.

Cause 2 — replay behavioral check credentialbroker-control.list-tags-resource-arn-bounds-rejected:
1. CreateCredentialProviderPool(name=<unique>, tags={sim2real: ...}); wait for READY and take its credentialProviderPoolArn.
2. POST /ListTagsForResource with resourceArn = the pool ARN's '<...>/credentialproviderpool/' prefix padded with 'a' to 1011 characters (one past the modeled @length max of 1010).
3. Read $.message of the 400. It must read exactly "1 validation error detected: Value at 'resourceArn' failed to satisfy constraint: Member must have length less than or equal to 1010" — no quoted value, no byte-count annotation.
