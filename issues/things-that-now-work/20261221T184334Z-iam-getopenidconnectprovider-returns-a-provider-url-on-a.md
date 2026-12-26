Issue-Source: trace-sweep-divergence
Issue-Trace: iam-add-client-id-to-openid-connect-provider
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-add-client-id-to-openid-connect-provider
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|GetOpenIDConnectProvider|2xx->2xx|$.GetOpenIDConnectProviderResponse.GetOpenIDConnectProviderResult.Url
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: e78c66d5fed87411b96387fb41d9fffe7d090547

# iam: GetOpenIDConnectProvider returns a provider Url on a host the emulator does not serve

> _Note: this issue was identified against the code base at commit `e78c66d5fed87411b96387fb41d9fffe7d090547`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOpenIDConnectProvider

## Description
One net-new wire cause in the iam emulator, grounded in a failing fixture step. The replay report marks this cluster neither stub-blocked nor owned by an open issue.

=== Cause 1 of 1: the OIDC provider Url the emulator hands back names a host the emulator does not serve (1 cluster, 1 step) ===

AWS: Smithy - CreateOpenIDConnectProvider{Url (required, OpenIDConnectProviderUrlType @length 1..255), ClientIDList, ThumbprintList, Tags, ContextProvider, IdentityCenterInstanceArn} -> {OpenIDConnectProviderArn}; GetOpenIDConnectProvider{OpenIDConnectProviderArn (required, arnType @length 20..2048)} -> {Url (OpenIDConnectProviderUrlType @length 1..255), ClientIDList, ThumbprintList, CreateDate, Tags, ContextProvider, IdentityCenterInstanceArn}; errors InvalidInputException (InvalidInput, 400), NoSuchEntityException (NoSuchEntity, 404), ServiceFailureException (ServiceFailure, 500). The semantics of the Url value are recorded behavior only: AWS stores the OIDC issuer URL supplied at creation (with the https:// scheme stripped) and returns it verbatim on every read, and that URL is the issuer a relying party actually fetches - OIDC discovery at <url>/.well-known/openid-configuration, then the JWKS it names, and the same string is the `oidc-provider` principal/condition key AssumeRoleWithWebIdentity evaluates. For an EMULATOR the requirement on that member is reachability: when the issuer is one the emulator itself serves (here a cognito-idp user pool, a service this emulator does serve), the Url it stores and returns must resolve to the address the emulator is reached on, in the host FORM `cognito-idp.<region>.<serving-domain>/<poolId>`. The pool id and Region in any one recording are per-run values and are not part of the requirement.

Emulator: GetOpenIDConnectProvider answers HTTP 200 and every other member matches, but $.GetOpenIDConnectProviderResponse.GetOpenIDConnectProviderResult.Url is returned on the real AWS host `cognito-idp.<region>.amazonaws.com/<poolId>` - an address the emulator does not serve (verdict host_not_own on that one key; expected and actual strings are byte-identical, so the divergence is not the value's shape but that the announced host is not the endpoint under test). The emulator echoes the issuer host straight out of its provider state instead of resolving it to the address it is reached on, so it announces an address other than the one it is reached on. No HTTP status or error code diverges.

Why: a client that does what the Url exists for - resolve the issuer, GET its /.well-known/openid-configuration, fetch the JWKS and validate a web-identity token before calling AssumeRoleWithWebIdentity - is sent to the public cognito-idp endpoint instead of the emulator. Against an emulator run that egress is refused and the client never reaches anything; against a sandbox with real egress it silently talks to a different service than the one holding the pool, so the federation path the provider was created for cannot be exercised end to end, and no round-trip from IAM's view of the provider to the emulator's own cognito-idp pool is possible.

Fix: the OpenID-Connect-provider state in the iam crate plus the CreateOpenIDConnectProvider / GetOpenIDConnectProvider / ListOpenIDConnectProviders / AddClientIDToOpenIDConnectProvider handlers that read it - an issuer URL naming a service the emulator serves must be normalized, when stored and when serialized back, to the address the emulator is reached on while keeping AWS's shape (scheme stripped, host labels `cognito-idp` and the Region, path /<poolId>). This is the IAM-side instance of the host-ownership defect that open issue 20261207T211628Z-cognito-idp-4-net-new-causes-the-hosted.md records for cognito-idp's hosted-UI domain and its openid-configuration document; that issue is behavioral, carries only cognito-idp check ids and does not carry this fixture step. Open issue 20261217T010516Z-iam-updateopenidconnectprovider-stub.md covers the unimplemented UpdateOpenIDConnectProvider operation only, not the Url the implemented read returns.

Traces: iam-add-client-id-to-openid-connect-provider#task#4 (GetOpenIDConnectProvider).

## Evidence
Cause 1 - fixture iam-add-client-id-to-openid-connect-provider, step task#4, operation GetOpenIDConnectProvider, verdict mismatch (expected status 200, actual status 200):

```
$.GetOpenIDConnectProviderResponse.GetOpenIDConnectProviderResult.Url: host_not_own
  (expected 'cognito-idp.us-west-2.amazonaws.com/us-west-2_04b258ba1',
   got      'cognito-idp.us-west-2.amazonaws.com/us-west-2_04b258ba1')
```

Expected: a 200 whose Url member names the issuer on an address the emulator is reached on, in the form `cognito-idp.<region>.<serving-domain>/<poolId>` with the https:// scheme stripped, so that resolving it, fetching /.well-known/openid-configuration from it and fetching the JWKS it names all land on the emulator.
Actual: a 200 whose Url member names `cognito-idp.<region>.amazonaws.com/<poolId>` - the public AWS host, which the emulator does not serve; the host-ownership check on that key fails even though the string equals the recording. (The `us-west-2_04b258ba1` pool id and the us-west-2 Region shown are per-run values filling the template, not requirements; the host form is.)

## Steps to Reproduce
1. Against the emulator, create a cognito-idp user pool and note its issuer URL (the pool's `cognito-idp.<region>.<endpoint>/<poolId>`).
2. iam CreateOpenIDConnectProvider with Url set to that issuer, a ThumbprintList and an initial ClientIDList.
3. iam AddClientIDToOpenIDConnectProvider(OpenIDConnectProviderArn=<arn>, ClientID=<second client id>).
4. iam GetOpenIDConnectProvider(OpenIDConnectProviderArn=<arn>) and read the Url member; then try to resolve that host and GET <https://Url>/.well-known/openid-configuration.
   Expected: Url names an address the emulator is reached on and the discovery fetch lands on the emulator.
   Actual: Url names cognito-idp.<region>.amazonaws.com/<poolId>, a host the emulator does not serve, so the fetch leaves the endpoint under test and is refused (replay flags the member host_not_own).
