Issue-Source: trace-sweep-divergence
Issue-Trace: cogid-pool-roles-value-arn-length-edges
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cogid-pool-roles-value-arn-length-edges cogid-update-pool-saml-provider-arn-length-bound cognito-identity-getid-account-id-length-bounds cognito-identity-update-pool-tag-value-length-edge
Issue-Shape-Id: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Key: cognito-identity|SetIdentityPoolRoles|4xx->2xx|$
Issue-Key: cognito-identity|SetIdentityPoolRoles|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-identity|SetIdentityPoolRoles|4xx->2xx|status
Issue-Key: cognito-identity|GetIdentityPoolRoles|2xx->2xx|$.Roles.authenticated
Issue-Key: cognito-identity|GetIdentityPoolRoles|2xx->2xx|$.Roles.unauthenticated
Issue-Key: cognito-identity|UpdateIdentityPool|4xx->2xx|$.__type
Issue-Key: cognito-identity|UpdateIdentityPool|4xx->2xx|$.message
Issue-Key: cognito-identity|UpdateIdentityPool|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-identity|UpdateIdentityPool|4xx->2xx|status
Issue-Key: cognito-identity|GetId|4xx->2xx|$.__type
Issue-Key: cognito-identity|GetId|4xx->2xx|$.message
Issue-Key: cognito-identity|GetId|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-identity|GetId|4xx->2xx|status
Issue-Key: cognito-identity|UpdateIdentityPool|2xx->2xx|$.IdentityPoolTags.tier
Issue-Key: cognito-identity|ListTagsForResource|2xx->2xx|$.Tags.tier
Issue-Key: cognito-identity|DescribeIdentityPool|2xx->2xx|$.IdentityPoolTags.tier
Issue-Finder-Service: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Commit: 5b411c503ca19d77b54204d59fa91b59c7bbfe7d

# cognito-identity: identity-pool writes AWS refuses are admitted and tag updates are dropped

> _Note: this issue was identified against the code base at commit `5b411c503ca19d77b54204d59fa91b59c7bbfe7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetIdentityPoolRoles

## Description
This issue bundles FOUR distinct net-new root causes in the cognito-identity identity-pool write path, all reached by replaying simparity-wire-aws-v1 against the emulator built from this checkout. All four must be fixed and re-replayed before closing. Common shape: a write AWS either REFUSES (because the principal/resource it names does not exist in the account) or APPLIES (a tag replacement) is handled the other way round by the emulator, so the stored pool state diverges from AWS and every later read of that pool diverges with it. Related but NOT covering: 20261210T152424Z-cognito-identity-6-net-new-root-causes-modeled.md covers modeled INPUT-CONSTRAINT checks that are missing; the causes below are about resource/account ACCESS checks on values that satisfy every modeled constraint, plus a dropped tag mutation, and none of its replay keys are the ones listed here.

=== Cause 1 of 4: SetIdentityPoolRoles stores a Roles ARN that names no role in the account, where AWS refuses the call with NotAuthorizedException and changes nothing ===
AWS: Smithy (services/service-com-amazonaws-cognitoidentity-awscognitoidentityservice): SetIdentityPoolRoles.Roles targets RolesMap @length {min:0,max:2}, key RoleType @length 1..128 @pattern ^(un)?authenticated$, value ARNString @length {min:20,max:2048}; modeled errors include NotAuthorizedException ('Thrown when a user is not authorized to access the requested resource'). An ARN whose LENGTH satisfies ARNString but which names a role the caller's account does not own (e.g. an iam role ARN with an empty account field) passes admission and is then refused by the role-access check: recorded response is HTTP 400 with __type / x-amzn-errortype = NotAuthorizedException and a message whose fixed text is "Access to Role '" + the role ARN from the request + the trailing clause (Hypothesis, by analogy with the recorded GetId refusal in cause 3: "' is forbidden."); the only variable part is the ARN copied from the request. The pool's role mapping is NOT changed, so a following GetIdentityPoolRoles still returns the roles the pool had before the refused call.
Emulator: the same request answers HTTP 200 with an EMPTY body - no __type, no message, no x-amzn-errortype - and STORES the ARN. The downstream read in the same fixture then diverges: GetIdentityPoolRoles returns $.Roles.unauthenticated = the bogus ARN from the refused call and no longer returns $.Roles.authenticated = the role the pool was legitimately configured with.
Why: this is a silent destructive accept on an authorization boundary. A client AWS protects from pointing a pool at a role it cannot assume gets a pool whose authenticated role mapping has been REPLACED by an unusable ARN; credential vending for that pool then resolves against state that could not exist in AWS, and the client's error path for the refusal is never exercised here but fires against real AWS.
Fix: the SetIdentityPoolRoles handler's role-access check - before mutating pool state, verify each Roles value ARN names a role in the caller's account and answer NotAuthorizedException with the "Access to Role '<arn>'" message otherwise; the refusal must be fail-closed (no partial write), so GetIdentityPoolRoles keeps serving the prior mapping.
Traces: cogid-pool-roles-value-arn-length-edges#task#5 (and #task#7) for the wrongly admitted write; cogid-pool-roles-value-arn-length-edges#task#9 for the resulting GetIdentityPoolRoles read.

=== Cause 2 of 4: UpdateIdentityPool accepts a SamlProviderARNs entry that names no SAML provider in the account ===
AWS: Smithy: UpdateIdentityPool.SamlProviderARNs targets SAMLProviderList whose member targets ARNString @length {min:20,max:2048}; modeled errors include NotAuthorizedException. An ARN at the minimum modeled length that names a SAML provider the account does not have passes admission and is refused by the provider-access check: HTTP 400, __type / x-amzn-errortype = NotAuthorizedException, message fixed text 'Identity provider ' + <the ARN from the request> + ' is not valid for account ' + <the caller's account id>; the pool is not updated.
Emulator: answers HTTP 200 and updates the pool - status, __type, message and x-amzn-errortype all diverge (expected 400 / NotAuthorizedException / the message above; got 200 and none of them).
Why: the pool is left configured with a federation provider that does not exist, so a client believes SAML login is wired up when it is not, and the refusal it relies on to detect a wrong-account provider ARN never arrives.
Fix: the UpdateIdentityPool handler - validate each SamlProviderARNs (and OpenIdConnectProviderARNs) entry against the providers that exist in the account before writing the pool, and answer NotAuthorizedException with the 'Identity provider <arn> is not valid for account <accountId>' message otherwise.
Traces: cogid-update-pool-saml-provider-arn-length-bound#task#3.

=== Cause 3 of 4: GetId mints an identity for an AccountId that is not the identity pool's account, where AWS refuses the pool as forbidden ===
AWS: Smithy: GetId.AccountId -> AccountId @length 1..15 @pattern ^\d+$ (optional), IdentityPoolId required; modeled errors include NotAuthorizedException. An AccountId that satisfies both modeled constraints but is not the account that owns the named pool is refused by the pool-access check: HTTP 400, __type / x-amzn-errortype = NotAuthorizedException, message fixed text "Access to IdentityPool '" + <the identity pool id from the request> + "' is forbidden." - the pool id is the only variable part. No identity id is returned and no identity is created.
Emulator: answers HTTP 200 and returns a newly minted IdentityId - status, __type, message and x-amzn-errortype are all absent/divergent - and the identity it created then shows up in the pool's ListIdentities (that downstream read is already owned by 20261029T230931Z-cognito-identity-identity-merge-and-login-list-state.md and is not re-filed here).
Why: GetId is the entry point of every Cognito identity flow and its AccountId check is a tenancy boundary. Accepting a foreign account id lets a caller create identities in a pool it does not own, and a client that relies on the refusal to detect a misconfigured account id proceeds with an identity AWS would never have issued.
Fix: the GetId handler's pool-access check - when AccountId is supplied, require it to match the account that owns IdentityPoolId and answer NotAuthorizedException "Access to IdentityPool '<poolId>' is forbidden." otherwise, before any identity is created.
Traces: cognito-identity-getid-account-id-length-bounds#task#3.

=== Cause 4 of 4: UpdateIdentityPool does not replace an existing IdentityPoolTags value, so the stale value is served by UpdateIdentityPool, ListTagsForResource and DescribeIdentityPool ===
AWS: Smithy: UpdateIdentityPool.IdentityPoolTags and the IdentityPool output both target IdentityPoolTagsType (key TagKeysType @length 1..128, value TagValueType @length 0..256); ListTagsForResource.Tags and DescribeIdentityPool.IdentityPoolTags target the same shape. Recorded behavior: an UpdateIdentityPool that supplies IdentityPoolTags REPLACES the pool's tag set, so a new value for a key that already exists (including replacing a value at the modeled 256-character maximum with a short one) is stored, echoed in the UpdateIdentityPool 200 response, and returned by both readers - the three responses always agree on the value the last update supplied.
Emulator: all three answer HTTP 200 but keep the PREVIOUSLY stored value for the key: UpdateIdentityPool echoes $.IdentityPoolTags.<key> = the old value instead of the value just sent, and ListTagsForResource ($.Tags.<key>) and DescribeIdentityPool ($.IdentityPoolTags.<key>) serve the same stale value afterwards. Hypothesis: the tag write merges without overwriting an existing key (or is dropped entirely when the key is already present) instead of replacing the tag map.
Why: the update reports success (200) while silently keeping the old value, so a client that re-tags a pool - cost allocation, environment/tier labelling, tag-based access control - believes the new tags are in force and every read confirms the stale ones. Nothing in the response signals the loss, and tag-driven authorization decisions diverge from AWS on a pool the client thinks it just corrected.
Fix: the UpdateIdentityPool handler's tag write in the cognito-identity pool state - replace the pool's IdentityPoolTags map with the request's map (overwriting existing keys) so the update response and both readers serve the submitted value.
Traces: cognito-identity-update-pool-tag-value-length-edge#task#2 (UpdateIdentityPool response), #task#3 (ListTagsForResource) and #task#5 (DescribeIdentityPool) - one defect, three reads.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: trace_set_id=simparity-wire-aws-v1, emulator_up=true, bootstrap_signal=false, 121 fixtures replayed, 965 steps, 922 passed, 43 mismatched, 0 errored, 0 blocked, score 95.5%, 22 divergence clusters. Every cluster below is net-new (stub_path empty, owned_by empty).

Cause 1 - cogid-pool-roles-value-arn-length-edges#task#5, SetIdentityPoolRoles, expected 400 got 200, 2 affected steps (#task#5, #task#7):
  status: expected 400, got 200
  $: empty_body - expected {'__type': 'NotAuthorizedException', 'message': "Access to Role '<role ARN from the request>' ..."}, got an empty body
  $headers.x-amzn-errortype: expected the shaped error type, got none
  Downstream, cogid-pool-roles-value-arn-length-edges#task#9, GetIdentityPoolRoles, 200 vs 200:
  $.Roles.authenticated: missing (expected the role ARN the pool was configured with, got None)
  $.Roles.unauthenticated: extra (expected None, got the ARN from the refused SetIdentityPoolRoles call)
  (the recorded ARNs are per-run probe values; the requirement is the NotAuthorizedException refusal and that the prior mapping is left intact.)

Cause 2 - cogid-update-pool-saml-provider-arn-length-bound#task#3, UpdateIdentityPool, expected 400 got 200:
  status: expected 400, got 200
  $.__type: missing (expected 'NotAuthorizedException', got None)
  $.message: missing (expected 'Identity provider <samlProviderArn> is not valid for account <accountId>', recorded as 'Identity provider arn:aws:iam:::saml/a is not valid for account 000000000000', got None)
  $headers.x-amzn-errortype: missing

Cause 3 - cognito-identity-getid-account-id-length-bounds#task#3, GetId, expected 400 got 200:
  status: expected 400, got 200
  $.__type: missing (expected 'NotAuthorizedException', got None)
  $.message: missing (expected "Access to IdentityPool '<identityPoolId>' is forbidden.", recorded as "Access to IdentityPool 'us-west-2:c0f9672f-e377-4731-acc4-f671e287b3e3' is forbidden.", got None)
  $headers.x-amzn-errortype: missing

Cause 4 - cognito-identity-update-pool-tag-value-length-edge, three reads of the same dropped write, all 200 vs 200:
  #task#2, UpdateIdentityPool: $.IdentityPoolTags.tier: value_mismatch (expected 'seed' - the value the update supplied - got the previously stored 256-character value)
  #task#3, ListTagsForResource: $.Tags.tier: value_mismatch (expected 'seed', got the same stale 256-character value)
  #task#5, DescribeIdentityPool: $.IdentityPoolTags.tier: value_mismatch (expected 'seed', got the same stale 256-character value)
  (the tag key 'tier', the value 'seed' and the 256-character predecessor are per-run probe values; the requirement is that the last supplied value is what all three return.)

Model basis (services/service-com-amazonaws-cognitoidentity-awscognitoidentityservice/smithy-model/com-amazonaws-cognitoidentity-awscognitoidentityservice.json): RolesMap @length 0..2, key RoleType @length 1..128 @pattern ^(un)?authenticated$, value ARNString @length 20..2048; SAMLProviderList member ARNString @length 20..2048; GetId.AccountId -> AccountId @length 1..15 @pattern ^\\d+$; IdentityPoolTagsType key TagKeysType @length 1..128, value TagValueType @length 0..256; SetIdentityPoolRoles / UpdateIdentityPool / GetId all model NotAuthorizedException.

## Steps to Reproduce
1. git clone the repo, boot the emulator built from it, and replay the simparity-wire-aws-v1 corpus (replay_wire_corpus) - all four causes reproduce as mismatched steps.
2. Cause 1: CreateIdentityPool, SetIdentityPoolRoles(IdentityPoolId=<pool>, Roles={'authenticated': <a real role ARN in the account>}), then SetIdentityPoolRoles(IdentityPoolId=<pool>, Roles={'unauthenticated': '<an ARN of at least 20 characters naming no role in the account, e.g. arn:aws:iam:::role/g>'}) -> expect HTTP 400 NotAuthorizedException "Access to Role '<arn>' ..." and no state change; observe HTTP 200 with an empty body. Then GetIdentityPoolRoles(IdentityPoolId=<pool>) -> expect Roles.authenticated = the real role ARN and no unauthenticated entry; observe the bogus unauthenticated ARN and no authenticated entry. Fixture cogid-pool-roles-value-arn-length-edges, steps task#5 and task#9.
3. Cause 2: UpdateIdentityPool(IdentityPoolId=<pool>, IdentityPoolName=<valid>, AllowUnauthenticatedIdentities=<bool>, SamlProviderARNs=['arn:aws:iam:::saml/a']) -> expect HTTP 400 NotAuthorizedException 'Identity provider <arn> is not valid for account <accountId>'; observe HTTP 200 and an updated pool. Fixture cogid-update-pool-saml-provider-arn-length-bound, step task#3.
4. Cause 3: GetId(IdentityPoolId=<pool owned by the caller's account>, AccountId=<a different, digits-only account id within 1..15 characters>) -> expect HTTP 400 NotAuthorizedException "Access to IdentityPool '<poolId>' is forbidden."; observe HTTP 200 with a minted IdentityId. Fixture cognito-identity-getid-account-id-length-bounds, step task#3.
5. Cause 4: CreateIdentityPool(..., IdentityPoolTags={'tier': <a 256-character value>}), then UpdateIdentityPool(IdentityPoolId=<pool>, IdentityPoolName=<valid>, AllowUnauthenticatedIdentities=<bool>, IdentityPoolTags={'tier': 'seed'}) -> expect the 200 response to echo IdentityPoolTags.tier='seed'; observe the old 256-character value. Then ListTagsForResource(ResourceArn=<pool arn>) and DescribeIdentityPool(IdentityPoolId=<pool>) -> expect 'seed' from both; observe the stale value from both. Fixture cognito-identity-update-pool-tag-value-length-edge, steps task#2, task#3 and task#5.
