Issue-Source: trace-sweep-divergence
Issue-Trace: sts-trust-bundles-account-provider-lifecycle
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sts-trust-bundles-account-provider-lifecycle
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: iam|CreateWorkloadIdentityProvider|2xx->2xx|$.CreateWorkloadIdentityProviderResponse.CreateWorkloadIdentityProviderResult.OutboundSigners.BundleEndpointUrl
Issue-Key: iam|CreateWorkloadIdentityProvider|2xx->2xx|$.CreateWorkloadIdentityProviderResponse.CreateWorkloadIdentityProviderResult.OutboundSigners.OidcIssuerUri
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 3ec57885729d2607279023f7633a89c2d7c8a7b6

# IAM CreateWorkloadIdentityProvider returns unreachable loopback OutboundSigners URIs

> _Note: this issue was identified against the code base at commit `3ec57885729d2607279023f7633a89c2d7c8a7b6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkloadIdentityProvider

## Description
Cause 1 of 1: CreateWorkloadIdentityProvider's OutboundSigners.OidcIssuerUri and OutboundSigners.BundleEndpointUrl are synthesised from a hard-coded loopback host and a port the emulator does not serve the API on, so neither URI is resolvable by the client that received it.

AWS: Smithy (com.amazonaws.iam#AWSIdentityManagementV20100508) — CreateWorkloadIdentityProvider output member OutboundSigners targets WorkloadIdentityOutboundSigners, whose members OidcIssuerUri and BundleEndpointUrl target workloadIdentitySignerUriType (@length min 1, max 255). The modelled documentation states OidcIssuerUri is "the issuer URI of the provider. It matches the iss claim of the JWT SPIFFE Verifiable Identity Document (SVID) credentials that the provider issues, and it is the OpenID Connect (OIDC) discovery root for the provider's JSON Web Key Set (JWKS)", and BundleEndpointUrl is "the SPIFFE trust bundle endpoint for the provider's trust domain"; there is one of each per provider, covering every signer reported. Both are therefore service-hosted https URIs that a relying party fetches: the OIDC discovery document under the issuer and the SPIFFE bundle under the bundle endpoint must be retrievable at the endpoint that served the provider, and the URI is derived from the provider's identity/trust domain, not from a transport detail of the server process. Recorded behavior only for the literal value: the fixture asserts the shape of these two members, not a literal string, and the recorded step is a 200 success.

Emulator: the 200 carries OutboundSigners.OidcIssuerUri = "https://127.0.0.1:46131/workload-identity-provider/<ProviderId>" and OutboundSigners.BundleEndpointUrl = "https://127.0.0.1:46131/workload-identity-provider/<ProviderId>/bundle" (the recorded run showed ProviderId AWPABGXEQES5NRCCJJWAN). The fixed parts of that template are the scheme+authority "https://127.0.0.1:46131" and the path prefix "/workload-identity-provider/"; the only variable part is the generated ProviderId, and "/bundle" is appended for the bundle endpoint. The announced authority is a loopback address, and its port is not the port the emulator is reached on — the replay reached the emulator on its :39093 data listener while the response advertised :46131 — so the emulator announced an address other than the one it is served on. Both members diverged from the recorded shape (verdict mismatch, expected status 200, actual status 200).

Why: a client that does what these members exist for — resolve the OIDC discovery root to validate the iss claim of an SVID, or fetch the SPIFFE trust bundle — dials an address the emulator is not listening on, so discovery and bundle retrieval fail outright even though provider creation reported success. A client running anywhere other than the emulator's own host cannot reach a 127.0.0.1 authority at all, and the stored iss value a later credential is validated against is wrong for the whole lifetime of the provider.

Fix: the CreateWorkloadIdentityProvider handler's construction of the OutboundSigners block (and the same construction as GetWorkloadIdentityProvider replays it from state) — the issuer and bundle URIs must be built from the endpoint the emulator actually serves the IAM API on and from the provider's trust domain / identity, not from a hard-coded loopback host and an unrelated port, and the value persisted in state must match what the running listener will answer.

Traces: sts-trust-bundles-account-provider-lifecycle#task#1 (the only member of this cluster). Note: the open issue 20261229T143122Z-iam-8-net-new-causes-generic-model-validation.md touches IAM workload-identity surface (CreateWorkloadIdentityTemplate attestation-policy validation) but does not cover this operation, these members, or this replay key, so it does not own this divergence.

## Evidence
Replay of fixture sts-trust-bundles-account-provider-lifecycle, step task#1 (service iam, operation CreateWorkloadIdentityProvider), verdict mismatch, expected status 200 / actual status 200:
  $.CreateWorkloadIdentityProviderResponse.CreateWorkloadIdentityProviderResult.OutboundSigners.OidcIssuerUri: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:46131/workload-identity-provider/AWPABGXEQES5NRCCJJWAN')
  $.CreateWorkloadIdentityProviderResponse.CreateWorkloadIdentityProviderResult.OutboundSigners.BundleEndpointUrl: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:46131/workload-identity-provider/AWPABGXEQES5NRCCJJWAN/bundle')
Emulator reachability at replay time: "/__admin/health answered 200 and the :39093 data listener accepts" — i.e. the advertised authority 127.0.0.1:46131 is neither the host nor the port the response was served from. The expected values are shape assertions, so the requirement is the URI's form and reachability, not the recording's literal string; the generated ProviderId is a per-run value and is not part of the requirement.

## Steps to Reproduce
1. Boot the emulator and note the host:port its IAM data listener accepts on.
2. Call iam CreateWorkloadIdentityProvider with a valid ProviderName and Scheme (as fixture sts-trust-bundles-account-provider-lifecycle step task#1 does).
3. Read OutboundSigners.OidcIssuerUri and OutboundSigners.BundleEndpointUrl from the 200 response: both name authority 127.0.0.1:46131 regardless of where the emulator is reached.
4. Issue an HTTPS GET for <OidcIssuerUri>/.well-known/openid-configuration and for <BundleEndpointUrl>: both fail, because nothing is listening on the announced authority.
5. Call GetWorkloadIdentityProvider for the same provider and observe the same unreachable URIs served from state.
