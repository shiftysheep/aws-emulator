// SPDX-License-Identifier: CC0-1.0

//! WHICH configuration a call that addresses one BY ID is about when the request states that id
//! more than once.
//!
//! A bucket's analytics, metrics, S3 Inventory and S3 Intelligent-Tiering configurations are
//! each addressed by the `id` query parameter the model binds as a required `@httpQuery`
//! member (`smithy_query(query="operation",operation="DeleteBucketInventoryConfiguration")`
//! reports `DELETE /{Bucket}?inventory` with `Id` required on `id`, and the other three
//! families are bound the same way on their own sub-resource). The rules under test:
//!
//! * a value that is no id at all — none stated, or one stated empty — addresses no
//!   configuration, which every family refuses against the ID ITSELF:
//!   `InvalidConfigurationId` / "The specified configuration id is invalid." at HTTP 400;
//! * a value the request DOES state is looked up and answered as the configuration that is not
//!   there (`NoSuchConfiguration`, HTTP 404) when the bucket carries none under it, however
//!   that value is spelled;
//! * and what a family makes of a request that states the parameter MORE THAN ONCE is that
//!   family's own, which is recorded behaviour: the S3 Inventory and S3 Intelligent-Tiering
//!   deletes take such a request to name no one configuration and refuse it against the id,
//!   while the analytics and metrics deletes resolve it to the one value a query reader takes —
//!   the FIRST the request states — and answer for that configuration, removing nothing else.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! answer — status, `<Code>` and `<Message>` — and the state behind it, read back through the
//! family's own GET.

use service_com_amazonaws_s3_amazons3::ops::put_bucket_analytics_configuration::PUT_BUCKET_ANALYTICS_CONFIGURATION_SUCCESS_STATUS;
use service_com_amazonaws_s3_amazons3::ops::put_bucket_inventory_configuration::PUT_BUCKET_INVENTORY_CONFIGURATION_SUCCESS_STATUS;
use service_com_amazonaws_s3_amazons3::state::{
    INVALID_CONFIGURATION_ID_CODE, INVALID_CONFIGURATION_ID_MESSAGE, NO_SUCH_CONFIGURATION_CODE,
    NO_SUCH_CONFIGURATION_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_analytics_configuration::{
    bucket, configuration, get_analytics, put_analytics, reported_configurations, DataExport,
    Filter,
};
use super::bucket_inventory_configuration::{
    get_inventory, put_inventory, reported_configurations as reported_inventory,
    Configuration as InventoryConfiguration, Destination,
};
use super::bucket_lifecycle::{router, send, Answer};

/// The status a refusal naming the id itself is rendered at: a fault of the REQUEST.
const INVALID_CONFIGURATION_ID_STATUS: u16 = 400;

/// The status the configuration that is not there is reported at.
const NO_SUCH_CONFIGURATION_STATUS: u16 = 404;

/// The four sub-resources a bucket holds per-id configurations of, each named by the query
/// parameter that selects it, beside what its delete makes of an id stated more than once
/// (`true` — the request names no one configuration; `false` — it resolves to the first value).
///
/// `OPERATIONS.md` binds the delete of each family at `DELETE /{Bucket}?<sub-resource>` with the
/// id on `id`; the split is recorded behaviour, held in one place in the crate under test
/// (`crate::service::configuration_id::RepeatedId`).
const ID_ADDRESSED_SUBRESOURCES: [(&str, bool); 4] = [
    ("inventory", true),
    ("intelligent-tiering", true),
    ("analytics", false),
    ("metrics", false),
];

/// An id the published rule admits and no bucket in this suite carries a configuration under.
const ABSENT_ID: &str = "absent.configuration_id-1";

/// `DELETE /<bucket>?<subresource><query>` — the id parameters spelled by the row itself, so a
/// request may state the id as many times as the case is about.
async fn delete_with(
    router: &MultiServiceRouter,
    bucket: &str,
    subresource: &str,
    query: &str,
) -> Answer {
    send(
        router,
        "DELETE",
        &format!("/{bucket}?{subresource}{query}"),
        &[],
        "",
    )
    .await
}

/// The body of an answer, for a failing case to report.
fn text(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// RULE: a delete answers for the id its request states — refusing a value that is no id against
/// the id itself, and reporting one it does state as the configuration that is not there — where
/// a request that states the id MORE THAN ONCE names no one configuration on the two families
/// recorded refusing it and resolves to the first value on the other two.
///
/// The rows differ along what the rule generalises over: HOW MANY times the id is stated, WHERE
/// the empty occurrence sits, whether the repeated values agree, how an occurrence is spelled
/// (percent-encoded, or as a bare flag), what else the query carries, and which configuration
/// family the call is about.
#[tokio::test]
async fn a_delete_answers_for_the_id_its_request_states() {
    let router = router();
    let name = "configuration-id-stated-twice";
    bucket(&router, name).await;

    // (the case, the id parameters the request states, whether the request states the parameter
    // more than once, whether the value it resolves to is no id at all).
    let rows: [(&str, String, bool, bool); 10] = [
        ("one id", format!("&id={ABSENT_ID}"), false, false),
        ("one id, stated empty", "&id=".to_string(), false, true),
        (
            "one id, stated as a bare flag",
            "&id".to_string(),
            false,
            true,
        ),
        (
            "an id beside a parameter whose name merely starts with it",
            format!("&id={ABSENT_ID}&identifier=7"),
            false,
            false,
        ),
        (
            "the same id twice",
            format!("&id={ABSENT_ID}&id={ABSENT_ID}"),
            true,
            false,
        ),
        (
            "the same id three times",
            format!("&id={ABSENT_ID}&id={ABSENT_ID}&id={ABSENT_ID}"),
            true,
            false,
        ),
        (
            "the same id twice, the second occurrence percent-encoded",
            format!("&id={ABSENT_ID}&id=absent%2Econfiguration_id-1"),
            true,
            false,
        ),
        (
            "two ids that differ",
            format!("&id={ABSENT_ID}&id=another.configuration"),
            true,
            false,
        ),
        (
            "an id and an empty one after it",
            format!("&id={ABSENT_ID}&id="),
            true,
            false,
        ),
        (
            "an empty id and an id after it",
            format!("&id=&id={ABSENT_ID}"),
            true,
            true,
        ),
    ];

    for (subresource, repetition_names_no_configuration) in ID_ADDRESSED_SUBRESOURCES {
        for (shape, query, states_it_twice, resolves_to_no_id) in &rows {
            let case = format!("the {subresource} delete, {shape}");
            let answered = delete_with(&router, name, subresource, query).await;
            // The id itself is what the answer names when the request resolves to no id, and —
            // on the two families recorded reading it that way — when it states the parameter
            // more than once; everything else is the configuration that is not there.
            let names_the_id =
                *resolves_to_no_id || (*states_it_twice && repetition_names_no_configuration);
            let expected = match names_the_id {
                true => (
                    INVALID_CONFIGURATION_ID_STATUS,
                    INVALID_CONFIGURATION_ID_CODE.to_string(),
                    INVALID_CONFIGURATION_ID_MESSAGE.to_string(),
                ),
                false => (
                    NO_SUCH_CONFIGURATION_STATUS,
                    NO_SUCH_CONFIGURATION_CODE.to_string(),
                    NO_SUCH_CONFIGURATION_MESSAGE.to_string(),
                ),
            };
            assert_eq!(
                (
                    answered.status,
                    answered.error_code(),
                    answered.error_message()
                ),
                expected,
                "case {case:?}: expected {expected:?}, got {:?} with body {:?}",
                (
                    answered.status,
                    answered.error_code(),
                    answered.error_message()
                ),
                text(&answered)
            );
        }
    }
}

/// RULE (the same rule, against the state behind it): on a family that RESOLVES a repeated id,
/// the delete removes the configuration its first occurrence names and leaves every other one
/// alone; on a family that takes it to name no configuration, the refused delete removes nothing
/// at all.
#[tokio::test]
async fn a_repeated_id_removes_only_what_the_family_reads_it_as_naming() {
    let router = router();
    let name = "configuration-id-repetition-state";
    bucket(&router, name).await;

    // Two analytics configurations this bucket really carries, so what the delete did is read
    // back through the family's own GET rather than inferred from its status.
    let kept = configuration(
        "kept.configuration",
        Some(Filter::Prefix("kept/".to_string())),
        Some(DataExport::new("configuration-destination", None, None)),
    );
    let removed = configuration(
        "removed.configuration",
        Some(Filter::Prefix("removed/".to_string())),
        Some(DataExport::new("configuration-destination", None, None)),
    );
    for stored in [&kept, &removed] {
        let recorded = put_analytics(&router, name, stored).await;
        assert_eq!(
            recorded.status,
            PUT_BUCKET_ANALYTICS_CONFIGURATION_SUCCESS_STATUS,
            "case setup for {:?}: the configuration must be recorded first, got {} with body \
             {:?}",
            stored.id,
            recorded.status,
            text(&recorded)
        );
    }

    // The analytics delete resolves a repeated id: two ids that each name a stored
    // configuration remove the one stated FIRST, and only that one.
    let deleted = delete_with(
        &router,
        name,
        "analytics",
        &format!("&id={}&id={}", removed.id, kept.id),
    )
    .await;
    assert_eq!(
        deleted.status,
        204,
        "case \"two stored analytics ids\": expected the modelled 204, got {} with body {:?}",
        deleted.status,
        text(&deleted)
    );
    let gone = get_analytics(&router, name, &removed.id).await;
    assert_eq!(
        (gone.status, gone.error_code()),
        (
            NO_SUCH_CONFIGURATION_STATUS,
            NO_SUCH_CONFIGURATION_CODE.to_string()
        ),
        "case \"two stored analytics ids\": the one stated first must be gone, got {:?} with \
         body {:?}",
        (gone.status, gone.error_code()),
        text(&gone)
    );
    let untouched = get_analytics(&router, name, &kept.id).await;
    assert_eq!(
        reported_configurations(&untouched),
        vec![kept.clone()],
        "case \"two stored analytics ids\": the one stated after it must be left alone, got {:?}",
        reported_configurations(&untouched)
    );

    // The S3 Inventory delete takes a repeated id to name no configuration: the refused call
    // leaves the configuration it could have named exactly where it was.
    let inventory = InventoryConfiguration::new(
        "kept.inventory_configuration",
        "All",
        "Daily",
        Destination::new("CSV"),
    );
    let recorded = put_inventory(&router, name, &inventory).await;
    assert_eq!(
        recorded.status,
        PUT_BUCKET_INVENTORY_CONFIGURATION_SUCCESS_STATUS,
        "case setup for the inventory configuration: it must be recorded first, got {} with \
         body {:?}",
        recorded.status,
        text(&recorded)
    );
    let refused = delete_with(
        &router,
        name,
        "inventory",
        &format!("&id={}&id={}", inventory.id, inventory.id),
    )
    .await;
    assert_eq!(
        (refused.status, refused.error_code()),
        (
            INVALID_CONFIGURATION_ID_STATUS,
            INVALID_CONFIGURATION_ID_CODE.to_string()
        ),
        "case \"a stored inventory id stated twice\": expected the refusal naming the id, got \
         {:?} with body {:?}",
        (refused.status, refused.error_code()),
        text(&refused)
    );
    let still_there = get_inventory(&router, name, &inventory.id).await;
    assert_eq!(
        reported_inventory(&still_there),
        vec![inventory.clone()],
        "case \"a stored inventory id stated twice\": the refused delete must remove nothing, \
         got {:?}",
        reported_inventory(&still_there)
    );
}
