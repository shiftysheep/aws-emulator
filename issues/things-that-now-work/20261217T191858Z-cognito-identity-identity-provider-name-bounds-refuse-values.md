Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-identity-credentials-for-identity-login-key-length-bound
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-identity-credentials-for-identity-login-key-length-bound cognito-identity-credentials-identity-id-length-bound cognito-identity-credentials-login-token-length-bounds cognito-identity-identity-pool-saml-provider-arn-length-bounds cognito-identity-login-provider-key-length-edge
Issue-Shape-Id: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Key: cognito-identity|GetCredentialsForIdentity|4xx->4xx|$.__type
Issue-Key: cognito-identity|GetCredentialsForIdentity|4xx->4xx|$.message
Issue-Key: cognito-identity|GetCredentialsForIdentity|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-identity|CreateIdentityPool|4xx->2xx|$.__type
Issue-Key: cognito-identity|CreateIdentityPool|4xx->2xx|$.message
Issue-Key: cognito-identity|CreateIdentityPool|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-identity|CreateIdentityPool|4xx->2xx|status
Issue-Key: cognito-identity|CreateIdentityPool|2xx->4xx|$.AllowUnauthenticatedIdentities
Issue-Key: cognito-identity|CreateIdentityPool|2xx->4xx|$.IdentityPoolId
Issue-Key: cognito-identity|CreateIdentityPool|2xx->4xx|$.IdentityPoolName
Issue-Key: cognito-identity|CreateIdentityPool|2xx->4xx|$.IdentityPoolTags
Issue-Key: cognito-identity|CreateIdentityPool|2xx->4xx|$.SupportedLoginProviders
Issue-Key: cognito-identity|CreateIdentityPool|2xx->4xx|status
Issue-Key: cognito-identity|CreateIdentityPool|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Commit: 3fc16546bb1dfd03785222d4b13124fe8172652b

# cognito-identity: identity-provider name bounds refuse values AWS admits, provider-ARN writes AWS refuses are accepted, and constraint-refusal text diverges

> _Note: this issue was identified against the code base at commit `3fc16546bb1dfd03785222d4b13124fe8172652b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCredentialsForIdentity

## Description
This issue bundles FIVE distinct net-new root causes in the cognito-identity identity-provider (login provider / SAML provider) admission path, all reached by replaying simparity-wire-aws-v1 against the emulator built from this checkout. ALL FIVE must be fixed and re-replayed before this issue is closed. Common shape: a value that AWS's admission layer ADMITS (because it satisfies every modeled constraint) is refused by the emulator, a value AWS REFUSES at the account/provider-access check is admitted by the emulator, and where both refuse the emulator words the refusal differently. Related but NOT covering: 20261216T191320Z-cognito-identity-identity-pool-writes-aws-refuses-are.md covers the same provider-access gap on UpdateIdentityPool/SetIdentityPoolRoles/GetId (not CreateIdentityPool), and 20261216T191320Z-cognito-identity-input-constraint-refusal-reports-diverge-in.md covers violation ORDER on single string members and the UnlinkIdentity LoginsToRemove list member; none of their replay keys are the ones listed below, and the causes here are on the logins/supportedLoginProviders MAP KEY and on CreateIdentityPool.

=== Cause 1 of 5: GetCredentialsForIdentity refuses a Logins map key that is exactly at the modeled maximum length, instead of refusing the login token ===
AWS: Smithy (services/service-com-amazonaws-cognitoidentity-awscognitoidentityservice/smithy-model/com-amazonaws-cognitoidentity-awscognitoidentityservice.json): GetCredentialsForIdentity.Logins -> LoginsMap @length {min:0,max:10}, key IdentityProviderName @length {min:1,max:128}, value IdentityProviderToken @length {min:1,max:50000} @sensitive; modeled errors include NotAuthorizedException ('Thrown when a user is not authorized to access the requested resource', modeled httpError 403 but recorded on the wire as 400). A provider name whose length is exactly the modeled maximum SATISFIES the key constraint, so the request passes admission and is refused further in by the login-token check: recorded response is HTTP 400 with __type / x-amzn-errortype = NotAuthorizedException and the message "Invalid login token. Can't pass in a Cognito token." — the whole text of that message is fixed, it has no variable part.
Emulator: answers HTTP 400 with __type = ValidationException and the map-key length envelope "1 validation error detected: Value '{<provider name>=*** REDACTED ***}' at 'logins' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]" — i.e. it treats a key AT the bound as over the bound (an inclusive/exclusive off-by-one on the map-key length check) and never reaches the token check. x-amzn-errortype diverges with the type ('ValidationException:').
Why: the two classes have opposite remediations — ValidationException means 'shorten the provider name', NotAuthorizedException means 'this login token is not acceptable for this identity'. A client keyed on the error code shortens a provider name that was never too long and is refused again, and is never told the token is the problem. Any provider name of exactly the maximum length is unusable against the emulator.
Fix: the GetCredentialsForIdentity input-validation path for Logins — make the LoginsMap key length check inclusive of the modeled max (and min) so a conforming key proceeds to the login-token check, which must answer the recorded NotAuthorizedException refusal.
Traces: cognito-identity-credentials-for-identity-login-key-length-bound#task#4 (and #task#5).

=== Cause 2 of 5: for GetCredentialsForIdentity inputs that genuinely violate a constraint, the ValidationException message text does not match AWS's ===
AWS: Smithy: GetCredentialsForIdentity.IdentityId -> IdentityId @length {min:1,max:55} @pattern ^[\w-]+:[0-9a-f-]+$ (required); Logins -> LoginsMap with key IdentityProviderName @length 1..128 and value IdentityProviderToken @length 1..50000 @sensitive. For a value that really does violate a bound, AWS answers HTTP 400 ValidationException whose message class is: the count prefix 'N validation error(s) detected: ', then per violation the frame "Value '<rendered value>' at '<wire member name>' failed to satisfy constraint: " followed by the constraint sentence, joined by '; '. For a map that is the offending member the value is rendered as '{key=value}' and the constraint sentence is 'Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]'. Fixed text: the prefix, the frame, the join and the constraint sentences; variable parts taken from the request and the model: N, the rendered value, the wire member name ('logins', 'identityId'), and the modeled bounds.
Emulator: answers HTTP 400 with __type = ValidationException (status and error class both correct) but a different $.message for the same violations — $.message is the only diverging key in the cluster, across the logins key, the logins token value and identityId probes. The replay report truncates both strings at the length of the probe value, so the exact differing span is not visible. Hypothesis: the emulator renders the sensitive Logins token as the literal '*** REDACTED ***' inside the rendered map value where AWS renders the submitted value, and/or emits the per-violation sentences in a different order than AWS for members that violate more than one constraint.
Why: the message is the only machine-readable detail of a framework constraint refusal; a client, SDK test suite or operator tool that asserts on or parses AWS's envelope does not match the emulator's, and an operator cannot tell from the text which member and bound were violated in the terms AWS states them.
Fix: the shared constraint-report builder used by the cognito-identity input-validation layer, as reached from GetCredentialsForIdentity — render the offending value and the constraint sentences exactly as AWS does for map members (including how a @sensitive map value is rendered) and emit multiple violations in AWS's order.
Traces: cognito-identity-credentials-for-identity-login-key-length-bound#task#6 (and #task#7), cognito-identity-credentials-identity-id-length-bound#task#3, cognito-identity-credentials-login-token-length-bounds#task#4 (and #task#5).

=== Cause 3 of 5: CreateIdentityPool accepts a SamlProviderARNs entry that names no SAML provider in the account ===
AWS: Smithy: CreateIdentityPool.SamlProviderARNs -> SAMLProviderList whose member targets ARNString @length {min:20,max:2048}; modeled errors include NotAuthorizedException. An ARN whose length satisfies ARNString but which names a SAML provider the caller's account does not have passes admission and is refused by the provider-access check: HTTP 400 with __type / x-amzn-errortype = NotAuthorizedException and a message whose fixed text is 'Identity provider ' + <the ARN from the request> + ' is not valid for account ' + <the caller's account id>; the two variable parts are the ARN copied from the request and the account id. No pool is created.
Emulator: answers HTTP 200 and creates the pool — status, __type, message and x-amzn-errortype all diverge (expected 400 / NotAuthorizedException / the message above; got 200 and none of them).
Why: the pool is created already configured with a federation provider that does not exist, so a client believes SAML login is wired up when it is not, and the refusal it relies on to catch a wrong-account or mistyped provider ARN never arrives — against real AWS the same deploy fails at creation. This is the CREATE-time half of the gap the open issue 20261216T191320Z-cognito-identity-identity-pool-writes-aws-refuses-are.md reports for UpdateIdentityPool, and it is not covered by it.
Fix: the CreateIdentityPool handler — validate each SamlProviderARNs (and OpenIdConnectProviderARNs) entry against the providers that exist in the account BEFORE the pool is written, and answer NotAuthorizedException 'Identity provider <arn> is not valid for account <accountId>' otherwise, fail-closed so no pool is created.
Traces: cognito-identity-identity-pool-saml-provider-arn-length-bounds#task#2 (and #task#4).

=== Cause 4 of 5: CreateIdentityPool refuses a SupportedLoginProviders key that is exactly at the modeled maximum length, which AWS accepts ===
AWS: Smithy: CreateIdentityPool.SupportedLoginProviders -> IdentityProviders @length {min:0,max:10}, key IdentityProviderName @length {min:1,max:128}, value IdentityProviderId @length {min:1,max:128} @pattern ^[\w.;_/-]+$. A provider key whose length is exactly the modeled maximum satisfies the constraint, so AWS CREATES the pool: HTTP 200 with the IdentityPool body echoing IdentityPoolId, IdentityPoolName, AllowUnauthenticatedIdentities, IdentityPoolTags and SupportedLoginProviders containing the submitted key and value.
Emulator: answers HTTP 400 and creates nothing — the whole success body is missing ($.IdentityPoolId, $.IdentityPoolName, $.AllowUnauthenticatedIdentities, $.IdentityPoolTags and $.SupportedLoginProviders all absent). Same inclusive/exclusive off-by-one on the identity-provider map KEY as cause 1, here on the create path.
Why: a legitimate pool AWS creates cannot be created at all against the emulator, so every later step of such a fixture/deployment fails for want of a pool; a client cannot provision a login provider whose name sits at the documented maximum.
Fix: the CreateIdentityPool input-validation path for SupportedLoginProviders — make the IdentityProviders key (and value) length check inclusive of the modeled max/min so a conforming key is admitted and the pool is created.
Traces: cognito-identity-login-provider-key-length-edge#task#1.

=== Cause 5 of 5: for a genuinely over-length SupportedLoginProviders key, the CreateIdentityPool ValidationException message text does not match AWS's map-key envelope ===
AWS: Smithy: same member as cause 4 (IdentityProviders, key IdentityProviderName @length 1..128). For a key that really does exceed the maximum, AWS answers HTTP 400 ValidationException with the map-key envelope: '1 validation error detected: ' + "Value '{<key>=<value>}' at 'supportedLoginProviders' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]". Fixed text: the count prefix, the frame "Value '" ... "' at '" ... "' failed to satisfy constraint: ", and the map-key sentence with the two bound sentences joined by ', ' inside the brackets. Variable parts: the rendered map (key and value from the request), the wire member name 'supportedLoginProviders' and the modeled bounds (128 / 1).
Emulator: answers HTTP 400 ValidationException (status and type correct) with a different $.message for the same single violation — $.message is the only diverging key. The replay report truncates both strings at the length of the probe key, so the differing span is not visible. Hypothesis (same builder as cause 2): the emulator renders the offending KEY alone rather than the '{key=value}' map, or substitutes a different constraint sentence for the map-key frame.
Why: as in cause 2, the envelope is the contract of a constraint refusal; a client or golden-file test that matches AWS's map-key envelope does not match the emulator's.
Fix: the shared constraint-report builder's rendering of MAP member violations in the CreateIdentityPool validation path — render the value as '{key=value}', name the member 'supportedLoginProviders' and use the 'Map keys must satisfy constraint: [<max sentence>, <min sentence>]' frame.
Traces: cognito-identity-login-provider-key-length-edge#task#3 (and #task#4).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: trace_set_id=simparity-wire-aws-v1, emulator_up=true, bootstrap_signal=false, 121 fixtures replayed, 965 steps, 928 passed, 35 mismatched, 0 errored, 2 blocked, score 96.2%, 21 divergence clusters. The five clusters below are net-new (stub_path empty, owned_by empty); the other 16 clusters are owned by already-open issues and are not re-filed.

Cause 1 — cognito-identity-credentials-for-identity-login-key-length-bound#task#4, GetCredentialsForIdentity, 400 vs 400, 2 affected steps (#task#4, #task#5):
  $.__type: value_mismatch (expected 'NotAuthorizedException', got 'ValidationException')
  $.message: value_mismatch (expected "Invalid login token. Can't pass in a Cognito token.", got "1 validation error detected: Value '{provider.kkkk…=*** REDACTED ***}' at 'logins' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]")
  $headers.x-amzn-errortype: shape_mismatch (expected the shaped error type, got 'ValidationException:')
  The probe key here is AT the modeled bound, so AWS admits it and refuses on the login token; the emulator refuses it as over-length. (The 'provider.kkkk…' key is the per-run probe value; the requirement is the error class and the fixed message text.)

Cause 2 — cognito-identity-credentials-for-identity-login-key-length-bound#task#6, GetCredentialsForIdentity, 400 vs 400, 5 affected steps (#task#6, #task#7, cognito-identity-credentials-identity-id-length-bound#task#3, cognito-identity-credentials-login-token-length-bounds#task#4, #task#5):
  $.message: value_mismatch — expected "1 validation error detected: Value '{<provider key>=<token>}' at 'logins' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"; the emulator's text differs. Both the recorded and the actual strings are truncated in the replay report by the length of the probe value, so only the common prefix is visible. Status 400 and __type ValidationException both match; $.message is the only diverging key, across the logins key, the logins token value and identityId probes.

Cause 3 — cognito-identity-identity-pool-saml-provider-arn-length-bounds#task#2, CreateIdentityPool, expected 400 got 200, 2 affected steps (#task#2, #task#4):
  status: expected 400, got 200
  $.__type: missing (expected 'NotAuthorizedException', got None)
  $.message: missing (expected 'Identity provider <samlProviderArn> is not valid for account <accountId>', recorded as 'Identity provider arn:aws:iam::saml/xy is not valid for account 000000000000', got None)
  $headers.x-amzn-errortype: missing (expected the shaped error type, got None)
  (the ARN and the account id are per-run probe values; the requirement is the NotAuthorizedException refusal and that no pool is created.)

Cause 4 — cognito-identity-login-provider-key-length-edge#task#1, CreateIdentityPool, expected 200 got 400:
  status: expected 200, got 400
  $.AllowUnauthenticatedIdentities: missing (expected False, got None)
  $.IdentityPoolId: missing (expected the shaped pool id, got None)
  $.IdentityPoolName: missing (expected the submitted pool name, got None)
  $.IdentityPoolTags: missing (expected {}, got None)
  $.SupportedLoginProviders: missing (expected the submitted map {'auth.kkkk…': '<provider id>'}, got None)
  The probe key is AT the modeled 128 maximum, so AWS creates the pool; the emulator refuses the create.

Cause 5 — cognito-identity-login-provider-key-length-edge#task#3, CreateIdentityPool, 400 vs 400, 2 affected steps (#task#3, #task#4):
  $.message: value_mismatch — expected "1 validation error detected: Value '{auth.kkkk…=<provider id>}' at 'supportedLoginProviders' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"; the emulator's text differs (both strings truncated in the replay report by the length of the probe key). Status 400 and __type ValidationException match; $.message is the only diverging key.

Model basis (services/service-com-amazonaws-cognitoidentity-awscognitoidentityservice/smithy-model/com-amazonaws-cognitoidentity-awscognitoidentityservice.json): LoginsMap @length 0..10, key IdentityProviderName @length 1..128, value IdentityProviderToken @length 1..50000 @sensitive; IdentityProviders @length 0..10, key IdentityProviderName @length 1..128, value IdentityProviderId @length 1..128 @pattern ^[\w.;_/-]+$; GetCredentialsForIdentity.IdentityId -> IdentityId @length 1..55 @pattern ^[\w-]+:[0-9a-f-]+$; SAMLProviderList member ARNString @length 20..2048; both GetCredentialsForIdentity and CreateIdentityPool model NotAuthorizedException (client; modeled httpError 403, recorded on the wire as 400).

## Steps to Reproduce
1. git clone the repo, boot the emulator built from it, and replay the simparity-wire-aws-v1 corpus (replay_wire_corpus) — all five causes reproduce as mismatched steps.
2. Cause 1: create an identity pool and a guest identity, then (with client-side parameter validation disabled) call GetCredentialsForIdentity(IdentityId=<id>, Logins={'<provider name of exactly 128 characters>': '<a token>'}) -> expect HTTP 400 NotAuthorizedException "Invalid login token. Can't pass in a Cognito token."; observe HTTP 400 ValidationException with the 'logins' map-key length envelope. Fixture cognito-identity-credentials-for-identity-login-key-length-bound, step task#4.
3. Cause 2: the same call with a provider name LONGER than 128 characters (and likewise an over-long Logins token value, and an IdentityId violating IdentityId's bounds) -> expect HTTP 400 ValidationException with AWS's envelope "1 validation error detected: Value '{<key>=<value>}' at 'logins' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"; observe a differently worded message with the same status and type. Fixtures cognito-identity-credentials-for-identity-login-key-length-bound step task#6, cognito-identity-credentials-identity-id-length-bound step task#3, cognito-identity-credentials-login-token-length-bounds step task#4.
4. Cause 3: CreateIdentityPool(IdentityPoolName=<valid>, AllowUnauthenticatedIdentities=false, SamlProviderARNs=['<an ARN of at least 20 characters naming no SAML provider in the account, e.g. arn:aws:iam::saml/xy>']) -> expect HTTP 400 NotAuthorizedException 'Identity provider <arn> is not valid for account <accountId>' and no pool; observe HTTP 200 and a created pool. Fixture cognito-identity-identity-pool-saml-provider-arn-length-bounds, step task#2 (repeat with an entry at the 2048 maximum, step task#4).
5. Cause 4: CreateIdentityPool(IdentityPoolName=<valid>, AllowUnauthenticatedIdentities=false, SupportedLoginProviders={'<a provider name of exactly 128 characters>': '<a valid provider id>'}) -> expect HTTP 200 with the IdentityPool body echoing that map; observe HTTP 400 and no pool. Fixture cognito-identity-login-provider-key-length-edge, step task#1.
6. Cause 5: the same call with a SupportedLoginProviders key LONGER than 128 characters -> expect HTTP 400 ValidationException with the map-key envelope at 'supportedLoginProviders'; observe a differently worded message. Fixture cognito-identity-login-provider-key-length-edge, step task#3.
