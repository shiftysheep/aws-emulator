// SPDX-License-Identifier: CC0-1.0

//! A proxy's ATTRIBUTES, over this service's own `rpcv2Cbor` wire.
//!
//! Every assertion here goes through `MultiServiceRouter::dispatch`, so it exercises the
//! same path a real SDK client takes: routing, deserialization, boundary constraint
//! validation, the handler, and error rendering.
//!
//! The rules under test, each over a SET of inputs rather than one request:
//!
//! * a proxy's attributes are the FIXED set this service defines, so `GetProxyAttributes`
//!   reports every one of them — the value written for it where a write named it, and the
//!   attribute's own default everywhere else — whatever the create carried;
//! * `UpdateProxyAttributes` writes the attributes the request names onto the set the proxy
//!   holds, leaves every attribute it does not name alone, and answers the set it left
//!   behind, which is what the next read reports;
//! * an attribute this service does not define, and a value outside the set an attribute
//!   admits, are refused WHOLE — by the create as well as by the update — so the proxy's
//!   attributes are left exactly as they were and no proxy is created carrying one;
//! * a proxy whose deletion protection is on is not deleted, and the same delete goes through
//!   once that attribute is written off;
//! * an identifier this account holds no proxy for is refused by both, with the one wording
//!   this service words that refusal in.
//!
//! The rows span what the rules generalise over: which attributes a call names and how many,
//! whether the value is a yes/no one or free text, whether it equals the attribute's default,
//! whether the attribute was set by the create or by a later write, and whether the proxy
//! named was never created or has been deleted.

use std::sync::Arc;

use aws_smithy_schema::codec::{Codec, FinishSerializer};
use aws_smithy_schema::serde::{SerializableStruct, ShapeSerializer};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{CborCodec, DeserializableStruct};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_elbproxy_elbproxy::ops::types::{
    Attribute, ConfigurationFile, CreateProxyInput, CreateProxyOutput, DeleteProxyInput,
    GetProxyAttributesInput, GetProxyAttributesOutput, GetProxyInput, ProxyConfiguration,
    ProxyIpAddressingConfiguration, ProxyIpConfiguration, ProxyNetworkUserConfiguration,
    ProxyVpcUserConfiguration, SecurityGroupDetails, SubnetDetails, UpdateProxyAttributesInput,
    UpdateProxyAttributesOutput, CREATE_PROXY_INPUT_SCHEMA, DELETE_PROXY_INPUT_SCHEMA,
    GET_PROXY_ATTRIBUTES_INPUT_SCHEMA, GET_PROXY_INPUT_SCHEMA, UPDATE_PROXY_ATTRIBUTES_INPUT_SCHEMA,
};
use service_com_amazonaws_elbproxy_elbproxy::EmulatedService;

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

/// Every attribute a proxy carries, with the default each of them reports — and `None` for
/// the one this service reports no default for.
///
/// Written out here rather than read off the implementation, so these cases pin the set and
/// the defaults rather than whatever the service happens to hold. Source: the answers the
/// model's own examples carry, every one of which lists exactly these keys with exactly
/// these defaults
/// (`smithy_query(query="operation",operation="GetProxyAttributes,UpdateProxyAttributes")`
/// reports the examples; `waf.web_acl_arn` is the entry they report with no `defaultValue`).
const CATALOG: &[(&str, Option<&str>)] = &[
    ("ddos_protection.syn_cookie.mode", Some("reactive")),
    ("deletion_protection.enabled", Some("false")),
    ("envoy.component_log_level", Some("")),
    ("envoy.log_level", Some("warn")),
    ("waf.fail_open.enabled", Some("false")),
    ("waf.web_acl_arn", None),
];

/// The attribute that decides whether a proxy may be deleted.
const DELETION_PROTECTION: &str = "deletion_protection.enabled";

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

/// One attribute as a read reports it: the key, the value, and the default beside it.
type Reported = (String, String, Option<String>);

/// The attributes one call names, as the rows write them.
type Pairs = &'static [(&'static str, &'static str)];

/// One row of the create table: the case, the proxy's name, and the attributes the create
/// names.
type CreateRow = (&'static str, &'static str, Pairs);

/// One row of the update table: the case, the attributes that write names, and the whole set
/// the proxy then holds.
type UpdateRow = (&'static str, Pairs, Pairs);

/// One row of the refusal table: the case, the attributes the write names, and the refusal
/// it earns.
type RefusalRow = (&'static str, Pairs, String);

/// One row of the deletion-protection table: the case, the proxy's name, the attributes the
/// create names, and whether a later write is what turns the protection on.
type ProtectionRow = (&'static str, &'static str, Pairs, bool);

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

    /// Create the proxy `name`, carrying `attributes`.
    async fn create(&self, name: &str, attributes: &[(&str, &str)]) -> Answer {
        self.call(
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
                attributes: match attributes.is_empty() {
                    true => None,
                    false => Some(attribute_list(attributes)),
                },
                ..Default::default()
            },
        )
        .await
    }

    /// Create the proxy `name` carrying `attributes`, failing the case when the create is
    /// refused, and answer the ARN it was stored under.
    async fn proxy(&self, case: &str, name: &str, attributes: &[(&str, &str)]) -> String {
        let answered = self.create(name, attributes).await;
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

    /// Read the attributes of the proxy `identifier` names.
    async fn get_attributes(&self, identifier: &str) -> Answer {
        self.call(
            "GetProxyAttributes",
            GET_PROXY_ATTRIBUTES_INPUT_SCHEMA,
            &GetProxyAttributesInput {
                proxy_identifier: identifier.to_string(),
            },
        )
        .await
    }

    /// Write `attributes` onto the proxy `identifier` names.
    async fn update_attributes(&self, identifier: &str, attributes: &[(&str, &str)]) -> Answer {
        self.call(
            "UpdateProxyAttributes",
            UPDATE_PROXY_ATTRIBUTES_INPUT_SCHEMA,
            &UpdateProxyAttributesInput {
                proxy_identifier: identifier.to_string(),
                attributes: attribute_list(attributes),
            },
        )
        .await
    }

    /// Delete the proxy `identifier` names.
    async fn delete(&self, identifier: &str) -> Answer {
        self.call(
            "DeleteProxy",
            DELETE_PROXY_INPUT_SCHEMA,
            &DeleteProxyInput {
                proxy_identifier: identifier.to_string(),
            },
        )
        .await
    }

    /// Read the proxy `identifier` names.
    async fn get(&self, identifier: &str) -> Answer {
        self.call(
            "GetProxy",
            GET_PROXY_INPUT_SCHEMA,
            &GetProxyInput {
                proxy_identifier: identifier.to_string(),
            },
        )
        .await
    }

    /// The attributes the proxy `identifier` names carries, failing the case when the read is
    /// refused.
    async fn attributes_of(&self, case: &str, identifier: &str) -> Vec<Reported> {
        let answered = self.get_attributes(identifier).await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: GetProxyAttributes expected 200, got {} with body {}",
            answered.status,
            answered.render()
        );
        let reported = answered
            .output::<GetProxyAttributesOutput>(case)
            .attributes
            .unwrap_or_else(|| {
                panic!("case {case:?}: GetProxyAttributes reports the proxy's attributes")
            });
        reported
            .into_iter()
            .map(|entry| (entry.key, entry.value, entry.default_value))
            .collect()
    }
}

/// `pairs` as the `ProxyAttributeList` a request carries.
fn attribute_list(pairs: &[(&str, &str)]) -> Vec<Attribute> {
    pairs
        .iter()
        .map(|(key, value)| Attribute {
            key: key.to_string(),
            value: value.to_string(),
        })
        .collect()
}

/// Every attribute as a read reports it once `written` has been written: the whole catalog,
/// each entry carrying the value written for it or the one it has until something is.
fn expected(written: &[(&str, &str)]) -> Vec<Reported> {
    CATALOG
        .iter()
        .map(|(key, default)| {
            let value = written
                .iter()
                .find(|(named, _)| named == key)
                .map_or_else(|| default.unwrap_or_default(), |(_, value)| value);
            (
                (*key).to_string(),
                value.to_string(),
                default.map(str::to_string),
            )
        })
        .collect()
}

/// The refusal a key this service defines no attribute under earns.
fn unrecognized_key(key: &str) -> String {
    format!("Proxy attribute key '{key}' is not recognized")
}

/// The refusal a value outside a yes/no attribute's set earns.
fn bad_boolean(value: &str) -> String {
    format!("'{value}' must be one of [true, false]")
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

/// RULE: a read reports every attribute this service defines, carrying the value the create
/// wrote for it and the attribute's own default where the create wrote none.
#[tokio::test]
async fn a_read_reports_every_attribute_a_create_wrote_and_the_defaults_it_did_not() {
    let emulator = Emulator::new();

    // The rows differ along which attributes the create names and how many: none at all, one
    // yes/no attribute, one free-text attribute, a value that equals the attribute's own
    // default, and the whole set at once.
    let rows: &[CreateRow] = &[
        ("no attributes at all", "plain-proxy", &[]),
        (
            "one yes/no attribute",
            "protected-proxy",
            &[(DELETION_PROTECTION, "true")],
        ),
        (
            "one free-text attribute",
            "logging-proxy",
            &[("envoy.component_log_level", "http:debug,router:debug")],
        ),
        (
            "a value that equals the attribute's own default",
            "default-proxy",
            &[("envoy.log_level", "warn")],
        ),
        (
            "the attribute this service reports no default for",
            "acl-proxy",
            &[(
                "waf.web_acl_arn",
                "arn:aws:wafv2:us-west-2:123456789012:regional/webacl/demo/1234",
            )],
        ),
        (
            "every attribute at once",
            "every-attribute-proxy",
            &[
                ("ddos_protection.syn_cookie.mode", "reactive"),
                (DELETION_PROTECTION, "false"),
                ("envoy.component_log_level", "upstream:info"),
                ("envoy.log_level", "debug"),
                ("waf.fail_open.enabled", "true"),
                ("waf.web_acl_arn", ""),
            ],
        ),
    ];

    for (case, name, written) in rows {
        let arn = emulator.proxy(case, name, written).await;
        let reported = emulator.attributes_of(case, &arn).await;
        assert_eq!(
            reported,
            expected(written),
            "case {case:?}: expected every attribute, the written ones carrying what the \
             create wrote, got {reported:?}"
        );
    }
}

/// RULE: a write changes the attributes it names and nothing else, and answers the set it
/// left behind — which is what the next read reports.
#[tokio::test]
async fn an_update_changes_only_what_it_names_and_a_read_reports_what_it_left() {
    let emulator = Emulator::new();
    let arn = emulator
        .proxy("created with one attribute", "updated-proxy", &[
            (DELETION_PROTECTION, "true"),
        ])
        .await;

    // Each row is applied to the proxy the row before it left, so the rule "attributes you
    // don't specify are unchanged" is asserted ACROSS writes: the case, the attributes that
    // write names, and the whole set the proxy then holds.
    let rows: &[UpdateRow] = &[
        (
            "a write naming nothing",
            &[],
            &[(DELETION_PROTECTION, "true")],
        ),
        (
            "a second attribute beside the first",
            &[("envoy.log_level", "debug")],
            &[(DELETION_PROTECTION, "true"), ("envoy.log_level", "debug")],
        ),
        (
            "a value replaced on an attribute already written",
            &[("envoy.log_level", "info")],
            &[(DELETION_PROTECTION, "true"), ("envoy.log_level", "info")],
        ),
        (
            "two attributes in one write",
            &[
                ("waf.fail_open.enabled", "true"),
                ("waf.web_acl_arn", "arn:aws:wafv2:us-west-2:123456789012:regional/webacl/demo/1234"),
            ],
            &[
                (DELETION_PROTECTION, "true"),
                ("envoy.log_level", "info"),
                ("waf.fail_open.enabled", "true"),
                ("waf.web_acl_arn", "arn:aws:wafv2:us-west-2:123456789012:regional/webacl/demo/1234"),
            ],
        ),
        (
            "an attribute written back to its own default",
            &[("envoy.log_level", "warn")],
            &[
                (DELETION_PROTECTION, "true"),
                ("envoy.log_level", "warn"),
                ("waf.fail_open.enabled", "true"),
                ("waf.web_acl_arn", "arn:aws:wafv2:us-west-2:123456789012:regional/webacl/demo/1234"),
            ],
        ),
        (
            "the yes/no attribute written off again",
            &[(DELETION_PROTECTION, "false")],
            &[
                (DELETION_PROTECTION, "false"),
                ("envoy.log_level", "warn"),
                ("waf.fail_open.enabled", "true"),
                ("waf.web_acl_arn", "arn:aws:wafv2:us-west-2:123456789012:regional/webacl/demo/1234"),
            ],
        ),
    ];

    for (case, written, held) in rows {
        let answered = emulator.update_attributes(&arn, written).await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: UpdateProxyAttributes expected 200, got {} with body {}",
            answered.status,
            answered.render()
        );
        let answered: Vec<Reported> = answered
            .output::<UpdateProxyAttributesOutput>(case)
            .attributes
            .into_iter()
            .map(|entry| (entry.key, entry.value, entry.default_value))
            .collect();
        assert_eq!(
            answered,
            expected(held),
            "case {case:?}: expected the write to answer the set it left behind, got \
             {answered:?}"
        );
        let reported = emulator.attributes_of(case, &arn).await;
        assert_eq!(
            reported, answered,
            "case {case:?}: expected the read to report what the write answered, got \
             {reported:?}"
        );
    }
}

/// RULE: a write naming an attribute this service does not define, or a value outside the
/// set an attribute admits, is refused whole — by the create as much as by the update — so
/// the proxy's attributes are left exactly as they were.
#[tokio::test]
async fn an_attribute_write_outside_the_catalog_is_refused_whole() {
    let emulator = Emulator::new();
    let held: &[(&str, &str)] = &[(DELETION_PROTECTION, "true")];
    let arn = emulator
        .proxy("created with one attribute", "refusing-proxy", held)
        .await;

    // The rows span a key no attribute carries, a key differing from a defined one only in
    // case, an undefined key beside a defined one, and three values a yes/no attribute does
    // not admit.
    let rows: &[RefusalRow] = &[
        (
            "a key no attribute carries",
            &[("access_logs.s3.enabled", "false")],
            unrecognized_key("access_logs.s3.enabled"),
        ),
        (
            "a key that differs only in case",
            &[("Deletion_Protection.Enabled", "true")],
            unrecognized_key("Deletion_Protection.Enabled"),
        ),
        (
            "an undefined key beside a defined one",
            &[("envoy.log_level", "debug"), ("envoy.listeners", "2")],
            unrecognized_key("envoy.listeners"),
        ),
        (
            "a word a yes/no attribute does not admit",
            &[(DELETION_PROTECTION, "yes")],
            bad_boolean("yes"),
        ),
        (
            "a yes/no value in the wrong case",
            &[("waf.fail_open.enabled", "TRUE")],
            bad_boolean("TRUE"),
        ),
        (
            "an empty value on a yes/no attribute",
            &[(DELETION_PROTECTION, "")],
            bad_boolean(""),
        ),
    ];

    for (case, written, message) in rows {
        let refused = emulator.update_attributes(&arn, written).await;
        assert_refusal(case, &refused, 400, "ValidationException", message);
        let reported = emulator.attributes_of(case, &arn).await;
        assert_eq!(
            reported,
            expected(held),
            "case {case:?}: a refused write leaves the attributes as they were, got \
             {reported:?}"
        );

        // The same reading judges the attributes a CREATE carries, and a create it refuses
        // stores no proxy at all: the name is still free afterwards.
        let name = "created-with-a-bad-attribute";
        let refused = emulator.create(name, written).await;
        assert_refusal(case, &refused, 400, "ValidationException", message);
        let created = emulator.proxy(case, name, &[]).await;
        assert_eq!(
            emulator.attributes_of(case, &created).await,
            expected(&[]),
            "case {case:?}: the refused create stored nothing, so the name was free"
        );
        let gone = emulator.delete(&created).await;
        assert_eq!(
            gone.status,
            200,
            "case {case:?}: DeleteProxy expected 200, got {} with body {}",
            gone.status,
            gone.render()
        );
    }
}

/// RULE: a proxy whose deletion protection is on is not deleted, whichever call turned it
/// on, and the same delete goes through once that attribute is written off.
#[tokio::test]
async fn deletion_protection_refuses_the_delete_until_the_attribute_is_written_off() {
    let emulator = Emulator::new();

    // The rows span how the protection got on: written by the create, written by a later
    // update, and written by an update onto a proxy created with it off.
    let rows: &[ProtectionRow] = &[
        (
            "protected by the create",
            "protected-at-create",
            &[(DELETION_PROTECTION, "true")],
            false,
        ),
        (
            "protected by a later write",
            "protected-later",
            &[],
            true,
        ),
        (
            "protected by a write onto a proxy created with it off",
            "protected-after-off",
            &[(DELETION_PROTECTION, "false")],
            true,
        ),
    ];

    for (case, name, created_with, protect_later) in rows {
        let arn = emulator.proxy(case, name, created_with).await;
        if *protect_later {
            let answered = emulator
                .update_attributes(&arn, &[(DELETION_PROTECTION, "true")])
                .await;
            assert_eq!(
                answered.status,
                200,
                "case {case:?}: UpdateProxyAttributes expected 200, got {} with body {}",
                answered.status,
                answered.render()
            );
        }

        let refused = emulator.delete(&arn).await;
        assert_refusal(
            case,
            &refused,
            400,
            "OperationNotPermittedException",
            &format!("Proxy {name} has deletion protection enabled and cannot be deleted."),
        );
        let still_there = emulator.get(&arn).await;
        assert_eq!(
            still_there.status,
            200,
            "case {case:?}: the refused delete left the proxy readable, got {} with body {}",
            still_there.status,
            still_there.render()
        );

        // Written off, the same delete goes through.
        let answered = emulator
            .update_attributes(&arn, &[(DELETION_PROTECTION, "false")])
            .await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: UpdateProxyAttributes expected 200, got {} with body {}",
            answered.status,
            answered.render()
        );
        let deleted = emulator.delete(&arn).await;
        assert_eq!(
            deleted.status,
            200,
            "case {case:?}: expected the delete to go through once protection is off, got {} \
             with body {}",
            deleted.status,
            deleted.render()
        );
    }
}

/// RULE: an identifier this account holds no proxy for names no attributes to read or to
/// write, and both calls are refused with the one wording this service words that refusal in.
#[tokio::test]
async fn attributes_of_a_proxy_this_account_does_not_hold_are_refused() {
    let emulator = Emulator::new();
    let deleted = emulator.proxy("a deleted proxy", "doomed-proxy", &[]).await;
    let answered = emulator.delete(&deleted).await;
    assert_eq!(
        answered.status,
        200,
        "case \"a deleted proxy\": DeleteProxy expected 200, got {} with body {}",
        answered.status,
        answered.render()
    );

    // The rows span an identifier nobody ever created and one whose proxy has been deleted.
    let rows: &[(&str, &str)] = &[
        ("a proxy nobody created", PROXY_NOBODY_HOLDS),
        ("a deleted proxy", deleted.as_str()),
    ];

    for (case, identifier) in rows {
        let message = format!("Proxy not found: {identifier}");
        assert_refusal(
            case,
            &emulator.get_attributes(identifier).await,
            404,
            "ResourceNotFoundException",
            &message,
        );
        assert_refusal(
            case,
            &emulator
                .update_attributes(identifier, &[(DELETION_PROTECTION, "true")])
                .await,
            404,
            "ResourceNotFoundException",
            &message,
        );
    }
}
