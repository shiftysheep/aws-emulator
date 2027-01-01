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
Issue-Commit: 0c4f1872797e837566458aed877886904935215c

# CreateWorkloadIdentityProvider publishes OutboundSigners addresses on a port the emulator is not reached on

> _Note: this issue was identified against the code base at commit `0c4f1872797e837566458aed877886904935215c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkloadIdentityProvider

## Description
Cause 1 of 1: the two dereferenceable addresses `CreateWorkloadIdentityProvider` returns inside `OutboundSigners` — `OidcIssuerUri` and `BundleEndpointUrl` — are composed over an authority that is NOT the authority the request reached the emulator on, so both published addresses point at a socket that does not answer the caller. Fixture `sts-trust-bundles-account-provider-lifecycle`, step `task#1`.

AWS: Smithy model `com.amazonaws.iam#WorkloadIdentityOutboundSigners` binds `OidcIssuerUri` and `BundleEndpointUrl` to `workloadIdentitySignerUriType` (@length 1..255). The model documents `OidcIssuerUri` as "The issuer URI of the provider. It matches the `iss` claim of the JWT SPIFFE Verifiable Identity Document (SVID) credentials that the provider issues, and it is the OpenID Connect (OIDC) discovery root for the provider's JSON Web Key Set (JWKS)", and `BundleEndpointUrl` as "The SPIFFE trust bundle endpoint for the provider's trust domain", with "one `OidcIssuerUri` and one `BundleEndpointUrl` per provider, covering every signer reported here". Both members are therefore addresses that exist to be DEREFERENCED: a relying party resolves the discovery root to find the key set behind the `iss` claim, and a workload fetches the trust domain's bundle from the bundle endpoint. AWS does not model a literal host, and the recorded response asserts the shape of these members rather than a literal value (`<shaped-not-asserted>`), so the requirement is the shape: an https URI, under the authority the provider's documents are actually served at, ending in the provider's own resource path. The HTTP status is 200 and it is 200 in both the recording and the emulator — nothing about the status or an error code diverges here; only these two members do.

Emulator: for this step the emulator answered 200 and reported `OidcIssuerUri` = `https://<loopback>:<process-reported-port>/workload-identity-provider/<ProviderId>` and `BundleEndpointUrl` = that same URI with `/bundle` appended, where `<process-reported-port>` is a port OTHER than the data listener the replay reached it on. In the replayed run the corpus was served on the data listener the replay harness reports accepting connections, while the two members announced port 37107 — a different port of the same loopback host. The path shape and the `/bundle` suffix are correct; the authority is not.

Why: a client that relies on AWS's behaviour takes `OidcIssuerUri` as the OIDC discovery root and fetches `<OidcIssuerUri>/.well-known/openid-configuration` and the JWKS it names, and takes `BundleEndpointUrl` as the SPIFFE bundle endpoint and fetches the trust bundle there. Against this emulator both fetches are directed at an authority nothing answers on, so they fail to connect instead of returning the provider's published keys. Every credential the provider issues then fails verification for a relying party that followed the `iss` claim, even though the provider itself was created successfully — the failure surfaces far from the call that caused it.

Fix: the address composition behind these two members, not the handler's record-keeping. The provider's published base is built in `workload_identity_published_base` (the `state` component of this service), which composes `service_common::data_plane_addressing::ANNOUNCED_SCHEME` over `announced_bound_emulator_authority(ctx.parts(), ctx.endpoint())`. That composition is falling through to the address the PROCESS reports for itself instead of the authority the request arrived on, so a provider created through one of the emulator's front doors publishes the other one's port. The announced authority must be the one this request reached the emulator at, and the documents served at `workload_identity_provider_document_route` must be reachable at exactly the URI the create reported. `GetWorkloadIdentityProvider` reports the same block and must come out consistent with it.

Note: the only other open iam issue touching this area, `20261229T132054Z-iam-listworkloadidentityprovideroutboundsigners-stub.md`, is the unimplemented-stub issue for `ListWorkloadIdentityProviderOutboundSigners` and does not cover this operation or these members.

## Evidence
Fixture `sts-trust-bundles-account-provider-lifecycle`, step `task#1`, operation `CreateWorkloadIdentityProvider` (service `iam`), verdict `mismatch`, expected status 200, actual status 200.

Replay detail, verbatim:
  $.CreateWorkloadIdentityProviderResponse.CreateWorkloadIdentityProviderResult.OutboundSigners.OidcIssuerUri: value_mismatch (expected '<shaped-not-asserted>', got 'https://localhost:37107/workload-identity-provider/AWPABGXEQES5NRCCJJWAN')
  $.CreateWorkloadIdentityProviderResponse.CreateWorkloadIdentityProviderResult.OutboundSigners.BundleEndpointUrl: value_mismatch (expected '<shaped-not-asserted>', got 'https://localhost:37107/workload-identity-provider/AWPABGXEQES5NRCCJJWAN/bundle')

Replay environment, verbatim from the run summary: "/__admin/health answered 200 and the :41075 data listener accepts" — the corpus was replayed against the listener on port 41075, while the two members announced port 37107.

Which parts of those strings are requirements and which are per-run values: the scheme `https`, the fixed path segment `workload-identity-provider`, the provider-id segment taken from the response's own `ProviderId`, and the fixed trailing segment `bundle` are the template. The host and port are NOT a literal requirement — but they must name the authority this emulator is reached on, and `37107` is not it. `localhost`, `37107`, `41075` and `AWPABGXEQES5NRCCJJWAN` are all per-run values of this one recording and none of them is part of the requirement.

Expected shape, stated generally: `<announced-scheme>://<authority-the-request-reached-this-emulator-at>/workload-identity-provider/<ProviderId>` for `OidcIssuerUri`, and that same URI plus `/bundle` for `BundleEndpointUrl`, both within `workloadIdentitySignerUriType`'s 1..255 length bound, and both resolvable to the documents this service serves for that provider.

## Steps to Reproduce
1. Boot the emulator and note the data-plane listener it is reached on (the replay reported the `:41075` data listener accepting).
2. Replay fixture `sts-trust-bundles-account-provider-lifecycle`, step `task#1`: call `CreateWorkloadIdentityProvider` with a `Scheme` of `SPIFFE` and a `WorkloadIdentityDomain`, so the provider is minted JWT outbound signing material and reports an `OutboundSigners` block.
3. Read `OutboundSigners.OidcIssuerUri` and `OutboundSigners.BundleEndpointUrl` out of the 200 response and compare their authority with the authority the request was sent to. Observe they carry a different port from the listener that served the call.
4. Dereference `OidcIssuerUri` (and `<OidcIssuerUri>/.well-known/openid-configuration`) and `BundleEndpointUrl` as an OIDC or SPIFFE client would: the fetch is directed at an authority the emulator does not answer on, so the provider's discovery document, JWKS and trust bundle cannot be retrieved at the addresses the create reported.
