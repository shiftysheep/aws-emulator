// SPDX-License-Identifier: CC0-1.0

//! What `ListProxyUpdates` reports about the configuration updates submitted against a proxy,
//! over this service's own `rpcv2Cbor` wire.
//!
//! Every assertion goes through `MultiServiceRouter::dispatch`, so request and response bodies
//! travel through the generated schema codec: what is asserted is what a client reads. Amazon
//! EC2 is mounted BESIDE this service on one engine, because a proxy is placed in the
//! account's subnets and those are EC2's facts.
//!
//! The rules under test, each over a SET of inputs rather than one request:
//!
//! * the listing is exactly the updates the proxy HOLDS — every id
//!   `UpdateProxyConfiguration` handed back, each once, most recently submitted first, and
//!   nothing for a proxy nothing was submitted against;
//! * each summary reports the update's own type and a modelled value for each of its two
//!   statuses, with `validatedAt` present exactly while the update is valid and `completedAt`
//!   exactly while its propagation is complete;
//! * an update another was submitted on top of is no longer in progress: the newer one either
//!   skipped it or arrived after every node already had it;
//! * a page carries at most `maxResults` summaries and its `nextToken` resumes exactly where
//!   it stopped, so following the tokens walks the history once, newest first;
//! * the history is per PROXY: one proxy's updates are not reported for another;
//! * a `proxyIdentifier` the account holds no proxy for is refused, and so is a `nextToken`
//!   this service did not mint.

use std::sync::Arc;

use aws_smithy_schema::codec::{Codec, FinishSerializer};
use aws_smithy_schema::serde::{SerializableStruct, ShapeSerializer};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{CborCodec, DeserializableStruct};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ec2_amazonec2::state as ec2;
use service_com_amazonaws_elbproxy_elbproxy::ops::types::{
    ConfigurationFile, CreateProxyInput, CreateProxyOutput, ListProxyUpdatesInput,
    ListProxyUpdatesOutput, ProxyConfiguration, ProxyIpAddressingConfiguration,
    ProxyIpConfiguration, ProxyNetworkUserConfiguration, ProxyUpdateSummary,
    ProxyVpcUserConfiguration, SecurityGroupDetails, SubnetDetails, UpdateProxyConfigurationInput,
    UpdateProxyConfigurationOutput, CREATE_PROXY_INPUT_SCHEMA, LIST_PROXY_UPDATES_INPUT_SCHEMA,
    PROXY_UPDATE_PROPAGATION_STATUS_VALUES, PROXY_UPDATE_TYPE_VALUES,
    PROXY_UPDATE_VALIDATION_STATUS_VALUES, UPDATE_PROXY_CONFIGURATION_INPUT_SCHEMA,
};
use service_com_amazonaws_elbproxy_elbproxy::EmulatedService;

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// This service's SigV4 signing name, the one it shares with the two Elastic Load Balancing
/// APIs.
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

/// The `ProxyUpdatePropagationStatus` of an update still being applied to the proxy's nodes.
const IN_PROGRESS: &str = "in-progress";

/// The `ProxyUpdatePropagationStatus` of an update every node has.
const COMPLETE: &str = "complete";

/// The `ProxyUpdateValidationStatus` of an update at least one node has.
const VALID: &str = "valid";

/// What one dispatched request answered.
struct Answer {
    status: u16,
    body: Vec<u8>,
}

impl Answer {
    /// The body as printable text, for an assertion message.
    fn render(&self) -> String {
        String::from_utf8_lossy(&self.body).escape_debug().to_string()
    }

    /// Whether the body carries `needle` as text.
    fn mentions(&self, needle: &str) -> bool {
        self.body
            .windows(needle.len())
            .any(|window| window == needle.as_bytes())
    }

    /// The modelled output this answer carries, read back through the generated
    /// deserializer.
    fn output<O: DeserializableStruct>(&self, case: &str) -> O {
        assert_eq!(
            self.status,
            200,
            "case {case:?}: expected 200, got {} with body {}",
            self.status,
            self.render()
        );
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

/// One emulator over one shared engine: every call sees the same store.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router, engine }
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
        Answer {
            status: response.status().as_u16(),
            body: response.body().to_vec(),
        }
    }

    /// Create the proxy `name` in the account's first subnet and answer what the create
    /// reported.
    async fn create_proxy(&self, case: &str, name: &str) -> CreateProxyOutput {
        let subnets = self.account_subnets();
        let placed: Vec<String> = subnets.iter().take(1).cloned().collect();
        let input = CreateProxyInput {
            name: name.to_string(),
            r#type: PROXY_TYPE.to_string(),
            proxy_version: "1.27".to_string(),
            role_arn: ROLE_ARN.to_string(),
            configuration: ProxyConfiguration {
                configuration_file: Some(ConfigurationFile {
                    configuration_bytes: b"static_resources:\n  listeners: []\n".to_vec(),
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
                    subnets: placed
                        .iter()
                        .map(|subnet_id| SubnetDetails {
                            subnet_id: subnet_id.clone(),
                        })
                        .collect(),
                    security_groups: vec![SecurityGroupDetails {
                        security_group_id: "sg-0123456789abcdef0".to_string(),
                    }],
                },
            },
            ..Default::default()
        };
        self.call("CreateProxy", CREATE_PROXY_INPUT_SCHEMA, &input)
            .await
            .output::<CreateProxyOutput>(case)
    }

    /// Submit one configuration rewrite against `identifier` and answer the update id it
    /// reported.
    async fn submit_update(&self, case: &str, identifier: &str, configuration: &[u8]) -> String {
        let answer = self
            .call(
                "UpdateProxyConfiguration",
                UPDATE_PROXY_CONFIGURATION_INPUT_SCHEMA,
                &UpdateProxyConfigurationInput {
                    proxy_identifier: identifier.to_string(),
                    configuration_file: Some(ConfigurationFile {
                        configuration_bytes: configuration.to_vec(),
                    }),
                    ..Default::default()
                },
            )
            .await;
        let output = answer.output::<UpdateProxyConfigurationOutput>(case);
        output.update_id.clone().unwrap_or_else(|| {
            panic!("case {case:?}: expected the submitted update's id, got {output:?}")
        })
    }

    /// `ListProxyUpdates` for `identifier`, with the page the request asks for.
    async fn list_updates(
        &self,
        identifier: &str,
        max_results: Option<i32>,
        next_token: Option<String>,
    ) -> Answer {
        self.call(
            "ListProxyUpdates",
            LIST_PROXY_UPDATES_INPUT_SCHEMA,
            &ListProxyUpdatesInput {
                proxy_identifier: identifier.to_string(),
                max_results,
                next_token,
            },
        )
        .await
    }

    /// Every update the proxy `identifier` holds, walked through as many pages as
    /// `max_results` makes, newest first.
    async fn walk_updates(
        &self,
        case: &str,
        identifier: &str,
        max_results: Option<i32>,
    ) -> Vec<ProxyUpdateSummary> {
        let mut walked = Vec::new();
        let mut next_token = None;
        loop {
            let page = self
                .list_updates(identifier, max_results, next_token)
                .await
                .output::<ListProxyUpdatesOutput>(case);
            if let Some(cap) = max_results {
                assert!(
                    i32::try_from(page.items.len()).unwrap_or(i32::MAX) <= cap,
                    "case {case:?}: expected at most {cap} summaries in a page, got {}",
                    page.items.len()
                );
            }
            walked.extend(page.items);
            match page.next_token {
                Some(token) => next_token = Some(token),
                None => break,
            }
        }
        walked
    }

    /// Every subnet the account holds in [`REGION`], as the service that OWNS subnets reports
    /// them.
    fn account_subnets(&self) -> Vec<String> {
        let network = ec2::service_state(&*self.engine).expect("the EC2 store is mounted");
        let mut store = network.lock();
        store.ensure_default_network(REGION);
        store
            .subnets
            .values()
            .filter(|subnet| {
                subnet.availability_zone.as_deref().is_some_and(|zone| {
                    ::service_common::aws_availability_zones::region_of_zone(zone) == Some(REGION)
                })
            })
            .filter_map(|subnet| subnet.subnet_id.clone())
            .collect()
    }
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

/// Assert everything that holds of one summary whenever it is read: a modelled type, a
/// modelled value for each status, and each instant present exactly while the status it
/// belongs to is reached.
///
/// Which status an update has reached depends on how much of its propagation the clock has
/// made due by the time of the read, so no row asserts a particular one; the instants the two
/// stages fall due at are pinned against a controlled clock by the unit tests of
/// `src/state/proxy_updates.rs`.
fn assert_summary_is_consistent(case: &str, summary: &ProxyUpdateSummary) {
    assert!(
        PROXY_UPDATE_TYPE_VALUES.contains(&summary.r#type.as_str()),
        "case {case:?}: expected a modelled update type, got {summary:?}"
    );
    assert!(
        PROXY_UPDATE_VALIDATION_STATUS_VALUES.contains(&summary.validation_status.as_str()),
        "case {case:?}: expected a modelled validation status, got {summary:?}"
    );
    assert!(
        PROXY_UPDATE_PROPAGATION_STATUS_VALUES.contains(&summary.propagation_status.as_str()),
        "case {case:?}: expected a modelled propagation status, got {summary:?}"
    );
    assert_eq!(
        summary.validated_at.is_some(),
        summary.validation_status == VALID,
        "case {case:?}: validatedAt is reported exactly while the update is valid, got \
         {summary:?}"
    );
    assert_eq!(
        summary.completed_at.is_some(),
        summary.propagation_status == COMPLETE,
        "case {case:?}: completedAt is reported exactly while propagation is complete, got \
         {summary:?}"
    );
    assert_eq!(
        summary.submitted_at.subsec_nanos(),
        0,
        "case {case:?}: submittedAt must be a whole epoch second, got {summary:?}"
    );
}

/// RULE: the updates reported for a proxy are exactly the ones submitted against it, each
/// once, most recently submitted first — with the type each was submitted as, and the state
/// each has reached rather than one frozen into the response.
///
/// The rows span the number of updates a proxy's history can hold: none at all, one, and
/// several.
#[tokio::test]
async fn a_proxys_updates_are_reported_newest_first() {
    let emulator = Emulator::new();

    for (case, submissions) in [("no update", 0usize), ("one update", 1), ("five updates", 5)] {
        let proxy = emulator
            .create_proxy(case, &format!("px-{}", submissions))
            .await;
        let identifier = proxy.arn.clone().unwrap_or_default();

        let mut submitted = Vec::new();
        for index in 0..submissions {
            submitted.push(
                emulator
                    .submit_update(
                        case,
                        &identifier,
                        format!("static_resources: {index}\n").as_bytes(),
                    )
                    .await,
            );
        }

        let listed = emulator.walk_updates(case, &identifier, None).await;
        let reported: Vec<String> = listed
            .iter()
            .map(|summary| summary.update_id.clone())
            .collect();
        let newest_first: Vec<String> = submitted.iter().rev().cloned().collect();
        assert_eq!(
            reported, newest_first,
            "case {case:?}: expected every submitted update once, most recently submitted \
             first, got {reported:?}"
        );
        for summary in &listed {
            assert_summary_is_consistent(case, summary);
        }
        // The submission instants come back in the order the listing claims.
        for pair in listed.windows(2) {
            assert!(
                pair[0].submitted_at.secs() >= pair[1].submitted_at.secs(),
                "case {case:?}: expected submittedAt to fall through the listing, got {:?} \
                 then {:?}",
                pair[0],
                pair[1]
            );
        }
    }
}

/// RULE: an update another was submitted on top of is no longer in progress — the newer one
/// either replaced it before every node had it (`skipped`) or arrived once they did
/// (`complete`) — while the newest update is the only one that can still be propagating.
#[tokio::test]
async fn an_overtaken_update_is_no_longer_in_progress() {
    let emulator = Emulator::new();
    let case = "three updates in a row";
    let proxy = emulator.create_proxy(case, "px-overtaken").await;
    let identifier = proxy.arn.clone().unwrap_or_default();

    for index in 0..3 {
        emulator
            .submit_update(
                case,
                &identifier,
                format!("static_resources: {index}\n").as_bytes(),
            )
            .await;
    }

    let listed = emulator.walk_updates(case, &identifier, None).await;
    assert_eq!(
        listed.len(),
        3,
        "case {case:?}: expected the three submitted updates, got {listed:?}"
    );
    for summary in listed.iter().skip(1) {
        assert_ne!(
            summary.propagation_status, IN_PROGRESS,
            "case {case:?}: an update a newer one was submitted on top of is not still in \
             progress, got {summary:?}"
        );
    }
}

/// RULE: a page carries at most `maxResults` summaries and a `nextToken` that resumes exactly
/// where it stopped, so following the tokens walks every update of the proxy once, newest
/// first, whatever the page size is.
#[tokio::test]
async fn pages_resume_exactly_where_they_stopped() {
    let emulator = Emulator::new();
    let case = "a paged history";
    let proxy = emulator.create_proxy(case, "px-paged").await;
    let identifier = proxy.arn.clone().unwrap_or_default();

    let mut submitted = Vec::new();
    for index in 0..4 {
        submitted.push(
            emulator
                .submit_update(
                    case,
                    &identifier,
                    format!("static_resources: {index}\n").as_bytes(),
                )
                .await,
        );
    }
    let newest_first: Vec<String> = submitted.iter().rev().cloned().collect();

    // The rows span the page sizes around the size of the history: one at a time, short of
    // it, exactly it, past it, and the largest the model admits.
    for cap in [1, 3, 4, 5, 100] {
        let walked: Vec<String> = emulator
            .walk_updates(case, &identifier, Some(cap))
            .await
            .iter()
            .map(|summary| summary.update_id.clone())
            .collect();
        assert_eq!(
            walked, newest_first,
            "case \"maxResults {cap}\": expected every update once, newest first, got \
             {walked:?}"
        );
    }
}

/// RULE: an update belongs to the proxy it was submitted against — one proxy's history is
/// never reported for another.
#[tokio::test]
async fn one_proxys_updates_are_not_reported_for_another() {
    let emulator = Emulator::new();
    let case = "two proxies";
    let first = emulator.create_proxy(case, "px-first").await;
    let second = emulator.create_proxy(case, "px-second").await;
    let first_identifier = first.arn.clone().unwrap_or_default();
    let second_identifier = second.arn.clone().unwrap_or_default();

    let submitted = emulator
        .submit_update(case, &first_identifier, b"static_resources: first\n")
        .await;

    let reported: Vec<String> = emulator
        .walk_updates(case, &first_identifier, None)
        .await
        .iter()
        .map(|summary| summary.update_id.clone())
        .collect();
    assert_eq!(
        reported,
        vec![submitted],
        "case {case:?}: expected the proxy the update was submitted against to report it, got \
         {reported:?}"
    );
    let other = emulator.walk_updates(case, &second_identifier, None).await;
    assert!(
        other.is_empty(),
        "case {case:?}: expected no update for the proxy none was submitted against, got \
         {other:?}"
    );
}

/// RULE: a listing is refused when it names a proxy this account holds none of, and when it
/// carries a `nextToken` this service did not issue.
#[tokio::test]
async fn a_listing_this_account_cannot_answer_is_refused() {
    let emulator = Emulator::new();
    let case = "an unheld proxy";
    let held = emulator.create_proxy(case, "px-refusals").await;
    let identifier = held.arn.clone().unwrap_or_default();

    // Identifiers of the form `ProxyIdentifier`'s own pattern requires that this account
    // holds no proxy for: another account's, another Region's, and another id under this
    // proxy's own name.
    let unheld = [
        (
            "another account",
            "arn:aws:elasticloadbalancing:us-west-2:210987654321:proxy/px-refusals:0123456789abcdef"
                .to_string(),
        ),
        (
            "another region",
            identifier.replace(REGION, "eu-west-1"),
        ),
        (
            "another id under the same name",
            format!(
                "arn:aws:elasticloadbalancing:{REGION}:123456789012:proxy/px-refusals:\
                 ffffffffffffffff"
            ),
        ),
    ];
    for (case, candidate) in unheld {
        let answer = emulator.list_updates(&candidate, None, None).await;
        assert_refusal(
            case,
            &answer,
            404,
            "ResourceNotFoundException",
            &format!("Proxy not found: {candidate}"),
        );
    }

    // Tokens no page of this service ever handed back.
    for (case, token) in [
        ("a token that is not this service's", "not-a-token"),
        ("a token of the wrong length", "abc"),
    ] {
        let answer = emulator
            .list_updates(&identifier, None, Some(token.to_string()))
            .await;
        assert_refusal(
            case,
            &answer,
            400,
            "ValidationException",
            "The nextToken is not a pagination token this service issued.",
        );
    }
}
