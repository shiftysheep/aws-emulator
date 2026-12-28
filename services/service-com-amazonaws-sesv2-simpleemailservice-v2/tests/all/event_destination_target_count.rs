// SPDX-License-Identifier: CC0-1.0

//! How many destination objects an `EventDestinationDefinition` may name, end to end over
//! HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — through the shared harness in [`crate::configuration_sets`], so routing, the
//! constraint walk, the handler, the store and serialization are all exercised.
//!
//! The rule these cases pin: an event destination is ONE place a configuration set's events
//! are delivered to, and `EventDestinationDefinition` carries one optional member per
//! destination kind (`smithy_query(query="shape",shape="EventDestinationDefinition")`), so a
//! definition names exactly one of them: a definition naming none, and one naming several,
//! are both refused `BadRequestException` (HTTP 400) — each in its own sentence, both of
//! them fixed text carrying no value of the request — and nothing is written, while a
//! definition naming any ONE of the kinds is accepted. The create of a destination and the
//! update of one are held to it alike.
//!
//! The tables below span what the rule generalises over: how many destinations the
//! definition names (none, each one on its own, two, three, every kind at once), WHICH kinds
//! those are, and which operation carried the definition.

use serde_json::{json, Map, Value};

use crate::configuration_set_event_destinations::{
    create_set, reported_destination, reported_names, EventDestinations,
};
use crate::configuration_sets::{Reply, Ses};

/// The update of an event destination, over the shared harness: the one call of this
/// surface the shared [`EventDestinations`] trait does not carry.
trait UpdateDestination {
    async fn update_destination(&self, set: &str, name: &str, definition: Value) -> Reply;
}

impl UpdateDestination for Ses {
    async fn update_destination(&self, set: &str, name: &str, definition: Value) -> Reply {
        self.call(
            "PUT",
            &format!("/v2/email/configuration-sets/{set}/event-destinations/{name}"),
            Some(json!({"EventDestination": definition})),
        )
        .await
    }
}

/// The configuration set every case attaches its destinations to.
const SET: &str = "events";

/// The sentence this service answers for a definition naming no destination at all: fixed
/// text with no variable part.
const NOT_PROVIDED: &str = "Event destination is not provided.";

/// The sentence this service answers for a definition naming several destinations: fixed
/// text with no variable part.
const ONLY_ONE: &str = "Please provide only one destination with each request. Either a \
                        Firehose Destination or a Cloudwatch Destination or an SNS \
                        Destination or an EventBridge Destination.";

/// Every destination KIND the definition carries a member for, as `(member, value)`, each
/// value the smallest object that member's own shape accepts.
fn destination_kinds() -> Vec<(&'static str, Value)> {
    let account = ::engine::emulator_account_id();
    vec![
        (
            "CloudWatchDestination",
            json!({"DimensionConfigurations": [{
                "DimensionName": "campaign",
                "DimensionValueSource": "MESSAGE_TAG",
                "DefaultDimensionValue": "none",
            }]}),
        ),
        (
            "KinesisFirehoseDestination",
            json!({
                "IamRoleArn": format!("arn:aws:iam::{account}:role/ses-to-firehose"),
                "DeliveryStreamArn": format!(
                    "arn:aws:firehose:us-east-1:{account}:deliverystream/ses-events"
                ),
            }),
        ),
        (
            "SnsDestination",
            json!({"TopicArn": format!("arn:aws:sns:us-east-1:{account}:ses-events")}),
        ),
        (
            "EventBridgeDestination",
            json!({
                "EventBusArn": format!("arn:aws:events:us-east-1:{account}:event-bus/default"),
            }),
        ),
        (
            "PinpointDestination",
            json!({"ApplicationArn": format!("arn:aws:mobiletargeting:us-east-1:{account}:apps/1")}),
        ),
    ]
}

/// An `EventDestinationDefinition` naming the destination kinds `named`.
fn definition(named: &[(&str, Value)]) -> Value {
    let mut members = Map::new();
    members.insert("Enabled".to_string(), json!(true));
    members.insert("MatchingEventTypes".to_string(), json!(["SEND"]));
    for (member, value) in named {
        members.insert((*member).to_string(), value.clone());
    }
    Value::Object(members)
}

/// The definition the destination an update addresses was created with: one CloudWatch
/// destination.
fn held_definition() -> Value {
    definition(&destination_kinds()[..1])
}

/// Assert `refused` is the modelled refusal worded `message`, on both operations.
fn assert_refused(case: &str, refused: &Reply, message: &str) {
    assert_eq!(
        refused.status, 400,
        "case {case:?}: expected HTTP 400, got {} {:?}",
        refused.status,
        refused.message()
    );
    assert_eq!(
        refused.error_code(),
        "BadRequestException",
        "case {case:?}: expected BadRequestException, got {:?}",
        refused.error_code()
    );
    assert_eq!(
        refused.message(),
        message,
        "case {case:?}: expected the refusal to be worded {message:?}, got {:?}",
        refused.message()
    );
}

/// One row of the combination table: the case, the destination kinds the definition names,
/// and the refusal those name — `None` where the definition names exactly one.
struct Combination {
    case: String,
    named: Vec<(&'static str, Value)>,
    refusal: Option<&'static str>,
}

/// Every combination of destination kinds a case drives, with the refusal it answers —
/// `None` where the definition names exactly one.
fn combinations() -> Vec<Combination> {
    let kinds = destination_kinds();
    let mut rows = vec![Combination {
        case: "no destination at all".to_string(),
        named: Vec::new(),
        refusal: Some(NOT_PROVIDED),
    }];
    for kind in &kinds {
        rows.push(Combination {
            case: format!("{} alone", kind.0),
            named: vec![kind.clone()],
            refusal: None,
        });
    }
    // Two kinds, in both orders of the pair, so the refusal depends on the count and not on
    // which member the request stated first.
    for pair in [(0, 1), (1, 0), (0, 3), (2, 4)] {
        rows.push(Combination {
            case: format!("{} with {}", kinds[pair.0].0, kinds[pair.1].0),
            named: vec![kinds[pair.0].clone(), kinds[pair.1].clone()],
            refusal: Some(ONLY_ONE),
        });
    }
    rows.push(Combination {
        case: "three kinds at once".to_string(),
        named: vec![kinds[0].clone(), kinds[2].clone(), kinds[3].clone()],
        refusal: Some(ONLY_ONE),
    });
    rows.push(Combination {
        case: "every kind at once".to_string(),
        named: kinds,
        refusal: Some(ONLY_ONE),
    });
    rows
}

#[tokio::test]
async fn a_definition_names_exactly_one_destination_on_the_create_and_the_update() {
    for Combination {
        case,
        named,
        refusal,
    } in combinations()
    {
        let ses = Ses::new();
        create_set(&ses, SET).await;
        assert_eq!(
            ses.create_destination(SET, "held", held_definition())
                .await
                .status,
            200,
            "case {case:?}: the addressed destination must be created first"
        );

        let created = ses
            .create_destination(SET, "new", definition(&named))
            .await;
        let updated = ses
            .update_destination(SET, "held", definition(&named))
            .await;

        match refusal {
            None => {
                for (operation, reply) in [("the create", &created), ("the update", &updated)] {
                    assert_eq!(
                        reply.status, 200,
                        "case {case:?} on {operation}: expected HTTP 200, got {} {:?}",
                        reply.status,
                        reply.message()
                    );
                }
                // The one destination the definition named is what the read reports.
                let (member, value) = &named[0];
                for name in ["new", "held"] {
                    let reported = reported_destination(&ses, SET, name)
                        .await
                        .unwrap_or(Value::Null);
                    assert_eq!(
                        reported.get(*member).cloned().unwrap_or(Value::Null),
                        *value,
                        "case {case:?}: expected {name:?} to report {member} as it was named, \
                         got {reported:?}"
                    );
                }
            }
            Some(message) => {
                assert_refused(&format!("{case} on the create"), &created, message);
                assert_refused(&format!("{case} on the update"), &updated, message);
                // The refused create took no name, and the refused update left the
                // destination it addressed exactly as it was.
                assert_eq!(
                    reported_names(&ses, SET).await,
                    vec!["held".to_string()],
                    "case {case:?}: a refused call must store no destination, got {:?}",
                    reported_names(&ses, SET).await
                );
                let held = reported_destination(&ses, SET, "held")
                    .await
                    .unwrap_or(Value::Null);
                assert_eq!(
                    held.get("CloudWatchDestination").cloned(),
                    held_definition().get("CloudWatchDestination").cloned(),
                    "case {case:?}: a refused update must leave the stored definition alone, \
                     got {held:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn how_many_destinations_are_named_is_read_before_any_ones_own_content() {
    // The count is a fault of the definition as a whole, so it is answered even where one of
    // the destinations named is itself illegal — here a CloudWatch destination declaring one
    // dimension past the ceiling of ten, which on its own is refused naming that ceiling.
    let over_the_ceiling: Vec<Value> = (0..=10)
        .map(|index| {
            json!({
                "DimensionName": format!("d{index:02}"),
                "DimensionValueSource": "MESSAGE_TAG",
                "DefaultDimensionValue": "none",
            })
        })
        .collect();
    let illegal_cloud_watch = (
        "CloudWatchDestination",
        json!({"DimensionConfigurations": over_the_ceiling}),
    );
    let sns = destination_kinds()[2].clone();

    let ses = Ses::new();
    create_set(&ses, SET).await;
    let refused = ses
        .create_destination(
            SET,
            "two-targets",
            definition(&[illegal_cloud_watch.clone(), sns]),
        )
        .await;
    assert_refused("an illegal CloudWatch destination beside an SNS one", &refused, ONLY_ONE);

    // ... and that same CloudWatch destination, named ALONE, is refused for its dimensions
    // instead, so the count really is read first.
    let alone = ses
        .create_destination(SET, "one-target", definition(&[illegal_cloud_watch]))
        .await;
    assert_refused(
        "the same CloudWatch destination alone",
        &alone,
        "CloudWatch destinations cannot have more than 10 dimensions.",
    );

    assert!(
        reported_names(&ses, SET).await.is_empty(),
        "a refused create must store no destination, got {:?}",
        reported_names(&ses, SET).await
    );
}
