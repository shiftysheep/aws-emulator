// SPDX-License-Identifier: CC0-1.0

//! The outbound signing material a workload identity provider publishes: what a create and a
//! read REPORT of it, and what the addresses they report actually SERVE.
//!
//! The rule under test has three parts, and every one of them holds over the whole provider
//! family rather than over one request:
//!
//! * Signing material belongs to a provider that has a TRUST DOMAIN. `BundleEndpointUrl` is
//!   "the SPIFFE trust bundle endpoint for the provider's trust domain" and `OidcIssuerUri`
//!   "matches the `iss` claim of the JWT SPIFFE Verifiable Identity Document (SVID) credentials
//!   that the provider issues" (`WorkloadIdentityOutboundSigners`), so a provider that roots no
//!   identifier at a domain — one whose scheme "renders the path alone, with neither the
//!   `spiffe://` prefix nor the domain" — issues no such credential and reports no
//!   `OutboundSigners` member at all.
//! * A provider that holds some reports its `Jwt` signers as a LIST with one entry per
//!   supported signing algorithm: "IAM creates one JSON Web Token (JWT) outbound signer for
//!   each supported signing algorithm along with the provider"
//!   (`CreateWorkloadIdentityProvider`), each entry naming the algorithm its key signs under,
//!   the algorithm of the key itself and the instant it started signing — "when the provider
//!   was created … with no propagation wait" (`$StartSigningTime`). The `X509` list is reported
//!   empty, because "a format with no signer reports an empty list" and nothing attaches a
//!   certificate authority to a provider yet.
//! * The two addresses it reports are addresses THIS emulator answers at: the trust bundle
//!   endpoint and the key set under the OIDC discovery root each serve the PUBLIC half of
//!   exactly the keys the reported signers name, and an address no provider publishes is
//!   answered 404.
//!
//! The fourth rule here is about the two members the same reports carry for a provider that
//! holds nothing in them: the create reports the `Description` the request submitted, as
//! submitted, and every reader reports the provider's tag set as an element whatever it holds —
//! empty when it holds none — which is how every tagged entity of this service is reported
//! (`tests/all/empty_member_reports.rs`).
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the HTTP
//! behaviour of a provider that was PERSISTED. The awsQuery harness is
//! `tests/all/user_lifecycle.rs`'s and the served router is the one
//! `tests/all/workload_identity_providers.rs` owns, so a request is built exactly one way
//! across this crate.

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::role_lifecycle::{borrowed, optional, param, reported_tags};
use crate::user_lifecycle::{call, element, elements};
use crate::workload_identity_providers::router_at;

/// The address this emulator is served at across the suite: the published addresses are built
/// on it, so a document fetched at one of them is fetched at this host.
const ENDPOINT: &str = "https://emulator.test:8443";

/// The JWK parameters a published entry may carry: the PUBLIC parameters of an RSA key (RFC
/// 7518 §6.3.1) and of an elliptic-curve one (§6.2.1), plus the `alg`, `kid` and `use` a
/// verifier reads beside them (RFC 7517 §4). Anything else in a published entry would be a
/// private parameter leaving the emulator.
const PUBLIC_JWK_PARAMETERS: &[&str] = &["alg", "crv", "e", "kid", "kty", "n", "use", "x", "y"];

/// One provider the suite creates: its name, its naming scheme and the domain it claims.
struct SignerCase {
    case: &'static str,
    name: &'static str,
    scheme: &'static str,
    /// `WorkloadIdentityDomain` — `None` for a provider that roots no identifier at a domain,
    /// which is what decides whether it holds signing material at all.
    domain: Option<&'static str>,
}

/// The table: both naming schemes, and domains of one, two and several labels on the side that
/// claims one — the shapes the rule generalises over.
const SIGNER_CASES: &[SignerCase] = &[
    SignerCase {
        case: "a provider that renders the path alone",
        name: "PathsOnly",
        scheme: "NONE",
        domain: None,
    },
    SignerCase {
        case: "a provider rooted at a single-label domain",
        name: "SingleLabel",
        scheme: "SPIFFE",
        domain: Some("example"),
    },
    SignerCase {
        case: "a provider rooted at a two-label domain",
        name: "PaymentsProd",
        scheme: "SPIFFE",
        domain: Some("payments.example.com"),
    },
    SignerCase {
        case: "a provider rooted at a nested domain",
        name: "Nested.provider-9",
        scheme: "SPIFFE",
        domain: Some("a.b.prod.example.org"),
    },
    SignerCase {
        case: "a second provider that renders the path alone",
        name: "PathsOnlyToo",
        scheme: "NONE",
        domain: None,
    },
];

/// Create the provider `case` names, answering the body of the create and of the read of it.
async fn created_and_read(router: &MultiServiceRouter, case: &SignerCase) -> (String, String) {
    let mut params = vec![param("ProviderName", case.name), param("Scheme", case.scheme)];
    if let Some(domain) = case.domain {
        params.push(param("WorkloadIdentityDomain", domain));
    }
    let (status, created) = call(
        router,
        "CreateWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: the fixture create must succeed, got {status}: {created}",
        case.case
    );
    let arn = element(&created, "Arn");
    let read_params = vec![param("WorkloadIdentityProviderArn", &arn)];
    let (status, read) = call(
        router,
        "GetWorkloadIdentityProvider",
        &borrowed(&read_params),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: the read of the created provider must succeed, got {status}: {read}",
        case.case
    );
    (created, read)
}

/// One anonymous `GET` of a published address, as the relying party that was told to fetch it
/// makes it: no credential, no `Action`, the absolute locator the provider reported.
async fn fetch(router: &MultiServiceRouter, url: &str) -> (u16, Value) {
    let authority = url
        .split_once("://")
        .map_or(url, |(_, rest)| rest)
        .split('/')
        .next()
        .unwrap_or_default()
        .to_string();
    let request = http::Request::builder()
        .method("GET")
        .uri(url)
        .header("host", authority)
        .body(bytes::Bytes::new())
        .expect("a well-formed fetch of a published document");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = response.into_body();
    let parsed = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The algorithms the supported signers sign under, as the crate's catalog records them.
fn supported_signing_algorithms() -> Vec<String> {
    state::WORKLOAD_IDENTITY_JWT_SIGNERS
        .iter()
        .map(|signer| signer.signing_algorithm.to_string())
        .collect()
}

// ---------------------------------------------------------------------------
// Which providers hold signing material, and what they report of it
// ---------------------------------------------------------------------------

/// RULE: a provider with a trust domain reports one JWT outbound signer per supported signing
/// algorithm — on the create and on every read of it — and a provider with no trust domain
/// reports no `OutboundSigners` member at all.
#[tokio::test]
async fn signing_material_is_reported_only_for_a_provider_with_a_trust_domain() {
    let (router, _engine) = router_at(ENDPOINT);
    for case in SIGNER_CASES {
        let (created, read) = created_and_read(&router, case).await;
        let provider_id = element(&created, "ProviderId");
        for (reader, body) in [
            ("CreateWorkloadIdentityProvider", &created),
            ("GetWorkloadIdentityProvider", &read),
        ] {
            let named = format!("{} read by {reader}", case.case);
            // The element carries the protocol's namespace attribute, so it is counted on the
            // open tag without its closing `>`.
            let blocks = body.matches("<OutboundSigners").count();
            assert_eq!(
                blocks,
                usize::from(case.domain.is_some()),
                "case {named:?}: expected an <OutboundSigners> element only for a provider with \
                 a trust domain, got {blocks}: {body}"
            );
            if case.domain.is_none() {
                // Nothing of the block is reported in pieces either.
                for member in ["Jwt", "X509", "OidcIssuerUri", "BundleEndpointUrl"] {
                    assert!(
                        !body.contains(&format!("<{member}")),
                        "case {named:?}: expected no <{member}> for a provider with no trust \
                         domain, got {body}"
                    );
                }
                continue;
            }

            // One entry per supported algorithm, in the order the catalog declares them, each
            // naming its own key algorithm and the instant it started signing.
            let algorithms = elements(body, "SigningAlgorithm");
            assert_eq!(
                algorithms,
                supported_signing_algorithms(),
                "case {named:?}: expected one JWT signer per supported signing algorithm, got \
                 {algorithms:?}: {body}"
            );
            let key_algorithms = elements(body, "KeyAlgorithm");
            let expected_keys: Vec<String> = state::WORKLOAD_IDENTITY_JWT_SIGNERS
                .iter()
                .map(|signer| signer.key_algorithm.to_string())
                .collect();
            assert_eq!(
                key_algorithms, expected_keys,
                "case {named:?}: expected each signer to name its key's algorithm, got \
                 {key_algorithms:?}: {body}"
            );
            let started = elements(body, "StartSigningTime");
            assert_eq!(
                started,
                vec![element(body, "CreateDate"); algorithms.len()],
                "case {named:?}: expected every signer to sign from the instant the provider was \
                 created, got {started:?}: {body}"
            );
            // "A format with no signer reports an empty list": nothing has attached a
            // certificate authority, so the X.509 list is reported and is empty.
            assert_eq!(
                body.matches("<X509>").count(),
                1,
                "case {named:?}: expected an empty <X509> list, got {body}"
            );
            assert!(
                !body.contains("CertificateAuthorityId"),
                "case {named:?}: expected no X.509 signer, got {body}"
            );
            // One issuer and one bundle endpoint per provider, both under this emulator and
            // under the provider's own id.
            let issuer = element(body, "OidcIssuerUri");
            assert_eq!(
                issuer,
                format!("{ENDPOINT}/workload-identity-provider/{provider_id}"),
                "case {named:?}: expected the issuer under the served endpoint, got {issuer:?}"
            );
            let bundle = element(body, "BundleEndpointUrl");
            assert_eq!(
                bundle,
                format!("{issuer}/bundle"),
                "case {named:?}: expected the trust bundle endpoint under the issuer, got \
                 {bundle:?}"
            );
            // `workloadIdentitySignerUriType` is modelled len 1..255.
            for (member, value) in [("OidcIssuerUri", &issuer), ("BundleEndpointUrl", &bundle)] {
                assert!(
                    (1..=255).contains(&value.len()),
                    "case {named:?}: expected {member} to be 1..255 characters, got {} in \
                     {value:?}",
                    value.len()
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// What the published addresses serve
// ---------------------------------------------------------------------------

/// RULE: both addresses a provider reports are addresses this emulator answers — each serving
/// the PUBLIC half of exactly the keys its reported signers name, unchanged across fetches —
/// and an address no provider publishes is answered 404.
#[tokio::test]
async fn the_published_addresses_serve_the_keys_the_reported_signers_name() {
    let (router, _engine) = router_at(ENDPOINT);
    for case in SIGNER_CASES {
        let (created, _read) = created_and_read(&router, case).await;
        let provider_id = element(&created, "ProviderId");
        let issuer = format!("{ENDPOINT}/workload-identity-provider/{provider_id}");
        let addresses = [
            ("the trust bundle endpoint", format!("{issuer}/bundle")),
            (
                "the key set under the discovery root",
                format!("{issuer}/.well-known/jwks.json"),
            ),
        ];

        if case.domain.is_none() {
            // A provider that holds no signing material publishes nothing at either address.
            for (what, url) in &addresses {
                let (status, body) = fetch(&router, url).await;
                assert_eq!(
                    status, 404,
                    "case {:?}: expected {what} of a provider with no trust domain to be \
                     answered 404, got {status}: {body}",
                    case.case
                );
            }
            continue;
        }

        let reported = elements(&created, "SigningAlgorithm");
        for (what, url) in &addresses {
            let (status, document) = fetch(&router, url).await;
            assert_eq!(
                status, 200,
                "case {:?}: expected {what} to be served, got {status}: {document}",
                case.case
            );
            let keys = document
                .get("keys")
                .and_then(Value::as_array)
                .unwrap_or_else(|| {
                    panic!("case {:?}: expected {what} to carry a key set, got {document}", case.case)
                });
            let published: Vec<String> = keys
                .iter()
                .filter_map(|key| key.get("alg").and_then(Value::as_str))
                .map(str::to_string)
                .collect();
            assert_eq!(
                published, reported,
                "case {:?}: expected {what} to publish a key for every reported signer \
                 {reported:?}, got {published:?}: {document}",
                case.case
            );
            for key in keys {
                let named = key
                    .get("kid")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                assert!(
                    !named.is_empty(),
                    "case {:?}: expected every published key to name itself, got {key}",
                    case.case
                );
                let members = key.as_object().unwrap_or_else(|| {
                    panic!("case {:?}: expected a published key object, got {key}", case.case)
                });
                for parameter in members.keys() {
                    assert!(
                        PUBLIC_JWK_PARAMETERS.contains(&parameter.as_str()),
                        "case {:?}: expected only public JWK parameters in {what}, got \
                         {parameter:?}: {key}",
                        case.case
                    );
                }
            }
            // The keys are the provider's own and are never regenerated, so a second fetch
            // hands back the same document.
            let (status, again) = fetch(&router, url).await;
            assert_eq!(
                (status, &again),
                (200, &document),
                "case {:?}: expected {what} to be served unchanged, got {status}: {again}",
                case.case
            );
        }
    }

    // An id this account holds no provider under publishes nothing, whichever document is
    // asked for.
    for (what, url) in [
        (
            "a trust bundle of an id nothing holds",
            format!("{ENDPOINT}/workload-identity-provider/AWPANOTHINGHOLDSTHIS/bundle"),
        ),
        (
            "a key set of an id nothing holds",
            format!("{ENDPOINT}/workload-identity-provider/AWPANOTHINGHOLDSTHIS/.well-known/jwks.json"),
        ),
    ] {
        let (status, body) = fetch(&router, &url).await;
        assert_eq!(
            status, 404,
            "case {what:?}: expected 404, got {status}: {body}"
        );
    }
}

// ---------------------------------------------------------------------------
// What the discovery root publishes about itself
// ---------------------------------------------------------------------------

/// RULE: the address a provider reports as its `OidcIssuerUri` is an OpenID Connect DISCOVERY
/// ROOT — it publishes the discovery document RFC 8414 §3 puts under a root, stating that same
/// root back as its own `issuer` and naming the key set that lists exactly the signers the
/// provider reports — and a root no provider of this account publishes answers 404.
#[tokio::test]
async fn the_discovery_root_publishes_the_metadata_of_the_key_set_it_roots() {
    let (router, _engine) = router_at(ENDPOINT);
    for case in SIGNER_CASES {
        let (created, _read) = created_and_read(&router, case).await;
        let provider_id = element(&created, "ProviderId");
        let issuer = format!("{ENDPOINT}/workload-identity-provider/{provider_id}");
        let discovery = format!("{issuer}/.well-known/openid-configuration");

        if case.domain.is_none() {
            // A provider that holds no signing material is the root of nothing.
            let (status, body) = fetch(&router, &discovery).await;
            assert_eq!(
                status, 404,
                "case {:?}: expected the discovery document of a provider with no trust domain \
                 to be answered 404, got {status}: {body}",
                case.case
            );
            continue;
        }

        let (status, document) = fetch(&router, &discovery).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the discovery document to be served, got {status}: {document}",
            case.case
        );
        // "The `issuer` value returned MUST be identical to the issuer URL that was used as
        // the prefix to `/.well-known/openid-configuration`" (RFC 8414 §3.3).
        let stated = document.get("issuer").and_then(Value::as_str);
        assert_eq!(
            stated,
            Some(issuer.as_str()),
            "case {:?}: expected the document to state the root it was retrieved under, got \
             {document}",
            case.case
        );
        assert_eq!(
            stated.map(str::to_string),
            Some(element(&created, "OidcIssuerUri")),
            "case {:?}: expected the stated issuer to be the one the create reported, got \
             {document}",
            case.case
        );
        let announced = document.get("jwks_uri").and_then(Value::as_str);
        assert_eq!(
            announced,
            Some(format!("{issuer}/.well-known/jwks.json").as_str()),
            "case {:?}: expected the document to announce the key set under the root, got \
             {document}",
            case.case
        );
        let reported = elements(&created, "SigningAlgorithm");
        let supported: Vec<String> = document
            .get("id_token_signing_alg_values_supported")
            .and_then(Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            supported, reported,
            "case {:?}: expected the document to announce the algorithms the reported signers \
             name {reported:?}, got {document}",
            case.case
        );

        // The key set the document announces is reachable at the locator it announced, and it
        // publishes a key for every signer the provider reports.
        let (status, key_set) = fetch(&router, announced.unwrap_or_default()).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the announced key set to be served, got {status}: {key_set}",
            case.case
        );
        let published: Vec<String> = key_set
            .get("keys")
            .and_then(Value::as_array)
            .map(|keys| {
                keys.iter()
                    .filter_map(|key| key.get("alg").and_then(Value::as_str))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            published, reported,
            "case {:?}: expected the announced key set to publish a key for every reported \
             signer {reported:?}, got {key_set}",
            case.case
        );
    }

    // A root this account holds no provider under publishes no metadata either.
    let (status, body) = fetch(
        &router,
        &format!(
            "{ENDPOINT}/workload-identity-provider/AWPANOTHINGHOLDSTHIS/.well-known/openid-configuration"
        ),
    )
    .await;
    assert_eq!(
        status, 404,
        "case \"a discovery document of an id nothing holds\": expected 404, got {status}: {body}"
    );
}

// ---------------------------------------------------------------------------
// The form the trust bundle is published in
// ---------------------------------------------------------------------------

/// RULE: the trust bundle a provider publishes is a SPIFFE trust bundle — a JWK Set carrying
/// `spiffe_refresh_hint` and authorities whose `use` says which kind of SVID each verifies, so
/// every key in it is a `jwt-svid` authority of the trust domain — while the key set under the
/// provider's discovery root stays an ordinary signature key set.
#[tokio::test]
async fn the_trust_bundle_states_the_authorities_of_the_trust_domain() {
    let (router, _engine) = router_at(ENDPOINT);
    for case in SIGNER_CASES.iter().filter(|case| case.domain.is_some()) {
        let (created, _read) = created_and_read(&router, case).await;
        let provider_id = element(&created, "ProviderId");
        let issuer = format!("{ENDPOINT}/workload-identity-provider/{provider_id}");

        let (status, bundle) = fetch(&router, &format!("{issuer}/bundle")).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the trust bundle to be served, got {status}: {bundle}",
            case.case
        );
        // "spiffe_refresh_hint – How often, in seconds, to get the trust bundle again"
        // (`TrustBundleEntry$Bundle`, the security-token service's model).
        let hint = bundle.get("spiffe_refresh_hint").and_then(Value::as_u64);
        assert!(
            hint.is_some_and(|seconds| seconds > 0),
            "case {:?}: expected the bundle to tell a workload how often to fetch it again, got \
             {bundle}",
            case.case
        );
        let authorities = bundle
            .get("keys")
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!("case {:?}: expected the bundle to carry keys, got {bundle}", case.case)
            });
        assert_eq!(
            authorities.len(),
            state::WORKLOAD_IDENTITY_JWT_SIGNERS.len(),
            "case {:?}: expected one authority per supported signing algorithm, got {bundle}",
            case.case
        );
        for authority in authorities {
            // "A key with a `use` value of `jwt-svid` verifies JWT-SVIDs, and its `kid` member
            // matches the `kid` header of the JWT-SVIDs that it signs."
            assert_eq!(
                authority.get("use").and_then(Value::as_str),
                Some("jwt-svid"),
                "case {:?}: expected every authority to verify JWT SVIDs, got {authority}",
                case.case
            );
            assert!(
                authority
                    .get("kid")
                    .and_then(Value::as_str)
                    .is_some_and(|kid| !kid.is_empty()),
                "case {:?}: expected every authority to name itself, got {authority}",
                case.case
            );
        }

        // The key set under the discovery root is the same keys, published as an ordinary
        // signature key set rather than as bundle authorities.
        let (status, key_set) = fetch(&router, &format!("{issuer}/.well-known/jwks.json")).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the key set to be served, got {status}: {key_set}",
            case.case
        );
        let uses: Vec<String> = key_set
            .get("keys")
            .and_then(Value::as_array)
            .map(|keys| {
                keys.iter()
                    .filter_map(|key| key.get("use").and_then(Value::as_str))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            uses,
            vec!["sig".to_string(); state::WORKLOAD_IDENTITY_JWT_SIGNERS.len()],
            "case {:?}: expected the key set to publish signature keys, got {key_set}",
            case.case
        );
    }
}

// ---------------------------------------------------------------------------
// The two members a provider holding nothing in them is reported with
// ---------------------------------------------------------------------------

/// One row of the table below: what the create submits in the two members, which is what the
/// reports are asserted against.
struct SubmittedCase {
    case: &'static str,
    name: &'static str,
    /// `Description`, or `None` for a request that submits none.
    description: Option<&'static str>,
    /// The tags the request attaches, in request order.
    tags: &'static [(&'static str, &'static str)],
}

/// RULE: the create reports the `Description` the request submitted — the empty value when it
/// submitted none — and both readers report the provider's tag set as an element whatever the
/// provider holds in it, so "carries no tags" is the empty report rather than a missing member.
#[tokio::test]
async fn the_reports_carry_the_description_and_the_tag_set_a_provider_holds() {
    // The rows span what the rule generalises over: whether a description was submitted and how
    // long it is, and the tag count from none to several arriving unsorted.
    let rows = [
        SubmittedCase {
            case: "neither member submitted",
            name: "Bare",
            description: None,
            tags: &[],
        },
        SubmittedCase {
            case: "a description and one tag",
            name: "Described",
            description: Some("The payments fleet's issuer"),
            tags: &[("env", "prod")],
        },
        SubmittedCase {
            case: "no description and several tags, unsorted",
            name: "Tagged",
            description: None,
            tags: &[("zeta", "last"), ("alpha", "first"), ("mu", "middle")],
        },
        SubmittedCase {
            case: "an empty description submitted explicitly",
            name: "EmptyDescription",
            description: Some(""),
            tags: &[],
        },
    ];

    let (router, _engine) = router_at(ENDPOINT);
    for row in rows {
        let mut params = vec![param("ProviderName", row.name), param("Scheme", "NONE")];
        if let Some(description) = row.description {
            params.push(param("Description", description));
        }
        for (position, (key, value)) in row.tags.iter().enumerate() {
            let index = position + 1;
            params.push(param(&format!("Tags.member.{index}.Key"), key));
            params.push(param(&format!("Tags.member.{index}.Value"), value));
        }
        let (status, created) = call(
            &router,
            "CreateWorkloadIdentityProvider",
            &borrowed(&params),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: the create must succeed, got {status}: {created}",
            row.case
        );
        let arn = element(&created, "Arn");
        let read_params = vec![param("WorkloadIdentityProviderArn", &arn)];
        let (status, read) = call(
            &router,
            "GetWorkloadIdentityProvider",
            &borrowed(&read_params),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: the read must succeed, got {status}: {read}",
            row.case
        );

        // The create reports what it was submitted, which for a request that submitted no
        // description is the empty value rather than no element at all.
        let reported = optional(&created, "Description");
        assert_eq!(
            reported.as_deref(),
            Some(row.description.unwrap_or_default()),
            "case {:?}: expected the create to report the submitted description, got \
             {reported:?}: {created}",
            row.case
        );
        // The read reports the description the PROVIDER carries, and a provider created
        // without one carries none.
        let reported = optional(&read, "Description");
        assert_eq!(
            reported.as_deref(),
            row.description,
            "case {:?}: expected the read to report the carried description, got {reported:?}: \
             {read}",
            row.case
        );

        let expected: std::collections::BTreeMap<String, String> = row
            .tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        for (reader, body) in [
            ("CreateWorkloadIdentityProvider", &created),
            ("GetWorkloadIdentityProvider", &read),
        ] {
            let elements = body.matches("<Tags>").count();
            assert_eq!(
                elements, 1,
                "case {:?}: expected {reader} to report exactly one <Tags> element, got \
                 {elements}: {body}",
                row.case
            );
            let actual = reported_tags(body);
            assert_eq!(
                actual, expected,
                "case {:?}: expected {reader} to report the attached tags {expected:?}, got \
                 {actual:?}: {body}",
                row.case
            );
        }
    }
}
