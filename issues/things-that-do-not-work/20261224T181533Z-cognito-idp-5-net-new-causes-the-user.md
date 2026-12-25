Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.create-duplicate-domain-fails cognito-idp.create-user-pool-domain-concurrent-creation-conflict cognito-idp.op-contract-createUserPoolDomain cognito-idp.create-describe-delete-domain cognito-idp.describe-domain-after-delete-fails cognito-idp.op-contract-delete-user-pool-domain cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens cognito-idp.provisioned-limit-numeric-precision-preserved
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.create-duplicate-domain-fails|run#10|AssertionError|assert message == "Domain already exists.", (
Issue-Key: cognito-idp.create-user-pool-domain-concurrent-creation-conflict|run#11|AssertionError|assert (code, message) == ("InvalidParameterException", "Domain already exists."), (
Issue-Key: cognito-idp.op-contract-createUserPoolDomain|run#14|AssertionError|assert err.get("Message") == want, f"expected message {want!r}, got {err.get('Message')!r}"
Issue-Key: cognito-idp.create-describe-delete-domain|run#17|AssertionError|assert message == "No such domain or user pool exists.", (
Issue-Key: cognito-idp.describe-domain-after-delete-fails|run#15|AssertionError|assert message == expected_message, f"expected message {expected_message!r}, got {message!r}"
Issue-Key: cognito-idp.op-contract-delete-user-pool-domain|run#22|AssertionError|assert message2 == "No such domain or user pool exists.", f"repeat DeleteUserPoolDomain: message {message2!r}"
Issue-Key: cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token|run#23|AssertionError|assert headers.get("Content-Type") == "application/json;charset=UTF-8", (
Issue-Key: cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens|run#21|AssertionError|assert challenge == f"Bearer realm={realm}, error={want_error}", (
Issue-Key: cognito-idp.provisioned-limit-numeric-precision-preserved|run#8|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 53edffe120df2673f718ee7c7cb40f6fb7cdb391

# cognito-idp: 5 net-new causes — the user-pool-domain duplicate/absent refusal sentences are emulator-authored, /oauth2/token serves no Content-Type, /oauth2/userInfo refusals carry no WWW-Authenticate, and UpdateProvisionedLimit accepts the same-value no-op

> _Note: this issue was identified against the code base at commit `53edffe120df2673f718ee7c7cb40f6fb7cdb391`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUserPoolDomain

## Description
Five net-new root causes in the cognito-idp emulator, all grounded in failing behavioral checks of the simparity-behavioral-aws-v1 suite. None of the nine checks below is marked ALREADY FILED or OWNED in the replay report. A fixer must close ALL FIVE causes before submitting; each cause names its own failing check ids.

=== Cause 1 of 5: CreateUserPoolDomain refuses a domain name that is already in use with an emulator-authored sentence (3 checks) ===

AWS: Smithy — CreateUserPoolDomain{Domain @required @length 1..63 @pattern ^[a-z0-9](?:[a-z0-9\-]{0,61}[a-z0-9])?$, UserPoolId @required, ManagedLoginVersion?, CustomDomainConfig?, Routing?} -> {CloudFrontDomain, ManagedLoginVersion, Routing}; modeled errors ConcurrentModificationException(400), FeatureUnavailableInTierException(403), InvalidParameterException(400), LimitExceededException(400), NotAuthorizedException(403), OperationNotEnabledException(400), ResourceNotFoundException(404), InternalErrorException(500). The message text is recorded behavior only (the model gives InvalidParameterException only a free-form `message`). Recorded behavior: a CreateUserPoolDomain naming a Domain that is already taken — including a re-create of the very domain the SAME pool already holds, and each loser of several concurrent creates of one name — is refused HTTP 400, error code `InvalidParameterException`, message `Domain already exists.` That message is entirely FIXED text for this error class: it interpolates no domain, pool id or Region, and the duplicate-name rule is decided before any one-domain-per-pool rule, so the same-pool re-create gets this sentence too. The rejected create has no effect: DescribeUserPoolDomain still reports the domain bound to its owning pool and ACTIVE.

Emulator: the refusal is correctly coded `InvalidParameterException` with HTTP 400, but it carries the emulator's own sentence `User pool already has a domain configured.` instead of `Domain already exists.` The handler picks the message by WHOSE configuration the name collides with — services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/ops/create_user_pool_domain.rs lines 304-322 select `crate::state::POOL_ALREADY_HAS_DOMAIN_MESSAGE` when the stored domain belongs to the requesting pool and `DOMAIN_OF_ANOTHER_POOL_EXISTS_MESSAGE` otherwise — so no caller of this operation can ever observe AWS's sentence for a name collision.

Why: clients and test suites branch on the refusal text, because InvalidParameterException is one code shared by dozens of different refusals of this operation and the message is the only discriminator AWS gives. A client that distinguishes "this domain prefix is taken, pick another" from any other parameter defect cannot do so here, and a concurrency-safe create loop that retries on `Domain already exists.` never matches.

Fix: the CreateUserPoolDomain handler's name-collision refusal (create_user_pool_domain.rs) and the message constants it selects in src/state.rs — the already-taken-name refusal must answer AWS's fixed sentence `Domain already exists.` for every colliding name, whichever pool holds it, while leaving the effect-absent behavior (the stored domain unchanged, still ACTIVE on its pool) as it is.

Traces (check ids): cognito-idp.create-duplicate-domain-fails, cognito-idp.create-user-pool-domain-concurrent-creation-conflict, cognito-idp.op-contract-createUserPoolDomain.

=== Cause 2 of 5: DeleteUserPoolDomain refuses a domain that no longer exists with the mismatched-pool sentence instead of the absent-domain one (3 checks) ===

AWS: Smithy — DeleteUserPoolDomain{Domain @required @length 1..63 @pattern ^[a-z0-9](?:[a-z0-9\-]{0,61}[a-z0-9])?$, UserPoolId @required} -> {} (empty output); modeled errors ConcurrentModificationException(400), InvalidParameterException(400), NotAuthorizedException(403), OperationNotEnabledException(400), ResourceNotFoundException(404), InternalErrorException(500). The message text is recorded behavior only. Recorded behavior distinguishes TWO refusals, both HTTP 400 `InvalidParameterException`, by their message alone:
  * the domain exists but is attached to a different pool than the one named -> `The domain is not configured for this user pool.`
  * the (Domain, UserPoolId) pair names no live domain at all — the domain was already deleted, or never existed -> `No such domain or user pool exists.`
Both sentences are entirely fixed text; neither interpolates the domain or the pool id. AWS does NOT answer ResourceNotFoundException for either.

Emulator: the mismatched-pool case is right (the same check asserts that sentence and it passes), but a delete of an ALREADY-DELETED domain is refused with the mismatched-pool sentence: HTTP 400 `InvalidParameterException` / `The domain is not configured for this user pool.` where `No such domain or user pool exists.` is required. In services/.../src/ops/delete_user_pool_domain.rs the `NO_SUCH_DOMAIN_MESSAGE` refusal is reached only when the `Domain` string could never name a domain at all (`crate::state::names_a_domain`), so `domain_not_configured_for_pool()` absorbs the absent-domain case as well. DescribeUserPoolDomain after the delete already reports an empty DomainDescription, and the freed name is reusable — only the second delete's wording diverges.

Why: these two sentences are the only signal that tells a client whether the domain is gone (nothing to do, proceed) or is owned by another pool (a real configuration conflict). Idempotent teardown code keyed on `No such domain or user pool exists.` treats the emulator's answer as a genuine cross-pool conflict and aborts, and a caller can no longer tell a dead identifier from a misattributed one.

Fix: the DeleteUserPoolDomain handler's refusal selection (delete_user_pool_domain.rs, the `no_such_domain()` / `domain_not_configured_for_pool()` branches) — a pair that resolves to no live domain must answer `No such domain or user pool exists.`, and `The domain is not configured for this user pool.` must stay reserved for a live domain held by another pool.

Traces (check ids): cognito-idp.create-describe-delete-domain, cognito-idp.describe-domain-after-delete-fails, cognito-idp.op-contract-delete-user-pool-domain.

=== Cause 3 of 5: a successful hosted /oauth2/token response carries no Content-Type header (1 check) ===

AWS: recorded behavior only — the hosted token endpoint is not in the Smithy model. A 200 from POST {pool domain}/oauth2/token is a JSON document served with the response header `Content-Type: application/json;charset=UTF-8`. That whole header value is fixed text: nothing in it comes from the request, the pool or the run. In this check every other requirement of the refresh grant already matches — the 400 `invalid_grant` (garbage refresh token), 400 `invalid_client` (unknown client_id) and 400 `invalid_request`/`invalid_refresh_token` (no refresh_token) refusals, and the 200 itself are all reached.

Emulator: the refresh grant answers HTTP 200 with the expected body but with NO Content-Type header at all (`AssertionError: token response Content-Type was None`).

Why: a client that selects its parser from the response media type — any OAuth/OIDC library, and a browser reading the response of a hosted-UI code exchange — gets an untyped body and will not treat it as JSON, so the token exchange breaks even though the payload is correct.

Fix: the hosted OAuth2 token-endpoint response serializer in the cognito-idp crate — it must set `Content-Type: application/json;charset=UTF-8` on the grant response (its JSON refusal bodies must be typed the same way). NOTE: this repeats fixed issue 20261222T154151Z-cognito-idp-3-net-new-causes-on-the.md (its Cause 2, same check key), so this is a regression of that fix rather than a newly discovered behavior.

Traces (check ids): cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token.

=== Cause 4 of 5: hosted /oauth2/userInfo refusals omit the WWW-Authenticate Bearer challenge (1 check) ===

AWS: recorded behavior only — userInfo is not in the Smithy model. Every refusal of GET {pool domain}/oauth2/userInfo carries a response header of the form `WWW-Authenticate: Bearer realm=<issuer>, error=<ERROR>`. Fixed text: `Bearer realm=`, the `, error=` separator and the uppercase error token. Variable part: the realm, which is the pool's OIDC issuer (https://cognito-idp.<region>.amazonaws.com/<userPoolId> on AWS; the pool's issuer at the served endpoint in replay). The error token is fixed per refusal class — `INVALID_TOKEN` for the 401 `{"error":"invalid_token"}` answers (a malformed bearer token, error_description `Access token format is not valid`; a token without the openid scope, error_description `Access token does not contain the 'openid' scope`) and `INVALID_REQUEST` for the 400 `{"error":"invalid_request","error_description":"Authorization header required, but missing from request"}`.

Emulator: the statuses and JSON bodies of all three refusals match, but no WWW-Authenticate header is emitted — the assertion reports it as the empty string for the first refusal (a malformed token), where `Bearer realm=<pool issuer>, error=INVALID_TOKEN` is required.

Why: an OAuth client or an API gateway reads WWW-Authenticate to learn which realm rejected it and why, and to decide whether to refresh and retry. With no challenge header the 401 is indistinguishable from any other failure and the documented recovery cannot be driven.

Fix: the hosted /oauth2/userInfo handler's refusal path in the cognito-idp crate — emit the Bearer challenge beside each error body, realm set to the pool's issuer and the error token matching the error class. NOTE: this repeats fixed issue 20261222T154151Z-cognito-idp-3-net-new-causes-on-the.md (its Cause 3, same check key) — a regression of that fix.

Traces (check ids): cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens.

=== Cause 5 of 5: UpdateProvisionedLimit accepts a RequestedLimitValue that already equals the enforced ProvisionedLimitValue instead of refusing the no-op (1 check) ===

AWS: Smithy — UpdateProvisionedLimit{LimitDefinition: LimitDefinitionType @required, RequestedLimitValue: IntegerType @required} -> {Limit: LimitType @required}; modeled errors InvalidParameterException(400), ServiceQuotaExceededException(400), NotAuthorizedException(403), ResourceNotFoundException(404), TooManyRequestsException(429), InternalErrorException(500). The message text is recorded behavior only. Recorded behavior: a request whose RequestedLimitValue equals the ProvisionedLimitValue that GetProvisionedLimit currently publishes for that LimitDefinition is refused HTTP 400 `InvalidParameterException` with the message `Requested value is the same as the current provisioned limit` (fixed text, no interpolated value, and no trailing period). A value above the account's Service Quotas ceiling is refused HTTP 400 `ServiceQuotaExceededException` with `Requested value <requested> exceeds Service Quota ceiling of <ceiling>`, where the two integers come from the request and the account's quota. A value inside the range is accepted with 200 and echoed exactly as an integer.

Emulator: for LimitDefinition {LimitClass: API_CATEGORY, Attributes: {Category: UserCreation}} whose ProvisionedLimitValue already equals its FreeLimitValue, UpdateProvisionedLimit with RequestedLimitValue set to that same value answers 200 instead of the 400 refusal (`AssertionError: UpdateProvisionedLimit accepted RequestedLimitValue=50 even though it already equals the current ProvisionedLimitValue -- real AWS rejects this as a no-op`; the 50 is that run's published value filling the template, not part of the requirement).

Why: a caller cannot tell a limit increase that landed from one that changed nothing, so provisioning code that treats 200 as "the new rate is now enforced" is validated against behavior AWS does not have, and the documented no-op refusal is never exercised.

Fix: the UpdateProvisionedLimit handler's precondition in the cognito-idp crate — compare RequestedLimitValue against the ProvisionedLimitValue currently in force (the value GetProvisionedLimit publishes for the same LimitDefinition) and refuse an equal value with 400 InvalidParameterException and the fixed sentence above, while still ACCEPTING an in-range different value (open issue 20261219T103405Z-cognito-idp-2-net-new-causes-updateprovisionedlimit-refuses.md records the opposite failure, a valid API_CATEGORY update refused with 400, from the wire corpus — the guard must satisfy both). This same-value refusal has also regressed repeatedly: fixed issues 20261215T083221Z-cognito-idp-updateprovisionedlimit-accepts-a-requestedlimitvalue-that-already--r2.md, 20261211T224453Z-cognito-idp-updateprovisionedlimit-accepts-a-requestedlimitvalue-that-already.md and 20261206T224324Z-cognito-idp-updateprovisionedlimit-the-same-value-no-op.md each claimed it, so this is a regression of them, not a newly discovered behavior.

Traces (check ids): cognito-idp.provisioned-limit-numeric-precision-preserved.

## Evidence
All nine failures come from one replay of suite simparity-behavioral-aws-v1 against the emulator (1373/1454 checks passed; the emulator is up and serving — service cognito-idp alone answered 1090 checks).

Cause 1 — CreateUserPoolDomain duplicate name:
```
check_cognito_idp_create_duplicate_domain_fails.py, line 38, in run
    assert message == "Domain already exists.", (
AssertionError: expected the exact duplicate-domain message, got 'User pool already has a domain configured.'

check_cognito_idp_create_user_pool_domain_concurrent_creation_conflict.py, line 36, in run
    assert (code, message) == ("InvalidParameterException", "Domain already exists."), (
AssertionError: expected each losing racer to get InvalidParameterException 'Domain already exists.', got InvalidParameterException 'User pool already has a domain configured.'

check_cognito_idp_op_contract_createUserPoolDomain.py, line 47, in run
    assert err.get("Message") == want, ...
AssertionError: expected message 'Domain already exists.', got 'User pool already has a domain configured.'
```
Expected: HTTP 400, code `InvalidParameterException`, message `Domain already exists.` (fixed text, no interpolation) for any Domain already in use — the same-pool re-create and every loser of six concurrent creates of one name; the stored domain stays bound to its pool and ACTIVE.
Actual: HTTP 400, code `InvalidParameterException`, message `User pool already has a domain configured.` The generated domain prefixes and pool ids in any single run are not part of the requirement.

Cause 2 — DeleteUserPoolDomain on a gone domain:
```
check_cognito_idp_create_describe_delete_domain.py, line 57, in run
    assert message == "No such domain or user pool exists.", ...
AssertionError: expected the exact already-deleted-domain message, got 'The domain is not configured for this user pool.'

check_cognito_idp_describe_domain_after_delete_fails.py, line 43, in run
    assert message == expected_message, ...
AssertionError: expected message 'No such domain or user pool exists.', got 'The domain is not configured for this user pool.'

check_cognito_idp_op_contract_delete_user_pool_domain.py, line 72, in run
    assert message2 == "No such domain or user pool exists.", ...
AssertionError: repeat DeleteUserPoolDomain: message 'The domain is not configured for this user pool.'
```
Expected: a second DeleteUserPoolDomain(Domain, UserPoolId) after the domain has been deleted -> HTTP 400, `InvalidParameterException`, `No such domain or user pool exists.`; a delete of a LIVE domain naming another pool -> the same status and code with `The domain is not configured for this user pool.` (the emulator already answers this one correctly, asserted and passing in op-contract-delete-user-pool-domain).
Actual: the already-deleted case answers the cross-pool sentence. Both sentences are fixed text; no value from the request appears in either.

Cause 3 — /oauth2/token 200 without Content-Type:
```
check_cognito_idp_oauth2_token_refresh_grant_returns_new_access_token_without_refresh_token.py, line 84, in run
    assert headers.get("Content-Type") == "application/json;charset=UTF-8", (
AssertionError: token response Content-Type was None
```
Expected: HTTP 200 with header `Content-Type: application/json;charset=UTF-8` (entirely fixed text) on the refresh grant.
Actual: HTTP 200, correct body, no Content-Type header at all.

Cause 4 — /oauth2/userInfo refusals without WWW-Authenticate:
```
check_cognito_idp_oauth2_userinfo_returns_claims_and_rejects_bad_tokens.py, line 96, in run
    assert challenge == f"Bearer realm={realm}, error={want_error}", (
AssertionError: userInfo with a malformed token: WWW-Authenticate was '', expected realm <issuer>, error=INVALID_TOKEN
```
Expected: each refusal answers `WWW-Authenticate: Bearer realm=<pool issuer>, error=INVALID_TOKEN` (the two 401 invalid_token cases) or `... error=INVALID_REQUEST` (the 400 missing-Authorization case), beside the already-matching status and JSON body.
Actual: no WWW-Authenticate header on the refusal. The realm's concrete host:port and pool id in any single run are not part of the requirement.

Cause 5 — UpdateProvisionedLimit same-value no-op accepted:
```
check_cognito_idp_provisioned_limit_numeric_precision_preserved.py, line 42, in run
    raise AssertionError(
AssertionError: UpdateProvisionedLimit accepted RequestedLimitValue=50 even though it already equals the current ProvisionedLimitValue -- real AWS rejects this as a no-op
```
Expected: HTTP 400, `InvalidParameterException`, `Requested value is the same as the current provisioned limit` when RequestedLimitValue equals the ProvisionedLimitValue GetProvisionedLimit publishes for the same LimitDefinition; the persisted value is unchanged.
Actual: HTTP 200 with the limit echoed. The integer 50 is this run's published value, not a requirement.

## Steps to Reproduce
Cause 1:
1. CreateUserPool; CreateUserPoolDomain(Domain=<prefix>, UserPoolId=<pool>); wait until DescribeUserPoolDomain reports ACTIVE.
2. Call CreateUserPoolDomain again with the SAME Domain and the SAME UserPoolId (and, for the race case, issue six such creates concurrently behind a barrier so exactly one wins).
   Expect: HTTP 400 InvalidParameterException `Domain already exists.` for the duplicate / for every loser; DescribeUserPoolDomain still shows the domain on its pool, Status ACTIVE.
   Observe: HTTP 400 InvalidParameterException `User pool already has a domain configured.`

Cause 2:
1. CreateUserPool (twice, for the cross-pool leg); CreateUserPoolDomain(Domain=<prefix>, UserPoolId=<poolA>).
2. DeleteUserPoolDomain(Domain=<prefix>, UserPoolId=<poolB>) while the domain is live — expect 400 InvalidParameterException `The domain is not configured for this user pool.` (this already matches).
3. DeleteUserPoolDomain(Domain=<prefix>, UserPoolId=<poolA>) — succeeds; DescribeUserPoolDomain(Domain=<prefix>) now returns an empty DomainDescription.
4. DeleteUserPoolDomain(Domain=<prefix>, UserPoolId=<poolA>) again.
   Expect: HTTP 400 InvalidParameterException `No such domain or user pool exists.`
   Observe: HTTP 400 InvalidParameterException `The domain is not configured for this user pool.`

Cause 3:
1. Create a pool, a client with ALLOW_ADMIN_USER_PASSWORD_AUTH + ALLOW_REFRESH_TOKEN_AUTH (AccessTokenValidity 30 minutes, IdTokenValidity 45 minutes), a prefix domain, and a user with a permanent password; AdminInitiateAuth to obtain a refresh token.
2. Read token_endpoint from {issuer}/.well-known/openid-configuration and POST grant_type=refresh_token&client_id=<id>&refresh_token=<rt> to it.
   Expect: HTTP 200 with `Content-Type: application/json;charset=UTF-8`.
   Observe: HTTP 200 with no Content-Type header.

Cause 4:
1. Create a pool with a client allowing the code flow and scopes openid+email, a prefix domain, and a confirmed user.
2. GET {domain}/oauth2/userInfo with (a) `Authorization: Bearer not-a-jwt`, (b) an access token lacking the openid scope, (c) no Authorization header.
   Expect: 401 / 401 / 400 with the documented JSON bodies AND `WWW-Authenticate: Bearer realm=<pool issuer>, error=INVALID_TOKEN|INVALID_TOKEN|INVALID_REQUEST`.
   Observe: bodies and statuses match; the WWW-Authenticate header is absent.

Cause 5:
1. GetProvisionedLimit(LimitDefinition={LimitClass:'API_CATEGORY', Attributes:{'Category':'UserCreation'}}) and note ProvisionedLimitValue (equal to FreeLimitValue on a fresh account).
2. UpdateProvisionedLimit with the same LimitDefinition and RequestedLimitValue set to exactly that ProvisionedLimitValue.
   Expect: HTTP 400 InvalidParameterException `Requested value is the same as the current provisioned limit`.
   Observe: HTTP 200 echoing the limit.
3. Confirm an in-range DIFFERENT value is still accepted with 200 and echoed as the exact integer, and that default+1 is still refused ServiceQuotaExceededException `Requested value <requested> exceeds Service Quota ceiling of <ceiling>`.
4. Re-replay the nine check ids in trace_ids to confirm the fix.
