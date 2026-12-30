// SPDX-License-Identifier: CC0-1.0

//! A custom detection rule association's tags through the GENERIC tagging endpoint,
//! end to end over the wire.
//!
//! Every request goes through [`smithy_server_runtime::MultiServiceRouter::dispatch`]
//! (the harness lives in the `detector_lifecycle` suite), so routing, restJson1
//! (de)serialization, the modelled-constraint walk and the handlers are exercised
//! together. The association fixture and the tag helpers come from the suites beside
//! this one, so it cannot disagree with them about how an association is made or how
//! a tag write travels.
//!
//! This is the SAME rule the `malware_protection_plan_tags` suite asserts for a plan,
//! on the other resource class of this service that carries a tag map outside a
//! detector: `/tags/{ResourceArn}` addresses a resource of this service by the ARN
//! that resource's own read publishes
//! (`smithy_query(operation="GetCustomDetectionRuleAssociation")` reports both `Arn`
//! and `Tags`), whatever its resource path — so the report hands back the map the
//! association carries, key for key the map its own read reports, and both writers
//! reach that same map. An ARN of that form this endpoint resolves no association for
//! is refused in the one fixed sentence the tagging surface answers an unresolvable
//! ARN with.

use serde_json::Value;

use crate::custom_detection_rule_association_identity::associate;
use crate::detector_lifecycle::{
    call_in, error_code, new_router, published_rule_ids, Router,
};
use crate::resource_tag_addition::tag_in;
use crate::resource_tag_removal::{arn_of, tag_map, untag_in, uri_label};
use service_com_amazonaws_guardduty_guarddutyapiservice::service::refusals::INVALID_RESOURCE_ARN_MESSAGE;
use service_com_amazonaws_guardduty_guarddutyapiservice::state::{
    CUSTOM_DETECTION_RULE_ARN_PATH, CUSTOM_DETECTION_RULE_ASSOCIATION_ARN_SEGMENT,
};

/// The Region every request in this suite is signed for, unless a case names another.
const REGION: &str = "us-east-1";

/// A second Region, so a row can call one endpoint with another endpoint's ARN.
const OTHER_REGION: &str = "eu-west-1";

/// The path one rule's associations are read under
/// (`smithy_query(operation="GetCustomDetectionRuleAssociation")`).
const RULES_PATH: &str = "/custom-detection-rule/rule";

/// The error class every client rejection of this service carries in the body's
/// `__type` discriminator.
const INVALID_INPUT: &str = "InvalidInputException";

/// An `AssociationId` of the modelled form (`^[a-zA-Z0-9_-]{1,64}$`) that no create
/// ever minted.
const ABSENT_ASSOCIATION_ID: &str = "deadbeefdeadbeefdeadbeefdeadbeef";

/// The tags every association in this suite starts out carrying. The value of one of
/// them is the empty string a `TagValue` (`len 0..256` —
/// `smithy_query(shape="TagMap")`) may be.
const BASE_TAGS: [(&str, &str); 3] = [("Env", "prod"), ("Team/Owner", "security"), ("Reviewed", "")];

/// The ARN of the association `association_id` of `rule_id`, as `region`'s endpoint
/// reports it — built with the same `engine::emulator_arn` the service builds every
/// ARN it reports with, so a test ARN cannot drift from the one it resolves.
fn association_arn(region: &str, rule_id: &str, association_id: &str) -> String {
    arn_of(
        region,
        &format!(
            "{CUSTOM_DETECTION_RULE_ARN_PATH}/{rule_id}/\
             {CUSTOM_DETECTION_RULE_ASSOCIATION_ARN_SEGMENT}/{association_id}"
        ),
    )
}

/// The `tags` map the association's OWN read reports, asserting the member is there at
/// all — every read of this service reports it, empty when nothing tagged the record.
async fn association_tags(
    router: &Router,
    region: &str,
    rule_id: &str,
    association_id: &str,
    case: &str,
) -> Value {
    let (status, body) = call_in(
        router,
        region,
        "GET",
        &format!("{RULES_PATH}/{rule_id}/association/{association_id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the association's own read to answer 200, got {status} {body:?}"
    );
    let tags = body.get("tags").cloned().unwrap_or(Value::Null);
    assert!(
        tags.is_object(),
        "case {case:?}: the tags member is always reported, got {tags:?}"
    );
    tags
}

/// The `tags` map the generic report hands back for `arn`.
async fn listed(router: &Router, region: &str, arn: &str, case: &str) -> Value {
    let (status, body) = call_in(
        router,
        region,
        "GET",
        &format!("/tags/{}", uri_label(arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the tag report to answer 200, got {status} {body:?}"
    );
    let tags = body.get("tags").cloned().unwrap_or(Value::Null);
    assert!(
        tags.is_object(),
        "case {case:?}: the tags member is always reported, got {tags:?}"
    );
    tags
}

/// Make an association carrying `tags` in `region` and answer `(rule_id, id, arn)`,
/// with the ARN read off the association's own report rather than built here.
async fn associated(
    router: &Router,
    region: &str,
    rule_index: usize,
    tags: &Value,
) -> (String, String, String) {
    let rules = published_rule_ids(router).await;
    let rule_id = rules
        .get(rule_index)
        .unwrap_or_else(|| panic!("the published catalogue carries a rule at {rule_index}"))
        .clone();
    // The fixture's create carries no tags, so the map is written through the tagging
    // surface's own writer — which is the only way an association is tagged once it
    // exists, and is what this suite is about.
    let association = associate(router, region, &rule_id, "LIVE").await;
    let id = association["associationId"]
        .as_str()
        .unwrap_or_else(|| panic!("the create reports an associationId, got {association:?}"))
        .to_string();
    let arn = association["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("the create reports an arn, got {association:?}"))
        .to_string();
    assert_eq!(
        arn,
        association_arn(region, &rule_id, &id),
        "the ARN the create reports is the one this suite addresses the association by"
    );
    let (status, body) = tag_in(router, region, &arn, tags).await;
    assert_eq!(
        status, 204,
        "tagging the association: expected 204, got {status} {body:?}"
    );
    (rule_id, id, arn)
}

// ---------------------------------------------------------------------------
// The report, the two writers and the association's own read all reach one map.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_associations_tags_are_reported_and_written_through_its_own_arn() {
    // The rows differ along what the rule generalises over: which published rule the
    // association binds (so the ARN's rule segment varies) and the Region serving it.
    for (case, region, rule_index) in [
        ("the first published rule in us-east-1", REGION, 0),
        ("another published rule in us-east-1", REGION, 1),
        ("the first published rule in eu-west-1", OTHER_REGION, 0),
    ] {
        let router = new_router();
        let written = tag_map(&BASE_TAGS);
        let (rule_id, id, arn) = associated(&router, region, rule_index, &written).await;

        // Both reads report what the write left.
        let reported = listed(&router, region, &arn, case).await;
        assert_eq!(
            reported, written,
            "case {case:?}: expected the written tags {written:?}, got {reported:?}"
        );
        let own = association_tags(&router, region, &rule_id, &id, case).await;
        assert_eq!(
            own, reported,
            "case {case:?}: the generic report and the association's own read must agree, \
             expected {reported:?}, got {own:?}"
        );

        // And a removal through the write half stops being reported by both.
        let (status, body) = untag_in(&router, region, &arn, &["Env"]).await;
        assert_eq!(
            status, 204,
            "case {case:?}: expected the tag removal to answer 204, got {status} {body:?}"
        );
        let remaining = tag_map(&[("Team/Owner", "security"), ("Reviewed", "")]);
        let reported = listed(&router, region, &arn, case).await;
        assert_eq!(
            reported, remaining,
            "case {case:?}: expected the remaining tags {remaining:?}, got {reported:?}"
        );
        let own = association_tags(&router, region, &rule_id, &id, case).await;
        assert_eq!(
            own, reported,
            "case {case:?}: expected the association's own read to report {reported:?}, got \
             {own:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// An association ARN this endpoint resolves nothing for.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_unresolvable_association_arn_is_refused_by_every_operation_of_the_tagging_surface() {
    let router = new_router();
    let written = tag_map(&BASE_TAGS);
    let (rule_id, id, held_arn) = associated(&router, REGION, 0, &written).await;
    let other_rule = published_rule_ids(&router)
        .await
        .get(1)
        .expect("the published catalogue carries a second rule")
        .clone();

    // The rows differ along each part of the scope the ARN claims, which endpoint is
    // called, and each half of the two-part identity the path carries.
    let rows: Vec<(String, &str, String)> = vec![
        (
            "another account's association".to_string(),
            REGION,
            format!(
                "arn:aws:guardduty:{REGION}:111122223333:{CUSTOM_DETECTION_RULE_ARN_PATH}/\
                 {rule_id}/{CUSTOM_DETECTION_RULE_ASSOCIATION_ARN_SEGMENT}/{id}"
            ),
        ),
        (
            "another partition's association".to_string(),
            REGION,
            format!(
                "arn:aws-cn:guardduty:{REGION}:000000000000:{CUSTOM_DETECTION_RULE_ARN_PATH}/\
                 {rule_id}/{CUSTOM_DETECTION_RULE_ASSOCIATION_ARN_SEGMENT}/{id}"
            ),
        ),
        (
            "an ARN claiming another Region".to_string(),
            REGION,
            association_arn(OTHER_REGION, &rule_id, &id),
        ),
        (
            "this Region's ARN at another Region's endpoint".to_string(),
            OTHER_REGION,
            association_arn(REGION, &rule_id, &id),
        ),
        (
            "an associationId no create minted".to_string(),
            REGION,
            association_arn(REGION, &rule_id, ABSENT_ASSOCIATION_ID),
        ),
        (
            "the association's own id under another rule".to_string(),
            REGION,
            association_arn(REGION, &other_rule, &id),
        ),
        (
            "an association path carrying no id at all".to_string(),
            REGION,
            arn_of(
                REGION,
                &format!(
                    "{CUSTOM_DETECTION_RULE_ARN_PATH}/{rule_id}/\
                     {CUSTOM_DETECTION_RULE_ASSOCIATION_ARN_SEGMENT}"
                ),
            ),
        ),
        (
            "the PUBLISHED rule itself, which carries no tag map of this account's".to_string(),
            REGION,
            arn_of(REGION, &format!("{CUSTOM_DETECTION_RULE_ARN_PATH}/{rule_id}")),
        ),
    ];

    for (case, region, arn) in rows {
        for (operation, answer) in [
            ("listing", {
                call_in(
                    &router,
                    region,
                    "GET",
                    &format!("/tags/{}", uri_label(&arn)),
                    None,
                )
                .await
            }),
            ("tagging", tag_in(&router, region, &arn, &tag_map(&[("Owner", "me")])).await),
            ("untagging", untag_in(&router, region, &arn, &["Env"]).await),
        ] {
            let case = format!("{operation} {case}");
            let (status, body) = answer;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} {body:?}"
            );
            assert_eq!(
                error_code(&body),
                INVALID_INPUT,
                "case {case:?}: expected the {INVALID_INPUT} class, got {body:?}"
            );
            let message = body["message"].as_str().unwrap_or_default();
            assert_eq!(
                message, INVALID_RESOURCE_ARN_MESSAGE,
                "case {case:?}: expected {INVALID_RESOURCE_ARN_MESSAGE:?}, got {message:?}"
            );
            assert!(
                !message.contains(arn.as_str()),
                "case {case:?}: the refusal must not echo {arn:?}, got {message:?}"
            );
        }
    }

    // None of them persisted anything: the association this endpoint does hold still
    // reports exactly the map the write left, through both reads.
    let case = "the association the endpoint holds";
    assert_eq!(
        listed(&router, REGION, &held_arn, case).await,
        written,
        "case {case:?}: a refused call must change nothing, expected {written:?}"
    );
    assert_eq!(
        association_tags(&router, REGION, &rule_id, &id, case).await,
        written,
        "case {case:?}: expected the association's own read to agree"
    );
}
