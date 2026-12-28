// SPDX-License-Identifier: CC0-1.0

//! The tag keys the PLATFORM reserves for itself, over every route of this service that takes
//! a caller's tag keys, end to end over HTTP.
//!
//! The RULE pinned here: a request asking this service to MUTATE a tag whose key begins in the
//! reserved namespace — to write one or to REMOVE one — is refused as a whole with the modelled
//! `BadRequestException` (HTTP 400) carrying the family's `BadRequest` code and its one
//! sentence, and nothing of the request is applied: an ordinary key sent in the same list is
//! neither written nor removed, and a create carrying such a key mints no resource. A key that
//! merely CARRIES the reserved prefix further along is an ordinary key, because the namespace
//! is where a key BEGINS.
//!
//! The table spans what the rule generalises over: WHICH route takes the keys (the two generic
//! tagging writes and both creates that carry `Tags`), the CASING the namespace is spelled in
//! (the prefix is matched without regard to ASCII case), whether the reserved key arrives
//! alone, first or last in a list beside ordinary keys, and — for the keys the rule leaves
//! alone — where the prefix sits in the key.
//!
//! The sentence and the namespace are read from the crate's own statement of the rule
//! (`crate::state`, which re-exports the family's), so a case cannot drift from the handler by
//! spelling either a second time.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmessaging_chimemessagingservice::state::{
    SYSTEM_TAG_MUTATION_CODE, SYSTEM_TAG_MUTATION_REFUSED,
};

// The restJson1 label/query encoder and the one-service harness this binary's other suites
// already state: one copy for the whole test target.
use crate::channel_messaging::{encode, Emulator, Reply};

/// The `AppInstanceArn` every resource below is created under — the one the shared harness
/// publishes and the one its `x-amz-chime-bearer` identity belongs to.
const APP_INSTANCE: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1";
/// A processor Lambda ARN inside the modelled `LambdaFunctionArn` pattern, for the channel
/// flow the create rows declare.
const PROCESSOR_LAMBDA: &str = "arn:aws:lambda:us-east-1:111122223333:function:redact";

/// The tag KEYS every resource a tagging row acts on starts out carrying — the ordinary keys
/// the rows send beside a reserved one, so a refusal that nevertheless applied part of the
/// list would show.
const BASELINE_KEYS: &[&str] = &["team", "tier"];

/// The value every tag a case writes carries; the rule is about the KEY, so one value serves
/// every row.
const TAG_VALUE: &str = "platform";

/// Which route of this service the row hands the keys to.
#[derive(Debug, Clone, Copy)]
enum Route {
    /// `POST /tags?operation=tag-resource`, which WRITES the keys.
    TagResource,
    /// `POST /tags?operation=untag-resource`, which REMOVES them.
    UntagResource,
    /// `CreateChannel`, which writes the keys its `Tags` carries.
    CreateChannel,
    /// `CreateChannelFlow`, the other create of this service carrying `Tags`.
    CreateChannelFlow,
}

const ROUTES: &[Route] = &[
    Route::TagResource,
    Route::UntagResource,
    Route::CreateChannel,
    Route::CreateChannelFlow,
];

fn wire_tags(keys: &[&str]) -> Value {
    Value::Array(
        keys.iter()
            .map(|key| json!({ "Key": key, "Value": TAG_VALUE }))
            .collect(),
    )
}

async fn tag_resource(emulator: &Emulator, arn: &str, keys: &[&str]) -> Reply {
    emulator
        .call(
            "POST",
            "/tags?operation=tag-resource",
            Some(&json!({ "ResourceARN": arn, "Tags": wire_tags(keys) })),
        )
        .await
}

async fn untag_resource(emulator: &Emulator, arn: &str, keys: &[&str]) -> Reply {
    emulator
        .call(
            "POST",
            "/tags?operation=untag-resource",
            Some(&json!({ "ResourceARN": arn, "TagKeys": keys })),
        )
        .await
}

/// `GET /tags?arn=…`, as the map a client reads the answer as.
async fn list_tags(emulator: &Emulator, arn: &str) -> (u16, BTreeMap<String, String>) {
    let reply = emulator
        .call("GET", &format!("/tags?arn={}", encode(arn)), None)
        .await;
    let tags = reply.body["Tags"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|tag| {
                    Some((
                        tag["Key"].as_str()?.to_string(),
                        tag["Value"].as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    (reply.status, tags)
}

/// Create a channel under `APP_INSTANCE` with the tags `keys` names, at an id of the caller's
/// choosing so a row can ask afterwards whether the resource was minted.
async fn create_channel(emulator: &Emulator, channel_id: &str, keys: &[&str]) -> Reply {
    let mut request = json!({
        "AppInstanceArn": APP_INSTANCE,
        "Name": channel_id,
        "ChannelId": channel_id,
        "ClientRequestToken": format!("tok-{channel_id}"),
    });
    if !keys.is_empty() {
        request["Tags"] = wire_tags(keys);
    }
    emulator.call("POST", "/channels", Some(&request)).await
}

/// Create a channel flow under `APP_INSTANCE` with the tags `keys` names.
async fn create_channel_flow(emulator: &Emulator, name: &str, keys: &[&str]) -> Reply {
    let mut request = json!({
        "AppInstanceArn": APP_INSTANCE,
        "Name": name,
        "ClientRequestToken": format!("tok-{name}"),
        "Processors": [{
            "Name": "p1",
            "Configuration": { "Lambda": {
                "ResourceArn": PROCESSOR_LAMBDA,
                "InvocationType": "ASYNC",
            } },
            "ExecutionOrder": 1,
            "FallbackAction": "CONTINUE",
        }],
    });
    if !keys.is_empty() {
        request["Tags"] = wire_tags(keys);
    }
    emulator
        .call("POST", "/channel-flows", Some(&request))
        .await
}

/// Assert `reply` is the refusal the rule owes: the modelled `BadRequestException`, HTTP 400,
/// the family's code and its one sentence.
fn assert_system_tag_refusal(case: &str, route: Route, reply: &Reply) {
    assert_eq!(
        (
            reply.status,
            reply.body["Code"].as_str(),
            reply.body["Message"].as_str(),
        ),
        (
            400,
            Some(SYSTEM_TAG_MUTATION_CODE),
            Some(SYSTEM_TAG_MUTATION_REFUSED),
        ),
        "case {case:?} ({route:?}): expected the reserved-namespace refusal, got {} {:?}",
        reply.status,
        reply.body
    );
    let discriminator = reply.body["__type"].as_str().unwrap_or("<no __type>");
    assert!(
        discriminator.contains("BadRequestException"),
        "case {case:?} ({route:?}): expected the modelled BadRequestException, got \
         {discriminator:?}"
    );
}

/// RULE: every route of this service that takes a caller's tag keys refuses the WHOLE request
/// when any key begins in the namespace the platform reserves for its own tags — removing one
/// exactly as writing one — and applies nothing.
#[tokio::test]
async fn a_reserved_tag_key_refuses_every_route_that_takes_tag_keys() {
    // The spellings of the reserved namespace, and the company it arrives in. The namespace
    // is `aws:`, matched without regard to ASCII case, and ANY key in it refuses the whole
    // list (services/common/src/chime_tags.rs: `names_system_tag_key`,
    // `mutates_a_system_tag`).
    let rows: &[(&str, &[&str])] = &[
        ("the reserved namespace alone", &["aws:owner"]),
        ("the namespace upper-cased", &["AWS:owner"]),
        ("the namespace mixed-cased", &["Aws:Owner"]),
        ("the bare namespace with no name under it", &["aws:"]),
        ("a reserved key after an ordinary one", &["team", "aws:owner"]),
        ("a reserved key before an ordinary one", &["aws:owner", "team"]),
        (
            "a reserved key between ordinary ones",
            &["team", "aws:cloudformation:stack-name", "tier"],
        ),
    ];

    for (index, (case, keys)) in rows.iter().enumerate() {
        for route in ROUTES {
            let emulator = Emulator::new();
            let baseline: BTreeMap<String, String> = BASELINE_KEYS
                .iter()
                .map(|key| ((*key).to_string(), TAG_VALUE.to_string()))
                .collect();

            match route {
                Route::TagResource | Route::UntagResource => {
                    let channel_id = format!("c{index}");
                    let reply = create_channel(&emulator, &channel_id, BASELINE_KEYS).await;
                    assert_eq!(
                        reply.status, 201,
                        "case {case:?}: the resource the row acts on must be created, got {} {:?}",
                        reply.status, reply.body
                    );
                    let arn = reply.body["ChannelArn"]
                        .as_str()
                        .expect("CreateChannel returns a ChannelArn")
                        .to_string();
                    // The baseline carries the ordinary keys the rows send beside a reserved
                    // one, so a refusal that nevertheless applied part of the list would show.
                    let (status, before) = list_tags(&emulator, &arn).await;
                    assert_eq!(
                        (status, &before),
                        (200, &baseline),
                        "case {case:?} ({route:?}): expected the baseline tags before the call"
                    );

                    let reply = match route {
                        Route::TagResource => tag_resource(&emulator, &arn, keys).await,
                        _ => untag_resource(&emulator, &arn, keys).await,
                    };
                    assert_system_tag_refusal(case, *route, &reply);

                    let (status, after) = list_tags(&emulator, &arn).await;
                    assert_eq!(
                        (status, &after),
                        (200, &baseline),
                        "case {case:?} ({route:?}): a refused call must leave every tag as it \
                         was, including the ordinary keys it named"
                    );
                }
                Route::CreateChannel => {
                    let channel_id = format!("ct{index}");
                    let reply = create_channel(&emulator, &channel_id, keys).await;
                    assert_system_tag_refusal(case, *route, &reply);

                    // Nothing was minted: the ARN the create would have taken (the id is the
                    // caller's, so the row knows it) names no channel, and a tagging call on
                    // an ARN this store holds no resource under is refused as absent.
                    let arn = format!("{APP_INSTANCE}/channel/{channel_id}");
                    let listed = emulator
                        .call("GET", &format!("/tags?arn={}", encode(&arn)), None)
                        .await;
                    assert_eq!(
                        (listed.status, listed.body["Code"].as_str()),
                        (400, Some("NotFound")),
                        "case {case:?} ({route:?}): a refused create must mint no channel, got \
                         {} {:?}",
                        listed.status,
                        listed.body
                    );
                }
                Route::CreateChannelFlow => {
                    let name = format!("ft{index}");
                    let reply = create_channel_flow(&emulator, &name, keys).await;
                    assert_system_tag_refusal(case, *route, &reply);

                    let listed = emulator
                        .call(
                            "GET",
                            &format!("/channel-flows?app-instance-arn={}", encode(APP_INSTANCE)),
                            None,
                        )
                        .await;
                    let flows = listed.body["ChannelFlows"]
                        .as_array()
                        .map(Vec::len)
                        .unwrap_or_default();
                    assert_eq!(
                        (listed.status, flows),
                        (200, 0),
                        "case {case:?} ({route:?}): a refused create must mint no channel flow, \
                         got {:?}",
                        listed.body
                    );
                }
            }
        }
    }
}

/// RULE: the reserved namespace is where a key BEGINS, so a key that merely carries the
/// prefix further along — or carries it without the separator that ends it — is an ordinary
/// key every route writes, lists and removes.
#[tokio::test]
async fn a_key_that_only_carries_the_reserved_prefix_is_ordinary() {
    // Each row is one ordinary key the prefix appears in somewhere other than at its start,
    // plus the plain key the issue's class contrasts with.
    let rows: &[(&str, &str)] = &[
        ("the prefix further along the key", "team:aws:owner"),
        ("the prefix without its separator", "awsowner"),
        ("the prefix upper-cased without its separator", "AWSOwner"),
        ("the separator without the prefix", "team:owner"),
        ("an ordinary key", "team"),
    ];

    for (index, (case, key)) in rows.iter().enumerate() {
        let emulator = Emulator::new();

        // The create carrying the key is served, and the resource it mints lists it.
        let channel_id = format!("ok{index}");
        let reply = create_channel(&emulator, &channel_id, &[key]).await;
        assert_eq!(
            reply.status, 201,
            "case {case:?} ({key:?}): expected CreateChannel to be served, got {} {:?}",
            reply.status, reply.body
        );
        let arn = reply.body["ChannelArn"]
            .as_str()
            .expect("CreateChannel returns a ChannelArn")
            .to_string();
        let (status, listed) = list_tags(&emulator, &arn).await;
        assert_eq!(
            (status, listed.get(*key).map(String::as_str)),
            (200, Some(TAG_VALUE)),
            "case {case:?}: expected the create-time tag to be listed, got {listed:?}"
        );

        // So is a write of the same key through the tagging route, and its removal.
        let reply = tag_resource(&emulator, &arn, &[key]).await;
        assert_eq!(
            reply.status, 204,
            "case {case:?} ({key:?}): expected TagResource to be served, got {} {:?}",
            reply.status, reply.body
        );
        let reply = untag_resource(&emulator, &arn, &[key]).await;
        assert_eq!(
            reply.status, 204,
            "case {case:?} ({key:?}): expected UntagResource to be served, got {} {:?}",
            reply.status, reply.body
        );
        let (status, listed) = list_tags(&emulator, &arn).await;
        assert_eq!(
            (status, &listed),
            (200, &BTreeMap::new()),
            "case {case:?}: expected the key to have been removed, got {listed:?}"
        );
    }
}
