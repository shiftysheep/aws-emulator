// SPDX-License-Identifier: CC0-1.0

//! The tags a resource of this service carries, over its own `rpcv2Cbor` wire.
//!
//! Every assertion here goes through `MultiServiceRouter::dispatch`, so it exercises the
//! same path a real SDK client takes: routing, deserialization, boundary constraint
//! validation, the handler, and error rendering.
//!
//! The rules under test, each over a SET of inputs rather than one request:
//!
//! * `TagResource` writes the tags the request carries onto the set the resource HOLDS — a
//!   key the resource does not carry is added, a key it carries has its value replaced, and
//!   every other tag is left alone;
//! * `UntagResource` takes the keys the request names off that set, leaves every other tag
//!   alone, and removes nothing for a key the resource does not carry;
//! * `ListTagsForResource` reports exactly that stored set, for a resource carrying none
//!   too;
//! * a tag key in the `aws:` namespace AWS reserves for itself is no caller's to write or
//!   to remove: every call carrying one is refused whole, leaving the stored set untouched;
//! * a tag set belongs to the resource it was written against, and to no other;
//! * an ARN this account holds no resource under is refused by both, with the one wording
//!   this service words that refusal in;
//! * the set is bounded: a write that would take a resource past the tags-per-resource
//!   ceiling is refused whole, leaving the stored tags exactly as they were, while a write
//!   that only replaces values a resource already carries still serves at the ceiling.
//!
//! The rows span what the rules generalise over: how many tags one call writes, whether a
//! key is new or held, the length and the alphabet of a key and a value (including the
//! empty value and the longest key and value the model admits), whether the resource was
//! created with tags or without, and whether the resource named was never created or has
//! been deleted.

use std::collections::HashMap;
use std::sync::Arc;

use aws_smithy_schema::codec::{Codec, FinishSerializer};
use aws_smithy_schema::serde::{SerializableStruct, ShapeSerializer};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{CborCodec, DeserializableStruct};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_elbproxy_elbproxy::ops::types::{
    ConfigurationFile, CreateProxyInput, CreateProxyOutput, DeleteProxyInput,
    ListTagsForResourceInput, ListTagsForResourceOutput, ProxyConfiguration,
    ProxyIpAddressingConfiguration, ProxyIpConfiguration, ProxyNetworkUserConfiguration,
    ProxyVpcUserConfiguration, SecurityGroupDetails, SubnetDetails, TagResourceInput,
    UntagResourceInput, CREATE_PROXY_INPUT_SCHEMA, DELETE_PROXY_INPUT_SCHEMA,
    LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA, TAG_RESOURCE_INPUT_SCHEMA, UNTAG_RESOURCE_INPUT_SCHEMA,
};
use service_com_amazonaws_elbproxy_elbproxy::{state, EmulatedService};

/// The Region every request below is signed for. Deliberately NOT the emulator's fallback
/// (`us-east-1`).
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

/// An ARN of the form `ProxyIdentifier`'s pattern requires that this account holds no proxy
/// under — nobody ever created it.
const PROXY_NOBODY_HOLDS: &str =
    "arn:aws:elasticloadbalancing:us-west-2:123456789012:proxy/absent:0000000000000000";

/// The longest tag KEY the model admits: `TagKey` is 1..128 characters
/// (`smithy_query(query="shape",shape="TagKey")`).
const MAX_TAG_KEY_LENGTH: usize = 128;

/// The longest tag VALUE the model admits: `TagValue` is 0..256 characters
/// (`smithy_query(query="shape",shape="TagValue")`).
const MAX_TAG_VALUE_LENGTH: usize = 256;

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

/// This service on one shared engine: every call below sees the same store.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are not the subject of these cases; the requests still carry the SigV4
        // credential scope, which is what routes them and names the Region.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router }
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

    /// Create a proxy named `name`, carrying `tags`, and answer the ARN it was stored under.
    async fn proxy(&self, case: &str, name: &str, tags: &[(&str, &str)]) -> String {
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
                    tags: match tags.is_empty() {
                        true => None,
                        false => Some(tag_map(tags)),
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

    /// Write `tags` onto the resource `resource_arn` names.
    async fn tag(&self, resource_arn: &str, tags: HashMap<String, String>) -> Answer {
        self.call(
            "TagResource",
            TAG_RESOURCE_INPUT_SCHEMA,
            &TagResourceInput {
                resource_arn: resource_arn.to_string(),
                tags,
            },
        )
        .await
    }

    /// Take the tags `tag_keys` names off the resource `resource_arn` names.
    async fn untag(&self, resource_arn: &str, tag_keys: &[&str]) -> Answer {
        self.call(
            "UntagResource",
            UNTAG_RESOURCE_INPUT_SCHEMA,
            &UntagResourceInput {
                resource_arn: resource_arn.to_string(),
                tag_keys: tag_keys.iter().map(|key| key.to_string()).collect(),
            },
        )
        .await
    }

    /// Read the tags the resource `resource_arn` names holds.
    async fn list_tags(&self, resource_arn: &str) -> Answer {
        self.call(
            "ListTagsForResource",
            LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
            &ListTagsForResourceInput {
                resource_arn: resource_arn.to_string(),
            },
        )
        .await
    }

    /// The tags the resource `resource_arn` names holds, as sorted pairs, failing the case
    /// when the read is refused.
    async fn tags_of(&self, case: &str, resource_arn: &str) -> Vec<(String, String)> {
        let answered = self.list_tags(resource_arn).await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: ListTagsForResource expected 200, got {} with body {}",
            answered.status,
            answered.render()
        );
        let reported = answered
            .output::<ListTagsForResourceOutput>(case)
            .tags
            .unwrap_or_else(|| {
                panic!("case {case:?}: ListTagsForResource reports the resource's tag set")
            });
        sorted(reported.into_iter())
    }

    /// Write `tags` onto `resource_arn`, failing the case when the write is refused.
    async fn tag_ok(&self, case: &str, resource_arn: &str, tags: HashMap<String, String>) {
        let answered = self.tag(resource_arn, tags).await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: TagResource expected 200, got {} with body {}",
            answered.status,
            answered.render()
        );
    }

    /// Remove `tag_keys` from `resource_arn`, failing the case when the removal is refused.
    async fn untag_ok(&self, case: &str, resource_arn: &str, tag_keys: &[&str]) {
        let answered = self.untag(resource_arn, tag_keys).await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: UntagResource expected 200, got {} with body {}",
            answered.status,
            answered.render()
        );
    }
}

/// `pairs` as the `TagMap` a request carries.
fn tag_map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

/// `pairs` in key order, so two tag sets compare by content rather than by iteration order.
fn sorted(pairs: impl Iterator<Item = (String, String)>) -> Vec<(String, String)> {
    let mut sorted: Vec<(String, String)> = pairs.collect();
    sorted.sort();
    sorted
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

/// One row of the write table: the case, the tags that call writes, and the WHOLE set the
/// resource holds afterwards.
type WriteRow = (&'static str, HashMap<String, String>, Vec<(String, String)>);

/// One row of the removal table: the case, the keys that call names, and the WHOLE set the
/// resource holds afterwards.
type RemovalRow = (&'static str, &'static [&'static str], Vec<(String, String)>);

/// RULE: a tag write adds the keys the resource does not carry and replaces the values of
/// the keys it does, leaving every other tag alone; a read reports exactly that stored set.
#[tokio::test]
async fn a_write_adds_and_replaces_tags_and_a_read_reports_the_stored_set() {
    let emulator = Emulator::new();
    let proxy = emulator
        .proxy("created with tags", "tagged-proxy", &[("env", "prod")])
        .await;

    // The longest key and value the model admits, and a value of zero characters — the
    // bounds `TagKey` (1..128) and `TagValue` (0..256) publish.
    let longest_key = "k".repeat(MAX_TAG_KEY_LENGTH);
    let longest_value = "v".repeat(MAX_TAG_VALUE_LENGTH);

    let held = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        sorted(
            pairs
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string())),
        )
    };

    // (case, the tags this call writes, the WHOLE set the resource then holds)
    let rows: Vec<WriteRow> = vec![
        (
            "a key the resource does not carry is added",
            tag_map(&[("team", "networking")]),
            held(&[("env", "prod"), ("team", "networking")]),
        ),
        (
            "a key it already carries has its value replaced",
            tag_map(&[("env", "staging")]),
            held(&[("env", "staging"), ("team", "networking")]),
        ),
        (
            "several keys at once, one new and one held",
            tag_map(&[("env", "prod"), ("owner", "platform")]),
            held(&[
                ("env", "prod"),
                ("owner", "platform"),
                ("team", "networking"),
            ]),
        ),
        (
            "a value of zero characters",
            tag_map(&[("cost-centre", "")]),
            held(&[
                ("cost-centre", ""),
                ("env", "prod"),
                ("owner", "platform"),
                ("team", "networking"),
            ]),
        ),
        (
            "a key and a value outside ASCII",
            tag_map(&[("città", "naïve ✓")]),
            held(&[
                ("cost-centre", ""),
                ("città", "naïve ✓"),
                ("env", "prod"),
                ("owner", "platform"),
                ("team", "networking"),
            ]),
        ),
        (
            "the longest key and value the model admits",
            [(longest_key.clone(), longest_value.clone())]
                .into_iter()
                .collect(),
            {
                let mut expected = held(&[
                    ("cost-centre", ""),
                    ("città", "naïve ✓"),
                    ("env", "prod"),
                    ("owner", "platform"),
                    ("team", "networking"),
                ]);
                expected.push((longest_key.clone(), longest_value.clone()));
                sorted(expected.into_iter())
            },
        ),
        (
            "no tags at all writes nothing",
            HashMap::new(),
            {
                let mut expected = held(&[
                    ("cost-centre", ""),
                    ("città", "naïve ✓"),
                    ("env", "prod"),
                    ("owner", "platform"),
                    ("team", "networking"),
                ]);
                expected.push((longest_key.clone(), longest_value.clone()));
                sorted(expected.into_iter())
            },
        ),
    ];

    // The tags a create carried are the resource's tags before any write: a read reports
    // them, so later rows assert a change to a set that was already there.
    assert_eq!(
        emulator.tags_of("created with tags", &proxy).await,
        held(&[("env", "prod")]),
        "case {:?}: a read reports the tags the create stored",
        "created with tags"
    );

    for (case, written, expected) in rows {
        emulator.tag_ok(case, &proxy, written).await;
        let actual = emulator.tags_of(case, &proxy).await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the tag set {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: a resource created without tags carries none, and a read of it reports an empty tag
/// set rather than refusing.
#[tokio::test]
async fn a_resource_that_carries_no_tags_reports_an_empty_set() {
    let emulator = Emulator::new();
    let case = "created without tags";
    let proxy = emulator.proxy(case, "untagged-proxy", &[]).await;

    let actual = emulator.tags_of(case, &proxy).await;
    assert!(
        actual.is_empty(),
        "case {case:?}: expected no tags, got {actual:?}"
    );
}

/// RULE: a tag set belongs to the resource it was written against, and a write against one
/// resource changes no other resource's tags.
#[tokio::test]
async fn a_tag_set_belongs_to_the_resource_it_was_written_against() {
    let emulator = Emulator::new();
    let case = "two resources of one account";
    let first = emulator.proxy(case, "first-proxy", &[("env", "prod")]).await;
    let second = emulator
        .proxy(case, "second-proxy", &[("env", "test")])
        .await;

    emulator
        .tag_ok(case, &first, tag_map(&[("team", "networking")]))
        .await;

    let first_tags = emulator.tags_of(case, &first).await;
    assert_eq!(
        first_tags,
        vec![
            ("env".to_string(), "prod".to_string()),
            ("team".to_string(), "networking".to_string()),
        ],
        "case {case:?}: expected the written tag on the resource it was written against, \
         got {first_tags:?}"
    );
    let second_tags = emulator.tags_of(case, &second).await;
    assert_eq!(
        second_tags,
        vec![("env".to_string(), "test".to_string())],
        "case {case:?}: expected the other resource's tags unchanged, got {second_tags:?}"
    );
}

/// RULE: a tagging call naming an ARN this account holds no resource under is refused with
/// the modelled 404, naming the ARN the request carried — whether the resource was never
/// created or has been deleted, and for the write and the read alike.
#[tokio::test]
async fn an_arn_this_account_holds_no_resource_under_is_refused() {
    let emulator = Emulator::new();
    let deleted = emulator.proxy("a deleted resource", "gone-proxy", &[]).await;
    emulator.delete_proxy("a deleted resource", &deleted).await;

    // (case, the ARN named)
    let rows: Vec<(&str, &str)> = vec![
        ("a proxy ARN nobody created", PROXY_NOBODY_HOLDS),
        ("a resource that has been deleted", &deleted),
        (
            "an ARN of another service's resource",
            "arn:aws:acm:us-west-2:123456789012:certificate/00000000-0000-4000-8000-000000000000",
        ),
        ("a value that is no ARN at all", "not-an-arn"),
    ];

    for (case, resource_arn) in rows {
        let written = emulator.tag(resource_arn, tag_map(&[("env", "prod")])).await;
        assert_refusal(
            case,
            &written,
            404,
            "ResourceNotFoundException",
            &format!("Proxy not found: {resource_arn}"),
        );
        let read = emulator.list_tags(resource_arn).await;
        assert_refusal(
            case,
            &read,
            404,
            "ResourceNotFoundException",
            &format!("Proxy not found: {resource_arn}"),
        );
    }
}

/// RULE: a resource's tag set is bounded — a write that would take it past the
/// tags-per-resource ceiling is refused whole, leaving the stored tags exactly as they were,
/// while a write that only replaces values of keys it already carries still serves.
#[tokio::test]
async fn a_write_past_the_ceiling_is_refused_whole() {
    let emulator = Emulator::new();
    let case = "a resource at the ceiling";
    let proxy = emulator.proxy(case, "full-proxy", &[]).await;

    let ceiling = state::MAX_TAGS_PER_RESOURCE;
    let at_the_ceiling: HashMap<String, String> = (0..ceiling)
        .map(|index| (format!("key-{index:04}"), format!("value-{index:04}")))
        .collect();
    emulator
        .tag_ok(case, &proxy, at_the_ceiling.clone())
        .await;
    let filled = emulator.tags_of(case, &proxy).await;
    assert_eq!(
        filled.len(),
        ceiling,
        "case {case:?}: expected {ceiling} tags stored, got {}",
        filled.len()
    );

    // One more key than the resource can hold, and a batch of them: both are refused, and
    // neither leaves a partial write behind.
    let expected_message = format!(
        "You have reached the maximum number of tags ({ceiling}) that can be added to a \
         resource."
    );
    for (over_case, written) in [
        ("one key past the ceiling", tag_map(&[("one-too-many", "x")])),
        (
            "a batch of keys past the ceiling",
            tag_map(&[("over-a", "x"), ("over-b", "y"), ("over-c", "z")]),
        ),
        (
            "a batch mixing held keys with new ones",
            tag_map(&[("key-0000", "replaced"), ("over-d", "x")]),
        ),
    ] {
        let refused = emulator.tag(&proxy, written).await;
        assert_refusal(
            over_case,
            &refused,
            402,
            "ServiceQuotaExceededException",
            &expected_message,
        );
        let after = emulator.tags_of(over_case, &proxy).await;
        assert_eq!(
            after,
            sorted(at_the_ceiling.clone().into_iter()),
            "case {over_case:?}: expected the stored tags unchanged by a refused write, got \
             {} of them",
            after.len()
        );
    }

    // Replacing the value of a key the resource already carries does not grow the set, so it
    // is served at the ceiling.
    let replace_case = "replacing a held key at the ceiling";
    emulator
        .tag_ok(
            replace_case,
            &proxy,
            tag_map(&[("key-0000", "replaced"), ("key-0001", "replaced")]),
        )
        .await;
    let after = emulator.tags_of(replace_case, &proxy).await;
    assert_eq!(
        after.len(),
        ceiling,
        "case {replace_case:?}: expected {ceiling} tags still stored, got {}",
        after.len()
    );
    assert_eq!(
        after
            .iter()
            .filter(|(_, value)| value == "replaced")
            .count(),
        2,
        "case {replace_case:?}: expected both replaced values stored, got {after:?}"
    );
}

/// RULE: a removal takes exactly the keys the request names off the set the resource HOLDS,
/// leaves every other tag alone, and removes nothing for a key the resource does not carry —
/// so a read after a round trip of writes and removals reports what they left.
#[tokio::test]
async fn a_removal_takes_the_named_keys_off_and_leaves_every_other_tag() {
    let emulator = Emulator::new();
    let case = "a resource created with tags";
    let proxy = emulator
        .proxy(case, "untagged-later-proxy", &[("env", "prod"), ("stage", "beta")])
        .await;
    emulator
        .tag_ok(
            case,
            &proxy,
            tag_map(&[("team", "networking"), ("owner", "platform")]),
        )
        .await;

    let held = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        sorted(
            pairs
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string())),
        )
    };

    // (case, the keys this removal names, the WHOLE set the resource then holds) — the rows
    // differ in how many keys one call names and in whether the resource carries them.
    let rows: Vec<RemovalRow> = vec![
        (
            "one key the resource carries",
            &["stage"],
            held(&[
                ("env", "prod"),
                ("owner", "platform"),
                ("team", "networking"),
            ]),
        ),
        (
            "a key the resource does not carry removes nothing",
            &["absent"],
            held(&[
                ("env", "prod"),
                ("owner", "platform"),
                ("team", "networking"),
            ]),
        ),
        (
            "the same key again, already gone",
            &["stage"],
            held(&[
                ("env", "prod"),
                ("owner", "platform"),
                ("team", "networking"),
            ]),
        ),
        (
            "several keys at once, one of them absent",
            &["owner", "team", "absent"],
            held(&[("env", "prod")]),
        ),
        ("the last key the resource carries", &["env"], Vec::new()),
    ];

    for (row_case, removed, expected) in rows {
        emulator.untag_ok(row_case, &proxy, removed).await;
        let actual = emulator.tags_of(row_case, &proxy).await;
        assert_eq!(
            actual, expected,
            "case {row_case:?}: expected the tag set {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: a tag key in the `aws:` namespace AWS reserves for its own metadata is no caller's
/// to write or to remove — whatever the case of the prefix and whichever operation carries
/// it, the request is refused whole with the modelled 400 `ValidationException`, naming the
/// operation it invoked, and the stored tag set is left exactly as it was.
#[tokio::test]
async fn a_tag_key_aws_reserves_is_refused_on_every_call_that_writes_or_removes_tags() {
    let emulator = Emulator::new();
    let case = "a resource carrying the account's own tags";
    let proxy = emulator
        .proxy(case, "reserved-key-proxy", &[("env", "prod"), ("stage", "beta")])
        .await;
    let untouched = vec![
        ("env".to_string(), "prod".to_string()),
        ("stage".to_string(), "beta".to_string()),
    ];

    // The message each operation words the refusal in: one sentence whose only variable part
    // is the operation name as the request invoked it, lower-cased.
    let tag_refusal = "An error occurred when calling the tagresource operation: Tag keys \
                       beginning with aws: are reserved for AWS use.";
    let untag_refusal = "An error occurred when calling the untagresource operation: Tag keys \
                         beginning with aws: are reserved for AWS use.";
    let create_refusal = "An error occurred when calling the createproxy operation: Tag keys \
                          beginning with aws: are reserved for AWS use.";

    // (case, the keys the call carries) — spanning the case of the prefix, what follows it,
    // and whether the call also carries keys the account may hold.
    let reserved_rows: Vec<(&str, &[&str])> = vec![
        ("the prefix in lower case", &["aws:owner"]),
        ("the prefix in upper case", &["AWS:owner"]),
        ("the prefix in mixed case", &["Aws:Cloudformation:Stack-Name"]),
        ("the prefix with nothing after it", &["aws:"]),
        ("a reserved key beside a legal one", &["team", "aws:owner"]),
        ("two reserved keys", &["aws:owner", "aws:created-by"]),
    ];

    for (row_case, keys) in reserved_rows {
        let written = emulator
            .tag(
                &proxy,
                keys.iter().map(|key| (key.to_string(), "x".to_string())).collect(),
            )
            .await;
        assert_refusal(row_case, &written, 400, "ValidationException", tag_refusal);

        let removed = emulator.untag(&proxy, keys).await;
        assert_refusal(row_case, &removed, 400, "ValidationException", untag_refusal);

        let after = emulator.tags_of(row_case, &proxy).await;
        assert_eq!(
            after, untouched,
            "case {row_case:?}: expected the stored tags unchanged by a refused call, got \
             {after:?}"
        );
    }

    // A create carries tags too, and the same rule holds for them: the proxy is not created,
    // which is why the same name is still free afterwards.
    let create_case = "a create carrying a reserved key";
    let refused = emulator
        .call(
            "CreateProxy",
            CREATE_PROXY_INPUT_SCHEMA,
            &CreateProxyInput {
                name: "reserved-create-proxy".to_string(),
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
                tags: Some(tag_map(&[("env", "prod"), ("aws:owner", "platform")])),
                ..Default::default()
            },
        )
        .await;
    assert_refusal(
        create_case,
        &refused,
        400,
        "ValidationException",
        create_refusal,
    );
    let created = emulator
        .proxy(create_case, "reserved-create-proxy", &[("env", "prod")])
        .await;
    let created_tags = emulator.tags_of(create_case, &created).await;
    assert_eq!(
        created_tags,
        vec![("env".to_string(), "prod".to_string())],
        "case {create_case:?}: expected the refused create to have stored nothing, so the \
         name is free and the proxy created under it carries only the legal tag, got \
         {created_tags:?}"
    );
}

/// RULE: only the reserved namespace itself is reserved — a key that merely resembles it is
/// the account's to write, read and remove like any other.
#[tokio::test]
async fn a_key_that_only_resembles_the_reserved_namespace_is_the_accounts_to_hold() {
    let emulator = Emulator::new();
    let case = "keys outside the reserved namespace";
    let proxy = emulator.proxy(case, "aws-lookalike-proxy", &[]).await;

    // Keys sharing letters with the reserved prefix but lying outside the namespace: the
    // prefix without its colon, a longer word starting with it, the prefix behind another
    // segment, and the prefix behind a space.
    let legal: &[&str] = &["aws", "awsome", "my-aws:key", " aws:owner", "AWSKEY"];

    for key in legal {
        emulator
            .tag_ok(case, &proxy, tag_map(&[(key, "held")]))
            .await;
        let after = emulator.tags_of(case, &proxy).await;
        assert!(
            after
                .iter()
                .any(|(held, value)| held == key && value == "held"),
            "case {key:?}: expected the key stored like any other, got {after:?}"
        );
        emulator.untag_ok(case, &proxy, &[key]).await;
        let after = emulator.tags_of(case, &proxy).await;
        assert!(
            after.iter().all(|(held, _)| held != key),
            "case {key:?}: expected the key removed like any other, got {after:?}"
        );
    }
}
