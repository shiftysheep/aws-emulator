Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity.deploy-cognito-identity-3-cfn-principal-tag-governs-tenant-access
Issue-Shape-Id: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Key: cognito-identity.deploy-cognito-identity-3-cfn-principal-tag-governs-tenant-access|run#25|AssertionError|assert issuer == f"https://{provider}", (
Issue-Finder-Service: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Commit: 4d9f5264bcb5ff5fd5bec430905f0462421a645b

# cognito-identity: the ID token minted for a user-pool login carries iss = the emulator's own listener authority (https://<host>:<port>/<userPoolId>) instead of the pool's ProviderName issuer, so a CFN-deployed IdentityPoolPrincipalTag scenario is never graded

> _Note: this issue was identified against the code base at commit `4d9f5264bcb5ff5fd5bec430905f0462421a645b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AdminInitiateAuth

## Description
Cause 1 of 1: the `iss` claim of the ID token a user pool mints (here via AdminInitiateAuth with AuthFlow=ADMIN_USER_PASSWORD_AUTH) is the emulator's bare serving authority — scheme+host+port of the endpoint under test — with the user pool id as the path, instead of the pool's issuer `https://cognito-idp.<region>.<domain>/<userPoolId>`, which is the exact same string the CloudFormation stack's `ProviderName` output returns and the string the Cognito Identity Logins map must be keyed by. Failing check id for this cause: cognito-identity.deploy-cognito-identity-3-cfn-principal-tag-governs-tenant-access.

AWS: a user pool's token issuer is `https://cognito-idp.<region>.<domain>/<userPoolId>`, and that is the `iss` claim of every ID token the pool issues. Smithy (com.amazonaws.cognitoidentity, CognitoIdentityProvider$ProviderName): "The provider name for an Amazon Cognito user pool. For example, cognito-idp.us-east-1.amazonaws.com/us-east-1_123456789" — i.e. the pool's provider identity is `cognito-idp.<region>.<domain>/<userPoolId>`, it is the key of a Cognito Identity pool's Logins map, and it is what the ID token names in `iss`. The claim set inside the JWS itself is recorded behavior only: the recording shows an RS256 JWS whose `iss` equals `https://` + the pool's ProviderName verbatim, so that the Logins key the caller builds from the token's issuer resolves to the registered user-pool provider. The region and the pool id are values taken from the request and the emulator's own state; the `cognito-idp.<region>.<domain>` host form and the `/<userPoolId>` path are the fixed part. No HTTP status or error code is involved — the call succeeds and the minted claim is wrong.

Emulator: the deployment and the pool configuration are correct up to this point — the stack's ProviderName output is the proper issuer form (its last path segment is the user pool id), the AWS::Cognito::IdentityPoolPrincipalTag Ref is `<pool id>|<provider name>`, and GetPrincipalTagAttributeMap echoes the CFN-declared {"tenant": "custom:tenant"} with UseDefaults=false. But the ID token returned for the created user carries `iss` = the emulator's own listener authority with the pool id appended, e.g. `https://127.0.0.1:33027/us-west-2_0ecb48a22`, while the pool's ProviderName is `cognito-idp.us-west-2.amazonaws.com/us-west-2_0ecb48a22`. The host and port shown are per-run environment values; the violated requirement is the FORM of the authority — it carries no `cognito-idp` label and no region label at all, so the issuer cannot be matched to the pool's provider name positionally or literally.

Why: the `iss` claim is what identifies the pool to every consumer. A client builds its Cognito Identity Logins key from the token's issuer (`cognito-idp.<region>.<domain>/<poolId>`) and derives `{iss}/.well-known/openid-configuration` and `{iss}/.well-known/jwks.json` from it; API Gateway JWT authorizers, AppSync and ALB authenticate-cognito all gate on it. Against the emulator any correct client builds a Logins key that does not match the registered provider, so GetId/GetCredentialsForIdentity on a federated user-pool identity cannot be reached, and issuer-based verification points at the emulator's bare listener rather than the pool. In this check the issuer read is the first use of the token, so the entire downstream scenario is never exercised: per-tenant identities from two user-pool logins, the principal-tag-scoped S3 reads (tenant/<tenant>/obj readable, cross-tenant and unmapped org/username prefixes refused with AccessDenied attributed to the identity policy), the non-replacing Modify change set that moves enforcement to a new tag key, and UseDefaults=true swapping in the default mapping {"client": "aud", "username": "sub"}.

Fix: belongs in the token-issuance path that computes the `iss` claim for ID/access tokens on the user-pool authentication handlers (AdminInitiateAuth and InitiateAuth), plus the provider-identity wiring cognito-identity uses to key the Logins map: the issuer published in the token must be the pool's provider name in the `cognito-idp.<region>.<domain>/<userPoolId>` form — the same value the pool reports as ProviderName — on an address the emulator actually serves, rather than the listener authority the request happened to arrive on; cognito-identity's Logins-key matching must agree with it.

Related open issue that does NOT carry this check's key: 20261125T095227Z-cognito-identity-cognito-idp-the-id-token-admininitiateauth.md records the same bare-authority `iss` under the cognito-identity__cognito-idp heading for a different check; 20261125T015700Z-cognito-idp-reopens-the-token-issuer-the-emulator-stamps-into.md and 20261222T153306Z-cognito-identity-2-net-new-root-causes-oidc.md record adjacent issuer defects for other operations. None of them carries this check, so this filing records it under the cognito-identity heading where the CFN-deployed principal-tag scenario is blocked.

Traces: cognito-identity.deploy-cognito-identity-3-cfn-principal-tag-governs-tenant-access (assertion at check line 125, immediately after AdminInitiateAuth).

## Evidence
Replay of simparity-behavioral-aws-v1, check cognito-identity.deploy-cognito-identity-3-cfn-principal-tag-governs-tenant-access (service cognito-identity, 314/331), verdict mismatch:

  File "check_cognito_identity_deploy_cognito_identity_3_cfn_principal_tag_governs_tenant_access.py", line 125, in run
    assert issuer == f"https://{provider}", (
  AssertionError: the ID token issuer 'https://127.0.0.1:33027/us-west-2_0ecb48a22' is not the pool's ProviderName 'cognito-idp.us-west-2.amazonaws.com/us-west-2_0ecb48a22'

Expected (AWS): the IdToken returned by AdminInitiateAuth is a JWS whose `iss` claim equals `https://` + the user pool's ProviderName, i.e. `https://cognito-idp.<region>.<domain>/<userPoolId>` — host label[0] = 'cognito-idp', label[1] = the request's region, at least one further non-empty label, path exactly '/<userPoolId>'. Region and pool id are request/state values; the 'cognito-idp.<region>.' host prefix and the '/<userPoolId>' path are the fixed form.
Actual (emulator): `iss` is the emulator's own serving authority with the pool id as the path (scheme https, host 127.0.0.1, port = the per-run listener port, path '/<userPoolId>'). The host and port are per-run values and are not the requirement; the defect is that the authority has no 'cognito-idp' label and no region label, so it cannot equal the pool's ProviderName.

Everything asserted before that point passed: the stack reached a terminal OK status and exported UserPoolId/ClientId/IdentityPoolId/ProviderName/BucketName; ProviderName's last path segment equalled the user pool id; the AWS::Cognito::IdentityPoolPrincipalTag Ref and physical id were both '<pool id>|<provider name>'; GetPrincipalTagAttributeMap returned PrincipalTags {'tenant': 'custom:tenant'} with UseDefaults=false; AdminCreateUser/AdminSetUserPassword/AdminInitiateAuth all succeeded.

Smithy (com.amazonaws.cognitoidentity#CognitoIdentityProvider$ProviderName): "The provider name for an Amazon Cognito user pool. For example, cognito-idp.us-east-1.amazonaws.com/us-east-1_123456789." The JWS claim set itself is recorded behavior only; the recording shows `iss` == 'https://' + that provider name.

## Steps to Reproduce
1. CreateStack with a template declaring AWS::Cognito::UserPool, AWS::Cognito::UserPoolClient (ExplicitAuthFlows allowing ADMIN_USER_PASSWORD_AUTH), AWS::Cognito::IdentityPool with that user pool as a CognitoIdentityProvider, AWS::Cognito::IdentityPoolPrincipalTag with PrincipalTags={"tenant": "custom:tenant"} and UseDefaults=false, an S3 bucket and a named authenticated role; Capabilities=['CAPABILITY_NAMED_IAM']. Wait for CREATE_COMPLETE and read the outputs UserPoolId, ClientId, IdentityPoolId, ProviderName.
2. Observe ProviderName is the issuer form 'cognito-idp.<region>.<domain>/<userPoolId>' (correct).
3. AdminCreateUser(MessageAction='SUPPRESS', UserAttributes=[{'Name':'custom:tenant','Value':'tenant-a'}]), then AdminSetUserPassword(Permanent=True).
4. AdminInitiateAuth(UserPoolId=<pool>, ClientId=<client>, AuthFlow='ADMIN_USER_PASSWORD_AUTH', AuthParameters={USERNAME, PASSWORD}) and base64url-decode AuthenticationResult.IdToken's payload.
5. Read the `iss` claim. Expected 'https://' + the stack's ProviderName output; observed the emulator's own authority with the pool id as path, e.g. 'https://127.0.0.1:<port>/<userPoolId>'.
6. Consequence: that `iss` cannot be used as the Logins key for cognito-identity GetId/GetCredentialsForIdentity on the registered user-pool provider, so the principal-tag-governed S3 reads, the PrincipalTags-only change-set update and the UseDefaults=true default mapping are never exercised.
(check id: cognito-identity.deploy-cognito-identity-3-cfn-principal-tag-governs-tenant-access)
