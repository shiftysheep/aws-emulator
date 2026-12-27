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
Issue-Commit: e288df990d1574c73200732e154f333d81ffe8a0

# iam: GetOpenIDConnectProvider returns the emulator's own listener authority instead of the Url the provider was created with

> _Note: this issue was identified against the code base at commit `e288df990d1574c73200732e154f333d81ffe8a0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOpenIDConnectProvider

## Description
1 cause.

Cause 1 of 1 — the stored OIDC provider Url is replaced by the emulator's data-listener host:port.
AWS: Smithy iam#GetOpenIDConnectProvider -> output member Url, target OpenIDConnectProviderUrlType ('Contains a URL that specifies the endpoint for an OpenID Connect provider', string length 1..255). AWS echoes back the provider URL supplied to CreateOpenIDConnectProvider, normalised by stripping the scheme: the host and path the caller registered, verbatim and unchanged by any later AddClientIDToOpenIDConnectProvider call. The value is request-derived state — whatever authority and path the create call carried — and never anything about the server answering the read.
Emulator: answers 200 but substitutes its own data listener's authority for the registered host, keeping only the path. In the recorded step the provider was created for an OIDC issuer whose host is the identity provider's own domain and whose path is the pool id; GetOpenIDConnectProvider came back with '<emulator-ip>:<emulator-port>/<pool-id>' in Url instead of '<registered-host>/<pool-id>'. The host:port is the emulator's ephemeral listener, which is per-run and never a requirement; the defect is that the registered host is discarded at all.
Why: the OIDC provider Url is the identity of the trust relationship. A client that reads it back to verify which issuer a role trusts, to build the matching sts:AssumeRoleWithWebIdentity audience/issuer condition, or to look the provider up by URL, sees an issuer that is not the one it registered — so the round-trip create/read never confirms, and the provider cannot be matched to its own ARN by URL. It also makes the response unstable across runs, since it embeds whatever port the emulator bound.
Fix: the GetOpenIDConnectProvider handler/serializer in the iam service — it must emit the scheme-stripped Url persisted at CreateOpenIDConnectProvider rather than reconstructing one from the request's own endpoint. The create path's stored Url should be checked too, in case the substitution happens on write.
Traces: iam-add-client-id-to-openid-connect-provider#task#4.

No open issue carries a replay key for this divergence (the open iam workload-identity-provider issues, 20261221T045001Z and 20261221T052246Z, cover CreateWorkloadIdentityProvider/GetWorkloadIdentityProvider Tags/Description/OutboundSigners, a different operation and different members).

## Evidence
Replay of trace_set simparity-wire-aws-v1 against the emulator built from this checkout.

Fixture iam-add-client-id-to-openid-connect-provider, step task#4, operation GetOpenIDConnectProvider, expected status 200 / actual status 200:
  $.GetOpenIDConnectProviderResponse.GetOpenIDConnectProviderResult.Url: value_mismatch (expected 'cognito-idp.us-west-2.amazonaws.com/us-west-2_e62485009', got '127.0.0.1:41723/us-west-2_e62485009')

The path segment ('us-west-2_e62485009', the pool id supplied at create time) survives; the registered authority is replaced by the emulator's ephemeral data listener (the specific ip:port, 127.0.0.1:41723 here, is per-run and is not itself the requirement). affected_count 1.

Model citation: Smithy iam#GetOpenIDConnectProvider — output Url targets OpenIDConnectProviderUrlType (string, @length min 1 max 255); errors NoSuchEntityException -> NoSuchEntity/404, InvalidInputException -> InvalidInput/400, ServiceFailureException -> ServiceFailure/500.

## Steps to Reproduce
1. git clone the repo, build and boot the emulator.
2. Call CreateOpenIDConnectProvider with a Url whose host is an external issuer domain and whose path identifies the pool (the recorded fixture uses a Cognito user-pool issuer URL).
3. Call AddClientIDToOpenIDConnectProvider for that provider ARN.
4. Call GetOpenIDConnectProvider with the same ARN and read GetOpenIDConnectProviderResult.Url.
5. Observe the Url's authority is the emulator's own host:port with only the registered path retained, instead of the scheme-stripped host+path that was registered. Replay fixture iam-add-client-id-to-openid-connect-provider step task#4 to confirm.
