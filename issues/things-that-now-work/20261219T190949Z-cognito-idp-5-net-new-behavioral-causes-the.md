Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.confirm-sign-up-with-another-users-sign-up-session-rejected cognito-idp.confirm-sign-up-session-signs-the-user-in-once cognito-idp.openid-discovery-and-jwks-answer-a-browser-origin-with-cors cognito-idp.update-provisioned-limit-out-of-range-value-rejected cognito-idp.user-pool-replica-lifecycle cognito-idp.user-pool-replica-update-lifecycle
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.confirm-sign-up-with-another-users-sign-up-session-rejected|_refusal#34|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Key: cognito-idp.confirm-sign-up-session-signs-the-user-in-once|_refusal#36|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Key: cognito-idp.openid-discovery-and-jwks-answer-a-browser-origin-with-cors|run#18|PublishedUrlRejected|status, media, allow, doc = _fetch(tls, ctx.endpoint_url(f"{iss}/.well-known/openid-configuration"))
Issue-Key: cognito-identity-provider|UpdateProvisionedLimit|InvalidParameterException
Issue-Key: cognito-idp.user-pool-replica-lifecycle|run#16|AssertionError|assert status == "INACTIVE", (
Issue-Key: cognito-idp.user-pool-replica-update-lifecycle|_poll_until#19|AssertionError|raise AssertionError(f"condition not met within {timeout_s}s, last value={value!r}")
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: f018543b56bad4b452ba77a3a0e3a866a4e4d550

# cognito-idp: 5 net-new behavioral causes — the sign-up/ConfirmSignUp Session is not bound to a user (ConfirmSignUp and InitiateAuth both accept another user's session), the published token issuer is still unserved for OIDC discovery with CORS, UpdateProvisionedLimit refuses re-applying the current value, and the user-pool replica lifecycle never settles

> _Note: this issue was identified against the code base at commit `f018543b56bad4b452ba77a3a0e3a866a4e4d550`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ConfirmSignUp

## Description
Five net-new root causes in the cognito-idp emulator, all grounded in failing behavioral checks that the replay report marks neither "ALREADY FILED" nor "OWNED by". A fixer must close ALL FIVE before submitting.

=== Cause 1 of 5: ConfirmSignUp accepts a sign-up Session that was minted for a DIFFERENT user ===
Failing check: cognito-idp.confirm-sign-up-with-another-users-sign-up-session-rejected

AWS: Smithy: ConfirmSignUp input member Session -> SessionType (@length 20..4096, @sensitive), documented as "The optional session ID from a SignUp API request. You can sign in a user directly from the sign-up process with the USER_AUTH authentication flow"; output member Session -> SessionType. Modeled errors include CodeMismatchException (client, HTTP 400) — "This exception is thrown if the provided code doesn't match what the server was expecting". A Session is bound to the (client, user) that SignUp minted it for. When ConfirmSignUp is called with a Username and a correct ConfirmationCode but a Session that belongs to another user of the same app client, AWS refuses the call with HTTP 400 CodeMismatchException and the message "Invalid code or auth state for the user." (the entire sentence is fixed text for this refusal class — it carries no request- or state-derived values), and the named user stays UNCONFIRMED.

Emulator: the same request is ACCEPTED. The emulator answers HTTP 200 with an empty JSON body (`{}` — content-length 2, no Session member at all) and confirms the user. The replay records: `AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {... 'HTTPStatusCode': 200 ...}}`. The Session input is not checked against the user it was issued for; on this path it is not echoed back either.

Why: the sign-up session is an authentication artifact. A client (or an attacker) holding ANY user's sign-up session can drive the confirmation of a different username, and nothing distinguishes a correctly-bound session from a foreign one. Code that relies on CodeMismatchException to detect a crossed/stale session sees a success instead, and a user AWS leaves UNCONFIRMED becomes CONFIRMED in the emulator, so every downstream state (status, auto sign-in eligibility) diverges.

Fix: the ConfirmSignUp handler and its validation in the cognito-idp crate — the Session input must be resolved against the stored sign-up session state and refused with CodeMismatchException (400) / "Invalid code or auth state for the user." when it was not minted for the named user of that app client, leaving the user UNCONFIRMED; and the 200 path must serve the output Session.

Traces: cognito-idp.confirm-sign-up-with-another-users-sign-up-session-rejected.

=== Cause 2 of 5: InitiateAuth(USER_AUTH) ignores the ConfirmSignUp Session — a foreign session is not refused, and a valid one does not sign the user in ===
Failing check: cognito-idp.confirm-sign-up-session-signs-the-user-in-once

AWS: Smithy: InitiateAuth input member Session -> SessionType (@length 20..4096), documented as "The optional session ID from a ConfirmSignUp API request. You can sign in a user directly from the sign-up process with the USER_AUTH authentication flow. When you pass the session ID to InitiateAuth, Amazon Cognito assumes the SMS or email message one-time verification password from ConfirmSignUp as the primary authentication factor. You're not required to submit this code a second time. This option is only valid for users who have confirmed their sign-up and are signing in for the first time within the authentication flow session duration of the session ID." Modeled error NotAuthorizedException (client, HTTP 403). So: (a) InitiateAuth(AuthFlow=USER_AUTH, USERNAME=A, Session=<confirmation session of user B>) is refused HTTP 403 NotAuthorizedException with the message "Invalid code or auth state for the user."; (b) with the user's OWN confirmation session the call returns 200 carrying AuthenticationResult (AccessToken/IdToken/RefreshToken) and NO ChallengeName — the confirmation code counts as the first factor; (c) replaying a spent confirmation session is refused HTTP 403 NotAuthorizedException "Invalid session for the user, session can only be used once." All three messages are fixed text for their refusal class; nothing in them is request- or state-derived.

Emulator: the Session input is ignored. With ANOTHER user's confirmation session the emulator answers HTTP 200 and starts a fresh USER_AUTH challenge instead of refusing: `{'ChallengeName': 'SELECT_CHALLENGE', 'Session': '<new session>', 'ChallengeParameters': {}, 'AvailableChallenges': ['PASSWORD_SRP', 'PASSWORD']}` (the check records `AssertionError: the call was expected to be refused but returned {...'ChallengeName': 'SELECT_CHALLENGE'...}`). Because the session is not consulted at all, the legs behind this refusal — the own-session sign-in that must yield tokens without a challenge, and the single-use replay refusal — cannot be reached either.

Why: the documented "sign in straight out of sign-up" flow does not work against the emulator at all: a client that passes the ConfirmSignUp session gets an interactive challenge and must prompt for a password, and a client that passes someone else's session is not told the session is invalid (403) — it is handed a brand-new sign-in session for the username it named. A session that should be single-use and user-bound is effectively a no-op parameter.

Fix: the InitiateAuth handler for AuthFlow=USER_AUTH in the cognito-idp crate, together with the sign-up/confirmation session state — the Session input must be resolved, bound to the named user and app client, refused with NotAuthorizedException (403) / "Invalid code or auth state for the user." when it belongs to another user, consumed as the primary authentication factor (200 + AuthenticationResult, no ChallengeName) when it is the user's own first sign-in, and marked spent so a replay is refused NotAuthorizedException (403) / "Invalid session for the user, session can only be used once."

Traces: cognito-idp.confirm-sign-up-session-signs-the-user-in-once.

=== Cause 3 of 5: the issuer stamped into issued tokens is a host the emulator does not serve, so OIDC discovery/JWKS cannot be fetched by a browser origin ===
Failing check: cognito-idp.openid-discovery-and-jwks-answer-a-browser-origin-with-cors

AWS: recorded/documented behavior only (the issuer host and the two well-known documents are not modelled members). A user pool's token issuer is https://cognito-idp.<region>.<domain>/<userPoolId>; that value is the `iss` claim of the issued ID token, and the issuer itself SERVES {iss}/.well-known/openid-configuration and the jwks_uri it names. Fetched with a browser `Origin` header, both answer HTTP 200, Content-Type application/json and Access-Control-Allow-Origin: * ; the discovery document's `issuer` equals {iss}, and the key set contains exactly one key whose `kid` is the ID token header's kid, with kty=RSA and base64url n/e that verify the token's RS256 signature. Reference: Cognito "Federation endpoints" and OpenID Connect Discovery 1.0. For an emulator the requirement is reachability: a value it publishes as an address must be an address it is reached on.

Emulator: the `iss` it stamps into the ID token is `https://cognito-idp.<region>.amazonaws.com/<userPoolId>` — a real-AWS host the emulator does not serve — so dereferencing the published issuer is refused before any request leaves the client: `simparity.published.PublishedUrlRejected: endpoint_url was given https://cognito-idp.us-west-2.amazonaws.com/us-west-2_5b3aface0/.well-known/openid-configuration (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. (Region, pool id and port are per-run values; the published host FORM is the requirement violated.) No status, no body, no CORS header exists, because nothing is sent.

Why: a browser-based relying party that follows the documented procedure — read `iss` from the token, GET {iss}/.well-known/openid-configuration, follow jwks_uri, verify RS256 — cannot complete the first step, and the CORS contract that makes that fetch possible from a page origin is unobservable. Every consumer that validates a Cognito token by its issuer is blocked.

Fix: the issuer publication in the token-issuance path of the cognito-idp crate together with the OIDC discovery/JWKS routing — the published issuer must be an address the emulator serves (the endpoint under test, or a host registered as the emulator's own on a per-resource listener), {iss}/.well-known/openid-configuration and {iss}/.well-known/jwks.json must be routed on it, and both must answer 200 application/json with Access-Control-Allow-Origin: * for a request carrying an Origin.

Related (does NOT cover this check): open issue 20261125T015700Z-cognito-idp-reopens-the-token-issuer-the-emulator-stamps-into.md records the same unserved-issuer family for nine other cognito-idp checks (it recorded the host `cognito-idp.<region>.localhost:<port>`; this run shows `cognito-idp.<region>.amazonaws.com`), and 20261207T211628Z / 20261216T085513Z record the unserved hosted-UI prefix domain. None of them carries this check's key, and none covers the CORS leg.

Traces: cognito-idp.openid-discovery-and-jwks-answer-a-browser-origin-with-cors.

=== Cause 4 of 5: UpdateProvisionedLimit refuses a request whose RequestedLimitValue equals the limit currently in force ===
Failing check: cognito-idp.update-provisioned-limit-out-of-range-value-rejected

AWS: Smithy: UpdateProvisionedLimit input = { LimitDefinition: LimitDefinitionType (@required), RequestedLimitValue: IntegerType (@required) }; output member Limit (@required) -> LimitType { LimitDefinition, ProvisionedLimitValue, FreeLimitValue — all @required }. Modeled errors: InvalidParameterException 400, ServiceQuotaExceededException 400 ("The request exceeded your account's service quota"), NotAuthorizedException 403, ResourceNotFoundException 404, TooManyRequestsException 429, InternalErrorException 500. Re-applying the value that is already in force for a category is a well-formed, in-quota request: AWS answers HTTP 200 and echoes LimitType with ProvisionedLimitValue equal to the requested value. "Same as the current value" is not a refusal condition anywhere in the model; the only value-range refusal is ServiceQuotaExceededException, for a value ABOVE the account quota.

Emulator: UpdateProvisionedLimit for LimitClass=API_CATEGORY, Attributes={Category: <category>} with RequestedLimitValue set to the value GetProvisionedLimit currently reports is refused: `botocore.errorfactory.InvalidParameterException: An error occurred (InvalidParameterException) when calling the UpdateProvisionedLimit operation: Requested value is the same as the current provisioned limit`. That message is emulator-authored — AWS has no such refusal — and the 400 means the positive control of the check never gets past the first write, so the out-of-range leg (which must be ServiceQuotaExceededException, with the stored limit unchanged) is never reached.

Why: a client that reconciles account limits idempotently (read the current limit, write the desired value, including when they are equal — the normal shape of a converging configuration loop) gets a hard 400 for a no-op write. The error class is also wrong for the only genuine range refusal: a caller cannot distinguish "over quota" (ServiceQuotaExceededException) from this invented InvalidParameterException.

Fix: the UpdateProvisionedLimit handler and its validation in the cognito-idp crate plus the account-level provisioned-limit state — a RequestedLimitValue equal to the value in force must be accepted (200 + the required Limit/LimitType with ProvisionedLimitValue = the requested value and the category's FreeLimitValue), and a value beyond the account's quota range must be refused with ServiceQuotaExceededException (400) leaving the stored limit unchanged.

Related (does NOT cover this check): open issue 20261219T103405Z-cognito-idp-2-net-new-causes-updateprovisionedlimit-refuses.md records, from the wire corpus, that a valid API_CATEGORY update is refused 400 with no Limit; it carries only the fixture key cognito-idp-provisioned-limit-round-trip#task#2 and does not carry this check id, nor the "same as the current provisioned limit" message or the missing ServiceQuotaExceededException classification.

Traces: cognito-idp.update-provisioned-limit-out-of-range-value-rejected.

=== Cause 5 of 5: the user-pool replica lifecycle never settles — a freshly created replica does not reach INACTIVE in ListUserPoolReplicas, and a deleted one stays DELETING ===
Failing checks: cognito-idp.user-pool-replica-lifecycle, cognito-idp.user-pool-replica-update-lifecycle

AWS: Smithy: CreateUserPoolReplica / ListUserPoolReplicas / UpdateUserPoolReplica / DeleteUserPoolReplica all carry UserPoolReplicaType { RegionName, Status -> ReplicaStatusType, Role, UserPoolArn }. The Status documentation enumerates the state machine: CREATING ("the replica is being created"), INACTIVE ("the replica has been created, but is not accepting requests for end-users. Administrator configuration operations are supported"), ACTIVE ("available for both end-user and administrator operations"), DELETING ("the replica is being deleted"). UpdateUserPoolReplica.Status is UpdateReplicaStatusType = [ACTIVE, INACTIVE]. So a replica created on a PLUS-tier pool with a customer-managed multi-Region CMK leaves CREATING and SETTLES at INACTIVE while remaining listed by ListUserPoolReplicas; ACTIVE is reached only by UpdateUserPoolReplica(Status=ACTIVE); after DeleteUserPoolReplica it passes through DELETING and is eventually dropped from the listing entirely, after which UpdateUserPoolReplica on that Region is refused ResourceNotFoundException with "Replica not found in the requested region".

Emulator: the listing never reaches either resting state.
(a) cognito-idp.user-pool-replica-lifecycle — immediately after CreateUserPoolReplica the replica IS listed, but the very next ListUserPoolReplicas poll no longer reports it: the status read is None instead of INACTIVE (`AssertionError: expected a freshly created replica to settle INACTIVE, got None`). A created replica drops out of the listing instead of settling at INACTIVE, so the ACTIVE/INACTIVE transitions and the not-found refusal behind it can never be exercised.
(b) cognito-idp.user-pool-replica-update-lifecycle — this run did get past CREATING/ACTIVE/INACTIVE, but after DeleteUserPoolReplica the replica is still reported DELETING on every ListUserPoolReplicas read and is never dropped (`AssertionError: condition not met within 0.0s, last value='DELETING'`; by that point the check's own budget was spent, so the observation is the last status read rather than a full-length wait — the DELETING state is the emulator's, the budget is the check's).
Taken together the replica records move between listing states non-deterministically and never reach a terminal one.

Why: a client cannot wait for a replica. The documented poll — create, poll ListUserPoolReplicas until the Status leaves CREATING, act on INACTIVE/ACTIVE, delete, poll until it is gone — never terminates: either the replica vanishes mid-provisioning (so a waiter that treats "absent" as "deleted" concludes the create failed) or it is pinned at DELETING forever (so a waiter that polls for absence hangs until its own timeout). Any multi-Region user-pool automation built on these four operations is unusable.

Fix: the user-pool replica state machine in the cognito-idp crate's state plus the CreateUserPoolReplica/DeleteUserPoolReplica handlers and the ListUserPoolReplicas serializer — a created replica must stay listed and settle at INACTIVE (reaching ACTIVE only via UpdateUserPoolReplica), and a deleted one must leave DELETING and be removed from the listing, after which UpdateUserPoolReplica on that Region answers ResourceNotFoundException / "Replica not found in the requested region".

Traces: cognito-idp.user-pool-replica-lifecycle, cognito-idp.user-pool-replica-update-lifecycle.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the emulator: 1302/1454 checks passed (89.5%); cognito-idp 998/1090 (92%). Of the cognito-idp failures, every one except the six below is marked "ALREADY FILED" (blocked by an unimplemented scaffold stub: SetUserPoolSessionConfiguration, GetUserPoolSessionConfiguration, CreateCIMDPolicy, GetDerivedToken) or "OWNED by" an open issue. The six below carry no such marker.

Cause 1 — cognito-idp.confirm-sign-up-with-another-users-sign-up-session-rejected [mismatch]:
  File "check_...confirm_sign_up_with_another_users_sign_up_session_rejected.py", line 328, in run
    refused = _refusal(lambda: idp_once.confirm_sign_up(ClientId=client_id, Username=member, ConfirmationCode=code, Session=sessions[other]))
  AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'content-length': '2', ...}}}
  Expected: HTTP 400 CodeMismatchException, Message "Invalid code or auth state for the user.", user left UNCONFIRMED. Actual: HTTP 200, empty body, user confirmed.

Cause 2 — cognito-idp.confirm-sign-up-session-signs-the-user-in-once [mismatch]:
  File "check_...confirm_sign_up_session_signs_the_user_in_once.py", line 340, in run
    crossed = _refusal(lambda: idp.initiate_auth(ClientId=client_id, AuthFlow="USER_AUTH", AuthParameters={"USERNAME": member}, Session=confirmed[other]))
  AssertionError: the call was expected to be refused but returned {'ChallengeName': 'SELECT_CHALLENGE', 'Session': '<new session>', 'ChallengeParameters': {}, 'AvailableChallenges': ['PASSWORD_SRP', 'PASSWORD'], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  Expected: HTTP 403 NotAuthorizedException, Message "Invalid code or auth state for the user.". Actual: HTTP 200 with a fresh SELECT_CHALLENGE. (The session value and request id in the capture are per-run; the 200-with-challenge instead of the 403 is the divergence.)

Cause 3 — cognito-idp.openid-discovery-and-jwks-answer-a-browser-origin-with-cors [mismatch]:
  File "context.py", line 740, in endpoint_route -> _published_target
  simparity.published.PublishedUrlRejected: endpoint_url was given https://cognito-idp.us-west-2.amazonaws.com/us-west-2_5b3aface0/.well-known/openid-configuration (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:37595/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener
  The URL is built from the `iss` claim of the ID token the emulator issued (the check asserts iss startswith https:// and ends in /<poolId>, then GETs {iss}/.well-known/openid-configuration with Origin: https://spa.example.com).
  Expected: 200 / application/json / Access-Control-Allow-Origin: * / issuer == iss, then the same for jwks_uri with exactly one key whose kid matches the token header and whose RSA n,e verify the token. Actual: nothing is sent — the published issuer host is not served. (Region, pool id and port are per-run values.)

Cause 4 — cognito-idp.update-provisioned-limit-out-of-range-value-rejected [error]:
  botocore.errorfactory.InvalidParameterException: An error occurred (InvalidParameterException) when calling the UpdateProvisionedLimit operation: Requested value is the same as the current provisioned limit
  Raised by the check's POSITIVE CONTROL: update_provisioned_limit(LimitDefinition={'LimitClass':'API_CATEGORY','Attributes':{'Category':'UserAuthentication'}}, RequestedLimitValue=<the value get_provisioned_limit just reported>).
  Expected: HTTP 200 with Limit.ProvisionedLimitValue == the requested value; and for RequestedLimitValue far beyond the account quota, ServiceQuotaExceededException (400) with the stored limit unchanged. Actual: HTTP 400 InvalidParameterException with an emulator-authored message; the out-of-range leg never ran.

Cause 5 — cognito-idp.user-pool-replica-lifecycle [mismatch]:
  File "check_cognito_idp_user_pool_replica_lifecycle.py", line 78, in run
  AssertionError: expected a freshly created replica to settle INACTIVE, got None
  (The replica was present in the ListUserPoolReplicas read taken right after CreateUserPoolReplica; the next read no longer contains it, so _replica_status returns None.)
  and cognito-idp.user-pool-replica-update-lifecycle [mismatch]:
  File "check_cognito_idp_user_pool_replica_update_lifecycle.py", line 100, in run -> _poll_until
  AssertionError: condition not met within 0.0s, last value='DELETING'
  Expected per the ReplicaStatusType documentation: CREATING -> INACTIVE (listed), ACTIVE only via UpdateUserPoolReplica, DELETING -> removed from the listing, then UpdateUserPoolReplica -> ResourceNotFoundException "Replica not found in the requested region". Actual: the created replica leaves the listing before settling, and the deleted replica is still DELETING on the last read.

Per-service bootstrap gate: get_bootstrap_status() reports an empty `pending` list, so no cognito-idp finding is deferred.

## Steps to Reproduce
Cause 1 (ConfirmSignUp session not bound to the user):
1. CreateUserPool with AutoVerifiedAttributes=['email'] and CreateUserPoolClient(GenerateSecret=False, ExplicitAuthFlows=['ALLOW_USER_AUTH','ALLOW_REFRESH_TOKEN_AUTH']).
2. SignUp two users A and B against that client; keep the Session each SignUp returns.
3. Call ConfirmSignUp(ClientId, Username=A, ConfirmationCode=<A's correct code>, Session=<B's SignUp session>).
4. Observe HTTP 200 with an empty body and A now CONFIRMED. AWS answers HTTP 400 CodeMismatchException "Invalid code or auth state for the user." and leaves A UNCONFIRMED; confirming with A's own session then returns 200 with a Session.

Cause 2 (InitiateAuth ignores the ConfirmSignUp session):
1. As above, confirm both A and B with their own sessions and keep the Session each ConfirmSignUp returns.
2. Call InitiateAuth(ClientId, AuthFlow='USER_AUTH', AuthParameters={'USERNAME': A}, Session=<B's confirmation session>).
3. Observe HTTP 200 with ChallengeName SELECT_CHALLENGE and AvailableChallenges ['PASSWORD_SRP','PASSWORD']. AWS answers HTTP 403 NotAuthorizedException "Invalid code or auth state for the user.".
4. Then call InitiateAuth with A's OWN confirmation session: AWS returns 200 with AuthenticationResult and no ChallengeName; repeating that call is refused HTTP 403 NotAuthorizedException "Invalid session for the user, session can only be used once.".

Cause 3 (unserved token issuer / OIDC discovery with CORS):
1. CreateUserPool, CreateUserPoolClient(ExplicitAuthFlows=['ALLOW_ADMIN_USER_PASSWORD_AUTH','ALLOW_REFRESH_TOKEN_AUTH']), AdminCreateUser(MessageAction='SUPPRESS'), AdminSetUserPassword(Permanent=True).
2. AdminInitiateAuth(ADMIN_USER_PASSWORD_AUTH) and base64url-decode the IdToken payload; read `iss`.
3. GET {iss}/.well-known/openid-configuration with header `Origin: https://spa.example.com`, then GET the jwks_uri it names with the same Origin.
4. Observe that `iss` names cognito-idp.<region>.amazonaws.com — a host the emulator does not serve — so the fetch cannot be issued. AWS serves both documents on the issuer with 200, Content-Type application/json and Access-Control-Allow-Origin: *, the discovery `issuer` equal to iss, and a key set containing exactly one key whose kid matches the token header and whose RSA n/e verify its RS256 signature.

Cause 4 (UpdateProvisionedLimit refuses a no-op value):
1. GetProvisionedLimit(LimitDefinition={'LimitClass':'API_CATEGORY','Attributes':{'Category':'UserAuthentication'}}) and read ProvisionedLimitValue (or FreeLimitValue when unset).
2. Call UpdateProvisionedLimit with the same LimitDefinition and RequestedLimitValue set to exactly that value.
3. Observe HTTP 400 InvalidParameterException "Requested value is the same as the current provisioned limit". AWS answers HTTP 200 with Limit = {LimitDefinition: the submitted definition, ProvisionedLimitValue: the requested value, FreeLimitValue: the category's free rate}.
4. Then call it with RequestedLimitValue=2000000000: AWS refuses ServiceQuotaExceededException (400) and GetProvisionedLimit still reports the previous value.

Cause 5 (replica lifecycle):
1. Create a multi-Region customer-managed KMS key and replicate it into a second Region.
2. CreateUserPool(UserPoolTier='PLUS', KeyConfiguration={'KeyType':'CUSTOMER_MANAGED_KEY','KmsKeyArn':<key arn>}), then CreateUserPoolReplica(UserPoolId, RegionName=<second Region>).
3. Poll ListUserPoolReplicas: the replica is present on the first read and absent on the next, so its Status is never INACTIVE. AWS keeps it listed and settles it at INACTIVE.
4. On a run that does settle, UpdateUserPoolReplica(Status='ACTIVE'), UpdateUserPoolReplica(Status='INACTIVE'), DeleteUserPoolReplica, then poll ListUserPoolReplicas: the entry stays DELETING indefinitely. AWS drops it from the listing, after which UpdateUserPoolReplica for that Region answers ResourceNotFoundException "Replica not found in the requested region".
