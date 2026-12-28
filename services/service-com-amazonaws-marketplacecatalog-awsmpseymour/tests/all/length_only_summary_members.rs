// SPDX-License-Identifier: CC0-1.0

//! The members a per-type `EntitySummary` reports whose target the model bounds by LENGTH
//! alone, end to end over HTTP.
//!
//! The rule under test: a details member the catalog READS to report it in a per-type
//! summary member holds exactly what the model says about THAT value — the set the member
//! publishes where it publishes one, and otherwise the `@length` of the shape it targets
//! together with every `@pattern` declared by a member reporting the same value — so a
//! member whose target carries a `@length` and no `@pattern` admits ANY characters up to
//! that length, while a member whose target or doc says more is held to that too.
//!
//! `SubsidiaryAuthorizationSummary` is where the model's length-only string members are:
//! `Name`, `Status`, `ResourceId` and `ResourceName` each target a plain string carrying a
//! `@length` and no `@pattern` (`smithy_query(query="shape",
//! shape="SubsidiaryAuthorizationSummary")`), and the four are contracted three ways —
//! `ResourceId` and `ResourceName` by their length alone, `Status` by the values its own
//! doc publishes, `Name` by `EntityNameString`'s pattern, since `EntitySummary$Name`
//! reports that same value for every type. The rows below are those four plus the two
//! patterned members beside them, with the same name values on the types whose own name
//! member DOES declare `^(.)+$` as the contrast.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization. Nothing seeds the
//! store: the entities read back are the ones the change sets started below created.
//!
//! `tests/all/subsidiary_authorization_entities.rs` drives this type's own shapes (its
//! summary, filters and sorts) and bounds some of the same members from the other side;
//! the overlap is deliberate, since what is under test here is which contract each member
//! is judged against, not which shapes serve the type.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Map, Value};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The catalog every operation's `Catalog` member documents as its fixed value.
const CATALOG: &str = "AWSMarketplace";

/// A SigV4 credential scope naming this service's signing name (`aws-marketplace`), which
/// is what routes a request here.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/aws-marketplace/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The `ErrorDetail$ErrorCode` the catalog reports for a details value it cannot read.
const INVALID_VALUE: &str = "INVALID_VALUE";

/// How long a poll waits for a change set to end its run before giving up: far longer than
/// any span this service schedules, so a loaded host waits rather than failing.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll sleeps between looks.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The `@length(max)` of `SubsidiaryAuthorizationSummaryNameString`,
/// `SubsidiaryAuthorizationSummaryResourceIdString` and
/// `SubsidiaryAuthorizationSummaryResourceNameString`, written out here from the model
/// (`smithy_query(query="shape", shape="SubsidiaryAuthorizationSummary")`) rather than read
/// from the crate — the same max `EntityNameString` carries for an entity of any type.
const SUBSIDIARY_MAX: usize = 255;

/// The `@length(max)` of `SubsidiaryAuthorizationSummaryStatusString`, the plain string
/// that member targets: the length its value set makes no use of.
const STATUS_MAX: usize = 64;

/// The `@length(max)` of `OfferNameString`, the name member `OfferSummary` declares — the
/// model bounds an offer's name more tightly than an entity's common name member does.
const OFFER_NAME_MAX: usize = 150;

/// `EntityNameString`'s `@pattern`, the one every entity's name satisfies because
/// `EntitySummary$Name` reports it (`smithy_query(query="shape", shape="EntityNameString")`).
const NON_BLANK_START: &str = r"^\S+[\S\s]*$";

/// The `@pattern` of the per-type name members of `OfferSummary` and
/// `ResaleAuthorizationSummary`, beside `EntityNameString`'s own, as a refusal joins the
/// two forms a value reported by both members satisfies.
const ONE_LINE_AND_NON_BLANK_START: &str = r"^(.)+$ and ^\S+[\S\s]*$";

/// `SubsidiaryAuthorizationSummarySubsidiaryAccountIdString`'s `@pattern`, as this service
/// quotes an account-id form back.
const ACCOUNT_ID_PATTERN: &str = r"^\d{12}$";

/// `DateTimeISO8601`'s `@pattern` (`smithy_query(query="shape", shape="DateTimeISO8601")`).
const INSTANT_PATTERN: &str = r"^([\d]{4})\-(1[0-2]|0[1-9])\-(3[01]|0[1-9]|[12][\d])T(2[0-3]|[01][\d]):([0-5][\d]):([0-5][\d])Z$";

/// The statuses a subsidiary authorization publishes, from
/// `SubsidiaryAuthorizationSummary$Status`'s own doc ("Valid values are: `Draft` …
/// `Active` … `Restricted`") and the enum a `SubsidiaryAuthorizationFilters$Status`
/// selects through (`smithy_query(query="shape",
/// shape="SubsidiaryAuthorizationStatusString")`).
const PUBLISHED_STATUSES: &[&str] = &["Draft", "Active", "Restricted"];

/// What a refusal states the member accepts, as the model's declaration implies it.
enum Accepts {
    /// The `@length(min, max)` of the member's target and NOTHING else: the whole contract
    /// of a member the model bounds by length alone, which names no pattern because the
    /// model declares none.
    LengthAlone(usize, usize),
    /// That length together with the `@pattern`(s) the value satisfies.
    LengthMatching(usize, usize, &'static str),
    /// The set the member publishes, which is its whole contract: an enumerated contract
    /// is judged against the set, so no character length appears in it.
    OneOf(&'static [&'static str]),
}

impl Accepts {
    /// Assert `message` — an `ErrorDetail$ErrorMessage` — names `member` and states this
    /// contract.
    fn assert_stated_by(&self, case: &str, member: &str, message: &str) {
        let head = format!("Details.{member} accepts ");
        assert!(
            message.starts_with(&head),
            "case {case:?}: the refusal must name the member it is about, got {message:?}"
        );
        let accepts = &message[head.len()..];
        match self {
            Self::LengthAlone(min, max) => {
                assert!(
                    accepts.starts_with(&format!("{min} to {max} characters, not ")),
                    "case {case:?}: a member the model bounds by length alone accepts that \
                     length, got {accepts:?}"
                );
                assert!(
                    !accepts.contains(" matching "),
                    "case {case:?}: the model declares no pattern for this member, so the \
                     refusal must state none, got {accepts:?}"
                );
            }
            Self::LengthMatching(min, max, pattern) => {
                let length = if min == max {
                    format!("{min} characters")
                } else {
                    format!("{min} to {max} characters")
                };
                assert!(
                    accepts.starts_with(&format!("{length} matching {pattern}, not ")),
                    "case {case:?}: the refusal must state the length and the pattern the \
                     value has to satisfy, got {accepts:?}"
                );
            }
            Self::OneOf(values) => {
                assert!(
                    accepts.starts_with("one of "),
                    "case {case:?}: a member that publishes its values accepts that set, \
                     got {accepts:?}"
                );
                for value in *values {
                    assert!(
                        accepts.contains(value),
                        "case {case:?}: the published value {value:?} must be in the set \
                         the refusal states, got {accepts:?}"
                    );
                }
                assert!(
                    !accepts.contains("characters"),
                    "case {case:?}: the contract of a member that publishes its values is \
                     that set and not the length its target carries, got {accepts:?}"
                );
            }
        }
    }
}

/// What the catalog does with the row's value.
enum Verdict {
    /// Reads it: the change set succeeds and the per-type summary reports the value back.
    Reported,
    /// Cannot read it: the change set fails with one `INVALID_VALUE` naming the member and
    /// stating this contract.
    Refused(Accepts),
}

/// One case: a change creating an entity of `entity_type` whose details carry `value` at
/// `member`, with everything else about those details sound.
struct Row {
    case: String,
    entity_type: &'static str,
    member: &'static str,
    value: Value,
    verdict: Verdict,
}

/// A row the catalog has to read and report.
fn reported(case: &str, entity_type: &'static str, member: &'static str, value: Value) -> Row {
    Row {
        case: case.to_string(),
        entity_type,
        member,
        value,
        verdict: Verdict::Reported,
    }
}

/// A row the catalog has to refuse, stating `accepts`.
fn refused(
    case: &str,
    entity_type: &'static str,
    member: &'static str,
    value: Value,
    accepts: Accepts,
) -> Row {
    Row {
        case: case.to_string(),
        entity_type,
        member,
        value,
        verdict: Verdict::Refused(accepts),
    }
}

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The string at `pointer`, or the empty string.
    fn text(&self, pointer: &str) -> String {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The array at `pointer`, or an empty one when the member is absent.
    fn list(&self, pointer: &str) -> Vec<Value> {
        self.body
            .pointer(pointer)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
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
        builder = builder.header("content-type", "application/json");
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

/// The details of a sound subsidiary authorization: every member its own summary reports,
/// each value inside the contract the model declares for that member.
fn sound_authorization() -> Map<String, Value> {
    json!({
        "Name": "an authorization",
        "Status": "Active",
        "ResourceId": "prod-example123",
        "ResourceName": "an authorized product",
        "SubsidiaryAccountId": "111122223333",
        "CreatedDate": "2026-01-01T00:00:00Z",
    })
    .as_object()
    .cloned()
    .expect("the sound details are a JSON object")
}

/// The details one row's change carries: the sound details of its type with `member`
/// holding the row's value, so the row is the only thing the catalog can refuse.
fn details_of(row: &Row) -> Value {
    let mut members = if row.entity_type == "SubsidiaryAuthorization" {
        sound_authorization()
    } else {
        // Every other type here is exercised through its name alone, the one member whose
        // contract the contrast rows are about.
        Map::new()
    };
    members.insert(row.member.to_string(), row.value.clone());
    Value::Object(members)
}

/// The `ChangeSetName` the row's change set is started under: unique per row, so one
/// `ListChangeSets` filtered by it names that row's change set and the entity it created
/// (`ChangeSetName` is `@length(1, 100)` with `@pattern("^[\\w\\s+=.:@-]+$")`).
fn change_set_name(index: usize) -> String {
    format!("summary-member-census-{index}")
}

/// Start one change set per row, each creating a new entity of the row's type, and answer
/// the change set ids in order.
async fn started_change_sets(router: &MultiServiceRouter, rows: &[Row]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let started = call(
            router,
            "POST",
            "/StartChangeSet",
            Some(json!({
                "Catalog": CATALOG,
                "ChangeSetName": change_set_name(index),
                "ChangeSet": [{
                    "ChangeType": "CreateProduct",
                    "Entity": {"Type": format!("{}@1.0", row.entity_type)},
                    "DetailsDocument": details_of(row),
                }],
            })),
        )
        .await;
        assert_eq!(
            started.status, 200,
            "case {:?}: a change set the catalog judges once it runs must be accepted, got \
             {} with {:?}",
            row.case, started.status, started.body
        );
        ids.push(started.text("/ChangeSetId"));
    }
    ids
}

/// `DescribeChangeSet` of `change_set_id` once its run has ended: look again until the
/// change set reports an ended run, never for a fixed span.
async fn ended_change_set(router: &MultiServiceRouter, change_set_id: &str) -> Answer {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let described = call(
            router,
            "GET",
            &format!("/DescribeChangeSet?catalog={CATALOG}&changeSetId={change_set_id}"),
            None,
        )
        .await;
        let status = described.text("/Status");
        if status == "SUCCEEDED" || status == "FAILED" {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "the change set {change_set_id} must end its run, got {status:?} with {:?}",
            described.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The entity the change set created, as `ListChangeSets` names it.
async fn created_entity(
    router: &MultiServiceRouter,
    case: &str,
    index: usize,
    change_set_id: &str,
) -> String {
    let listed = call(
        router,
        "POST",
        "/ListChangeSets",
        Some(json!({
            "Catalog": CATALOG,
            "FilterList": [{
                "Name": "ChangeSetName",
                "ValueList": [change_set_name(index)],
            }],
        })),
    )
    .await;
    let summary = listed
        .list("/ChangeSetSummaryList")
        .into_iter()
        .find(|item| item["ChangeSetId"].as_str() == Some(change_set_id))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the change set {change_set_id} must be listed, got {:?}",
                listed.body
            )
        });
    summary["EntityIdList"][0]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the change set must name its entity, got {summary:?}")
        })
        .to_string()
}

/// The `EntitySummary` `ListEntities` reports for `entity_id`.
async fn listed_entity(
    router: &MultiServiceRouter,
    case: &str,
    entity_type: &str,
    entity_id: &str,
) -> Value {
    let answer = call(
        router,
        "POST",
        "/ListEntities",
        Some(json!({"Catalog": CATALOG, "EntityType": entity_type, "MaxResults": 50})),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: listing {entity_type} must answer a page, got {} with {:?}",
        answer.status, answer.body
    );
    answer
        .list("/EntitySummaryList")
        .into_iter()
        .find(|summary| summary["EntityId"].as_str() == Some(entity_id))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the created entity {entity_id} must be listed, got {:?}",
                answer.body
            )
        })
}

/// The `ErrorDetail`s the one change of an ended change set reports.
fn change_errors(described: &Answer) -> Vec<Value> {
    described
        .list("/ChangeSet")
        .first()
        .map(|change| {
            change["ErrorDetailList"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .unwrap_or_default()
}

/// The cases: every member of `SubsidiaryAuthorizationSummary`, with the same name values
/// on the types whose own name member declares a pattern as the contrast.
///
/// The rows differ along the member, the entity type, the kind of contract the model
/// declares (a length alone, a length and a pattern, a published set) and where the value
/// sits in it (at the published bound, one past it, below it, outside a pattern, inside the
/// length but outside the set, and a value only a member with no pattern can hold).
fn rows() -> Vec<Row> {
    let longest = "n".repeat(SUBSIDIARY_MAX);
    let one_too_long = "n".repeat(SUBSIDIARY_MAX + 1);
    // Characters a `@pattern` of this catalogue would refuse — a leading separator, a tab,
    // a line break, punctuation and non-ASCII letters — which a member bounded by `@length`
    // alone still holds.
    let unconstrained = " \ta resource/name: 100% \u{e9}l\u{e8}ve\nover two lines";
    vec![
        // `Name`: `EntityNameString`'s pattern and nothing else, since
        // `SubsidiaryAuthorizationSummary$Name` declares none of its own.
        reported(
            "a name at the published max",
            "SubsidiaryAuthorization",
            "Name",
            json!(longest),
        ),
        reported(
            "a name across two lines, which this type's own name member admits",
            "SubsidiaryAuthorization",
            "Name",
            json!("an authorization\nnamed across two lines"),
        ),
        refused(
            "a name one character past the published max",
            "SubsidiaryAuthorization",
            "Name",
            json!(one_too_long),
            Accepts::LengthMatching(1, SUBSIDIARY_MAX, NON_BLANK_START),
        ),
        refused(
            "a name starting with a space",
            "SubsidiaryAuthorization",
            "Name",
            json!(" an authorization"),
            Accepts::LengthMatching(1, SUBSIDIARY_MAX, NON_BLANK_START),
        ),
        // `ResourceId` and `ResourceName`: the length their targets publish, and no pattern
        // at all.
        reported(
            "a resource id of characters no pattern admits",
            "SubsidiaryAuthorization",
            "ResourceId",
            json!(unconstrained),
        ),
        reported(
            "a resource id at the published max",
            "SubsidiaryAuthorization",
            "ResourceId",
            json!("r".repeat(SUBSIDIARY_MAX)),
        ),
        refused(
            "a resource id one character past the published max",
            "SubsidiaryAuthorization",
            "ResourceId",
            json!("r".repeat(SUBSIDIARY_MAX + 1)),
            Accepts::LengthAlone(1, SUBSIDIARY_MAX),
        ),
        refused(
            "an empty resource id, below the published min",
            "SubsidiaryAuthorization",
            "ResourceId",
            json!(""),
            Accepts::LengthAlone(1, SUBSIDIARY_MAX),
        ),
        reported(
            "a resource name of characters no pattern admits",
            "SubsidiaryAuthorization",
            "ResourceName",
            json!(unconstrained),
        ),
        refused(
            "a resource name one character past the published max",
            "SubsidiaryAuthorization",
            "ResourceName",
            json!("p".repeat(SUBSIDIARY_MAX + 1)),
            Accepts::LengthAlone(1, SUBSIDIARY_MAX),
        ),
        // `Status`: the set its doc publishes, which its target's `@length` says nothing
        // about.
        reported(
            "a published status",
            "SubsidiaryAuthorization",
            "Status",
            json!("Draft"),
        ),
        refused(
            "a status inside its target's length but outside the published set",
            "SubsidiaryAuthorization",
            "Status",
            json!("Expired"),
            Accepts::OneOf(PUBLISHED_STATUSES),
        ),
        refused(
            "a status at its target's published max, outside the published set",
            "SubsidiaryAuthorization",
            "Status",
            json!("d".repeat(STATUS_MAX)),
            Accepts::OneOf(PUBLISHED_STATUSES),
        ),
        refused(
            "a published status in another case",
            "SubsidiaryAuthorization",
            "Status",
            json!("draft"),
            Accepts::OneOf(PUBLISHED_STATUSES),
        ),
        // The two members whose own target DOES declare a pattern carry it.
        refused(
            "an account id of twelve characters, one of them not a digit",
            "SubsidiaryAuthorization",
            "SubsidiaryAccountId",
            json!("11112222333a"),
            Accepts::LengthMatching(12, 12, ACCOUNT_ID_PATTERN),
        ),
        refused(
            "a created date carrying a subsecond",
            "SubsidiaryAuthorization",
            "CreatedDate",
            json!("2026-01-01T00:00:00.000Z"),
            Accepts::LengthMatching(20, 20, INSTANT_PATTERN),
        ),
        // The contrast: the same name values on the types whose own name member declares
        // `^(.)+$` beside `EntityNameString`'s pattern, and its own tighter max.
        refused(
            "an offer named across two lines, which its own name member refuses",
            "Offer",
            "Name",
            json!("an offer\nnamed across two lines"),
            Accepts::LengthMatching(1, OFFER_NAME_MAX, ONE_LINE_AND_NON_BLANK_START),
        ),
        refused(
            "an offer name one character past its own published max",
            "Offer",
            "Name",
            json!("o".repeat(OFFER_NAME_MAX + 1)),
            Accepts::LengthMatching(1, OFFER_NAME_MAX, ONE_LINE_AND_NON_BLANK_START),
        ),
        reported(
            "an offer name at its own published max",
            "Offer",
            "Name",
            json!("o".repeat(OFFER_NAME_MAX)),
        ),
        refused(
            "a resale authorization named across two lines",
            "ResaleAuthorization",
            "Name",
            json!("an authorization\nnamed across two lines"),
            Accepts::LengthMatching(1, SUBSIDIARY_MAX, ONE_LINE_AND_NON_BLANK_START),
        ),
    ]
}

/// A details member the catalog reports through a per-type summary member holds exactly
/// what the model declares for that member — so a member bounded by `@length` alone holds
/// any characters up to that length, and one the model says more about is held to that too.
#[tokio::test]
async fn a_summary_members_contract_is_what_the_model_declares_for_it() {
    let router = emulator();
    let rows = rows();
    let change_sets = started_change_sets(&router, &rows).await;

    for (index, (row, change_set_id)) in rows.iter().zip(change_sets.iter()).enumerate() {
        let case = row.case.as_str();
        let described = ended_change_set(&router, change_set_id).await;
        match &row.verdict {
            Verdict::Reported => {
                assert_eq!(
                    described.text("/Status"),
                    "SUCCEEDED",
                    "case {case:?}: a value inside the member's contract must be applied, \
                     got {:?}",
                    described.body
                );
                let entity_id = created_entity(&router, case, index, change_set_id).await;
                let summary = listed_entity(&router, case, row.entity_type, &entity_id).await;
                let pointer = format!("/{}Summary/{}", row.entity_type, row.member);
                let reported = summary.pointer(&pointer).cloned().unwrap_or(Value::Null);
                assert_eq!(
                    reported, row.value,
                    "case {case:?}: the per-type summary must report the value the change \
                     submitted at {pointer}, got {summary:?}"
                );
            }
            Verdict::Refused(accepts) => {
                assert_eq!(
                    (described.text("/Status"), described.text("/FailureCode")),
                    ("FAILED".to_string(), "CLIENT_ERROR".to_string()),
                    "case {case:?}: a value outside the member's contract must fail the \
                     change set, got {:?}",
                    described.body
                );
                let errors = change_errors(&described);
                assert_eq!(
                    errors.len(),
                    1,
                    "case {case:?}: the change must report the one defect it carries, got \
                     {:?}",
                    described.body
                );
                assert_eq!(
                    errors[0]["ErrorCode"].as_str().unwrap_or_default(),
                    INVALID_VALUE,
                    "case {case:?}: a value outside a member's contract is an \
                     {INVALID_VALUE}, got {:?}",
                    errors[0]
                );
                accepts.assert_stated_by(
                    case,
                    row.member,
                    errors[0]["ErrorMessage"].as_str().unwrap_or_default(),
                );
            }
        }
    }

    // A refused change applied nothing, so the only entities the catalog holds are the ones
    // the reported rows created.
    for entity_type in ["SubsidiaryAuthorization", "Offer", "ResaleAuthorization"] {
        let expected = rows
            .iter()
            .filter(|row| {
                row.entity_type == entity_type && matches!(row.verdict, Verdict::Reported)
            })
            .count();
        let answer = call(
            &router,
            "POST",
            "/ListEntities",
            Some(json!({"Catalog": CATALOG, "EntityType": entity_type, "MaxResults": 50})),
        )
        .await;
        assert_eq!(
            answer.list("/EntitySummaryList").len(),
            expected,
            "case {entity_type:?}: only the changes the catalog could read may leave an \
             entity behind, got {:?}",
            answer.body
        );
    }
}
