// SPDX-License-Identifier: CC0-1.0

//! Associating an ACM certificate with a proxy, over this service's own `rpcv2Cbor` wire.
//!
//! Every assertion here goes through `MultiServiceRouter::dispatch`, so it exercises the
//! same path a real SDK client takes: routing, deserialization, boundary constraint
//! validation, the handler, and error rendering.
//!
//! Certificate Manager is mounted BESIDE this service on one engine — the way the assembled
//! emulator mounts them — because whether the account HOLDS a certificate is that service's
//! fact, not this one's. Every certificate a case names was minted through that service's
//! OWN API, over the in-process callback this service's own resolution reaches it through:
//! no certificate ARN below is written into the test.
//!
//! The rules under test, each over a SET of inputs rather than one request:
//!
//! > **`AssociateCertificate` serves only a pair of resources the account holds**: the proxy
//! > `proxyIdentifier` names, in this service's own store, and the certificate
//! > `certificateIdentifier` names, in the store of the service that holds certificates.
//! > Either one the account does not hold is refused 404 `ResourceNotFoundException` naming
//! > the identifier the request carried, and nothing is stored.
//!
//! > **An association that IS made is stored on the proxy and reported from that record**:
//! > the call hands back an association still being put in place, the clock owes it `active`
//! > a span later, a repeat of the `@idempotent` call reports the association the first one
//! > made rather than a second one, `ListCertificateAssociations` reports the same stored
//! > records a page at a time, and the service that HOLDS the certificate reports the proxy
//! > as a resource using it — until the proxy is deleted and the reference it gave up falls
//! > due.
//!
//! > **`DisassociateCertificate` takes away the association the proxy's own record holds**:
//! > a proxy the account does not hold and a certificate the proxy does not present are both
//! > refused 404 `ResourceNotFoundException` naming the identifier the request carried, and
//! > the removal that is accepted is handed back on that same stored record with the clock
//! > owing it `disassociated` a span later — after which the proxy presents the certificate
//! > no more, neither in its own listing nor to the service that holds it, while every other
//! > association of that proxy is untouched and the certificate can be associated afresh.
//!
//! The rows span what the rules generalise over: how the certificate came to be in
//! Certificate Manager (requested of it, or imported by the client), which half of the pair
//! the account does not hold, whether a proxy was never created or has been deleted, the
//! instant an association is read at relative to the move the clock owes it, and the page
//! size a listing asks for.

use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_smithy_schema::codec::{Codec, FinishSerializer};
use aws_smithy_schema::serde::{SerializableStruct, ShapeSerializer};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{CborCodec, DeserializableStruct};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use service_com_amazonaws_elbproxy_elbproxy::ops::types::{
    AssociateCertificateInput, AssociateCertificateOutput, ConfigurationFile, CreateProxyInput,
    CreateProxyOutput, DeleteProxyInput, DisassociateCertificateInput,
    DisassociateCertificateOutput, ListCertificateAssociationsInput,
    ListCertificateAssociationsOutput, ProxyConfiguration, ProxyIpAddressingConfiguration,
    ProxyIpConfiguration, ProxyNetworkUserConfiguration, ProxyVpcUserConfiguration,
    SecurityGroupDetails, SubnetDetails, ASSOCIATE_CERTIFICATE_INPUT_SCHEMA,
    CREATE_PROXY_INPUT_SCHEMA, DELETE_PROXY_INPUT_SCHEMA, DISASSOCIATE_CERTIFICATE_INPUT_SCHEMA,
    LIST_CERTIFICATE_ASSOCIATIONS_INPUT_SCHEMA,
};
use service_com_amazonaws_elbproxy_elbproxy::{state, EmulatedService};

/// The Region every request below is signed for, and the Region the certificates are minted
/// in. Deliberately NOT the emulator's fallback (`us-east-1`).
const REGION: &str = "us-west-2";

/// This service's SigV4 signing name, from the model (`OPERATIONS.md`, "Wire protocol").
const SIGNING_NAME: &str = "elasticloadbalancing";

/// The Smithy service shape name, which is the `rpcv2Cbor` URI's service segment.
const SERVICE_SHAPE: &str = "ELBProxy";

/// The media type an `rpcv2Cbor` body is labelled with, in both directions.
const CBOR_CONTENT_TYPE: &str = "application/cbor";

/// The value the `smithy-protocol` header carries on that wire.
const CBOR_PROTOCOL: &str = "rpc-v2-cbor";

/// The IAM role every proxy below runs its configuration under.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/elb-proxy";

/// The only value `ProxyType` admits.
const PROXY_TYPE: &str = "envoy";

/// An ARN of the form `CertificateIdentifier`'s pattern requires that Certificate Manager
/// holds no certificate under — the account never asked it for one.
const CERTIFICATE_NOBODY_HOLDS: &str =
    "arn:aws:acm:us-west-2:123456789012:certificate/00000000-0000-4000-8000-000000000000";

/// An ARN of the form `ProxyIdentifier`'s pattern requires that this account holds no proxy
/// under.
const PROXY_NOBODY_HOLDS: &str =
    "arn:aws:elasticloadbalancing:us-west-2:123456789012:proxy/absent:0000000000000000";

/// How long a case waits for a move the CLOCK owes before it gives up, and how often it
/// looks again while it waits.
///
/// Generous on purpose: a case waits for the CONDITION it needs rather than for a fixed
/// time, so what it asserts does not depend on how fast or how loaded the host is.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
/// See [`SETTLE_DEADLINE`].
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// What one dispatched request answered.
struct Answer {
    status: u16,
    content_type: String,
    smithy_protocol: String,
    body: Vec<u8>,
}

impl Answer {
    /// The body as printable text, for an assertion message.
    fn render(&self) -> String {
        String::from_utf8_lossy(&self.body).escape_debug().to_string()
    }

    /// Whether the body carries `needle` as text. A CBOR text string is its UTF-8 bytes
    /// behind a length prefix, so this is how an error envelope's own code and message —
    /// which belong to no operation shape — are read.
    fn mentions(&self, needle: &str) -> bool {
        self.body
            .windows(needle.len())
            .any(|window| window == needle.as_bytes())
    }

    /// The modelled output this answer carries, read back through the generated
    /// deserializer.
    fn output<O: DeserializableStruct>(&self, case: &str) -> O {
        let codec = CborCodec::default();
        let mut deserializer = codec.create_deserializer(&self.body);
        O::deserialize(&mut deserializer).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: the response does not deserialize ({error}), body {}",
                self.render()
            )
        })
    }
}

/// This service and the service that HOLDS certificates on one shared engine, plus a
/// certificate client over the router's own in-process callback — the seam this service's
/// own resolution reaches that service through.
struct Emulator {
    router: MultiServiceRouter,
    certificates: ::aws_sdk_acm::Client,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are not the subject of these cases; the requests still carry the SigV4
        // credential scope, which is what routes them and names the Region.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_acm_certificatemanager::EmulatedService::new(Arc::clone(&engine)),
        );
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self {
            certificates: certificate_client(&callback),
            router,
        }
    }

    /// Dispatch one `rpcv2Cbor` request for `operation`, with `input` serialized against
    /// `schema`.
    async fn call<I: SerializableStruct>(
        &self,
        operation: &str,
        schema: &Schema,
        input: &I,
    ) -> Answer {
        let codec = CborCodec::default();
        let mut serializer = codec.create_serializer();
        serializer
            .write_struct(schema, input)
            .expect("a serializable request body");
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("/service/{SERVICE_SHAPE}/operation/{operation}"))
            .header("host", format!("elb-proxy.{REGION}.amazonaws.com"))
            .header("content-type", CBOR_CONTENT_TYPE)
            .header("smithy-protocol", CBOR_PROTOCOL)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDELBPROXYTEST/20260101/{REGION}/\
                     {SIGNING_NAME}/aws4_request, SignedHeaders=host, Signature=0f0f"
                ),
            )
            .body(bytes::Bytes::from(serializer.finish()))
            .expect("a well-formed test request");
        let response = self.router.dispatch(request).await;
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_string()
        };
        Answer {
            status: response.status().as_u16(),
            content_type: header("content-type"),
            smithy_protocol: header("smithy-protocol"),
            body: response.body().to_vec(),
        }
    }

    /// Associate `certificate_identifier` with the proxy `proxy_identifier` names.
    async fn associate(&self, proxy_identifier: &str, certificate_identifier: &str) -> Answer {
        self.call(
            "AssociateCertificate",
            ASSOCIATE_CERTIFICATE_INPUT_SCHEMA,
            &AssociateCertificateInput {
                proxy_identifier: proxy_identifier.to_string(),
                certificate_identifier: certificate_identifier.to_string(),
            },
        )
        .await
    }

    /// Take the association of `certificate_identifier` away from the proxy
    /// `proxy_identifier` names.
    async fn disassociate(&self, proxy_identifier: &str, certificate_identifier: &str) -> Answer {
        self.call(
            "DisassociateCertificate",
            DISASSOCIATE_CERTIFICATE_INPUT_SCHEMA,
            &DisassociateCertificateInput {
                proxy_identifier: proxy_identifier.to_string(),
                certificate_identifier: certificate_identifier.to_string(),
            },
        )
        .await
    }

    /// Create a proxy named `name` and answer the ARN it was stored under.
    async fn proxy(&self, case: &str, name: &str) -> String {
        let answered = self
            .call(
                "CreateProxy",
                CREATE_PROXY_INPUT_SCHEMA,
                &CreateProxyInput {
                    name: name.to_string(),
                    r#type: PROXY_TYPE.to_string(),
                    proxy_version: "1.0".to_string(),
                    role_arn: ROLE_ARN.to_string(),
                    configuration: ProxyConfiguration {
                        configuration_file: Some(ConfigurationFile {
                            configuration_bytes: b"listeners: []".to_vec(),
                        }),
                        configuration_archive: None,
                    },
                    network_configuration: ProxyNetworkUserConfiguration {
                        ip_configuration: ProxyIpConfiguration {
                            ip_addressing_configuration: ProxyIpAddressingConfiguration {
                                ipv4_addressability: "internal".to_string(),
                                ipv6_addressability: "off".to_string(),
                            },
                        },
                        vpc_configuration: ProxyVpcUserConfiguration {
                            subnets: vec![SubnetDetails {
                                subnet_id: "subnet-0123456789abcdef0".to_string(),
                            }],
                            security_groups: vec![SecurityGroupDetails {
                                security_group_id: "sg-0123456789abcdef0".to_string(),
                            }],
                        },
                    },
                    ..Default::default()
                },
            )
            .await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: CreateProxy({name}) expected 200, got {} with body {}",
            answered.status,
            answered.render()
        );
        answered
            .output::<CreateProxyOutput>(case)
            .arn
            .unwrap_or_else(|| panic!("case {case:?}: CreateProxy reports the ARN it stored"))
    }

    /// Delete the proxy `identifier` names.
    async fn delete_proxy(&self, case: &str, identifier: &str) {
        let answered = self
            .call(
                "DeleteProxy",
                DELETE_PROXY_INPUT_SCHEMA,
                &DeleteProxyInput {
                    proxy_identifier: identifier.to_string(),
                },
            )
            .await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: DeleteProxy expected 200, got {} with body {}",
            answered.status,
            answered.render()
        );
    }

    /// The resources the service that HOLDS `certificate_arn` reports as using it.
    async fn in_use_by(&self, case: &str, certificate_arn: &str) -> Vec<String> {
        let answer = self
            .certificates
            .describe_certificate()
            .certificate_arn(certificate_arn)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: DescribeCertificate must succeed: {error:?}")
            });
        answer
            .certificate()
            .map(|certificate| certificate.in_use_by().to_vec())
            .unwrap_or_default()
    }

    /// One page of the associations the proxy `identifier` names holds.
    async fn list(
        &self,
        identifier: &str,
        max_results: Option<i32>,
        next_token: Option<String>,
    ) -> Answer {
        self.call(
            "ListCertificateAssociations",
            LIST_CERTIFICATE_ASSOCIATIONS_INPUT_SCHEMA,
            &ListCertificateAssociationsInput {
                proxy_identifier: identifier.to_string(),
                max_results,
                next_token,
            },
        )
        .await
    }

    /// Every association `ListCertificateAssociations` reports for the proxy `identifier`
    /// names, following its `nextToken` to the end, as (certificate ARN, status code) pairs.
    async fn listed(
        &self,
        case: &str,
        identifier: &str,
        max_results: Option<i32>,
    ) -> Vec<(String, String)> {
        let mut reported = Vec::new();
        let mut token = None;
        loop {
            let answered = self.list(identifier, max_results, token.clone()).await;
            assert_eq!(
                answered.status,
                200,
                "case {case:?}: ListCertificateAssociations expected 200, got {} with body {}",
                answered.status,
                answered.render()
            );
            let page = answered.output::<ListCertificateAssociationsOutput>(case);
            if let Some(requested) = max_results {
                assert!(
                    i32::try_from(page.items.len()).unwrap_or(i32::MAX) <= requested,
                    "case {case:?}: a page of maxResults {requested} carried {} items",
                    page.items.len()
                );
            }
            reported.extend(
                page.items
                    .iter()
                    .map(|item| (item.certificate_arn.clone(), item.status.code.clone())),
            );
            match page.next_token {
                Some(next) => token = Some(next),
                None => return reported,
            }
        }
    }
}

/// A certificate-manager client for [`REGION`] over `callback`, the in-process seam this
/// emulator routes on: no socket is opened and the endpoint URL is only the address that
/// transport routes by.
fn certificate_client(callback: &EmbeddedEmulator) -> ::aws_sdk_acm::Client {
    let config = ::aws_sdk_acm::Config::builder()
        .behavior_version(::aws_sdk_acm::config::BehaviorVersion::latest())
        .region(::aws_sdk_acm::config::Region::new(REGION.to_string()))
        .endpoint_url(format!("https://acm.{REGION}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_acm::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_acm::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_acm::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_acm::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_acm::Client::from_conf(config)
}

/// How the certificate a row names came to be in Certificate Manager.
#[derive(Clone, Copy, Debug)]
enum Issuance {
    /// The account asked that service for one, through `RequestCertificate`.
    RequestedOfTheManager,
    /// The client brought its own material in, through `ImportCertificate`.
    ImportedByTheClient,
}

/// Mint one certificate of `issuance` for `name` through Certificate Manager's OWN API, and
/// answer the ARN it is stored under.
async fn certificate(emulator: &Emulator, case: &str, issuance: Issuance, name: &str) -> String {
    let minted = match issuance {
        Issuance::RequestedOfTheManager => emulator
            .certificates
            .request_certificate()
            .domain_name(name)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: RequestCertificate must succeed: {error:?}")
            })
            .certificate_arn()
            .map(str::to_string),
        Issuance::ImportedByTheClient => {
            let key = rcgen::KeyPair::generate().expect("a key pair");
            let params =
                rcgen::CertificateParams::new(vec![name.to_string()]).expect("certificate params");
            let signed = params.self_signed(&key).expect("a self-signed certificate");
            emulator
                .certificates
                .import_certificate()
                .certificate(::aws_smithy_types::Blob::new(signed.pem().into_bytes()))
                .private_key(::aws_smithy_types::Blob::new(
                    key.serialize_pem().into_bytes(),
                ))
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: ImportCertificate must succeed: {error:?}")
                })
                .certificate_arn()
                .map(str::to_string)
        }
    };
    minted.unwrap_or_else(|| panic!("case {case:?}: the certificate manager reports the ARN it stored"))
}

/// Assert `answer` is the modelled refusal `code` with `status`, carrying `message`.
fn assert_refusal(case: &str, answer: &Answer, status: u16, code: &str, message: &str) {
    assert_eq!(
        answer.status,
        status,
        "case {case:?}: expected HTTP {status}, got {} with body {}",
        answer.status,
        answer.render()
    );
    assert_eq!(
        (
            answer.content_type.as_str(),
            answer.smithy_protocol.as_str()
        ),
        (CBOR_CONTENT_TYPE, CBOR_PROTOCOL),
        "case {case:?}: expected this protocol's envelope headers, got {:?} and {:?} with body {}",
        answer.content_type,
        answer.smithy_protocol,
        answer.render()
    );
    assert!(
        answer.mentions(code),
        "case {case:?}: expected the error class {code}, got {}",
        answer.render()
    );
    assert!(
        answer.mentions(message),
        "case {case:?}: expected the message {message:?}, got {}",
        answer.render()
    );
}

/// RULE: an association is served only for a pair the account holds — the proxy in this
/// service's store and the certificate in the store of the service that holds certificates.
/// Either one it does not hold is a 404 naming the identifier the request carried.
#[tokio::test]
async fn an_association_resolves_both_halves_of_the_pair_it_names() {
    let emulator = Emulator::new();
    let held_proxy = emulator.proxy("the pair", "pair-proxy").await;
    let requested = certificate(
        &emulator,
        "the pair",
        Issuance::RequestedOfTheManager,
        "requested.example.com",
    )
    .await;
    let imported = certificate(
        &emulator,
        "the pair",
        Issuance::ImportedByTheClient,
        "imported.example.com",
    )
    .await;
    // A proxy that WAS held and is not any more: the account holds no proxy under it now.
    let deleted_proxy = emulator.proxy("a deleted proxy", "deleted-proxy").await;
    emulator.delete_proxy("a deleted proxy", &deleted_proxy).await;

    // (case, the proxy named, the certificate named, the refusal expected)
    let rows: Vec<(&str, &str, &str, Option<String>)> = vec![
        (
            "a held proxy and a certificate the manager was asked for",
            &held_proxy,
            &requested,
            None,
        ),
        (
            "a held proxy and a certificate the client imported",
            &held_proxy,
            &imported,
            None,
        ),
        (
            "a held proxy and a certificate nobody holds",
            &held_proxy,
            CERTIFICATE_NOBODY_HOLDS,
            Some(state::certificate_not_found_message(
                CERTIFICATE_NOBODY_HOLDS,
            )),
        ),
        (
            "a proxy nobody holds and a held certificate",
            PROXY_NOBODY_HOLDS,
            &requested,
            Some(state::proxy_not_found_message(PROXY_NOBODY_HOLDS)),
        ),
        (
            "a deleted proxy and a held certificate",
            &deleted_proxy,
            &requested,
            Some(state::proxy_not_found_message(&deleted_proxy)),
        ),
        (
            "neither half held",
            PROXY_NOBODY_HOLDS,
            CERTIFICATE_NOBODY_HOLDS,
            Some(state::proxy_not_found_message(PROXY_NOBODY_HOLDS)),
        ),
    ];

    for (case, proxy_identifier, certificate_identifier, refused) in rows {
        let answered = emulator.associate(proxy_identifier, certificate_identifier).await;
        let Some(message) = refused else {
            assert_eq!(
                answered.status,
                200,
                "case {case:?}: expected the association to be made, got {} with body {}",
                answered.status,
                answered.render()
            );
            let association = answered
                .output::<AssociateCertificateOutput>(case)
                .certificate_association;
            assert_eq!(
                association.certificate_arn, certificate_identifier,
                "case {case:?}: expected the association to name the certificate it was made \
                 against, got {association:?}"
            );
            continue;
        };
        assert_refusal(case, &answered, 404, "ResourceNotFoundException", &message);
        // A refused call stores nothing: the certificate it named is used by nothing this
        // service recorded.
        if certificate_identifier != CERTIFICATE_NOBODY_HOLDS {
            assert!(
                !emulator
                    .in_use_by(case, certificate_identifier)
                    .await
                    .contains(&proxy_identifier.to_string()),
                "case {case:?}: a refused association records no reference to the certificate"
            );
        }
    }

    // The pair rule holds for the READ as well: a proxy the account does not hold has no
    // associations to report, and the proxy it does holds exactly the two the accepted rows
    // made.
    for (case, identifier) in [
        ("a listing of a proxy nobody holds", PROXY_NOBODY_HOLDS),
        ("a listing of a deleted proxy", deleted_proxy.as_str()),
    ] {
        assert_refusal(
            case,
            &emulator.list(identifier, None, None).await,
            404,
            "ResourceNotFoundException",
            &state::proxy_not_found_message(identifier),
        );
    }
    let mut expected = vec![requested.clone(), imported.clone()];
    expected.sort();
    let reported: Vec<String> = emulator
        .listed("the pair", &held_proxy, None)
        .await
        .into_iter()
        .map(|(arn, _)| arn)
        .collect();
    assert_eq!(
        reported, expected,
        "case \"the pair\": expected the proxy to hold exactly the certificates the accepted \
         rows associated, got {reported:?}"
    );
}

/// RULE: an association that is made is STORED on the proxy and reported from that record —
/// handed back still being put in place with the clock owing it `active`, answered again
/// unchanged by a repeat of the `@idempotent` call, and reported by the service that holds
/// the certificate as a proxy using it until that proxy is gone.
#[tokio::test]
async fn an_association_is_stored_and_reported_from_the_record_it_made() {
    let case = "an association made";
    let emulator = Emulator::new();
    let proxy = emulator.proxy(case, "stored-proxy").await;
    let certificate_arn = certificate(
        &emulator,
        case,
        Issuance::RequestedOfTheManager,
        "stored.example.com",
    )
    .await;

    let answered = emulator.associate(&proxy, &certificate_arn).await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: expected the association to be made, got {} with body {}",
        answered.status,
        answered.render()
    );
    let made = answered
        .output::<AssociateCertificateOutput>(case)
        .certificate_association;
    assert_eq!(
        made.status.code,
        state::ASSOCIATION_IN_PROGRESS,
        "case {case:?}: an association is handed back still being put in place, got {made:?}"
    );
    assert!(
        made.status.reasons.is_empty() && made.created_at.is_some(),
        "case {case:?}: expected no status reason and the instant it was made, got {made:?}"
    );

    // The service that HOLDS the certificate reports the proxy as a resource using it: the
    // association is a fact outside this service's own store too.
    assert_eq!(
        emulator.in_use_by(case, &certificate_arn).await,
        vec![proxy.clone()],
        "case {case:?}: expected the holder of the certificate to report the proxy using it, \
         got {:?}",
        emulator.in_use_by(case, &certificate_arn).await
    );

    // The listing reports the SAME stored record: the certificate it was made against and
    // the status that record derives, read back out of the proxy.
    assert_eq!(
        emulator.listed(case, &proxy, None).await,
        vec![(certificate_arn.clone(), made.status.code.clone())],
        "case {case:?}: expected the listing to report the association that was made, got {:?}",
        emulator.listed(case, &proxy, None).await
    );

    // A second association on the same proxy, so the listing is paged over more than one
    // record: a page carries at most `maxResults` of them and the `nextToken` resumes
    // exactly where it stopped, whatever page size the caller asks for.
    let second = certificate(
        &emulator,
        case,
        Issuance::ImportedByTheClient,
        "second.example.com",
    )
    .await;
    assert_eq!(
        emulator.associate(&proxy, &second).await.status,
        200,
        "case {case:?}: the second association must be made"
    );
    let mut expected = vec![certificate_arn.clone(), second.clone()];
    expected.sort();
    // The rows span the page sizes a caller can ask for: none, one per page, exactly the
    // number held, and more than are held.
    for requested in [None, Some(1), Some(2), Some(100)] {
        let reported: Vec<String> = emulator
            .listed(case, &proxy, requested)
            .await
            .into_iter()
            .map(|(arn, _)| arn)
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?} with maxResults {requested:?}: expected every association once in \
             certificate order, got {reported:?}"
        );
    }

    // A repeat of the `@idempotent` call answers the association the first one made, rather
    // than a second one with a later instant. Looked at again until the clock has made the
    // `active` move due, rather than sleeping for it.
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let settled = loop {
        let repeated = emulator.associate(&proxy, &certificate_arn).await;
        assert_eq!(
            repeated.status,
            200,
            "case {case:?}: a repeat expected 200, got {} with body {}",
            repeated.status,
            repeated.render()
        );
        let again = repeated
            .output::<AssociateCertificateOutput>(case)
            .certificate_association;
        assert_eq!(
            (again.certificate_arn.clone(), again.created_at),
            (made.certificate_arn.clone(), made.created_at),
            "case {case:?}: a repeat reports the association the first call made, got {again:?}"
        );
        if again.status.code == state::ASSOCIATION_ACTIVE {
            break again;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the association never became {}; the last read reported {:?}",
            state::ASSOCIATION_ACTIVE,
            again.status
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    };
    assert!(
        settled.status.reasons.is_empty(),
        "case {case:?}: expected no status reason on a settled association, got {:?}",
        settled.status.reasons
    );

    // The proxy is deleted, so it presents nothing: the reference it gave up is accounted
    // for until its teardown falls due, and gone after.
    emulator.delete_proxy(case, &proxy).await;
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let using = emulator.in_use_by(case, &certificate_arn).await;
        if using.is_empty() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the deleted proxy never gave up the certificate; it is still \
             reported as used by {using:?}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// RULE: `DisassociateCertificate` takes away the association the PROXY'S OWN RECORD holds —
/// a proxy the account does not hold and a certificate the proxy does not present are both a
/// 404 naming the identifier the request carried, and the removal that is accepted is handed
/// back on that stored record, with the clock owing it `disassociated` a span later; after
/// that the proxy presents the certificate no more, in its own listing or to the service that
/// holds the certificate, while its other associations are untouched.
#[tokio::test]
async fn a_disassociation_takes_away_the_association_the_record_holds() {
    let case = "a disassociation";
    let emulator = Emulator::new();
    let proxy = emulator.proxy(case, "disassociating-proxy").await;
    // Two certificates ON the proxy, so a removal has to leave the other one alone, and one
    // the manager holds that the proxy was never associated with.
    let presented = certificate(
        &emulator,
        case,
        Issuance::RequestedOfTheManager,
        "presented.example.com",
    )
    .await;
    let kept = certificate(
        &emulator,
        case,
        Issuance::ImportedByTheClient,
        "kept.example.com",
    )
    .await;
    let never_associated = certificate(
        &emulator,
        case,
        Issuance::RequestedOfTheManager,
        "never-associated.example.com",
    )
    .await;
    let deleted_proxy = emulator.proxy(case, "disassociating-deleted").await;
    assert_eq!(
        emulator.associate(&deleted_proxy, &presented).await.status,
        200,
        "case {case:?}: the proxy to be deleted must hold an association first"
    );
    emulator.delete_proxy(case, &deleted_proxy).await;
    let made: Vec<_> = {
        let mut records = Vec::new();
        for certificate_arn in [&presented, &kept] {
            let answered = emulator.associate(&proxy, certificate_arn).await;
            assert_eq!(
                answered.status,
                200,
                "case {case:?}: AssociateCertificate expected 200, got {} with body {}",
                answered.status,
                answered.render()
            );
            records.push(
                answered
                    .output::<AssociateCertificateOutput>(case)
                    .certificate_association,
            );
        }
        records
    };

    // The rows span what a removal can name: a proxy nobody holds, a proxy that was deleted,
    // a certificate the manager holds that this proxy does not present, a certificate
    // nobody holds at all, and the pair the proxy really does hold.
    let rows: Vec<(&str, &str, &str, Option<String>)> = vec![
        (
            "a proxy nobody holds",
            PROXY_NOBODY_HOLDS,
            &presented,
            Some(state::proxy_not_found_message(PROXY_NOBODY_HOLDS)),
        ),
        (
            "a deleted proxy",
            &deleted_proxy,
            &presented,
            Some(state::proxy_not_found_message(&deleted_proxy)),
        ),
        (
            "a certificate the proxy does not present",
            &proxy,
            &never_associated,
            Some(state::certificate_not_found_message(&never_associated)),
        ),
        (
            "a certificate nobody holds",
            &proxy,
            CERTIFICATE_NOBODY_HOLDS,
            Some(state::certificate_not_found_message(
                CERTIFICATE_NOBODY_HOLDS,
            )),
        ),
        ("the association the proxy holds", &proxy, &presented, None),
    ];
    for (row, proxy_identifier, certificate_identifier, refused) in rows {
        let answered = emulator
            .disassociate(proxy_identifier, certificate_identifier)
            .await;
        let Some(message) = refused else {
            assert_eq!(
                answered.status,
                200,
                "case {row:?}: expected the removal to be accepted, got {} with body {}",
                answered.status,
                answered.render()
            );
            let removed = answered
                .output::<DisassociateCertificateOutput>(row)
                .certificate_association;
            assert_eq!(
                (removed.certificate_arn.as_str(), removed.created_at),
                (presented.as_str(), made[0].created_at),
                "case {row:?}: expected the stored record of the association it takes away, \
                 got {removed:?}"
            );
            assert_eq!(
                removed.status.code,
                state::ASSOCIATION_DISASSOCIATE_IN_PROGRESS,
                "case {row:?}: an accepted removal is handed back being taken away, got \
                 {removed:?}"
            );
            assert!(
                removed.status.reasons.is_empty(),
                "case {row:?}: expected no status reason, got {:?}",
                removed.status.reasons
            );
            continue;
        };
        assert_refusal(row, &answered, 404, "ResourceNotFoundException", &message);
    }

    // A refused removal took nothing away: the proxy still presents both certificates, and
    // the one it never presented is used by nothing.
    let mut still_held = vec![presented.clone(), kept.clone()];
    still_held.sort();
    assert!(
        emulator
            .in_use_by(case, &never_associated)
            .await
            .is_empty(),
        "case {case:?}: a refused removal records nothing about a certificate the proxy never \
         presented"
    );

    // The removal that WAS accepted is owed `disassociated`: the certificate drops out of
    // the proxy's own listing once that falls due, and the certificate's holder stops
    // reporting the proxy as using it. Looked at again until the clock has made both due,
    // rather than sleeping for them.
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let listed = emulator.listed(case, &proxy, None).await;
        let gone = !listed.iter().any(|(arn, _)| *arn == presented);
        let released = !emulator
            .in_use_by(case, &presented)
            .await
            .contains(&proxy.clone());
        // Until it falls due the record is still reported, and reported as being taken away.
        if !gone {
            let reported = listed
                .iter()
                .find(|(arn, _)| *arn == presented)
                .map(|(_, code)| code.clone())
                .unwrap_or_default();
            assert_eq!(
                reported,
                state::ASSOCIATION_DISASSOCIATE_IN_PROGRESS,
                "case {case:?}: a record still listed must be reported as being taken away, \
                 got {reported:?}"
            );
        }
        // The other association is untouched throughout, whatever the removal has reached.
        assert!(
            listed.iter().any(|(arn, _)| *arn == kept),
            "case {case:?}: expected the proxy's other association to be untouched, got \
             {listed:?}"
        );
        if gone && released {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the removal never fell due; the listing reports {listed:?} and the \
             certificate is used by {:?}",
            emulator.in_use_by(case, &presented).await
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
    // The certificate the proxy kept is still its own, and still reported as in use by it.
    assert_eq!(
        emulator.listed(case, &proxy, None).await.len(),
        1,
        "case {case:?}: expected only the association the proxy kept, got {:?}",
        emulator.listed(case, &proxy, None).await
    );
    assert_eq!(
        emulator.in_use_by(case, &kept).await,
        vec![proxy.clone()],
        "case {case:?}: expected the kept certificate to still be reported as used by the \
         proxy, got {:?}",
        emulator.in_use_by(case, &kept).await
    );

    // A certificate the proxy gave up can be associated afresh: a NEW record, still being
    // put in place, rather than the one it gave up.
    let answered = emulator.associate(&proxy, &presented).await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: expected the certificate to be associated again, got {} with body {}",
        answered.status,
        answered.render()
    );
    let afresh = answered
        .output::<AssociateCertificateOutput>(case)
        .certificate_association;
    assert_eq!(
        afresh.status.code,
        state::ASSOCIATION_IN_PROGRESS,
        "case {case:?}: expected a fresh association being put in place, got {afresh:?}"
    );
    assert!(
        afresh.created_at.map(|at| at.secs()) >= made[0].created_at.map(|at| at.secs()),
        "case {case:?}: expected the fresh association to be dated at the call that made it, \
         got {afresh:?} against the record the proxy gave up {:?}",
        made[0]
    );
    let reported: Vec<String> = emulator
        .listed(case, &proxy, None)
        .await
        .into_iter()
        .map(|(arn, _)| arn)
        .collect();
    assert_eq!(
        reported, still_held,
        "case {case:?}: expected the proxy to present both certificates again, got {reported:?}"
    );
}

/// RULE: a listing reports the associations the proxy's OWN record holds, in
/// certificate-ARN order and at most `maxResults` of them per page, each page resuming
/// exactly where the one before it stopped and the page that reports the last record
/// resuming nothing; a `nextToken` this service did not mint names no page to resume and is
/// refused; and the listing is a read, so what it reports is unchanged by having been read.
#[tokio::test]
async fn a_listing_pages_the_stored_associations_and_changes_nothing() {
    let case = "a paged listing";
    let emulator = Emulator::new();
    let proxy = emulator.proxy(case, "listing-proxy").await;

    // Enough associations that a page can stop short of the end, each certificate minted
    // through the service that HOLDS it — and both issuances are spanned, because an
    // association is made against the ARN however the certificate came to be there.
    let mut held = Vec::new();
    for index in 0..5u32 {
        let issuance = match index % 2 {
            0 => Issuance::RequestedOfTheManager,
            _ => Issuance::ImportedByTheClient,
        };
        let certificate_arn = certificate(
            &emulator,
            case,
            issuance,
            &format!("listed-{index}.example.com"),
        )
        .await;
        let answered = emulator.associate(&proxy, &certificate_arn).await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: AssociateCertificate({certificate_arn}) expected 200, got {} with \
             body {}",
            answered.status,
            answered.render()
        );
        held.push(certificate_arn);
    }
    held.sort();

    // The rows span the page sizes a caller can ask for: one record per page, a size that
    // divides the records evenly, one that does not, exactly as many as are held, the
    // largest the model admits (`maxResults` range 1..100,
    // `smithy_query(query="operation",operation="ListCertificateAssociations")`), and no
    // `maxResults` at all.
    for max_results in [Some(1), Some(2), Some(3), Some(5), Some(100), None] {
        let page_case = format!("{case}, maxResults {max_results:?}");
        let reported: Vec<String> = emulator
            .listed(&page_case, &proxy, max_results)
            .await
            .into_iter()
            .map(|(arn, _)| arn)
            .collect();
        assert_eq!(
            reported, held,
            "case {page_case:?}: expected every stored association once, in ARN order, got \
             {reported:?}"
        );
    }

    // Page by page: each one carries exactly the records that fit and resumes the rest,
    // and the page that reports the last record resumes nothing.
    let mut token = None;
    let mut pages = Vec::new();
    loop {
        let answered = emulator.list(&proxy, Some(2), token.clone()).await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: ListCertificateAssociations expected 200, got {} with body {}",
            answered.status,
            answered.render()
        );
        let page = answered.output::<ListCertificateAssociationsOutput>(case);
        pages.push((page.items.len(), page.next_token.is_some()));
        match page.next_token {
            Some(next) => token = Some(next),
            None => break,
        }
    }
    assert_eq!(
        pages,
        vec![(2, true), (2, true), (1, false)],
        "case {case:?}: expected {} records over pages of two, got {pages:?}",
        held.len()
    );

    // The rows span the ways a token can fail to be one this service minted: text that is
    // no cursor at all, a cursor cut short, and bytes that decode to no text.
    for (row, forged) in [
        ("a nextToken that is no cursor", "not-a-token"),
        ("a nextToken cut short", "abc"),
        ("a nextToken that is no text", "ff"),
    ] {
        assert_refusal(
            row,
            &emulator.list(&proxy, None, Some(forged.to_string())).await,
            400,
            "ValidationException",
            "The nextToken is not a pagination token this service issued.",
        );
    }

    // Reading changed nothing a later caller sees: the same records are reported again, and
    // the service that holds each certificate still reports the proxy as using it.
    let again: Vec<String> = emulator
        .listed(case, &proxy, None)
        .await
        .into_iter()
        .map(|(arn, _)| arn)
        .collect();
    assert_eq!(
        again, held,
        "case {case:?}: expected a second listing to report the same records, got {again:?}"
    );
    for certificate_arn in &held {
        let using = emulator.in_use_by(case, certificate_arn).await;
        assert!(
            using.contains(&proxy),
            "case {case:?}: expected {certificate_arn} to still be reported as used by the \
             proxy, got {using:?}"
        );
    }
}
