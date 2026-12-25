// SPDX-License-Identifier: CC0-1.0

//! The sentences this service answers a refusal with, and the delivery configuration a
//! read of a configuration set reports, end to end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this
//! service registered — through the shared harness in the sibling
//! [`crate::configuration_sets`] suite, so routing, the constraint walk, the handler and
//! serialization are all exercised.
//!
//! The rules these cases pin:
//!
//! * the per-resource tag ceiling is refused with ONE wholly fixed sentence, which states
//!   the ceiling and nothing of the request — not the count it carried, not the tag and not
//!   the resource — whichever operation enforces it;
//! * a constraint clause names the member path and the requirement it broke and WITHHOLDS
//!   the value that broke it, whether the member was outside an enum's value set, past a
//!   range bound or absent where the shape requires it; a value shorter than a modelled
//!   length minimum is the one clause that quotes the value;
//! * the bracketed value list of an enum clause is the order THIS SERVICE publishes for
//!   that enum, which for `TlsPolicy` is not the order the model declares;
//! * each resource kind's naming-conflict and not-found sentences are the ones the service
//!   words for that kind and that operation, interpolating only the name from the request;
//! * every configuration set HAS delivery options, so a read reports the member whether or
//!   not a write configured one — carrying exactly the members a write stated, and empty
//!   where the set carries nothing of its own, which is also what a later write stating no
//!   member resets it to.
//!
//! The tables span what the rules generalise over: the operation that enforces the tag
//! ceiling and the number of tags past it, the constraint class and the member path the
//! clause names, the shape of a value outside an enum's set, the form of the name a
//! refusal interpolates, and the members a delivery write carries.

use serde_json::{json, Value};

use crate::configuration_sets::{reported_delivery_options, Reply, Ses};

/// Tags one resource may carry, from the crate's own constant: the model's `Tag`
/// documentation states "A resource can have as many as 50 tags"
/// (`smithy_query(query="shape",shape="Tag")`).
const MAX_TAGS_PER_RESOURCE: usize =
    service_com_amazonaws_sesv2_simpleemailservice_v2::state::MAX_TAGS_PER_RESOURCE;

/// The clause separator the framework renders, shared by every requirement.
const SEPARATOR: &str = " failed to satisfy constraint: ";

/// The canonical account id every emulated ARN of this account carries.
const ACCOUNT_ID: &str = "000000000000";

/// The Region every call in this suite is signed for.
const HOME: &str = "us-east-1";

/// The published bounds of `MaxDeliverySeconds`, from the member's own range
/// (`smithy_query(query="operation",operation="PutConfigurationSetDeliveryOptions")`:
/// range 300..50400).
const MIN_DELIVERY_SECONDS: i64 = 300;
const MAX_DELIVERY_SECONDS: i64 = 50400;

/// The value list this service states for `TlsPolicy`.
///
/// `smithy_query(query="shape",shape="TlsPolicy")` declares the values in the order
/// `REQUIRE, OPTIONAL`; the order below is the one the service states when it refuses a
/// policy outside the set.
const TLS_POLICY_LIST: &str = "[OPTIONAL, REQUIRE]";

/// Every value `TlsPolicy` declares (`smithy_query(query="shape",shape="TlsPolicy")`).
const TLS_POLICIES: [&str; 2] = ["REQUIRE", "OPTIONAL"];

/// The sentence this service answers a request that would leave one resource carrying more
/// tags than it may hold — wholly fixed text, spelled out here rather than read from the
/// crate so a change to the handler's wording fails these rows.
fn tag_ceiling_refusal() -> String {
    format!(
        "Maximum of {MAX_TAGS_PER_RESOURCE} user tags are allowed per resource, consider \
         reducing the number of tags in the request"
    )
}

/// `count` tags, as a request's `TagList`.
fn tags(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| json!({"Key": format!("key-{index}"), "Value": format!("value-{index}")}))
            .collect(),
    )
}

/// The calls this suite drives, over the shared harness.
trait Calls {
    async fn create_pool(&self, body: Value) -> Reply;
    async fn get_pool(&self, pool_name: &str) -> Reply;
    async fn get_dedicated_ips(&self, pool_name: &str) -> Reply;
    async fn create_template(&self, body: Value) -> Reply;
    async fn create_custom_template(&self, body: Value) -> Reply;
    async fn update_custom_template(&self, name: &str, body: Value) -> Reply;
    async fn create_endpoint(&self, body: Value) -> Reply;
    async fn tag_resource(&self, body: Value) -> Reply;
    async fn create_tenant(&self, body: Value) -> Reply;
    async fn put_delivery_options(&self, set: &str, body: Value) -> Reply;
}

impl Calls for Ses {
    /// `CreateDedicatedIpPool`: `POST /v2/email/dedicated-ip-pools`.
    async fn create_pool(&self, body: Value) -> Reply {
        self.call("POST", "/v2/email/dedicated-ip-pools", Some(body))
            .await
    }

    /// `GetDedicatedIpPool`: `GET /v2/email/dedicated-ip-pools/{PoolName}`.
    async fn get_pool(&self, pool_name: &str) -> Reply {
        self.call(
            "GET",
            &format!("/v2/email/dedicated-ip-pools/{pool_name}"),
            None,
        )
        .await
    }

    /// `GetDedicatedIps`: `GET /v2/email/dedicated-ips`, narrowed to one pool through its
    /// `@httpQuery` `PoolName`.
    async fn get_dedicated_ips(&self, pool_name: &str) -> Reply {
        self.call(
            "GET",
            &format!("/v2/email/dedicated-ips?PoolName={pool_name}"),
            None,
        )
        .await
    }

    /// `CreateEmailTemplate`: `POST /v2/email/templates`.
    async fn create_template(&self, body: Value) -> Reply {
        self.call("POST", "/v2/email/templates", Some(body)).await
    }

    /// `CreateCustomVerificationEmailTemplate`: `POST
    /// /v2/email/custom-verification-email-templates`.
    async fn create_custom_template(&self, body: Value) -> Reply {
        self.call(
            "POST",
            "/v2/email/custom-verification-email-templates",
            Some(body),
        )
        .await
    }

    /// `UpdateCustomVerificationEmailTemplate`: `PUT
    /// /v2/email/custom-verification-email-templates/{TemplateName}`.
    async fn update_custom_template(&self, name: &str, body: Value) -> Reply {
        self.call(
            "PUT",
            &format!("/v2/email/custom-verification-email-templates/{name}"),
            Some(body),
        )
        .await
    }

    /// `CreateMultiRegionEndpoint`: `POST /v2/email/multi-region-endpoints`.
    async fn create_endpoint(&self, body: Value) -> Reply {
        self.call("POST", "/v2/email/multi-region-endpoints", Some(body))
            .await
    }

    /// `TagResource`: `POST /v2/email/tags`.
    async fn tag_resource(&self, body: Value) -> Reply {
        self.call("POST", "/v2/email/tags", Some(body)).await
    }

    /// `CreateTenant`: `POST /v2/email/tenants`.
    async fn create_tenant(&self, body: Value) -> Reply {
        self.call("POST", "/v2/email/tenants", Some(body)).await
    }

    /// `PutConfigurationSetDeliveryOptions`: `PUT
    /// /v2/email/configuration-sets/{ConfigurationSetName}/delivery-options`.
    async fn put_delivery_options(&self, set: &str, body: Value) -> Reply {
        self.call(
            "PUT",
            &format!("/v2/email/configuration-sets/{set}/delivery-options"),
            Some(body),
        )
        .await
    }
}

/// The body of a custom-verification-email-template write, with `Tags` only where the
/// row carries some: `Tags` is not a member of the update request at all.
fn custom_template_body(name: &str, tag_count: Option<usize>) -> Value {
    let mut body = json!({
        "TemplateName": name,
        "FromEmailAddress": format!("verify-{name}@example.com"),
        "TemplateSubject": "Please confirm your address",
        "TemplateContent": "<html><body>Confirm your address.</body></html>",
        "SuccessRedirectionURL": "https://example.com/ok",
        "FailureRedirectionURL": "https://example.com/no",
    });
    if let Some(count) = tag_count {
        body["Tags"] = tags(count);
    }
    body
}

/// The operations of this service that enforce the per-resource tag ceiling: one row of
/// the tag-ceiling table each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TagCeilingCase {
    CreateDedicatedIpPool,
    CreateEmailTemplate,
    CreateCustomVerificationEmailTemplate,
    CreateMultiRegionEndpoint,
    TagResource,
}

impl TagCeilingCase {
    /// Every operation that enforces the ceiling.
    const ALL: [Self; 5] = [
        Self::CreateDedicatedIpPool,
        Self::CreateEmailTemplate,
        Self::CreateCustomVerificationEmailTemplate,
        Self::CreateMultiRegionEndpoint,
        Self::TagResource,
    ];

    /// This operation's request, carrying `count` tags.
    fn body(self, count: usize) -> Value {
        match self {
            Self::CreateDedicatedIpPool => json!({"PoolName": "warm-pool", "Tags": tags(count)}),
            Self::CreateEmailTemplate => json!({
                "TemplateName": "receipt",
                "TemplateContent": {"Subject": "Your receipt"},
                "Tags": tags(count),
            }),
            Self::CreateCustomVerificationEmailTemplate => {
                custom_template_body("verify", Some(count))
            }
            Self::CreateMultiRegionEndpoint => json!({
                "EndpointName": "global",
                "Details": {"RoutesDetails": [{"Region": "us-west-2"}]},
                "Tags": tags(count),
            }),
            // The ceiling is on the request itself, so it is answered before the ARN is
            // resolved: the pool this ARN addresses need not be one the account holds.
            Self::TagResource => json!({
                "ResourceArn":
                    format!("arn:aws:ses:{HOME}:{ACCOUNT_ID}:dedicated-ip-pool/warm-pool"),
                "Tags": tags(count),
            }),
        }
    }

    /// This operation, answered by `ses` with `count` tags in its request.
    async fn answered(self, ses: &Ses, count: usize) -> Reply {
        let body = self.body(count);
        match self {
            Self::CreateDedicatedIpPool => ses.create_pool(body).await,
            Self::CreateEmailTemplate => ses.create_template(body).await,
            Self::CreateCustomVerificationEmailTemplate => ses.create_custom_template(body).await,
            Self::CreateMultiRegionEndpoint => ses.create_endpoint(body).await,
            Self::TagResource => ses.tag_resource(body).await,
        }
    }
}

#[tokio::test]
async fn the_tag_ceiling_refusal_is_one_fixed_sentence_for_every_operation_that_enforces_it() {
    // The rows span the operation that enforces the ceiling and how far past it the
    // request reaches: one tag past it, and many past it. The sentence is the same for
    // every row — it names the ceiling and nothing of the request.
    for case in TagCeilingCase::ALL {
        for count in [MAX_TAGS_PER_RESOURCE + 1, MAX_TAGS_PER_RESOURCE + 10] {
            let row = format!("{case:?} with {count} tags");
            let ses = Ses::new();
            let refused = case.answered(&ses, count).await;
            assert_eq!(
                (refused.status, refused.error_code().as_str()),
                (400, "BadRequestException"),
                "case {row:?}: expected 400 BadRequestException, got {} {:?}",
                refused.status,
                refused.message()
            );
            assert_eq!(
                refused.message(),
                tag_ceiling_refusal(),
                "case {row:?}: expected the service's one tag-ceiling sentence, got {:?}",
                refused.message()
            );
            assert!(
                !refused.message().contains(&count.to_string()),
                "case {row:?}: expected the count not to be interpolated, got {:?}",
                refused.message()
            );
        }
    }
}

#[tokio::test]
async fn a_request_at_the_tag_ceiling_is_served() {
    // The other side of the rule: the ceiling itself is a count the service stores, so the
    // sentence above is answered only past it.
    let ses = Ses::new();
    let created = ses
        .create_pool(json!({"PoolName": "warm-pool", "Tags": tags(MAX_TAGS_PER_RESOURCE)}))
        .await;
    assert_eq!(
        created.status,
        200,
        "case \"a create at the ceiling\": expected 200, got {} {:?}",
        created.status,
        created.message()
    );
    let read = ses.get_pool("warm-pool").await;
    assert_eq!(
        read.pointer("/DedicatedIpPool/PoolName"),
        Some(json!("warm-pool")),
        "case \"a create at the ceiling\": expected the pool to be read back, got {:?}",
        read.message()
    );
}

/// One row of the constraint-clause table: the request to answer, and the clause the
/// refusal must state.
struct ClauseCase {
    case: &'static str,
    /// The member path the clause names, as the walk spells one.
    path: &'static str,
    /// The requirement half of the clause, the framework's own words.
    requirement: String,
    /// The subject's value, for the one clause that quotes it: `None` where the clause
    /// withholds the value.
    quoted: Option<&'static str>,
}

impl ClauseCase {
    /// The whole message the refusal must carry.
    fn message(&self) -> String {
        let subject = match self.quoted {
            Some(value) => format!("Value '{value}' at '{}'", self.path),
            None => format!("Value at '{}'", self.path),
        };
        format!("1 validation error detected: {subject}{SEPARATOR}{}", self.requirement)
    }
}

#[tokio::test]
async fn a_constraint_clause_names_the_member_and_withholds_the_value() {
    let ses = Ses::new();
    let set = "clauses";
    let created = ses
        .create_set(json!({"ConfigurationSetName": set}))
        .await;
    assert_eq!(
        created.status, 200,
        "creating the configuration set: expected 200, got {} {:?}",
        created.status,
        created.message()
    );
    // A request the constraint walk refuses never reaches a handler, so the update rows
    // below need no template behind the name they address.
    let held = "verify-held";

    // The rows span the constraint class and the member path: a value below a range
    // minimum, one above a range maximum, a value outside an enum's set, and a member the
    // shape requires that the request left out — reached through a nested structure and at
    // the top level of the request both. The last row is the boundary of the rule: a value
    // SHORTER than a length minimum is the one clause that quotes the value.
    let cases = [
        (
            ClauseCase {
                case: "a delivery bound below the published minimum, nested in a create",
                path: "deliveryOptions.maxDeliverySeconds",
                requirement: format!(
                    "Member must have value greater than or equal to {MIN_DELIVERY_SECONDS}"
                ),
                quoted: None,
            },
            ses.create_set(json!({
                "ConfigurationSetName": "below-the-bound",
                "DeliveryOptions": {"MaxDeliverySeconds": MIN_DELIVERY_SECONDS - 1},
            }))
            .await,
        ),
        (
            ClauseCase {
                case: "a delivery bound above the published maximum",
                path: "maxDeliverySeconds",
                requirement: format!(
                    "Member must have value less than or equal to {MAX_DELIVERY_SECONDS}"
                ),
                quoted: None,
            },
            ses.put_delivery_options(
                set,
                json!({"MaxDeliverySeconds": MAX_DELIVERY_SECONDS + 1}),
            )
            .await,
        ),
        (
            ClauseCase {
                case: "a TLS policy outside the modelled value set",
                path: "tlsPolicy",
                requirement: format!("Member must satisfy enum value set: {TLS_POLICY_LIST}"),
                quoted: None,
            },
            ses.put_delivery_options(set, json!({"TlsPolicy": "REQUIRED"}))
                .await,
        ),
        (
            ClauseCase {
                case: "a required member the update left out",
                path: "fromEmailAddress",
                requirement: "Member must not be null".to_string(),
                quoted: None,
            },
            ses.update_custom_template(
                held,
                json!({
                    "TemplateSubject": "Please confirm your address",
                    "TemplateContent": "<html><body>Confirm.</body></html>",
                    "SuccessRedirectionURL": "https://example.com/ok",
                    "FailureRedirectionURL": "https://example.com/no",
                }),
            )
            .await,
        ),
        (
            ClauseCase {
                case: "a required member the create left out",
                path: "poolName",
                requirement: "Member must not be null".to_string(),
                quoted: None,
            },
            ses.create_pool(json!({"ScalingMode": "STANDARD"})).await,
        ),
        (
            ClauseCase {
                case: "a value shorter than the published length minimum",
                path: "tenantName",
                requirement: "Member must have length greater than or equal to 1".to_string(),
                quoted: Some(""),
            },
            ses.create_tenant(json!({"TenantName": ""})).await,
        ),
    ];

    for (case, refused) in cases {
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (400, "BadRequestException"),
            "case {:?}: expected 400 BadRequestException, got {} {:?}",
            case.case,
            refused.status,
            refused.message()
        );
        assert_eq!(
            refused.message(),
            case.message(),
            "case {:?}: expected the clause the service states, got {:?}",
            case.case,
            refused.message()
        );
    }
}

#[tokio::test]
async fn a_refused_tls_policy_lists_the_value_set_in_the_published_order() {
    // The rows span the shapes an out-of-set value takes: a near miss, each declared value
    // in the wrong case, a value from another enum, the empty value and a long one. None of
    // them changes the list that is stated, and the two operations that carry the member
    // state the same one.
    for value in [
        "REQUIRED",
        "require",
        "Optional",
        "GLOBAL",
        "",
        "a-policy-nobody-offers-with-a-very-long-name",
    ] {
        let ses = Ses::new();
        let set = "tls-order";
        assert_eq!(
            ses.create_set(json!({"ConfigurationSetName": set})).await.status,
            200,
            "case {value:?}: the set must be created first"
        );
        let expected = format!(
            "1 validation error detected: Value at 'tlsPolicy'{SEPARATOR}Member must satisfy \
             enum value set: {TLS_POLICY_LIST}"
        );
        let written = ses.put_delivery_options(set, json!({"TlsPolicy": value})).await;
        assert_eq!(
            (written.status, written.message()),
            (400, expected.clone()),
            "case {value:?}: expected the published order from the write, got {} {:?}",
            written.status,
            written.message()
        );

        // The same member on the create path, nested inside `DeliveryOptions`, whose
        // clause names the member at its own position.
        let nested = format!(
            "1 validation error detected: Value at 'deliveryOptions.tlsPolicy'{SEPARATOR}Member \
             must satisfy enum value set: {TLS_POLICY_LIST}"
        );
        let created = ses
            .create_set(json!({
                "ConfigurationSetName": "tls-order-create",
                "DeliveryOptions": {"TlsPolicy": value},
            }))
            .await;
        assert_eq!(
            (created.status, created.message()),
            (400, nested),
            "case {value:?}: expected the published order from the create, got {} {:?}",
            created.status,
            created.message()
        );
    }
}

#[tokio::test]
async fn every_published_tls_policy_is_accepted_and_read_back() {
    // The other side of the rule: each value of the list the refusal states is a value the
    // member really takes, and the set reports it afterwards.
    for policy in TLS_POLICIES {
        let ses = Ses::new();
        let set = "tls-accepted";
        assert_eq!(
            ses.create_set(json!({"ConfigurationSetName": set})).await.status,
            200,
            "case {policy:?}: the set must be created first"
        );
        let written = ses.put_delivery_options(set, json!({"TlsPolicy": policy})).await;
        assert_eq!(
            written.status, 200,
            "case {policy:?}: expected 200 for a declared policy, got {} {:?}",
            written.status,
            written.message()
        );
        assert_eq!(
            ses.get_set(set).await.member("DeliveryOptions"),
            reported_delivery_options(json!({"TlsPolicy": policy})),
            "case {policy:?}: expected the written policy to be read back, got {:?}",
            ses.get_set(set).await.member("DeliveryOptions")
        );
    }
}

#[tokio::test]
async fn the_dedicated_ip_listing_states_its_own_pool_not_found_sentence() {
    let ses = Ses::new();

    // The rows span the form of the pool name the account holds no pool under: a plain
    // name, one character, underscores, a name differing from a held pool only in case, and
    // a long one. The sentence interpolates that name and nothing else.
    assert_eq!(
        ses.create_pool(json!({"PoolName": "marketing-pool"})).await.status,
        200,
        "the held pool must be created first"
    );
    for pool in [
        "warm-pool",
        "p",
        "pool_with_underscores",
        "Marketing-Pool",
        &"p".repeat(64),
    ] {
        let listed = ses.get_dedicated_ips(pool).await;
        assert_eq!(
            (listed.status, listed.error_code().as_str()),
            (404, "NotFoundException"),
            "case {pool:?}: expected 404 NotFoundException, got {} {:?}",
            listed.status,
            listed.message()
        );
        assert_eq!(
            listed.message(),
            format!("Dedicated pool <{pool}> not found."),
            "case {pool:?}: expected the listing's own sentence, got {:?}",
            listed.message()
        );

        // The contrast that places the rule: a call that ADDRESSES the pool itself answers
        // the sentence the service words for that call instead.
        let read = ses.get_pool(pool).await;
        assert_eq!(
            (read.status, read.message()),
            (
                404,
                format!("The requested pool <{pool}> does not exist.")
            ),
            "case {pool:?}: expected the pool read's own sentence, got {} {:?}",
            read.status,
            read.message()
        );
    }

    // The other side of the rule: a pool the account holds lists its addresses, which is an
    // empty list while none has been allocated to it.
    let held = ses.get_dedicated_ips("marketing-pool").await;
    assert_eq!(
        (held.status, held.member("DedicatedIps")),
        (200, json!([])),
        "case \"a pool the account holds\": expected an empty listing, got {} {:?}",
        held.status,
        held.member("DedicatedIps")
    );
}

#[tokio::test]
async fn a_second_custom_verification_template_under_one_name_is_refused_without_a_full_stop() {
    // The rows span the form of the template name the refusal interpolates: a one-character
    // name, a name of punctuation and mixed case, and a long one. The sentence ends without
    // a full stop whichever name it names.
    for name in [
        "v",
        "Verify.Address_v2-2026",
        "the-one-that-is-sixty-four-characters-long-and-then-some-more-x",
    ] {
        let ses = Ses::new();
        let sender = format!("verify-{name}@example.com");
        ses.verify_identity(&sender).await;
        let first = ses
            .create_custom_template(custom_template_body(name, None))
            .await;
        assert_eq!(
            first.status, 200,
            "case {name:?}: expected the first create to be accepted, got {} {:?}",
            first.status,
            first.message()
        );

        let again = ses
            .create_custom_template(custom_template_body(name, None))
            .await;
        assert_eq!(
            (again.status, again.error_code().as_str()),
            (400, "AlreadyExistsException"),
            "case {name:?}: expected 400 AlreadyExistsException, got {} {:?}",
            again.status,
            again.message()
        );
        assert_eq!(
            again.message(),
            format!("Custom verification email template <{name}> already exists"),
            "case {name:?}: expected the service's sentence for a taken name, got {:?}",
            again.message()
        );
    }
}

/// One row of the delivery read-back table: the members a write carries, and the
/// `DeliveryOptions` a read must report afterwards — those members, beside the shared-pool
/// delivery mode a set that stated none is delivered under.
struct DeliveryCase {
    case: &'static str,
    set: &'static str,
    written: Value,
    reported: Value,
}

#[tokio::test]
async fn a_delivery_write_is_read_back_and_a_later_write_resets_it() {
    // The rows span the members a write carries: the TLS policy alone, the policy with the
    // delivery window, the window alone, and no member at all. Each is written over a set
    // already carrying `REQUIRE`, so every row also pins what the later write RESET.
    let cases = [
        DeliveryCase {
            case: "the TLS policy alone",
            set: "delivery-tls",
            written: json!({"TlsPolicy": "OPTIONAL"}),
            reported: reported_delivery_options(json!({"TlsPolicy": "OPTIONAL"})),
        },
        DeliveryCase {
            case: "the policy and the delivery window together",
            set: "delivery-both",
            written: json!({"TlsPolicy": "REQUIRE", "MaxDeliverySeconds": MIN_DELIVERY_SECONDS}),
            reported: reported_delivery_options(json!({
                "TlsPolicy": "REQUIRE",
                "MaxDeliverySeconds": MIN_DELIVERY_SECONDS,
            })),
        },
        DeliveryCase {
            case: "the delivery window alone",
            set: "delivery-window",
            written: json!({"MaxDeliverySeconds": MAX_DELIVERY_SECONDS}),
            reported: reported_delivery_options(json!({
                "MaxDeliverySeconds": MAX_DELIVERY_SECONDS,
            })),
        },
        DeliveryCase {
            case: "no member at all",
            set: "delivery-none",
            written: json!({}),
            reported: reported_delivery_options(json!({})),
        },
    ];

    for case in cases {
        let ses = Ses::new();
        assert_eq!(
            ses.create_set(json!({"ConfigurationSetName": case.set})).await.status,
            200,
            "case {:?}: the set must be created first",
            case.case
        );
        // Before any write of the delivery configuration the set carries nothing of its
        // own, so the read reports the structure stating only the mode such a set is
        // delivered under.
        assert_eq!(
            ses.get_set(case.set).await.member("DeliveryOptions"),
            reported_delivery_options(json!({})),
            "case {:?}: a set nobody configured delivery for must report the structure under \
             the account's mode, got {:?}",
            case.case,
            ses.get_set(case.set).await.member("DeliveryOptions")
        );

        let first = ses
            .put_delivery_options(case.set, json!({"TlsPolicy": "REQUIRE"}))
            .await;
        assert_eq!(
            first.status, 200,
            "case {:?}: expected 200 from the first write, got {} {:?}",
            case.case,
            first.status,
            first.message()
        );
        assert_eq!(
            ses.get_set(case.set).await.member("DeliveryOptions"),
            reported_delivery_options(json!({"TlsPolicy": "REQUIRE"})),
            "case {:?}: expected the first write to be read back, got {:?}",
            case.case,
            ses.get_set(case.set).await.member("DeliveryOptions")
        );

        let again = ses.put_delivery_options(case.set, case.written.clone()).await;
        assert_eq!(
            again.status, 200,
            "case {:?}: expected 200 from the later write, got {} {:?}",
            case.case,
            again.status,
            again.message()
        );
        assert_eq!(
            ses.get_set(case.set).await.member("DeliveryOptions"),
            case.reported,
            "case {:?}: expected the later write to reset the member to {:?}, got {:?}",
            case.case,
            case.reported,
            ses.get_set(case.set).await.member("DeliveryOptions")
        );

        // A read changes nothing a later caller sees: the second read reports the same.
        assert_eq!(
            ses.get_set(case.set).await.member("DeliveryOptions"),
            case.reported,
            "case {:?}: expected the read to leave the set as it was, got {:?}",
            case.case,
            ses.get_set(case.set).await.member("DeliveryOptions")
        );
    }
}
