Issue-Source: trace-sweep-divergence
Issue-Trace: verifiedpermissions-cognito-identity-source-create-client-id-length-bounds
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: verifiedpermissions-cognito-identity-source-create-client-id-length-bounds verifiedpermissions-cognito-identity-source-update-client-id-length-bounds
Issue-Shape-Id: com.amazonaws.verifiedpermissions#VerifiedPermissions
Issue-Key: verifiedpermissions|GetIdentitySource|2xx->2xx|$.configuration.cognitoUserPoolConfiguration.issuer
Issue-Key: verifiedpermissions|GetIdentitySource|2xx->2xx|$.details.discoveryUrl
Issue-Finder-Service: com.amazonaws.verifiedpermissions#VerifiedPermissions
Issue-Trace-Services: com.amazonaws.verifiedpermissions#VerifiedPermissions
Issue-Commit: e9d66d1202865f1c59a8562552d482bb07c5e081

# Identity source endpoint URLs are served pointing at the real cognito-idp host instead of the emulator's own address

> _Note: this issue was identified against the code base at commit `e9d66d1202865f1c59a8562552d482bb07c5e081`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIdentitySource

## Description
Cause 1 of 1: GetIdentitySource serves the Cognito identity source's OIDC endpoint URLs with the real AWS Cognito host embedded, so the two URL-valued members of the response announce an address the emulator does not answer on.

AWS: GetIdentitySource returns `details.discoveryUrl` (Smithy: IdentitySourceDetails.discoveryUrl, target DiscoveryUrl, @length 1..2048, @pattern ^https://.*$, deprecated in favour of configuration.cognitoUserPoolConfiguration.issuer) and `configuration.cognitoUserPoolConfiguration.issuer` (Smithy: CognitoUserPoolConfigurationDetail.issuer, required, @length 1..2048, @pattern ^https://.*$). Both are documented as live, resolvable OIDC endpoints of the user pool backing the identity source: the discoveryUrl doc states it is "the well-known URL that points to this user pool's OIDC discovery endpoint" in the form `https://cognito-idp.<region>.amazonaws.com/<user-pool-id>/.well-known/openid-configuration`, and the issuer doc gives the form `https://cognito-idp.<region>.amazonaws.com/<user-pool-id>`. The fixed text of both templates is the scheme, the `cognito-idp.` label, the `.amazonaws.com` suffix and (for discoveryUrl) the `/.well-known/openid-configuration` path; the variable parts are the region and the user-pool id, which come from the userPoolArn supplied on CreateIdentitySource/UpdateIdentitySource. Status for the recorded step is 200 on both the expected and the actual side; no error code is involved.

Emulator: the replay flags both members `host_not_own` on the 200 response — the emulator emits the URLs with the upstream AWS Cognito host verbatim (host `cognito-idp.<region>.amazonaws.com`) rather than with the host and port the emulator itself is reached on, so the announced authority is not one the emulator serves. The same two JSON paths diverge on GetIdentitySource after a create and after an update, i.e. the value is wrong wherever the identity source detail is projected, not only on one code path.

Why: a client that does what these members exist for — fetch the discovery document, or validate an identity token's `iss` claim against the issuer, or hand the issuer to a JWT library that resolves JWKS from it — is sent off the emulator to the public AWS endpoint. Against an offline or sandboxed emulator that resolution fails outright; where egress does exist it reaches a user pool that does not exist in the emulator's state, so identity-source-backed authorization flows (IsAuthorizedWithToken and anything deriving principals from the pool) cannot be exercised at all. The failure surfaces far from this call, as a network or token-validation error, which makes it expensive to attribute.

Fix: the GetIdentitySource handler's response projection for identity source detail — the code that derives discoveryUrl and configuration.cognitoUserPoolConfiguration.issuer from the stored userPoolArn. It must keep AWS's URL template (scheme, path shape, region and user-pool id taken from the stored ARN) while rendering the authority as the emulator's own externally reachable host and port, the same address the request arrived on, so that every URL the emulator hands back resolves back to the emulator. The stored identity source state should keep the ARN as the source of truth and let the projection build the URLs, so create and update paths cannot drift apart.

Traces: verifiedpermissions-cognito-identity-source-create-client-id-length-bounds#task#9; verifiedpermissions-cognito-identity-source-update-client-id-length-bounds#task#9; verifiedpermissions-cognito-identity-source-update-client-id-length-bounds#task#11. No open issue covers this; the three open verifiedpermissions-related issues concern UpdatePolicy scope validation, CloudFormation resource type registration and Service Quotas rows.

## Evidence
Replay of simparity-wire-aws-v1, cluster divergence_key `service=verifiedpermissions|GetIdentitySource|status=200->200|keys=$.configuration.cognitoUserPoolConfiguration.issuer,$.details.discoveryUrl`, verdict `mismatch`, expected_status 200 / actual_status 200, 3 affected steps.

Detail reported for the representative step (verifiedpermissions-cognito-identity-source-create-client-id-length-bounds#task#9):
  $.details.discoveryUrl: host_not_own (expected 'https://cognito-idp.us-west-2.amazonaws.com/us-west-2_5ac781aa5', got 'https://cognito-idp.us-west-2.amazonaws.com/us-west-2_5ac781aa5')
  $.configuration.cognitoUserPoolConfiguration.issuer: host_not_own (expected 'https://cognito-idp.us-west-2.amazonaws.com/us-west-2_5ac781aa5', got 'https://cognito-idp.us-west-2.amazonaws.com/us-west-2_5ac781aa5')

Expected: both members carry AWS's documented URL shape with the authority rewritten to the host/port the emulator is reached on, so following the URL returns to the emulator.
Actual: both members carry the upstream `cognito-idp.<region>.amazonaws.com` authority, which the emulator does not serve — flagged `host_not_own`.

The region and user-pool id in the quoted strings are values from the request's userPoolArn and from this one recording; they are not part of the requirement. The requirement is the URL template plus an emulator-owned authority.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
2. Fixture `verifiedpermissions-cognito-identity-source-create-client-id-length-bounds`, step `task#9`: create a policy store, create a Cognito identity source for a user pool ARN, then call GetIdentitySource for it.
3. Inspect the 200 response body at $.details.discoveryUrl and $.configuration.cognitoUserPoolConfiguration.issuer: the host is `cognito-idp.<region>.amazonaws.com`, not the emulator's own host:port, so the announced endpoint is not reachable on the emulator.
4. The same two paths diverge after an update: fixture `verifiedpermissions-cognito-identity-source-update-client-id-length-bounds`, steps `task#9` and `task#11`.
