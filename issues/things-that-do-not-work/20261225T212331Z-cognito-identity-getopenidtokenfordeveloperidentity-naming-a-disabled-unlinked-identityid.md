Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity.developer-sign-in-after-unlink-mints-a-new-identity-and-forbids-the-old
Issue-Shape-Id: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Key: cognito-identity.developer-sign-in-after-unlink-mints-a-new-identity-and-forbids-the-old|_refusal#16|AssertionError|raise AssertionError(f"the call was expected to be refused but returned keys {sorted(answer)}")
Issue-Finder-Service: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Commit: e6bfc274584265575f8fe5c1dc2a6674f760ee11

# cognito-identity: GetOpenIdTokenForDeveloperIdentity naming a DISABLED (unlinked) IdentityId succeeds instead of refusing with NotAuthorizedException

> _Note: this issue was identified against the code base at commit `e6bfc274584265575f8fe5c1dc2a6674f760ee11`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOpenIdTokenForDeveloperIdentity

## Description
Cause 1 of 1: after UnlinkDeveloperIdentity has detached the developer identifier from an identity, the emulator still honours a GetOpenIdTokenForDeveloperIdentity request that explicitly names that now-unlinked identity, minting a fresh OIDC token for it instead of refusing the call. Failing check: cognito-identity.developer-sign-in-after-unlink-mints-a-new-identity-and-forbids-the-old.

AWS: UnlinkDeveloperIdentity removes the DeveloperProviderName/DeveloperUserIdentifier link from the named IdentityId; the identity is left with no linked logins and DescribeIdentity then reports Logins == ["DISABLED"] (Smithy: DescribeIdentity output member Logins -> LoginsList; UnlinkDeveloperIdentity input requires IdentityId, IdentityPoolId, DeveloperProviderName, DeveloperUserIdentifier). A subsequent GetOpenIdTokenForDeveloperIdentity that passes IdentityId = that disabled identity together with Logins = {<developer provider>: <identifier>} is refused, because the named identity no longer carries any login that matches the supplied Logins map. Smithy: GetOpenIdTokenForDeveloperIdentity declares error NotAuthorizedException (client, httpError 403). The recorded refusal is HTTP 403, error code "NotAuthorizedException", message "Logins don't match. Please include at least one valid login for this identity or identity pool." — that message is entirely fixed text for this error class (it carries no request- or state-derived values).

Emulator: the same call returns 200 with a full GetOpenIdTokenForDeveloperIdentityResponse — the replay reports "the call was expected to be refused but returned keys ['IdentityId', 'Token']". The emulator's DISABLED bookkeeping is itself correct (DescribeIdentity does settle on Logins == ["DISABLED"] before the refused call is attempted), so the defect is purely that the token-minting path does not consult the named identity's link state: it accepts any syntactically valid IdentityId belonging to the pool and vends a token for it.

Why: a client relying on AWS's behavior treats a successful GetOpenIdTokenForDeveloperIdentity for an explicitly named identity as proof that the identity is still linked to the developer identifier it signed in with. Against the emulator, an identity that has been deliberately unlinked — the mechanism applications use to revoke a federated user's association, e.g. on account deletion or re-provisioning — keeps vending valid OIDC tokens under its old IdentityId. Every downstream exchange (GetCredentialsForIdentity / AssumeRoleWithWebIdentity) therefore keeps succeeding for a subject the application believes it has revoked, so the unlink has no security effect and no error-handling path for NotAuthorizedException is ever exercised in testing.

Fix: in the GetOpenIdTokenForDeveloperIdentity handler of the cognito-identity service crate (the developer-identity token path and the identity-link state it reads). Before minting a token, when the request names an IdentityId, the handler must check that identity's linked logins and refuse with NotAuthorizedException (403) and the message above whenever the named identity carries none of the logins supplied in the request — in particular when it is in the DISABLED state left by UnlinkDeveloperIdentity. The request's Logins map must continue to mint/resolve a NEW identity when no IdentityId is named, which the same check must not disturb.

Traces: cognito-identity.developer-sign-in-after-unlink-mints-a-new-identity-and-forbids-the-old (assertion at check line 126, _refusal helper line 41).

Related but distinct open issue (does not cover this): 20261222T141738Z-cognito-identity-sts-cognito-identity-the-oidc-token-getopenidtokenfordeveloperidentity-mints-carries.md concerns the `iss` claim inside the minted token, not whether the call is refused at all.

## Evidence
Expected (AWS): GetOpenIdTokenForDeveloperIdentity(IdentityPoolId=<pool>, IdentityId=<identity just unlinked>, Logins={"login.examplecorp.staff": "richard.roe"}) -> HTTP 403, Error.Code = "NotAuthorizedException", Error.Message = "Logins don't match. Please include at least one valid login for this identity or identity pool." (fixed text; no variable parts).

Actual (emulator): HTTP 200 with a response body containing keys ['IdentityId', 'Token'] — a freshly minted OIDC token for the unlinked identity. Replay output: AssertionError: the call was expected to be refused but returned keys ['IdentityId', 'Token'].

State at the time of the call is correct in the emulator: DescribeIdentity(IdentityId=<old id>) already returned Logins == ["DISABLED"], so the link removal was recorded; only the token-minting path ignores it.

## Steps to Reproduce
1. CreateIdentityPool with AllowUnauthenticatedIdentities=false and DeveloperProviderName="login.examplecorp.staff".
2. GetOpenIdTokenForDeveloperIdentity(IdentityPoolId=<pool>, Logins={"login.examplecorp.staff": "richard.roe"}) -> note the returned IdentityId as OLD.
3. UnlinkDeveloperIdentity(IdentityId=OLD, IdentityPoolId=<pool>, DeveloperProviderName="login.examplecorp.staff", DeveloperUserIdentifier="richard.roe").
4. Poll DescribeIdentity(IdentityId=OLD) until Logins == ["DISABLED"] (the emulator does reach this).
5. Call GetOpenIdTokenForDeveloperIdentity(IdentityPoolId=<pool>, IdentityId=OLD, Logins={"login.examplecorp.staff": "richard.roe"}).
   Expected: ClientError NotAuthorizedException (403) with the message above. Observed: 200 with IdentityId and Token.
