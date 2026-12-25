// SPDX-License-Identifier: CC0-1.0

//! What a constraint refusal of this service STATES: the envelope, the member path, the
//! requirement — and whether the clause carries the value the request submitted.
//!
//! The rule under test: a refusal of a request the framework rejected before any handler
//! ran is HTTP 400 `ValidationException` carrying `N validation error(s) detected: ` over
//! one clause per broken constraint, each clause naming the member path and the requirement;
//! the clause quotes the NUMBER the request submitted wherever a `@range` bound was broken,
//! and quotes a submitted TEXT value — whole, however long, and a list as its bracketed
//! elements in request order — for the members of this service's resource-tagging and
//! pagination surface, and quotes nothing at all for every other member. Neither of the
//! framework's own stand-ins for a value (a collection rendered as a count of its items, a
//! long value clipped to a prefix plus a marker naming its byte size) is wire text AWS
//! emits, so no clause may carry one.
//!
//! Each row of each table below is one input the rule covers; the recorded cases are the
//! over-long tag value, the over-long listing cursor, the over-long id and the
//! past-its-ceiling extraction-trigger rows.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// One emulator with the OpenSearch Memory service mounted on a shared engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are not under test here; the request still carries a SigV4
        // credential scope, because that is what routes it and names its region.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// The status and body of one awsJson1_0 call.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("OpenSearchMemory.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTOPENSEARCHMEMORY/20261127/{REGION}/osm/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("serialize the request body"),
            ))
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = response.body();
        let body = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(payload).unwrap_or(Value::Null)
        };
        (status, body)
    }

    /// The message of the `ValidationException` `operation` answers `body` with.
    async fn refusal(&self, case: &str, operation: &str, body: Value) -> String {
        let (status, answered) = self.call(operation, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {answered:?}"
        );
        let class = answered["__type"].as_str().unwrap_or_default();
        assert!(
            class.ends_with("ValidationException"),
            "case {case:?}: expected a ValidationException, got {class:?} with {answered:?}"
        );
        answered["message"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }
}

/// An ARN of a space of this account, as this service mints them
/// (`crate::state::space_arn`).
fn space_arn(space_id: &str) -> String {
    service_com_amazonaws_opensearchmemory_opensearchmemory::state::space_arn(REGION, space_id)
}

/// The clause this service states for `member` with no value half, over `requirement`.
fn withheld(member: &str, requirement: &str) -> String {
    format!("1 validation error detected: Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// The clause this service states for `member` quoting `value`, over `requirement`.
fn quoting(member: &str, value: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// The requirement a `@length` MAXIMUM states, as the framework words it.
fn at_most(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// A member of this service's own surface states the requirement and NO value, whatever the
/// value was and whichever constraint class it broke.
///
/// The maxima below are the model's (`smithy_query` on `MemoryId`, `EventId`, `ActorIdList`,
/// `SessionId`, `MessageList` and `MetadataMap`), and the value set is `MetadataMode`'s in
/// model order.
#[tokio::test]
async fn a_service_member_is_refused_with_no_value() {
    let emulator = Emulator::new();
    let space = "sp-0123456789ab";
    let rows: [(&str, &str, Value, String); 7] = [
        (
            "a memory id past its maximum",
            "DeleteMemory",
            json!({"spaceId": space, "memoryId": "q".repeat(129)}),
            withheld("memoryId", &at_most(128)),
        ),
        (
            "an event id past its maximum",
            "DeleteEvent",
            json!({"spaceId": space, "eventId": "q".repeat(129)}),
            withheld("eventId", &at_most(128)),
        ),
        (
            "an actor id list past its maximum",
            "ListMemories",
            json!({
                "spaceId": space,
                "actorIds": (0..11).map(|at| format!("actor-{at}")).collect::<Vec<_>>(),
            }),
            withheld("actorIds", &at_most(10)),
        ),
        (
            "an actor id list under its minimum",
            "ListMemories",
            json!({"spaceId": space, "actorIds": Vec::<String>::new()}),
            withheld(
                "actorIds",
                "Member must have length greater than or equal to 1",
            ),
        ),
        (
            "a value outside an enum's set",
            "UpdateMemory",
            json!({"spaceId": space, "memoryId": "mem-1", "metadataMode": "APPEND"}),
            withheld(
                "metadataMode",
                "Member must satisfy enum value set: [REPLACE, MERGE]",
            ),
        ),
        (
            "a session id past its maximum",
            "DeleteEvent",
            json!({"spaceId": space, "eventId": "ev-1", "sessionId": "s".repeat(256)}),
            withheld("sessionId", &at_most(255)),
        ),
        (
            "a space id outside its expression",
            "GetMemory",
            json!({"spaceId": "sp-not-a-space", "memoryId": "mem-1"}),
            withheld(
                "spaceId",
                "Member must satisfy regular expression pattern: sp-[a-f0-9]{12}",
            ),
        ),
    ];
    for (case, operation, body, expected) in rows {
        let stated = emulator.refusal(case, operation, body).await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// A member of the tagging and pagination surface is refused with the value the request
/// carried, quoted WHOLE however long it was.
///
/// The maxima below are the model's (`smithy_query` on `TagValue`, `TagKey`, `NextToken`
/// and `SpaceArn`).
#[tokio::test]
async fn a_tagging_or_pagination_member_is_refused_quoting_its_value() {
    let emulator = Emulator::new();
    let arn = space_arn("sp-0123456789ab");
    let long_value = "v".repeat(257);
    let long_key = "k".repeat(129);
    let long_token = "A".repeat(4097);
    let long_arn = format!(
        "arn:aws:osm:{}:000000000000:space/sp-0123456789ab",
        "r".repeat(2049)
    );
    let rows: [(&str, &str, Value, String); 5] = [
        (
            "a tag value past its maximum",
            "CreateSpace",
            json!({"name": "a-space", "tags": [{"key": "env", "value": long_value.clone()}]}),
            quoting("tags.1.member.value", &long_value, &at_most(256)),
        ),
        (
            "a tag key past its maximum",
            "TagResource",
            json!({"resourceArn": arn, "tags": [{"key": long_key.clone(), "value": "live"}]}),
            quoting("tags.1.member.key", &long_key, &at_most(128)),
        ),
        (
            "a listing cursor past its maximum",
            "ListSpaces",
            json!({"nextToken": long_token.clone()}),
            quoting("nextToken", &long_token, &at_most(4096)),
        ),
        (
            "an ARN past its maximum",
            "ListTagsForResource",
            json!({"resourceArn": long_arn.clone()}),
            quoting("resourceArn", &long_arn, &at_most(2048)),
        ),
        (
            "an ARN outside its expression",
            "ListTagsForResource",
            json!({"resourceArn": space_arn("sp-gggggggggggg")}),
            quoting(
                "resourceArn",
                &space_arn("sp-gggggggggggg"),
                "Member must satisfy regular expression pattern: \
                 arn:aws:(ocm|osm):[a-z0-9-]+:[0-9]{12}:space/sp-[a-f0-9]{12}",
            ),
        ),
    ];
    for (case, operation, body, expected) in rows {
        let stated = emulator.refusal(case, operation, body).await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// A LIST member past its own maximum is refused quoting the list the request carried,
/// bracketed and in request order, where that member's clause states a value at all —
/// never the count of its items the framework's own walk renders in place of one. A
/// constraint one ELEMENT of that list broke is stated at the LIST too, quoting the same
/// collection and nesting every requirement the element shape declares, so one offending
/// element and two are one validation error about the member the model declares.
#[tokio::test]
async fn a_tag_key_list_is_refused_quoting_its_elements() {
    let emulator = Emulator::new();
    let arn = space_arn("sp-0123456789ab");
    let keys: Vec<String> = (0..201).map(|at| format!("unset-key-{at:03}")).collect();
    let rendered = format!("[{}]", keys.join(", "));
    let over_long = "k".repeat(129);
    // `TagKey`'s whole declared set (`smithy_query` on `TagKey`: length 1..128), closed by
    // the presence requirement an element of a list that is not `@sparse` carries.
    let tag_key_set = format!(
        "Member must satisfy constraint: [{}, Member must have length greater than or equal \
         to 1, Member must not be null]",
        at_most(128)
    );
    let rows: [(&str, Value, String); 4] = [
        (
            "a tag key list past its maximum",
            json!({"resourceArn": arn.clone(), "tagKeys": keys}),
            quoting("tagKeys", &rendered, &at_most(200)),
        ),
        (
            "one tag key of that list past ITS maximum",
            json!({"resourceArn": arn.clone(), "tagKeys": ["team", over_long.clone()]}),
            quoting("tagKeys", &format!("[team, {over_long}]"), &tag_key_set),
        ),
        (
            "the only tag key sent, past ITS maximum",
            json!({"resourceArn": arn.clone(), "tagKeys": [over_long.clone()]}),
            quoting("tagKeys", &format!("[{over_long}]"), &tag_key_set),
        ),
        (
            "two tag keys of that list at fault, under each end of the element bounds",
            json!({"resourceArn": arn, "tagKeys": ["", over_long.clone(), ""]}),
            quoting("tagKeys", &format!("[, {over_long}, ]"), &tag_key_set),
        ),
    ];
    for (case, body, expected) in rows {
        let stated = emulator.refusal(case, "UntagResource", body).await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
        for stand_in in [" items'", "... ["] {
            assert!(
                !stated.contains(stand_in),
                "case {case:?}: expected no {stand_in:?} stand-in, got {stated:?}"
            );
        }
    }
}

/// The expression a clause quotes for a space ARN names BOTH the ARN namespaces this
/// service's ARNs are accepted in, whichever operation the ARN was addressed to and whichever
/// part of the ARN is at fault — never the single namespace the model publishes, which would
/// tell a caller repairing the ARN that the other names no space of this service.
///
/// The rows differ along what the rule generalises over: which operation carries the
/// `resourceArn` (every one of this model that takes a `SpaceArn`) and which segment of the
/// ARN the value broke the expression at.
#[tokio::test]
async fn a_space_arn_clause_quotes_both_arn_namespaces() {
    let emulator = Emulator::new();
    // `SpaceArn`'s expression (`smithy_query` on `SpaceArn`) over the namespaces this service
    // answers for, without the whole-value anchors this service's clauses drop.
    let expression = "Member must satisfy regular expression pattern: \
                      arn:aws:(ocm|osm):[a-z0-9-]+:[0-9]{12}:space/sp-[a-f0-9]{12}";
    let outside_suffix = space_arn("sp-gggggggggggg");
    let outside_region = "arn:aws:osm:US-WEST-2:000000000000:space/sp-0123456789ab".to_string();
    let outside_account = "arn:aws:osm:us-west-2:00:space/sp-0123456789ab".to_string();
    let rows: [(&str, &str, Value, &String); 4] = [
        (
            "a listing of a space whose suffix is not hexadecimal",
            "ListTagsForResource",
            json!({"resourceArn": outside_suffix}),
            &outside_suffix,
        ),
        (
            "a tag write to an ARN whose region is upper case",
            "TagResource",
            json!({"resourceArn": outside_region, "tags": [{"key": "env", "value": "live"}]}),
            &outside_region,
        ),
        (
            "an untag of an ARN whose account is too short",
            "UntagResource",
            json!({"resourceArn": outside_account, "tagKeys": ["env"]}),
            &outside_account,
        ),
        (
            "a listing of an ARN of another service",
            "ListTagsForResource",
            json!({"resourceArn": "arn:aws:s3:::a-bucket"}),
            &String::from("arn:aws:s3:::a-bucket"),
        ),
    ];
    for (case, operation, body, submitted) in rows {
        let stated = emulator.refusal(case, operation, body).await;
        let expected = quoting("resourceArn", submitted, expression);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// The requirement a `@range` MAXIMUM states, as the framework words it.
fn value_at_most(max: i64) -> String {
    format!("Member must have value less than or equal to {max}")
}

/// The requirement a `@range` MINIMUM states, as the framework words it.
fn value_at_least(min: i64) -> String {
    format!("Member must have value greater than or equal to {min}")
}

/// A NUMERIC member is refused quoting the number the request carried — whichever member it
/// is, and at either end of its range.
///
/// The bounds below are the model's (`smithy_query` on `CreateSpace`, `ListSpaces`,
/// `ListEvents` and `MemoryStrategyConfiguration`): `eventExpiryDays` 1..365,
/// `memoryExpiryDays` 0..3650, `extractEveryNMessages` 1..1000, `idleTimeoutSeconds`
/// 1..86400, `extractionSeedTopK` 0..20 and `maxResults` 1..100. Every published bound is
/// exercised by a case one past it, and the at-limit control below shows each bound itself
/// is admitted.
#[tokio::test]
async fn a_numeric_member_is_refused_quoting_the_number_it_was_given() {
    let emulator = Emulator::new();
    let space = "sp-0123456789ab";
    let rows: [(&str, &str, Value, String); 8] = [
        (
            "an event expiry window one past its ceiling",
            "CreateSpace",
            json!({"name": "a-space", "eventExpiryDays": 366}),
            quoting("eventExpiryDays", "366", &value_at_most(365)),
        ),
        (
            "an event expiry window one under its floor",
            "CreateSpace",
            json!({"name": "a-space", "eventExpiryDays": 0}),
            quoting("eventExpiryDays", "0", &value_at_least(1)),
        ),
        (
            "a memory expiry window one past its ceiling",
            "UpdateSpace",
            json!({"spaceId": space, "memoryExpiryDays": 3651}),
            quoting("memoryExpiryDays", "3651", &value_at_most(3650)),
        ),
        (
            "a memory expiry window one under its floor",
            "CreateSpace",
            json!({"name": "a-space", "memoryExpiryDays": -1}),
            quoting("memoryExpiryDays", "-1", &value_at_least(0)),
        ),
        (
            "an extraction trigger one past its ceiling",
            "CreateSpace",
            json!({
                "name": "a-space",
                "memoryStrategies": [
                    {"type": "SEMANTIC", "configuration": {"extractEveryNMessages": 1001}},
                ],
            }),
            quoting(
                "memoryStrategies.1.member.configuration.extractEveryNMessages",
                "1001",
                &value_at_most(1000),
            ),
        ),
        (
            "an idle timeout one past its ceiling, on the SECOND strategy",
            "CreateSpace",
            json!({
                "name": "a-space",
                "memoryStrategies": [
                    {"type": "SEMANTIC"},
                    {"type": "SUMMARY", "configuration": {"idleTimeoutSeconds": 86401}},
                ],
            }),
            quoting(
                "memoryStrategies.2.member.configuration.idleTimeoutSeconds",
                "86401",
                &value_at_most(86400),
            ),
        ),
        (
            "a seed count one under its floor",
            "CreateSpace",
            json!({
                "name": "a-space",
                "memoryStrategies": [
                    {"type": "SEMANTIC", "configuration": {"extractionSeedTopK": -1}},
                ],
            }),
            quoting(
                "memoryStrategies.1.member.configuration.extractionSeedTopK",
                "-1",
                &value_at_least(0),
            ),
        ),
        (
            "a listing page size one past its ceiling",
            "ListEvents",
            json!({
                "spaceId": space,
                "actorId": "actor-1",
                "sessionId": "session-1",
                "maxResults": 101,
            }),
            quoting("maxResults", "101", &value_at_most(100)),
        ),
    ];
    for (case, operation, body, expected) in rows {
        let stated = emulator.refusal(case, operation, body).await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// A number ON each published bound is admitted: the refusals above are about the values one
/// past a bound, not about the bound itself.
#[tokio::test]
async fn a_number_on_its_bound_is_admitted() {
    let emulator = Emulator::new();
    let rows: [(&str, Value); 3] = [
        (
            "the greatest admitted event expiry window",
            json!({"name": "ceiling space", "eventExpiryDays": 365}),
        ),
        (
            "the least admitted event expiry window, with the least memory window",
            json!({"name": "floor space", "eventExpiryDays": 1, "memoryExpiryDays": 0}),
        ),
        (
            "the extraction settings on their own bounds",
            json!({
                "name": "bounded strategy space",
                "memoryStrategies": [{
                    "type": "SEMANTIC",
                    "configuration": {
                        "extractEveryNMessages": 1000,
                        "idleTimeoutSeconds": 86400,
                        "extractionSeedTopK": 20,
                    },
                }],
            }),
        ),
    ];
    for (case, body) in rows {
        let (status, answered) = emulator.call("CreateSpace", body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {answered:?}"
        );
    }
}

/// An absent `@required` member keeps the one value half that is about the request's shape
/// rather than a value it carried.
#[tokio::test]
async fn an_absent_required_member_is_stated_null() {
    let emulator = Emulator::new();
    let stated = emulator
        .refusal("an absent required member", "DeleteMemory", json!({}))
        .await;
    assert!(
        stated.contains("Value null at 'spaceId' failed to satisfy constraint: Member must not \
                         be null"),
        "case an absent required member: expected the null clause, got {stated:?}"
    );
}
