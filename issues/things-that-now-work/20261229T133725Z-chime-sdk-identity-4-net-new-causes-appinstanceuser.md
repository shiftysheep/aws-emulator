Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chime-sdk-identity.create-app-instance-user-same-token-replay-returns-same-user chime-sdk-identity.create-user-expiration-days-past-maximum-rejected chime-sdk-identity.create-user-members-read-back-then-delete-removes-user chime-sdk-identity.deleted-app-instance-user-is-gone-and-its-id-reusable chime-sdk-identity.register-endpoint-allow-messages-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Key: chime-sdk-identity|CreateAppInstanceUser|ConflictException
Issue-Key: chime-sdk-identity.create-user-expiration-days-past-maximum-rejected|run#13|AssertionError|assert absent == ("ForbiddenException", _NO_SUCH_USER), (
Issue-Key: chime-sdk-identity|DescribeAppInstanceUser|BadRequestException
Issue-Key: chime-sdk-identity.register-endpoint-allow-messages-outside-enum-rejected|run#16|AssertionError|assert re.fullmatch(r"[0-9a-f]{64}", kept), (
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Trace-Services: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 1552b1401fac64a1fbe6b67af4864cfec81ef68b

# chime-sdk-identity: 4 net-new causes — AppInstanceUser create idempotency, the absent-user refusal class (deleted and never-created), and the minted EndpointId shape

> _Note: this issue was identified against the code base at commit `1552b1401fac64a1fbe6b67af4864cfec81ef68b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAppInstanceUser

## Description
Four distinct root causes in the Chime SDK Identity emulator's AppInstanceUser surface, all reached by replayed behavioural checks. They are independent: closing one does not close the others. Causes 2 and 3 are deliberately SEPARATE — the emulator's classifier distinguishes the two absence classes, so a change that only records child deletions would fix cause 2 and leave cause 3 standing.

Cause 1 of 4: CreateAppInstanceUser refuses an identical re-create under a new ClientRequestToken instead of naming the user that already exists.
Failing check ids: chime-sdk-identity.create-app-instance-user-same-token-replay-returns-same-user
AWS: Smithy — CreateAppInstanceUser.ClientRequestToken is @idempotencyToken (ClientRequestToken, len 2..64, pattern ^[-_a-zA-Z0-9]*$, required); AppInstanceUserId is the caller's own id and the minted AppInstanceUserArn is fully determined by the request (<AppInstanceArn>/user/<AppInstanceUserId>). Recorded behavior: a CreateAppInstanceUser whose AppInstanceArn, AppInstanceUserId, Name and Metadata are identical to those of an existing user answers 201 with that user's AppInstanceUserArn and adds no second user — whether the ClientRequestToken is the one the first create used OR a brand-new token. Only a create that reuses a token with DIFFERENT parameters (e.g. another Name) is refused, with ConflictException and the message "The provided ClientRequestToken is already associated with an existing resource." (fixed text; no request values), leaving the original user untouched.
Emulator: the same-token replay is answered correctly, but the identical request under a FRESH token falls through to the store insert, which reports AlreadyExists, and the handler answers 409 ConflictException, Code "Conflict", message "The resource that you are trying to create already exists." (crate::state::RESOURCE_ALREADY_EXISTS_MESSAGE). The check never reaches the token-reuse assertion because this call throws first.
Why: a client that retries a create after a lost response with a regenerated token — the normal SDK/Terraform/CDK retry shape, since the token is minted per attempt — gets a hard 409 instead of the existing user's ARN, so an idempotent provisioning step becomes a permanent failure and the caller has no way to learn the ARN it already owns without a separate describe.
Fix: the CreateAppInstanceUser handler's insert branch (services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/create_app_instance_user.rs, the state::InsertUser::AlreadyExists arm): an existing user whose persisted members equal the ones this request carries must be reported as the create's own answer rather than as a conflict; the conflict must be kept only for a create that names the same id with DIFFERENT members. State/ARN citations under Traces.

Cause 2 of 4: DescribeAppInstanceUser / UpdateAppInstanceUser on a DELETED AppInstanceUser answer 400 BadRequestException instead of 403 ForbiddenException.
Failing check ids: chime-sdk-identity.create-user-members-read-back-then-delete-removes-user, chime-sdk-identity.deleted-app-instance-user-is-gone-and-its-id-reusable
AWS: Smithy — DescribeAppInstanceUser declares both BadRequestException (HTTP 400, "The input parameters don't match the service's restrictions") and ForbiddenException (HTTP 403, "The client is permanently forbidden from making the request"); UpdateAppInstanceUser declares the same pair. Recorded behavior: after DeleteAppInstanceUser succeeds, a describe or an update addressed to that user's ARN is refused with 403 ForbiddenException and the message "You are not allowed to make this request." — fixed text in full, carrying no value from the request or from state. The parent AppInstance is still live and keeps serving its other users.
Emulator: the delete removes the record but records nothing, so crate::state::unresolved_arn classifies the ARN as NeverExisted and the handler answers 400 BadRequestException, Code "NotFound", message "AppInstanceUser <arn> does not exist" — the same answer it gives for an ARN this service never minted.
Why: every client that polls for a delete to become visible, and every cleanup path that treats "gone" as a success, keys on the 403/ForbiddenException the API documents; a 400 BadRequestException is a client-error class that botocore surfaces as a different exception type, so delete-then-verify loops raise instead of converging and teardown code mistakes a successful delete for a malformed request.
Fix: the crate's one unresolved-ARN rule (src/state/unresolved_arn.rs) together with the child removals that feed it (src/state.rs remove_user, and the expiry collection in src/state/user_expiration.rs): removing a child identity has to leave the store able to say the ARN named a resource it held, so the rule answers the permanent-refusal class for it. Note the open issue 20261228T184013Z-chime-sdk-identity-describeappinstanceuser-wrong-behavior.md describes the same classifier from the inside as a doc/vocabulary inconsistency (severity LOW) and leaves "fix the doc" as an acceptable outcome; it does not state which answer AWS gives, so it does not cover this divergence — the required answer is 403 ForbiddenException with the sentence above.

Cause 3 of 4: DescribeAppInstanceUser on an AppInstanceUser that was never created answers 400 BadRequestException instead of 403 ForbiddenException.
Failing check ids: chime-sdk-identity.create-user-expiration-days-past-maximum-rejected
AWS: Smithy — as in cause 2, the operation declares both shapes. Recorded behavior: DescribeAppInstanceUser addressed to a well-formed AppInstanceUser ARN under a LIVE AppInstance for an id that was never created (here, the id of a create that was correctly refused for ExpirationDays past its maximum) is refused with 403 ForbiddenException, message "You are not allowed to make this request." — the service does not disclose whether the identity exists. The sibling bot space was already settled this way (fixed issue 20261218T055313Z-chime-sdk-identity-describeappinstancebot-on-a-well-formed-but-nonexistent-appinstancebotarn.md).
Emulator: answers 400 BadRequestException, Code "NotFound", message "AppInstanceUser arn:aws:chime:<region>:<account>:app-instance/<instance-id>/user/<user-id> does not exist". Fixed text is "AppInstanceUser " and " does not exist"; the ARN between them is taken from the request. No such message exists in AWS's answer for this operation.
Why: the emulator discloses the non-existence of an identity AWS refuses to talk about, and it does so in the wrong error class, so a caller's "does this user exist?" probe and its negative-path assertions both read the opposite of production.
Fix: the absence arm of the unresolved-ARN rule for the AppInstanceUser addressed resource (src/state/unresolved_arn.rs, classify_unresolved_arn / UnresolvedClass::Absence and absent_resource_sentence), as applied by src/ops/describe_app_instance_user.rs — an AppInstanceUser ARN this store holds nothing under must earn the permanent refusal whichever way it came to resolve to nothing, exactly as the bot space already does.

Cause 4 of 4: RegisterAppInstanceUserEndpoint mints EndpointId as a hyphenated UUID instead of a 64-character lowercase hex id.
Failing check ids: chime-sdk-identity.register-endpoint-allow-messages-outside-enum-rejected
AWS: Smithy says only that RegisterAppInstanceUserEndpoint output EndpointId targets String64 (length 0..64, pattern ".*") — the format is recorded behavior only: every EndpointId the service mints is exactly 64 lowercase hexadecimal characters ([0-9a-f]{64}) with no hyphens, and that id is what DescribeAppInstanceUserEndpoint, DeregisterAppInstanceUserEndpoint and ListAppInstanceUserEndpoints echo.
Emulator: crate::state::new_endpoint_id() returns new_uuid_v4(), so a register answers a 36-character hyphenated UUID; the replay saw an EndpointId of the form "53f2964a-9ff4-4336-94fc-da413529ad24" (the specific value is per-run; the SHAPE is the defect). The check fails on the accepted registration before it can exercise the AllowMessages enum refusal that follows it, so that refusal's wording is still unverified.
Why: a client that validates, stores in a fixed-width column, or round-trips an EndpointId through a pattern derived from production ids rejects every id this emulator mints, and any fixture recorded against AWS no longer matches.
Fix: the endpoint-id minting in the crate's state module (src/state.rs new_endpoint_id) — mint 64 lowercase hex characters rather than delegating to the uuid source the ARN minters use.

## Evidence
Replay evidence, per cause.

Cause 1 — check chime-sdk-identity.create-app-instance-user-same-token-replay-returns-same-user [error]:
  Expected: the third CreateAppInstanceUser (same AppInstanceArn/AppInstanceUserId/Name="Mary Major"/Metadata="replayed-create", NEW ClientRequestToken) answers 201 with the AppInstanceUserArn the first create minted, and ListAppInstanceUsers still shows exactly one user.
  Actual: botocore.errorfactory.ConflictException: An error occurred (ConflictException) when calling the CreateAppInstanceUser operation: The resource that you are trying to create already exists.
  (The same-token replay before it returned the correct ARN, so only the new-token path diverges.)

Cause 2 — check chime-sdk-identity.deleted-app-instance-user-is-gone-and-its-id-reusable [error] and chime-sdk-identity.create-user-members-read-back-then-delete-removes-user [error]:
  Expected after DeleteAppInstanceUser: 403 ForbiddenException, Message "You are not allowed to make this request." from both DescribeAppInstanceUser and UpdateAppInstanceUser on that ARN.
  Actual: botocore.errorfactory.BadRequestException: An error occurred (BadRequestException) when calling the DescribeAppInstanceUser operation: AppInstanceUser arn:aws:chime:us-east-1:<account>:app-instance/<instance-id>/user/departing-member does not exist  (and the same for .../user/member-<suffix> in the second check). HTTP 400, Code NotFound.
  Both checks wrap this read in a wait loop that breaks only on ForbiddenException and re-raises anything else, so the wrong class aborts the check before the reuse-the-id and sibling-retained assertions run.

Cause 3 — check chime-sdk-identity.create-user-expiration-days-past-maximum-rejected [mismatch]:
  The ExpirationDays=5476 create was correctly refused (ValidationException, "1 validation error detected: Value '5476' at 'expirationSettings.expirationDays' failed to satisfy constraint: Member must have value less than or equal to 5475" — that assertion passed).
  Expected next: DescribeAppInstanceUser on the never-created id answers ('ForbiddenException', 'You are not allowed to make this request.').
  Actual: AssertionError: the refused create left a user behind: describe answered ('BadRequestException', 'AppInstanceUser arn:aws:chime:us-east-1:<account>:app-instance/<instance-id>/user/expiring-<suffix> does not exist')

Cause 4 — check chime-sdk-identity.register-endpoint-allow-messages-outside-enum-rejected [mismatch]:
  Expected: re.fullmatch(r"[0-9a-f]{64}", EndpointId) for the accepted RegisterAppInstanceUserEndpoint (Type=GCM, AllowMessages=NONE, ResourceArn = a Pinpoint app ARN).
  Actual: AssertionError: the accepted registration returned EndpointId '53f2964a-9ff4-4336-94fc-da413529ad24' — a 36-character hyphenated UUID.

Code citations (current checkout, services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/):
  src/ops/create_app_instance_user.rs:301-309 — the InsertUser::AlreadyExists arm answering ConflictException with RESOURCE_ALREADY_EXISTS_MESSAGE.
  src/ops/describe_app_instance_user.rs:152-178 — the absent-user branch routing through state::unresolved_arn_refusal and wrapping Absence in BadRequestException.
  src/state/unresolved_arn.rs — the one classifier; its Absence arm carries NOT_FOUND_CODE and the "<Shape> <arn> does not exist" sentence, and only a DELETED AppInstance yields the Forbidden class.
  src/state.rs:1209-1216 — new_endpoint_id() { new_uuid_v4() }.
  src/ops/register_app_instance_user_endpoint.rs:355 — let endpoint_id = crate::state::new_endpoint_id();

## Steps to Reproduce
Against the emulator's chime-sdk-identity endpoint in us-east-1 (all four causes start from one AppInstance):

Setup: POST /app-instances {"Name":"inst","ClientRequestToken":"tok-inst"} -> AppInstanceArn A.

Cause 1:
1. POST /app-instance-users {"AppInstanceArn":A,"AppInstanceUserId":"u1","Name":"Mary Major","Metadata":"replayed-create","ClientRequestToken":"tok-a"} -> 201, AppInstanceUserArn U = A + "/user/u1".
2. Repeat the exact same body with ClientRequestToken "tok-a" -> 201 with U (correct today).
3. Repeat the exact same body with a NEW ClientRequestToken "tok-b". Observed: 409 ConflictException "The resource that you are trying to create already exists." Expected: 201 with U, and ListAppInstanceUsers(A) still showing exactly one user.
4. Then repeat with "tok-a" but Name "Richard Roe": expected 409 ConflictException "The provided ClientRequestToken is already associated with an existing resource." with U unchanged.

Cause 2:
5. DELETE /app-instance-users/{U} -> 204 (A stays live).
6. GET /app-instance-users/{U}. Observed: 400 BadRequestException, Code NotFound, "AppInstanceUser <U> does not exist". Expected: 403 ForbiddenException, "You are not allowed to make this request."
7. PUT /app-instance-users/{U} {"Name":"ghost","Metadata":"after-delete"} — same expectation, same divergence.

Cause 3:
8. GET /app-instance-users/{A + "/user/never-created"} for an id no create ever used. Observed: 400 BadRequestException, Code NotFound, "AppInstanceUser <arn> does not exist". Expected: 403 ForbiddenException, "You are not allowed to make this request."

Cause 4:
9. Create a Pinpoint application P (pinpoint CreateApp) in the same Region and a live AppInstanceUser V under A.
10. POST /app-instance-users/{V}/endpoints {"Name":"kept","Type":"GCM","ResourceArn":P.Arn,"EndpointAttributes":{"DeviceToken":"<token>"},"AllowMessages":"NONE","ClientRequestToken":"tok-ep"}. Observed EndpointId matches ^[0-9a-f-]{36}$ (a UUID). Expected: ^[0-9a-f]{64}$.
