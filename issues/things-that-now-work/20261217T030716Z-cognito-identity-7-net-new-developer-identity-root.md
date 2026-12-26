Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity.developer-token-principal-tags-claim-follows-each-issue cognito-identity.developer-principal-tag-value-over-256-characters-rejected cognito-identity.developer-identifiers-differing-in-case-or-whitespace-mint-separate-identities cognito-identity.developer-token-presented-under-the-developer-provider-key-rejected cognito-identity.get-open-id-token-keyed-by-the-developer-provider-rejected cognito-identity.developer-sign-in-after-unlink-mints-a-new-identity-and-forbids-the-old cognito-identity.developer-token-for-a-new-user-beside-a-linked-login-returns-that-identity cognito-identity.second-developer-user-on-a-held-identity-rejected cognito-identity.get-open-id-token-for-developer-identity-unsigned-or-wrong-secret-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Key: cognito-identity.developer-token-principal-tags-claim-follows-each-issue|run#14|AssertionError|assert c1.get(_TAGS_CLAIM) == {"principal_tags": {"team": ["blue"], "tier": ["gold"]}}, (
Issue-Key: cognito-identity.developer-principal-tag-value-over-256-characters-rejected|run#9|AssertionError|assert claim == {"principal_tags": {"dept": [at_limit]}}, (
Issue-Key: cognito-identity.developer-identifiers-differing-in-case-or-whitespace-mint-separate-identities|run#9|AssertionError|assert claims["amr"] == ["authenticated", _PROVIDER, f"{_PROVIDER}:{pool_id}:{identifier}"], (
Issue-Key: cognito-identity.developer-token-presented-under-the-developer-provider-key-rejected|run#19|AssertionError|assert got == ("InvalidParameterException", "Please provide a valid public provider"), (
Issue-Key: cognito-identity.get-open-id-token-keyed-by-the-developer-provider-rejected|run#12|AssertionError|assert got == ("InvalidParameterException", "Please provide a valid public provider"), (
Issue-Key: cognito-identity.developer-sign-in-after-unlink-mints-a-new-identity-and-forbids-the-old|_until#14|AssertionError|raise AssertionError(f"{what}: last read {value!r}")
Issue-Key: cognito-identity|GetOpenIdTokenForDeveloperIdentity|ResourceConflictException
Issue-Key: cognito-identity.second-developer-user-on-a-held-identity-rejected|_refusal#11|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer.get('IdentityId')!r}")
Issue-Key: cognito-identity.get-open-id-token-for-developer-identity-unsigned-or-wrong-secret-rejected|run#19|AssertionError|assert got == (BAD_SECRET_CODE, BAD_SECRET_MESSAGE), f"a wrong-secret request answered {got!r}"
Issue-Finder-Service: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Commit: 3788fd3a40633bb321950c4849a397654842048a

# cognito-identity: 7 net-new developer-identity root causes — PrincipalTags never reach the token, the amr list carries an extra entry, developer-provider Logins keys are misclassified, link/unlink decisions are inverted, and a bad signature answers the wrong error

> _Note: this issue was identified against the code base at commit `3788fd3a40633bb321950c4849a397654842048a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOpenIdTokenForDeveloperIdentity

## Description
This issue bundles 7 net-new root causes in cognito-identity's developer-authenticated-identity surface. Each cause is numbered and carries its own failing check ids; all seven must be closed before submitting. (Open issues 20261216T210048Z-cognito-identity-sts-... and 20261210T152424Z-cognito-identity-6-net-new-root-causes-... touch neighbouring behavior but carry none of the check ids below — the replay does not mark these checks owned.)

Cause 1 of 7: PrincipalTags passed to GetOpenIdTokenForDeveloperIdentity never reach the minted token.
AWS: PrincipalTags is a map of tag id to tag value (Smithy: GetOpenIdTokenForDeveloperIdentity.PrincipalTags, target PrincipalTags, @length 0..50, key PrincipalTagID @length 1..128, value PrincipalTagValue @length 1..256). The tags it carries appear in the returned OIDC token as the claim "https://aws.amazon.com/tags" with the shape {"principal_tags": {"<tag id>": ["<tag value>"]}}, and each issue of the token carries exactly the tags that issue requested — a value of exactly 256 characters is at the modeled limit and is accepted (a 257-character value is refused by the length rule).
Emulator: the claim is absent from the token entirely — the check reads it as None both for an ordinary two-tag request and for a request whose value is exactly 256 characters long.
Why: principal tags are the mechanism for ABAC on a developer identity; with no tags claim in the token, every sts:AssumeRoleWithWebIdentity session derived from it carries no session tags, so every aws:PrincipalTag-conditioned policy denies.
Fix: the GetOpenIdTokenForDeveloperIdentity handler's token-claims construction (and its PrincipalTagValue length validation, which must refuse only above 256).
Traces: cognito-identity.developer-token-principal-tags-claim-follows-each-issue, cognito-identity.developer-principal-tag-value-over-256-characters-rejected.

Cause 2 of 7: the developer-identity token's amr list carries an extra entry.
AWS: a token minted for a developer identity carries amr = ["authenticated", "<developer provider name>", "<developer provider name>:<identity pool id>:<developer user identifier>"] — exactly three entries, the second and third built from the DeveloperProviderName and the DeveloperUserIdentifier of the request and the pool id (recorded behavior; the model declares only Token as an OIDCToken string).
Emulator: the list has four entries — "cognito-identity.amazonaws.com" is inserted after "authenticated", so amr reads ["authenticated", "cognito-identity.amazonaws.com", "<provider>", "<provider>:<pool id>:<user>"].
Why: role trust policies and role mappings written against cognito-identity.amazonaws.com:amr — in particular ForAllValues conditions, which fail as soon as an unexpected value is present — evaluate differently than on AWS, so sessions that should be granted are denied (or the reverse).
Fix: the amr claim construction in the GetOpenIdTokenForDeveloperIdentity handler.
Traces: cognito-identity.developer-identifiers-differing-in-case-or-whitespace-mint-separate-identities.

Cause 3 of 7: a developer provider name used as a Logins KEY is refused with the wrong class and message.
AWS: the developer provider name is not a public provider, so presenting it as a Logins key — to GetOpenIdToken, or to GetCredentialsForIdentity with a developer token as the value — is refused 400 InvalidParameterException with the message "Please provide a valid public provider" (Smithy: both operations declare InvalidParameterException, httpError 400; the message is recorded behavior). The message is entirely fixed text.
Emulator: the call is refused 403 NotAuthorizedException instead — "Logins don't match. Please include at least one valid login for this identity or identity pool." when the key alone is presented, and "Invalid login token. Not a Cognito token." when a developer token is presented under that key. Both the HTTP status (403 vs 400), the error code and the message diverge.
Why: the caller is told it is unauthorized rather than that it used a malformed parameter, so an SDK retry/credential-refresh path fires on what is a permanent request defect, and the developer never learns the developer provider cannot be a Logins key.
Fix: the Logins-key classification shared by GetOpenIdToken and GetCredentialsForIdentity — a key equal to the pool's DeveloperProviderName must raise InvalidParameterException.
Traces: cognito-identity.developer-token-presented-under-the-developer-provider-key-rejected, cognito-identity.get-open-id-token-keyed-by-the-developer-provider-rejected.

Cause 4 of 7: an unlinked identity is not left DISABLED.
AWS: after UnlinkDeveloperIdentity, the identity that lost its developer login is retained but marked: DescribeIdentity reports 'DISABLED' among its Logins, and a later developer sign-in for the same user mints a NEW identity while the old one no longer vends (Smithy: UnlinkDeveloperIdentity{IdentityId, IdentityPoolId, DeveloperProviderName, DeveloperUserIdentifier} all required, returns Unit; the DISABLED marker is recorded behavior).
Emulator: the unlinked identity's Logins stay empty — it never reads as DISABLED (the check polled DescribeIdentity and last read []).
Why: a client cannot distinguish an identity that was deliberately unlinked from a fresh guest, so revoked identities look reusable and the "forbid the old identity" guarantee of an unlink is lost.
Fix: UnlinkDeveloperIdentity/UnlinkIdentity must replace the identity's login set with the disabled marker in identity state, and DescribeIdentity/ListIdentities must project it. Related open issue 20261029T230931Z-cognito-identity-identity-merge-and-login-list-state.md records the same marker from the wire corpus.
Traces: cognito-identity.developer-sign-in-after-unlink-mints-a-new-identity-and-forbids-the-old.

Cause 5 of 7: a new developer user presented beside an already-linked login is refused ResourceConflictException.
AWS: GetOpenIdTokenForDeveloperIdentity for a developer user that is not yet registered, presented together with a login that is already linked to an identity, SUCCEEDS: it returns that identity's IdentityId with a Token and links the new developer user to it (Smithy: the operation declares ResourceConflictException 409 and DeveloperUserAlreadyRegisteredException 400, neither of which applies to a new user joining an identity it is allowed to join).
Emulator: the call is refused 409 ResourceConflictException "Cannot link these logins."
Why: the normal path for attaching a developer identifier to an already-federated user fails, so applications cannot associate their own user ids with Cognito identities at all.
Fix: the identity-resolution/linking branch of the GetOpenIdTokenForDeveloperIdentity handler.
Traces: cognito-identity.developer-token-for-a-new-user-beside-a-linked-login-returns-that-identity.

Cause 6 of 7: a SECOND developer user on an identity that already holds one is accepted.
AWS: an identity may hold only one developer user per developer provider; asking GetOpenIdTokenForDeveloperIdentity to register a second DeveloperUserIdentifier against an IdentityId that already has one is REFUSED (recorded behavior; the operation's modeled refusals for this class are ResourceConflictException 409 / DeveloperUserAlreadyRegisteredException 400).
Emulator: the call succeeds and returns an IdentityId, so the second user is silently linked.
Why: two distinct application users collapse onto one Cognito identity and share its credentials and per-identity data — a cross-tenant leak — and the uniqueness invariant the API documents is unenforceable.
Fix: the developer-user uniqueness check in the GetOpenIdTokenForDeveloperIdentity handler and the identity state that records developer links. Note this cause is the mirror of cause 5: one refusal is missing where AWS refuses, the other is raised where AWS succeeds; fixing them together requires the full link-decision table, not a single flipped branch.
Traces: cognito-identity.second-developer-user-on-a-held-identity-rejected.

Cause 7 of 7: a request signed with the wrong secret answers the wrong error code and message.
AWS: a SigV4 request whose signature was computed with a wrong secret key is refused 403 with code InvalidSignatureException and the message "The request signature we calculated does not match the signature you provided. Check your AWS Secret Access Key and signing method. Consult the service documentation for details." — entirely fixed text (recorded behavior; this is the common SigV4 refusal, not an operation-modeled error).
Emulator: it answers code 'SignatureDoesNotMatch' with the message 'The request signature does not match' — a different error code and a truncated message.
Why: clients and SDK retry/credential-refresh logic key on the InvalidSignatureException code; an unknown code is classified as a generic client error, so clock-skew and stale-credential remediation never runs, and the message no longer tells the caller which key to check.
Fix: the request-authentication layer's SigV4 refusal mapping (shared by every cognito-identity operation that requires auth).
Traces: cognito-identity.get-open-id-token-for-developer-identity-unsigned-or-wrong-secret-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 (cognito-identity 305/331):
- developer-token-principal-tags-claim-follows-each-issue: "first token tag claim was None, expected team=blue and tier=gold" (claim "https://aws.amazon.com/tags" expected {"principal_tags": {"team": ["blue"], "tier": ["gold"]}}).
- developer-principal-tag-value-over-256-characters-rejected: "a 256-character tag value reached the token as None" (expected {"principal_tags": {"dept": [<256-char value>]}}).
- developer-identifiers-differing-in-case-or-whitespace-mint-separate-identities: amr was ['authenticated', 'cognito-identity.amazonaws.com', '<provider>', '<provider>:<pool id>:<user>'], expected ['authenticated', '<provider>', '<provider>:<pool id>:<user>'].
- developer-token-presented-under-the-developer-provider-key-rejected: got ('NotAuthorizedException', 'Invalid login token. Not a Cognito token.'), expected ('InvalidParameterException', 'Please provide a valid public provider').
- get-open-id-token-keyed-by-the-developer-provider-rejected: got ('NotAuthorizedException', "Logins don't match. Please include at least one valid login for this identity or identity pool."), expected ('InvalidParameterException', 'Please provide a valid public provider').
- developer-sign-in-after-unlink-mints-a-new-identity-and-forbids-the-old: "the unlinked identity never read as DISABLED: last read []".
- developer-token-for-a-new-user-beside-a-linked-login-returns-that-identity: [error] ResourceConflictException — "An error occurred (ResourceConflictException) when calling the GetOpenIdTokenForDeveloperIdentity operation: Cannot link these logins."; AWS returns 200 with the owning identity's IdentityId.
- second-developer-user-on-a-held-identity-rejected: "the call was expected to be refused but returned '<region>:<guid>'".
- get-open-id-token-for-developer-identity-unsigned-or-wrong-secret-rejected: got ('SignatureDoesNotMatch', 'The request signature does not match'), expected ('InvalidSignatureException', 'The request signature we calculated does not match the signature you provided. Check your AWS Secret Access Key and signing method. Consult the service documentation for details.').
Smithy (com.amazonaws.cognitoidentity): GetOpenIdTokenForDeveloperIdentity{IdentityPoolId required, IdentityId, Logins required (LoginsMap 0..10), PrincipalTags (0..50, PrincipalTagID 1..128 -> PrincipalTagValue 1..256), TokenDuration 1..86400} -> {IdentityId, Token}; errors DeveloperUserAlreadyRegisteredException 400, InvalidParameterException 400, NotAuthorizedException 403, ResourceConflictException 409, ResourceNotFoundException 404. UnlinkDeveloperIdentity requires IdentityId/IdentityPoolId/DeveloperProviderName/DeveloperUserIdentifier and returns Unit. The token's amr/tags claims and the DISABLED marker are recorded behavior only.

## Steps to Reproduce
1. Call GetOpenIdTokenForDeveloperIdentity with PrincipalTags={'team':'blue','tier':'gold'}, decode the returned Token and read the 'https://aws.amazon.com/tags' claim; repeat with a value of exactly 256 characters (cognito-identity.developer-token-principal-tags-claim-follows-each-issue, cognito-identity.developer-principal-tag-value-over-256-characters-rejected).
2. Mint a developer token and read its amr claim; it must have exactly three entries (cognito-identity.developer-identifiers-differing-in-case-or-whitespace-mint-separate-identities).
3. Call GetOpenIdToken with Logins keyed by the pool's DeveloperProviderName, and GetCredentialsForIdentity with a developer token under that same key; both must be InvalidParameterException 'Please provide a valid public provider' (cognito-identity.developer-token-presented-under-the-developer-provider-key-rejected, cognito-identity.get-open-id-token-keyed-by-the-developer-provider-rejected).
4. UnlinkDeveloperIdentity an identity, then poll DescribeIdentity for 'DISABLED' in Logins and sign the same developer user in again (cognito-identity.developer-sign-in-after-unlink-mints-a-new-identity-and-forbids-the-old).
5. Link a public-provider login to an identity, then call GetOpenIdTokenForDeveloperIdentity for an unregistered developer user together with that login — it must return the owning IdentityId (cognito-identity.developer-token-for-a-new-user-beside-a-linked-login-returns-that-identity).
6. Register one developer user on an identity, then call GetOpenIdTokenForDeveloperIdentity with the same IdentityId and a second DeveloperUserIdentifier — it must be refused (cognito-identity.second-developer-user-on-a-held-identity-rejected).
7. Call GetOpenIdTokenForDeveloperIdentity with credentials whose secret key is wrong and compare the error code and message (cognito-identity.get-open-id-token-for-developer-identity-unsigned-or-wrong-secret-rejected).
