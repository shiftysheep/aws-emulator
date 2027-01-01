// SPDX-License-Identifier: CC0-1.0

//! Every surface addressed by a resource ARN of the AWS Marketplace Catalog reads the SAME
//! stored record, end to end over HTTP.
//!
//! Each assertion goes through the router, so a case exercises routing, deserialization, the
//! boundary validator, the handler, the persisted state and serialization — the path a client
//! takes. Nothing seeds the store: the entities, the change set and the assessment addressed
//! below are the ones the calls here created.
//!
//! The rule under test: which stored record a resource ARN names is ONE question, answered
//! the same way for every operation addressed by one — a record of the kind the ARN carries,
//! held under the id it carries, and for an entity held under the `EntityType` the ARN
//! carries, so a record of another kind or another entity type is NOT the resource that ARN
//! names. The tag read (`ListTagsForResource`) and the tag writes (`TagResource`,
//! `UntagResource`) therefore serve exactly the same ARNs and refuse exactly the same ones,
//! and what the read reports is read off the record the question answered — the ARN the
//! record itself carries, not the one the request was written with. The resource-policy
//! surface asks the same question of the same records, and refuses an ARN whose id a record
//! of another kind or another entity type CONTRADICTS
//! (`resource_policy_held_kind_contradiction.rs`).
//!
//! The rows differ along the kind of the record (entity, change set, assessment), the entity
//! type, the resource type the ARN names the id under, the region the ARN was written for,
//! and whether the catalog holds the id at all.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The catalog every operation's `Catalog` member documents as its fixed value.
const CATALOG: &str = "AWSMarketplace";

/// A SigV4 credential scope naming this service's signing name (`aws-marketplace`), which is
/// what routes a request here. Its region is the one the ARNs this service mints name.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/aws-marketplace/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The region [`SIGNED_FOR_EU_WEST_1`] signs for, and so the region every ARN this run mints
/// carries.
const REGION: &str = "eu-west-1";

/// A region no request of this run is signed for: an ARN written for it names the very same
/// resource, since a region says where a resource lives rather than what it is.
const OTHER_REGION: &str = "us-east-2";

/// The account every emulated ARN carries.
const ACCOUNT: &str = "000000000000";

/// The restJson1 document media type: `application/json`, for answers and refusals alike.
const JSON: &str = "application/json";

/// The resource type segment a change set's ARN carries, as this service mints it.
const CHANGE_SET_RESOURCE_TYPE: &str = "ChangeSet";

/// The resource type segment an assessment's ARN carries, as `AssessmentIdentifier`'s ARN
/// form spells it (`smithy_query(query="shape", shape="AssessmentIdentifier")`).
const ASSESSMENT_RESOURCE_TYPE: &str = "Assessment";

/// The framework an `AmiProduct` is assessed against
/// (`smithy_query(query="doc", shape="StartAssessmentRequest", member="FrameworkId")`).
const AMI_FRAMEWORK: &str = "AMISecurity";

/// The smallest document `PutResourcePolicy` accepts: one statement stating its effect, its
/// action and the principal it is granted to, inside `ResourcePolicyJson`'s
/// `@length(min: 1, max: 10240)`.
const MINIMAL_POLICY_DOCUMENT: &str = "{\"Version\":\"2012-10-17\",\"Statement\":\
     [{\"Effect\":\"Allow\",\"Principal\":\"*\",\"Action\":\"aws-marketplace:DescribeEntity\"}]}";

/// How long a poll waits for a condition the clock owes before giving up: far longer than any
/// span this service schedules, so a loaded host waits rather than failing.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll sleeps between looks.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        let raw = self.body["__type"].as_str().unwrap_or_default();
        raw.rsplit('#').next().unwrap_or(raw)
    }

    /// The string at `pointer`, or the empty string.
    fn text(&self, pointer: &str) -> String {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The `Message` of a refusal, under either casing a protocol spells it.
    fn message(&self) -> String {
        let lower = self.text("/message");
        if lower.is_empty() {
            self.text("/Message")
        } else {
            lower
        }
    }

    /// The array at `pointer`, or an empty one when the member is absent.
    fn list(&self, pointer: &str) -> Vec<Value> {
        self.body
            .pointer(pointer)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    /// The tag set this answer reports, as a map from key to value — a resource's tags are a
    /// MAP, so the order a list reports them in is not part of what the resource carries.
    fn tags(&self) -> BTreeMap<String, String> {
        self.list("/Tags")
            .into_iter()
            .map(|tag| {
                (
                    tag["Key"].as_str().unwrap_or_default().to_string(),
                    tag["Value"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "catalog.marketplace.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_EU_WEST_1);
    if !payload.is_empty() {
        builder = builder.header("content-type", JSON);
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

async fn list_tags(router: &MultiServiceRouter, resource_arn: &str) -> Answer {
    call(
        router,
        "POST",
        "/ListTagsForResource",
        Some(json!({"ResourceArn": resource_arn})),
    )
    .await
}

async fn tag_resource(
    router: &MultiServiceRouter,
    resource_arn: &str,
    key: &str,
    value: &str,
) -> Answer {
    call(
        router,
        "POST",
        "/TagResource",
        Some(json!({
            "ResourceArn": resource_arn,
            "Tags": [{"Key": key, "Value": value}],
        })),
    )
    .await
}

async fn untag_resource(router: &MultiServiceRouter, resource_arn: &str, key: &str) -> Answer {
    call(
        router,
        "POST",
        "/UntagResource",
        Some(json!({"ResourceArn": resource_arn, "TagKeys": [key]})),
    )
    .await
}

async fn put_resource_policy(router: &MultiServiceRouter, resource_arn: &str) -> Answer {
    call(
        router,
        "POST",
        "/PutResourcePolicy",
        Some(json!({"ResourceArn": resource_arn, "Policy": MINIMAL_POLICY_DOCUMENT})),
    )
    .await
}

async fn get_resource_policy(router: &MultiServiceRouter, resource_arn: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/GetResourcePolicy?resourceArn={resource_arn}"),
        None,
    )
    .await
}

/// An AMI delivery option an assessment of the product can read, with every member a
/// satisfied control reads.
fn ami_version() -> Value {
    json!({
        "Version": {"VersionTitle": "1.0", "ReleaseNotes": "first release"},
        "DeliveryOptions": [{"Details": {"AmiDeliveryOptionDetails": {
            "AmiSource": {
                "AmiId": "ami-0abcdef1234567890",
                "AccessRoleArn": "arn:aws:iam::123456789012:role/MarketplaceScan",
                "UserName": "ec2-user",
            },
            "SecurityGroups": [{
                "IpProtocol": "tcp",
                "IpRanges": ["10.0.0.0/16"],
                "FromPort": 22,
                "ToPort": 22,
            }],
            "UsageInstructions": "Connect over SSH and run /opt/product/start.",
        }}}],
    })
}

/// Create one entity per `(entity_type, details)` through ONE change set and answer the entity
/// ids in the order asked for, beside the id of the change set that created them.
async fn created_entities(
    router: &MultiServiceRouter,
    specs: &[(&str, Value)],
) -> (Vec<String>, String) {
    let changes: Vec<Value> = specs
        .iter()
        .map(|(entity_type, details)| {
            json!({
                "ChangeType": "AddDeliveryOptions",
                "Entity": {"Type": format!("{entity_type}@1.0")},
                "DetailsDocument": details,
            })
        })
        .collect();
    let started = call(
        router,
        "POST",
        "/StartChangeSet",
        Some(json!({"Catalog": CATALOG, "ChangeSet": changes})),
    )
    .await;
    assert_eq!(
        started.status, 200,
        "the fixture's change set must be accepted, got {} with {:?}",
        started.status, started.body
    );
    let change_set_id = started.text("/ChangeSetId");

    // The change set is asynchronous, so the fixture waits for the CONDITION it needs — the
    // change set having succeeded, which is what makes its entities exist — and reads the
    // entities it created off its own summary.
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let listed = call(
            router,
            "POST",
            "/ListChangeSets",
            Some(json!({"Catalog": CATALOG, "MaxResults": 20})),
        )
        .await;
        let summary = listed
            .list("/ChangeSetSummaryList")
            .into_iter()
            .find(|item| item["ChangeSetId"].as_str() == Some(change_set_id.as_str()))
            .unwrap_or_else(|| {
                panic!(
                    "the fixture's change set {change_set_id} must be listed, got {:?}",
                    listed.body
                )
            });
        let status = summary["Status"].as_str().unwrap_or_default().to_string();
        if status == "SUCCEEDED" {
            let ids: Vec<String> = summary["EntityIdList"]
                .as_array()
                .map(|ids| {
                    ids.iter()
                        .map(|id| id.as_str().unwrap_or_default().to_string())
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                ids.len(),
                specs.len(),
                "the fixture's change set must report one entity per change, got {summary:?}"
            );
            return (ids, change_set_id);
        }
        assert!(
            status != "FAILED" && Instant::now() < deadline,
            "the fixture's change set must succeed, got {status:?} with {summary:?}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// The ARN the service minted for the entity it holds under `entity_id`.
async fn entity_arn(router: &MultiServiceRouter, entity_id: &str) -> String {
    let described = call(
        router,
        "GET",
        &format!("/DescribeEntity?catalog={CATALOG}&entityId={entity_id}"),
        None,
    )
    .await;
    assert_eq!(
        described.status, 200,
        "the created entity {entity_id} must be readable, got {} with {:?}",
        described.status, described.body
    );
    described.text("/EntityArn")
}

/// The ARN the service minted for the change set it holds under `change_set_id`.
async fn change_set_arn(router: &MultiServiceRouter, change_set_id: &str) -> String {
    let described = call(
        router,
        "GET",
        &format!("/DescribeChangeSet?catalog={CATALOG}&changeSetId={change_set_id}"),
        None,
    )
    .await;
    assert_eq!(
        described.status, 200,
        "the fixture's change set {change_set_id} must be readable, got {} with {:?}",
        described.status, described.body
    );
    described.text("/ChangeSetArn")
}

/// Start an assessment of `entity_id` and answer the id and the ARN of the assessment the
/// catalog now holds, read back off the assessment's own describe.
async fn started_assessment(router: &MultiServiceRouter, entity_id: &str) -> (String, String) {
    let started = call(
        router,
        "POST",
        "/StartAssessment",
        Some(json!({
            "Catalog": CATALOG,
            "EntityId": entity_id,
            "FrameworkId": AMI_FRAMEWORK,
        })),
    )
    .await;
    assert_eq!(
        started.status, 200,
        "starting the fixture's assessment must be accepted, got {} with {:?}",
        started.status, started.body
    );
    let assessment_id = started.text("/AssessmentId");

    let described = call(
        router,
        "POST",
        "/DescribeAssessment",
        Some(json!({"Catalog": CATALOG, "AssessmentIdentifier": assessment_id})),
    )
    .await;
    assert_eq!(
        described.status, 200,
        "the started assessment {assessment_id} must be held by the catalog, got {} with {:?}",
        described.status, described.body
    );
    (assessment_id, described.text("/AssessmentArn"))
}

/// An ARN of this catalog's own form, naming `id` under `resource_type`, written for
/// `region`.
fn catalog_arn_in(region: &str, resource_type: &str, id: &str) -> String {
    format!("arn:aws:aws-marketplace:{region}:{ACCOUNT}:{CATALOG}/{resource_type}/{id}")
}

/// The same, for the region this run's ARNs are minted in.
fn catalog_arn(resource_type: &str, id: &str) -> String {
    catalog_arn_in(REGION, resource_type, id)
}

/// Every resource this fixture's calls created, each named by the id and the ARN the service
/// itself answered for it.
struct Held {
    product_id: String,
    product_arn: String,
    offer_id: String,
    offer_arn: String,
    change_set_id: String,
    change_set_arn: String,
    assessment_id: String,
    assessment_arn: String,
}

/// One entity of each of two types, the change set that created them, and an assessment of the
/// product: one record of every kind this catalog holds.
async fn held_resources(router: &MultiServiceRouter) -> Held {
    let (entity_ids, change_set_id) = created_entities(
        router,
        &[
            ("AmiProduct", ami_version()),
            ("Offer", json!({"Name": "an offer", "ProductId": "prod-1"})),
        ],
    )
    .await;
    let (product_id, offer_id) = (entity_ids[0].clone(), entity_ids[1].clone());
    let product_arn = entity_arn(router, &product_id).await;
    let offer_arn = entity_arn(router, &offer_id).await;
    let change_set_arn = change_set_arn(router, &change_set_id).await;
    let (assessment_id, assessment_arn) = started_assessment(router, &product_id).await;
    Held {
        product_id,
        product_arn,
        offer_id,
        offer_arn,
        change_set_id,
        change_set_arn,
        assessment_id,
        assessment_arn,
    }
}

/// The sentence this service states a missing entity in, naming the id that was asked for.
fn entity_missing(id: &str) -> String {
    format!("Requested entity '{id}' does not exist.")
}

/// The same, for a change set.
fn change_set_missing(id: &str) -> String {
    format!("Requested change set '{id}' does not exist.")
}

/// The same, for an assessment.
fn assessment_missing(id: &str) -> String {
    format!("Requested assessment '{id}' does not exist.")
}

/// The tag set each of the four held resources carries, keyed by the ARN it was read through —
/// the snapshot a refusal has to leave exactly as it found it.
async fn held_tag_sets(
    router: &MultiServiceRouter,
    held: &Held,
) -> Vec<(String, BTreeMap<String, String>)> {
    let mut sets = Vec::new();
    for arn in [
        &held.product_arn,
        &held.offer_arn,
        &held.change_set_arn,
        &held.assessment_arn,
    ] {
        let listed = list_tags(router, arn).await;
        assert_eq!(
            listed.status, 200,
            "the held resource {arn} must report its tags, got {} with {:?}",
            listed.status, listed.body
        );
        sets.push((arn.clone(), listed.tags()));
    }
    sets
}

/// A resource ARN naming a record this catalog holds is served by the tag read AND by both tag
/// writes, against the SAME record: what the write leaves is what the read reports, and the
/// read answers the ARN the record itself carries rather than the one the request was written
/// with.
///
/// The rows differ along the kind of the record addressed, the entity type, and the region the
/// ARN was written for.
#[tokio::test]
async fn every_tagging_operation_serves_the_record_a_resource_arn_names() {
    let router = emulator();
    let held = held_resources(&router).await;

    // (case, the ARN addressed, the ARN the record carries)
    let rows: Vec<(&str, String, String)> = vec![
        (
            "an entity under its own type",
            held.product_arn.clone(),
            held.product_arn.clone(),
        ),
        (
            "an entity of another type",
            held.offer_arn.clone(),
            held.offer_arn.clone(),
        ),
        (
            "a change set",
            held.change_set_arn.clone(),
            held.change_set_arn.clone(),
        ),
        (
            "an assessment",
            held.assessment_arn.clone(),
            held.assessment_arn.clone(),
        ),
        (
            "an entity addressed through an ARN written for another region",
            catalog_arn_in(OTHER_REGION, "AmiProduct", &held.product_id),
            held.product_arn.clone(),
        ),
        (
            "a change set addressed through an ARN written for another region",
            catalog_arn_in(OTHER_REGION, CHANGE_SET_RESOURCE_TYPE, &held.change_set_id),
            held.change_set_arn.clone(),
        ),
    ];

    for (index, (case, arn, stored_arn)) in rows.iter().enumerate() {
        let key = format!("case-{index}");
        let written = tag_resource(&router, arn, &key, case).await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: TagResource on {arn} must answer 200, got {} with {:?}",
            written.status, written.body
        );

        let listed = list_tags(&router, arn).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: ListTagsForResource on {arn} must answer 200, got {} with {:?}",
            listed.status, listed.body
        );
        assert_eq!(
            &listed.text("/ResourceArn"),
            stored_arn,
            "case {case:?}: ListTagsForResource must report the ARN the record carries, got {:?}",
            listed.body
        );
        assert_eq!(
            listed.tags().get(&key).map(String::as_str),
            Some(*case),
            "case {case:?}: the tag written through {arn} must be the one reported, got {:?}",
            listed.tags()
        );

        // The write the read reports is reached through the SAME resolution, so removing the
        // key through the same ARN leaves the record without it.
        let removed = untag_resource(&router, arn, &key).await;
        assert_eq!(
            removed.status, 200,
            "case {case:?}: UntagResource on {arn} must answer 200, got {} with {:?}",
            removed.status, removed.body
        );
        let after = list_tags(&router, arn).await;
        assert_eq!(
            after.tags().get(&key),
            None,
            "case {case:?}: the removed key must be gone from {arn}, got {:?}",
            after.tags()
        );
        assert_eq!(
            &after.text("/ResourceArn"),
            stored_arn,
            "case {case:?}: the ARN reported must still be the record's own, got {:?}",
            after.body
        );
    }
}

/// A resource ARN naming NO record this catalog holds — an id held under another kind, an id
/// held under another entity type, or an id held at all — is refused alike by the tag read and
/// by both tag writes, with the modelled `ResourceNotFoundException` (HTTP 404) stating the
/// kind the ARN named and the id it carried, and every held record is left exactly as it was.
///
/// The rows differ along the kind the id is held as, the resource type the ARN names it under,
/// the entity type, and whether the id is held at all.
#[tokio::test]
async fn every_tagging_operation_refuses_an_arn_naming_no_held_record() {
    let router = emulator();
    let held = held_resources(&router).await;
    let before = held_tag_sets(&router, &held).await;

    // (case, the ARN, the sentence the refusal states). The entity types are ones this catalog
    // has (`smithy_query(query="doc", shape="ListEntitiesRequest", member="EntityType")`).
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a held entity's id under another entity type",
            catalog_arn("SaaSProduct", &held.product_id),
            entity_missing(&held.product_id),
        ),
        (
            "a held entity's id under a further entity type",
            catalog_arn("Offer", &held.product_id),
            entity_missing(&held.product_id),
        ),
        (
            "a held entity's id as a change set",
            catalog_arn(CHANGE_SET_RESOURCE_TYPE, &held.product_id),
            change_set_missing(&held.product_id),
        ),
        (
            "a held entity's id as an assessment",
            catalog_arn(ASSESSMENT_RESOURCE_TYPE, &held.product_id),
            assessment_missing(&held.product_id),
        ),
        (
            "a held change set's id under an entity type",
            catalog_arn("AmiProduct", &held.change_set_id),
            entity_missing(&held.change_set_id),
        ),
        (
            "a held assessment's id under an entity type",
            catalog_arn("AmiProduct", &held.assessment_id),
            entity_missing(&held.assessment_id),
        ),
        (
            "a held assessment's id as a change set",
            catalog_arn(CHANGE_SET_RESOURCE_TYPE, &held.assessment_id),
            change_set_missing(&held.assessment_id),
        ),
        (
            "an id this catalog holds no record of, under an entity type",
            catalog_arn("AmiProduct", "ent-00000000dead"),
            entity_missing("ent-00000000dead"),
        ),
        (
            "an id this catalog holds no record of, as a change set",
            catalog_arn(CHANGE_SET_RESOURCE_TYPE, "cs-00000000dead"),
            change_set_missing("cs-00000000dead"),
        ),
    ];

    for (case, arn, sentence) in &rows {
        let refusals = vec![
            ("ListTagsForResource", list_tags(&router, arn).await),
            (
                "TagResource",
                tag_resource(&router, arn, "owner", "the refused write").await,
            ),
            (
                "UntagResource",
                untag_resource(&router, arn, "owner").await,
            ),
        ];
        for (operation, refused) in refusals {
            assert_eq!(
                refused.status, 404,
                "case {case:?}: {operation} on {arn} must answer 404, got {} with {:?}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_code(),
                "ResourceNotFoundException",
                "case {case:?}: {operation} on {arn} must answer the modelled error, got {:?}",
                refused.body
            );
            assert_eq!(
                &refused.message(),
                sentence,
                "case {case:?}: {operation} on {arn} must state the missing resource, got {:?}",
                refused.message()
            );
        }
    }

    // A refused write reached no record at all: every held resource still carries the set it
    // carried before the refusals.
    let after = held_tag_sets(&router, &held).await;
    assert_eq!(
        after, before,
        "a refused tag write must leave every held record's tags alone, got {after:?} after \
         {before:?}"
    );
}

/// The resource-policy surface asks the same question of the same records: `PutResourcePolicy`
/// serves an ARN naming a held ENTITY and refuses one whose id a record of this catalog
/// CONTRADICTS — held under another entity type or another resource kind — with the sentence
/// this service states a missing entity in, and what it attached is read back for exactly that
/// resource.
#[tokio::test]
async fn the_resource_policy_surface_resolves_the_same_record() {
    let router = emulator();
    let held = held_resources(&router).await;

    let attached = put_resource_policy(&router, &held.product_arn).await;
    assert_eq!(
        attached.status, 200,
        "attaching a policy to the held entity must answer 200, got {} with {:?}",
        attached.status, attached.body
    );
    let read = get_resource_policy(&router, &held.product_arn).await;
    assert_eq!(
        read.text("/Policy"),
        MINIMAL_POLICY_DOCUMENT,
        "the policy attached to the held entity must be the one read back, got {:?}",
        read.body
    );

    // (case, the ARN, the sentence the refusal states). Every resource-policy operation is
    // documented for an ENTITY, so what such a call did not find is an entity whatever kind
    // of resource the ARN it was given names. An id this catalog holds NO record of
    // contradicts nothing, so it is not among these rows
    // (`resource_policy_held_kind_contradiction.rs` covers it).
    let rows: Vec<(&str, String)> = vec![
        (
            "a held entity's id under another entity type",
            catalog_arn("SaaSProduct", &held.product_id),
        ),
        (
            "a held entity of another type's id under this one's type",
            catalog_arn("AmiProduct", &held.offer_id),
        ),
        (
            "a held change set's id under an entity type",
            catalog_arn("AmiProduct", &held.change_set_id),
        ),
    ];
    for (case, arn) in &rows {
        let refused = put_resource_policy(&router, arn).await;
        assert_eq!(
            refused.status, 404,
            "case {case:?}: PutResourcePolicy on {arn} must answer 404, got {} with {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: PutResourcePolicy on {arn} must answer the modelled error, got {:?}",
            refused.body
        );
        let id = arn.rsplit('/').next().unwrap_or(arn);
        assert_eq!(
            refused.message(),
            entity_missing(id),
            "case {case:?}: PutResourcePolicy on {arn} must state the missing entity, got {:?}",
            refused.message()
        );
    }

    // The refusals attached nothing anywhere: the entity that carries a policy is still the
    // only one that does, and it still carries the document it was given.
    let still = get_resource_policy(&router, &held.product_arn).await;
    assert_eq!(
        still.text("/Policy"),
        MINIMAL_POLICY_DOCUMENT,
        "the held entity's policy must survive the refusals, got {:?}",
        still.body
    );
    let offer_policy = get_resource_policy(&router, &held.offer_arn).await;
    assert_eq!(
        offer_policy.text("/Policy"),
        "{}",
        "the entity no policy was attached to must still carry none, got {:?}",
        offer_policy.body
    );
}
