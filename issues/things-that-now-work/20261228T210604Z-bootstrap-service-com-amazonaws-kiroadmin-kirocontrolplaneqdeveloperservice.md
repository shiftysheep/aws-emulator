Issue-Severity: CRITICAL
Issue-Gap-Class: missing
Issue-Finder-Service: com.amazonaws.kiroadmin#KiroControlPlaneQDeveloperService
Issue-Commit: 09b7a1946b31c57011ba455eb44a39b1bde84f78

# Bootstrap the Kiro Admin (KiroControlPlaneQDeveloperService) emulator

_Filed: 2026-12-28T21:06:04Z_
_Operation: service-com-amazonaws-kiroadmin-kirocontrolplaneqdeveloperservice | Class: missing_

> _Note: this issue was identified against the code base at commit `09b7a1946b31c57011ba455eb44a39b1bde84f78`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every one of the 16 operations in this crate is an unmodified scaffold that answers HTTP 501 `NotImplemented`, and `src/state.rs` holds no fields at all (`// TODO: add service-specific state fields`). This issue defines the FIRST, SMALL slice to implement: the lifecycle of the service's primary resource, the **Profile**, plus one profile-scoped read.

Implement these 5 operations, in this order, all backed by the shared engine store reached via `crate::state::service_state(&*self.engine)`:

1. **CreateProfile** — input `identitySource` (IdentitySource union: `ssoIdentitySource`/`externalIdentitySource`, required), `profileName` (required, 1..100, `^[a-zA-Z][a-zA-Z0-9_-]*$`), `description`, `referenceTrackerConfiguration` (required; member `recommendationsWithReferences` = ALLOW|BLOCK), `clientToken` (@idempotencyToken), `kmsKeyArn`, `tags` (0..50 Tag{key,value}). Output: `profileArn` (required) — must be a freshly minted ARN matching the modeled pattern `^arn:[-.a-z0-9]{1,63}:(codewhisperer|transform):[-.a-z0-9]{1,63}:\d{12}:profile\/([a-zA-Z0-9]{12}|[a-z0-9]{24})$`, and the profile record must be STORED under that ARN. Re-creating the same `profileName` must raise `ConflictException`; repeating the same `clientToken` must return the SAME `profileArn` without creating a second profile.
2. **ListProfiles** — input `maxResults`, `nextToken`. Output `profiles` (required list<Profile>) built from the store, each `Profile{arn, identityDetails, profileName, description, status, creditPools}`; `status` is a ProfileStatus value (`ACTIVE` once created). Honor `maxResults` and return/accept an opaque `nextToken` matching the modeled base64 pattern; a token must resume where the previous page ended.
3. **UpdateProfile** — input `profileArn` (required), optional `profileName`, `description`, `referenceTrackerConfiguration`, `kmsKeyArn`. Must mutate the stored record (only the members present) and return the same `profileArn`. Unknown ARN → `ResourceNotFoundException`.
4. **ListUsers** — input `profileArn` (required), `maxResults`, `nextToken`; output `users` (required list<User>, each `User{userId, name, fullName}`) read from the profile's stored user set (empty list for a fresh profile is correct). Unknown `profileArn` → `ResourceNotFoundException`, which is what proves the read is state-backed rather than canned.
5. **DeleteProfile** — input `profileArn` (required), empty output. Must remove the record; a second DeleteProfile on the same ARN → `ResourceNotFoundException`, and ListProfiles must no longer contain it.

Every one of these must compute its response from persisted state: no canned bodies, no echoing the input back, and no minting an ARN that is never stored. A CreateProfile followed by ListProfiles must show exactly what was created; an UpdateProfile must be visible to the next ListProfiles; a DeleteProfile must make it gone.

## State Model

In `ComAmazonawsKiroadminKirocontrolplaneqdeveloperserviceState` (`src/state.rs`):

- `profiles: BTreeMap<String /* profileArn */, ProfileRecord>` — ordered so pagination is stable.
- `profile_names: BTreeMap<String /* profileName */, String /* profileArn */>` — the uniqueness index backing CreateProfile's `ConflictException`.
- `create_tokens: HashMap<String /* clientToken */, String /* profileArn */>` — idempotency replay for CreateProfile.
- `ProfileRecord { arn: String, profile_name: String, description: Option<String>, identity_source: IdentitySource, identity_details: Option<IdentityDetails>, status: ProfileStatus, reference_tracker: ReferenceTrackerConfiguration, kms_key_arn: Option<String>, tags: Vec<Tag>, credit_pools: Vec<CreditPool>, users: BTreeMap<String /* userId */, UserRecord>, groups: BTreeMap<String /* groupId */, GroupRecord> }`
- `UserRecord { user_id: String, name: Option<String>, full_name: Option<Name> }` (the `User` shape's members) — `groups`/`GroupRecord` may stay empty in this slice; they are the hook the later ListGroups/BatchDescribeGroups work fills in.

The remaining 11 operations (CreateAssignment, DeleteAssignment, ListAssignments, UpdateAssignment, ListCreditPurchases, ListUsageLimits, SetUsageLimit, BatchDescribeGroups, ListGroups, GetPaymentModelEligibility, BatchDescribeUsers) stay 501 for now and are tracked as individual gap issues.

## Evidence

All 16 handlers are scaffolds — e.g. `services/service-com-amazonaws-kiroadmin-kirocontrolplaneqdeveloperservice/src/ops/create_profile.rs:4`: `//! SCAFFOLDED, NOT IMPLEMENTED: this operation answers HTTP 501 `NotImplemented` and` (same line in delete_profile.rs:4, list_profiles.rs:4, update_profile.rs:4, list_users.rs:4 and the other 11 files).

No state exists: `services/.../src/state.rs:8` — `// TODO: add service-specific state fields` inside `pub struct ComAmazonawsKiroadminKirocontrolplaneqdeveloperserviceState`.

Contract quoted from `services/.../OPERATIONS.md`:
- line 96-97 (CreateProfile): "**Input:** `identitySource` (IdentitySource, required), `profileName` (string, len 1..100, pattern ^[a-zA-Z][a-zA-Z0-9_-]*$, required), `description` ..., `referenceTrackerConfiguration` (ReferenceTrackerConfiguration, required), `clientToken` (string, len 1..256, @idempotencyToken), `kmsKeyArn` ..., `tags` (list<Tag>, len 0..50)" / "**Output:** `profileArn` (string, ... required)".
- line 108-110 (ListProfiles): "**Traits:** @paginated(inputToken=nextToken, outputToken=nextToken, items=profiles), @readonly" ... "**Output:** `profiles` (list<Profile>, required), `nextToken`".
- line 115-116 (UpdateProfile): "**Input:** `profileArn` (..., required), `profileName`, `description`, `referenceTrackerConfiguration`, `kmsKeyArn`" / "**Output:** `profileArn` (..., required)".
- line 129-130 (ListUsers): "**Input:** `profileArn` (..., required), `maxResults`, `nextToken`" / "**Output:** `users` (list<User>, required)".
- line 102-104 (DeleteProfile): "**Input:** `profileArn` (..., required)" / "**Output:** (no members)" / errors include `ConflictException (HTTP 409)`, `ResourceNotFoundException (HTTP 404)`.

Smithy shape members for the stored record — `Profile`: "arn ... The Amazon Resource Name (ARN) of the profile", "identityDetails ... The identity source that the profile's users and groups come from", "profileName", "description", "status", "creditPools ... The profile's credit pool. Absent until the credit pool is created."; `ProfileStatus` values `[ACTIVE, CREATING, CREATE_FAILED, UPDATING, UPDATE_FAILED, DELETING, DELETE_FAILED]`; `User`: "userId ... The user's ID in your external identity provider", "name", "fullName".

Wire protocol from `services/.../OPERATIONS.md:10-11`: "**Protocol:** `awsJson1_0`" / "`POST /` with header `X-Amz-Target: KiroControlPlaneQDeveloperService.<OperationName>`".

## Steps to Reproduce

1. POST / with `X-Amz-Target: KiroControlPlaneQDeveloperService.CreateProfile` and body {"profileName":"demo","identitySource":{"ssoIdentitySource":{"instanceArn":"arn:aws:sso:::instance/ssoins-1234567890abcdef","ssoRegion":"us-east-1"}},"referenceTrackerConfiguration":{"recommendationsWithReferences":"BLOCK"},"description":"demo profile"} — expect 200 with a `profileArn` matching the modeled profile-ARN pattern; today it answers 501 NotImplemented.
2. Repeat the identical CreateProfile call with the same `clientToken` — expect the SAME `profileArn` and still only one profile; call it with the same `profileName` but a new token — expect ConflictException (409).
3. Call ListProfiles with no parameters — expect `profiles` to contain exactly one entry whose `arn` equals the returned `profileArn`, `profileName` == "demo", `description` == "demo profile", `status` == "ACTIVE".
4. Call UpdateProfile with that `profileArn` and {"description":"renamed"} — expect 200 returning the same `profileArn`; then ListProfiles must show `description` == "renamed" and an unchanged `profileName`.
5. Call ListUsers with that `profileArn` — expect 200 with `users: []`; call it with a syntactically valid but unknown profile ARN — expect ResourceNotFoundException (404), not an empty success.
6. Create a second profile, then call ListProfiles with {"maxResults":1} — expect 1 profile plus a `nextToken`, and passing that token back must return the OTHER profile and no duplicate.
7. Call DeleteProfile with the first `profileArn` — expect 200; then ListProfiles must no longer list it and a second DeleteProfile on the same ARN must raise ResourceNotFoundException (404).
