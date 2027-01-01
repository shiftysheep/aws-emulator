Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.delete-user-in-secondary-replica-region-rejected cognito-idp.get-device-in-inactive-replica-region-rejected-until-activated cognito-idp.get-tokens-from-refresh-token-in-inactive-replica-rejected cognito-idp.get-user-auth-factors-in-inactive-replica-region-rejected-until-activated cognito-idp.get-user-on-inactive-replica-rejected-until-active cognito-idp.global-sign-out-in-inactive-replica-region-rejected-until-activated cognito-idp.list-webauthn-credentials-in-inactive-replica-region-rejected cognito-idp.set-user-settings-in-replica-region-rejected cognito-idp.user-pool-replica-lifecycle cognito-idp.user-pool-replica-update-lifecycle
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.delete-user-in-secondary-replica-region-rejected|_refused#29|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: cognito-idp.get-device-in-inactive-replica-region-rejected-until-activated|_refusal#30|AssertionError|raise AssertionError(f"expected the call to be refused; it answered keys {sorted(answer)!r}")
Issue-Key: cognito-idp.get-tokens-from-refresh-token-in-inactive-replica-rejected|_refusal#36|AssertionError|raise AssertionError(f"the call was expected to be refused but returned keys {sorted(answer)!r}")
Issue-Key: cognito-idp.get-user-auth-factors-in-inactive-replica-region-rejected-until-activated|_refusal#25|AssertionError|raise AssertionError(f"expected the call to be refused; it answered keys {sorted(answer)!r}")
Issue-Key: cognito-idp.get-user-on-inactive-replica-rejected-until-active|_refused#25|AssertionError|raise AssertionError(f"the call was accepted where a refusal was expected: {answer!r}")
Issue-Key: cognito-idp.global-sign-out-in-inactive-replica-region-rejected-until-activated|_refused#33|AssertionError|raise AssertionError(f"expected a refusal, the call returned {answer!r}")
Issue-Key: cognito-idp.list-webauthn-credentials-in-inactive-replica-region-rejected|_error_of#34|AssertionError|raise AssertionError(f"expected a refusal, the call answered {answer!r}")
Issue-Key: cognito-idp.set-user-settings-in-replica-region-rejected|_refusal#25|AssertionError|raise AssertionError(f"expected a refusal, the call answered {answer!r}")
Issue-Key: cognito-idp.user-pool-replica-lifecycle|run#16|AssertionError|assert status == "INACTIVE", (
Issue-Key: cognito-idp.user-pool-replica-update-lifecycle|_poll_until#19|AssertionError|raise AssertionError(f"condition not met within {timeout_s}s, last value={value!r}")
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 694f5b24bc5446b0195cc53f6d1cd45058c7ec27

# cognito-idp: a secondary replica Region serves eight token-authenticated operations instead of refusing them, and the replica status machine never settles (3 causes)

> _Note: this issue was identified against the code base at commit `694f5b24bc5446b0195cc53f6d1cd45058c7ec27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetUser

## Description
Three distinct root causes in the cognito-idp multi-Region replica surface, each grounded in failing behavioral checks of this run. They are numbered; all three must be closed before this issue is submitted.

Context a fixer needs: the RESOLVED issue 20261229T150238Z-cognito-idp-10-net-new-causes-replica-regions.md described causes 1 and 2/3 below (its Cause 1 and Cause 2) and is filed as fixed, yet every one of its grounding checks fails again in this run with the same assertions, so neither the Region gate nor the replica state machine it describes is in force. A resolved issue does not cover these failures, which is why they are filed here. Related but NOT covering: 20261208T134020Z-cognito-idp-an-active-replica-region-accepts-deleteuserattributes.md carries DeleteUserAttributes only, and 20261219T213048Z-cognito-idp-2-net-new-causes-revoketoken-is.md carries RevokeToken and the token-based device calls only; none of the operations below is in either.

Cause 1 of 3: a Region that holds only a replica of a user pool serves token-authenticated (self-service) operations instead of refusing them.
AWS: Smithy models OperationNotEnabledException (errorKind client, httpError 400) on DeleteUser, GetUser, GetUserAuthFactors, GetDevice, GlobalSignOut, SetUserSettings, ListWebAuthnCredentials and GetTokensFromRefreshToken, and documents the shape as "This exception is thrown when an operation is not available in the current region or for the current user pool configuration. This can occur when attempting to perform operations that are not supported in secondary replica regions." Against the endpoint of a Region that is a secondary replica of the pool created by CreateUserPoolReplica — whether that replica is INACTIVE or ACTIVE — each of these operations is refused with HTTP 400, error code OperationNotEnabledException and the message "This operation is not enabled in this region for this User Pool". That message is entirely fixed text: it takes no name, id, value or limit from the request or from state. The same calls against the pool's home Region keep succeeding, and the replica Region does answer the reads it is allowed to answer (AdminGetUser mirrors the directory there), so this is a per-operation Region gate, not a pool-not-found condition.
Emulator: every one of those calls, issued against the replica Region's endpoint for the replicated pool, answers HTTP 200 with a normal payload — DeleteUser, GlobalSignOut and SetUserSettings return empty success bodies; GetUser returns Username/UserAttributes; GetDevice returns Device; GetUserAuthFactors returns Username/ConfiguredUserAuthFactors; ListWebAuthnCredentials returns Credentials; GetTokensFromRefreshToken returns AuthenticationResult.
Why: a client relying on AWS's Region scoping of a replicated pool reads and MUTATES directory state through a Region AWS refuses — it can delete a user, sign them out globally and rewrite their MFA options in a replica Region — so a replica looks writable, and any client that branches on OperationNotEnabledException to fail over to the primary Region never takes that branch.
Fix: the Region-scoping gate ahead of these operations' handlers in the cognito-idp ops layer, driven by the pool's replica state, must answer OperationNotEnabledException for a request served in a Region that is only a replica of the pool.
Traces: cognito-idp.delete-user-in-secondary-replica-region-rejected, cognito-idp.get-device-in-inactive-replica-region-rejected-until-activated, cognito-idp.get-tokens-from-refresh-token-in-inactive-replica-rejected, cognito-idp.get-user-auth-factors-in-inactive-replica-region-rejected-until-activated, cognito-idp.get-user-on-inactive-replica-rejected-until-active, cognito-idp.global-sign-out-in-inactive-replica-region-rejected-until-activated, cognito-idp.list-webauthn-credentials-in-inactive-replica-region-rejected, cognito-idp.set-user-settings-in-replica-region-rejected.

Cause 2 of 3: a freshly created replica never settles INACTIVE — it leaves the ListUserPoolReplicas listing instead.
AWS: recorded behavior (the model states only that CreateUserPoolReplica returns a UserPoolReplica and ListUserPoolReplicas returns UserPoolReplicas entries carrying RegionName and Status). A replica created with CreateUserPoolReplica is reported by ListUserPoolReplicas continuously: CREATING while it provisions, then INACTIVE. ACTIVE is reached only by asking for it with UpdateUserPoolReplica.
Emulator: ListUserPoolReplicas does list the replica on the read taken immediately after CreateUserPoolReplica, and the next status read finds the region absent from UserPoolReplicas altogether — the status reads as absent rather than ever reading CREATING or INACTIVE.
Why: a client polling ListUserPoolReplicas for a usable replica never sees one, so replica provisioning cannot be driven to completion and nothing downstream (activation, the Region gate of cause 1, replica-aware failover) can be reached.
Fix: the replica state machine behind CreateUserPoolReplica and the state ListUserPoolReplicas reads — a created replica must persist in the listing and settle INACTIVE.
Traces: cognito-idp.user-pool-replica-lifecycle.

Cause 3 of 3: a deleted replica stays DELETING and is not removed from the listing.
AWS: recorded behavior. DeleteUserPoolReplica leaves the replica listed as DELETING for a while and then drops it from ListUserPoolReplicas entirely; UpdateUserPoolReplica naming that Region afterwards is refused with HTTP 404 ResourceNotFoundException and the fixed message "Replica not found in the requested region".
Emulator: after the replica has been taken ACTIVE, deactivated and deleted, the status read following DeleteUserPoolReplica still reads DELETING and the entry is not removed. Hypothesis: DELETING is a terminal state in the emulator's replica state machine. Scope note for the fixer: this check's final poll was handed a zero-second budget because the run's own time budget had been spent on the earlier legs, so the evidence here is the single post-delete read, not a long wait; confirm by polling ListUserPoolReplicas after the delete until the entry disappears.
Why: a client cannot tell a replica teardown has finished, so it can neither re-create the replica in that Region nor delete the pool (DeleteUserPool of a pool that still has replicas is refused), and cleanup never completes.
Fix: the same replica state machine, in the DeleteUserPoolReplica path — a deleted replica must leave the listing, after which UpdateUserPoolReplica on it answers ResourceNotFoundException.
Traces: cognito-idp.user-pool-replica-update-lifecycle.

## Evidence
Cause 1 (each call issued against the second Region's cognito-idp endpoint for the replicated pool, expected (OperationNotEnabledException, "This operation is not enabled in this region for this User Pool")):
- DeleteUser answered HTTP 200 with an empty body: "the call was expected to be refused but returned {'ResponseMetadata': {...'HTTPStatusCode': 200...}}".
- GetUser answered HTTP 200: "the call was accepted where a refusal was expected: {'Username': '<user>', 'UserAttributes': [...], ...}".
- GetDevice answered keys ['Device', 'ResponseMetadata'].
- GetUserAuthFactors answered keys ['ConfiguredUserAuthFactors', 'ResponseMetadata', 'Username'].
- GlobalSignOut answered HTTP 200 with an empty body.
- ListWebAuthnCredentials answered {'Credentials': []} at HTTP 200.
- GetTokensFromRefreshToken answered keys ['AuthenticationResult', 'ResponseMetadata'].
- SetUserSettings answered HTTP 200 with an empty body.
Cause 2: "AssertionError: expected a freshly created replica to settle INACTIVE, got None" — None is the check's reading for "this Region is not in the UserPoolReplicas list", and the earlier assertion that the Region IS listed right after the create had passed.
Cause 3: "AssertionError: condition not met within 0.0s, last value='DELETING'" on the post-DeleteUserPoolReplica poll; the preceding INACTIVE -> ACTIVE -> INACTIVE transitions were observed on independent ListUserPoolReplicas reads.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite.
2. Cause 1: create a user pool with a customer-managed multi-Region KMS key, CreateUserPoolReplica into a second Region, wait until the replica Region mirrors the user (AdminGetUser there answers), then call DeleteUser / GetUser / GetUserAuthFactors / GetDevice / GlobalSignOut / SetUserSettings / ListWebAuthnCredentials / GetTokensFromRefreshToken against the second Region's endpoint with a token minted by the home Region — each answers HTTP 200 instead of HTTP 400 OperationNotEnabledException "This operation is not enabled in this region for this User Pool".
3. Cause 2: CreateUserPoolReplica, then poll ListUserPoolReplicas for that RegionName — the entry is present on the first read and absent on the next, and never reports CREATING or INACTIVE.
4. Cause 3: take a replica to ACTIVE with UpdateUserPoolReplica, back to INACTIVE, call DeleteUserPoolReplica and poll ListUserPoolReplicas — the entry stays DELETING and is never removed; UpdateUserPoolReplica on it should then answer ResourceNotFoundException "Replica not found in the requested region".
