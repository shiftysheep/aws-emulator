// SPDX-License-Identifier: CC0-1.0

//! `ListRoutingProfiles` — the routing profiles of one instance, driven over HTTP through the
//! same `MultiServiceRouter` the emulator serves with.
//!
//! RULE under test: a listing of an instance's routing profiles reports the profiles that
//! instance really holds — the default profile `CreateInstance` provisioned it with and every
//! profile a caller created in it — as summaries projected off the SAME stored records
//! `DescribeRoutingProfile` reports, one `MaxResults`-sized page at a time in identifier
//! order; an instance the account does not hold is refused with the service's modelled 404 and
//! a cursor this service never issued with its modelled 400.
//!
//! Each rule is asserted over a TABLE of inputs rather than over one recorded call. The rows
//! differ along what the rule generalises over:
//!
//! * which request minted the instance (every `IdentityManagementType` member, an alias and
//!   none, tags and none, more than one region), since the provisioned profile is a property
//!   of a created instance rather than of one request's shape;
//! * how many profiles a caller added on top, and the channels, queues and names each carries;
//! * the page size: both published bounds of the member's own `@range`, sizes between them, a
//!   size past the population, and no size at all;
//! * each way a request can name an instance the store cannot serve a listing for, and each
//!   way a page cursor can name no position in the scan.

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state as connect_state;

use super::harness::{
    connect_managed, looks_like_a_uuid, query, Answer, Connect, ABSENT_ID, RESOURCE_NOT_FOUND,
};

/// The modelled `@range` bounds of `com.amazonaws.connect#MaxResult1000`, the shape
/// `ListRoutingProfiles`'s `MaxResults` targets
/// (`smithy_query(query="operation",operation="ListRoutingProfiles")` -> `MaxResults` range
/// min 1 max 1000).
const MAX_RESULTS_MINIMUM: i32 = 1;
/// See [`MAX_RESULTS_MINIMUM`].
const MAX_RESULTS_MAXIMUM: i32 = 1000;

impl Connect {
    /// `ListRoutingProfiles`: `GET /routing-profiles-summary/{InstanceId}`.
    async fn list_routing_profiles(
        &self,
        instance_id: &str,
        max_results: Option<i32>,
        token: Option<&str>,
    ) -> Answer {
        self.send_answer(
            "GET",
            &format!(
                "/routing-profiles-summary/{instance_id}{}",
                query(max_results, token, "", &[])
            ),
            None,
        )
        .await
    }

    /// `DescribeRoutingProfile`: the read every summary is checked against.
    async fn read_routing_profile(&self, instance_id: &str, profile_id: &str) -> Answer {
        self.send_answer(
            "GET",
            &format!("/routing-profiles/{instance_id}/{profile_id}"),
            None,
        )
        .await
    }

    /// `CreateRoutingProfile` of `name`, handing back the identifier it minted.
    async fn routing_profile_named(
        &self,
        instance_id: &str,
        name: &str,
        outbound_queue_id: &str,
        channels: &[(&str, i64)],
    ) -> String {
        let media: Vec<Value> = channels
            .iter()
            .map(|(channel, concurrency)| json!({ "Channel": channel, "Concurrency": concurrency }))
            .collect();
        let created = self
            .send_answer(
                "PUT",
                &format!("/routing-profiles/{instance_id}"),
                Some(json!({
                    "Name": name,
                    "Description": format!("{name} of this instance"),
                    "DefaultOutboundQueueId": outbound_queue_id,
                    "MediaConcurrencies": media,
                })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "CreateRoutingProfile {name}: got {} {}",
            created.status, created.body
        );
        created.body["RoutingProfileId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "CreateRoutingProfile answers a RoutingProfileId, got {}",
                    created.body
                )
            })
            .to_string()
    }
}

/// Every summary one served listing carries, in the order the page listed them.
fn summaries(answer: &Answer) -> Vec<Value> {
    answer.body["RoutingProfileSummaryList"]
        .as_array()
        .unwrap_or_else(|| panic!("a RoutingProfileSummaryList, got {}", answer.body))
        .clone()
}

/// Every `Id` a served listing carries, in the order the page listed them.
fn summary_ids(answer: &Answer) -> Vec<String> {
    summaries(answer)
        .iter()
        .map(|entry| {
            entry["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("a summary carries an Id, got {entry}"))
                .to_string()
        })
        .collect()
}

/// Assert that `summary` is the projection of the stored record `DescribeRoutingProfile`
/// answers for the same identifier: every member the summary shape declares is the read's own
/// value for that fact.
async fn summary_agrees_with_the_read(
    connect: &Connect,
    case: &str,
    instance_id: &str,
    summary: &Value,
) {
    let id = summary["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a summary carries an Id, got {summary}"));
    assert!(
        looks_like_a_uuid(id),
        "case {case:?}: expected an identifier of the form this service mints, got {id:?}"
    );
    let read = connect.read_routing_profile(instance_id, id).await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: expected the summary's id to read back, got {} {}",
        read.status, read.body
    );
    let profile = &read.body["RoutingProfile"];
    // The members `RoutingProfileSummary` declares, each beside the member the read reports
    // the same fact under (`smithy_query(query="shape",shape="RoutingProfileSummary")`).
    for (summary_member, read_member) in [
        ("Id", "RoutingProfileId"),
        ("Arn", "RoutingProfileArn"),
        ("Name", "Name"),
        ("LastModifiedTime", "LastModifiedTime"),
        ("LastModifiedRegion", "LastModifiedRegion"),
    ] {
        assert_eq!(
            summary[summary_member], profile[read_member],
            "case {case:?}: the summary's {summary_member} and the read's {read_member} \
             describe one profile, got {summary} and {profile}"
        );
        assert!(
            !summary[summary_member].is_null(),
            "case {case:?}: a summary carries {summary_member}, got {summary}"
        );
    }
}

/// The `CreateInstance` requests the provisioned-profile suite spans, each paired with the
/// region its call is signed for: the provisioned profile is a property of a created instance,
/// not of one request's shape.
fn instance_requests() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "connect-managed, both channels, untagged",
            "us-east-1",
            connect_managed("routingone"),
        ),
        (
            "saml, inbound only, one tag, another region",
            "eu-west-2",
            json!({
                "IdentityManagementType": "SAML",
                "InstanceAlias": "routingtwo",
                "InboundCallsEnabled": true,
                "OutboundCallsEnabled": false,
                "Tags": { "env": "prod" },
            }),
        ),
        (
            "existing directory, no alias, outbound only",
            "ap-northeast-1",
            json!({
                "IdentityManagementType": "EXISTING_DIRECTORY",
                "DirectoryId": "d-0123456789",
                "InboundCallsEnabled": false,
                "OutboundCallsEnabled": true,
            }),
        ),
    ]
}

/// RULE: a created instance already holds the routing profile AWS provisions it with, so a
/// listing of an instance nobody has created a profile in reports exactly that one — a stored
/// profile with its own minted id, the instance-scoped ARN built from it, and the default
/// queue of the same instance as the queue its contacts go out on — and
/// `DescribeRoutingProfile` reads it back.
#[tokio::test]
async fn a_new_instance_is_born_with_its_default_routing_profile() {
    for (case, region, body) in instance_requests() {
        let connect = Connect::in_region(region);
        let (instance_id, instance_arn) = connect.create_instance(body).await;
        let (born_queue_id, _born_queue_arn) = connect.born_queue(&instance_id).await;

        let listed = connect.list_routing_profiles(&instance_id, None, None).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected HTTP 200, got {} {}",
            listed.status, listed.body
        );
        assert_eq!(
            listed.body["NextToken"],
            Value::Null,
            "case {case:?}: the whole provisioned set fits one default page, got {}",
            listed.body
        );

        let page = summaries(&listed);
        assert_eq!(
            page.len(),
            1,
            "case {case:?}: expected the one provisioned routing profile, got {}",
            listed.body
        );
        let summary = &page[0];
        assert_eq!(
            summary["Name"],
            json!(connect_state::DEFAULT_ROUTING_PROFILE_NAME),
            "case {case:?}: the provisioned profile's name, got {summary}"
        );
        let id = summary["Id"].as_str().unwrap_or_else(|| {
            panic!("case {case:?}: a summary carries an Id, got {summary}")
        });
        assert_eq!(
            summary["Arn"],
            json!(format!(
                "{instance_arn}/{}/{id}",
                connect_state::ROUTING_PROFILE_SEGMENT
            )),
            "case {case:?}: a profile's ARN is its instance's ARN plus the routing-profile \
             segment and its own id, got {summary}"
        );
        assert_eq!(
            summary["LastModifiedRegion"],
            json!(region),
            "case {case:?}: LastModifiedRegion, got {summary}"
        );
        summary_agrees_with_the_read(&connect, case, &instance_id, summary).await;

        // The provisioned profile is the instance's DEFAULT one, and it routes the default
        // queue the same instance was born with.
        let read = connect.read_routing_profile(&instance_id, id).await;
        let profile = &read.body["RoutingProfile"];
        assert_eq!(
            profile["IsDefault"],
            json!(true),
            "case {case:?}: the provisioned profile is the instance's default one, got {profile}"
        );
        assert_eq!(
            profile["DefaultOutboundQueueId"],
            json!(born_queue_id),
            "case {case:?}: the provisioned profile routes the instance's own default queue, \
             got {profile}"
        );
        assert_eq!(
            profile["Description"],
            json!(connect_state::DEFAULT_ROUTING_PROFILE_DESCRIPTION),
            "case {case:?}: the provisioned profile's description, got {profile}"
        );
    }
}

/// RULE: the listing reports what the store holds, so every profile a caller created joins it
/// beside the provisioned one, each as a summary of the record the create stored — whatever
/// channels, queues or name that create carried.
#[tokio::test]
async fn created_profiles_join_the_listing_as_summaries_of_the_stored_records() {
    // The rows differ along how many profiles the caller added and along what each one carries:
    // the channels and concurrencies (at the ends of the ranges the model documents per
    // channel) and names of different forms.
    for (case, profiles) in [
        (
            "one added profile, voice only",
            vec![("Inbound", vec![("VOICE", 1)])],
        ),
        (
            "several added profiles, every channel and concurrency end",
            vec![
                ("Chat Only", vec![("CHAT", 1)]),
                ("Chat And Tasks", vec![("CHAT", 10), ("TASK", 10)]),
                ("voice_and_chat-1", vec![("VOICE", 1), ("CHAT", 5)]),
            ],
        ),
    ] {
        let connect = Connect::new();
        let (instance_id, _arn) = connect
            .create_instance(connect_managed(&format!("listing{}", profiles.len())))
            .await;
        let (queue_id, _queue_arn) = connect.born_queue(&instance_id).await;

        let mut created: Vec<(String, String)> = Vec::new();
        for (name, channels) in &profiles {
            created.push((
                (*name).to_string(),
                connect
                    .routing_profile_named(&instance_id, name, &queue_id, channels)
                    .await,
            ));
        }

        let listed = connect.list_routing_profiles(&instance_id, None, None).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected HTTP 200, got {} {}",
            listed.status, listed.body
        );
        let page = summaries(&listed);
        assert_eq!(
            page.len(),
            profiles.len() + 1,
            "case {case:?}: expected the provisioned profile plus {} created ones, got {}",
            profiles.len(),
            listed.body
        );

        for (name, id) in &created {
            let summary = page
                .iter()
                .find(|entry| entry["Id"] == json!(id))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {name:?} is missing from {}", listed.body)
                });
            assert_eq!(
                summary["Name"],
                json!(name),
                "case {case:?}: the summary carries the name the create stored, got {summary}"
            );
            summary_agrees_with_the_read(&connect, case, &instance_id, summary).await;
            let read = connect.read_routing_profile(&instance_id, id).await;
            assert_eq!(
                read.body["RoutingProfile"]["IsDefault"],
                json!(false),
                "case {case:?}/{name:?}: a profile a caller minted is not the instance's \
                 default one, got {}",
                read.body
            );
        }
        assert!(
            page.iter()
                .any(|entry| entry["Name"] == json!(connect_state::DEFAULT_ROUTING_PROFILE_NAME)),
            "case {case:?}: the provisioned profile stays in the listing, got {}",
            listed.body
        );
    }
}

/// RULE: the listing is cut into `MaxResults`-sized pages in identifier order, each page
/// carrying a cursor only while profiles remain beyond it, so walking the cursors covers every
/// profile of the instance exactly once whatever the page size.
#[tokio::test]
async fn the_listing_pages_over_every_profile_exactly_once() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("routing-pages"))
        .await;
    let (queue_id, _queue_arn) = connect.born_queue(&instance_id).await;
    for index in 0..3 {
        connect
            .routing_profile_named(
                &instance_id,
                &format!("Added{index}"),
                &queue_id,
                &[("VOICE", 1)],
            )
            .await;
    }
    // The three added profiles plus the one the instance was provisioned with.
    let population = 4usize;

    // The whole listing, as the service orders it, read in one page.
    let whole = connect
        .list_routing_profiles(&instance_id, Some(MAX_RESULTS_MAXIMUM), None)
        .await;
    assert_eq!(
        whole.status, 200,
        "the published page-size maximum is served, got {} {}",
        whole.status, whole.body
    );
    let every_id = summary_ids(&whole);
    assert_eq!(
        every_id.len(),
        population,
        "expected every profile of the instance in one page, got {}",
        whole.body
    );
    let mut ordered = every_id.clone();
    ordered.sort();
    assert_eq!(
        every_id, ordered,
        "expected the page in ascending identifier order, got {every_id:?}"
    );

    // Both published bounds of the page size, a size between them, the population itself, one
    // past it, and no page size at all.
    let sizes: Vec<(String, Option<i32>)> = vec![
        ("no page size at all".to_string(), None),
        (
            format!("the range minimum ({MAX_RESULTS_MINIMUM})"),
            Some(MAX_RESULTS_MINIMUM),
        ),
        ("two at a time".to_string(), Some(2)),
        ("the whole population".to_string(), Some(population as i32)),
        (
            "one past the population".to_string(),
            Some(population as i32 + 1),
        ),
        (
            format!("the range maximum ({MAX_RESULTS_MAXIMUM})"),
            Some(MAX_RESULTS_MAXIMUM),
        ),
    ];
    for (case, max_results) in sizes {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0usize;
        loop {
            let answer = connect
                .list_routing_profiles(&instance_id, max_results, token.as_deref())
                .await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected HTTP 200, got {} {}",
                answer.status, answer.body
            );
            let page = summary_ids(&answer);
            if let Some(size) = max_results {
                assert!(
                    page.len() <= size as usize,
                    "case {case:?}: a page holds at most {size} summaries, got {}",
                    answer.body
                );
            }
            walked.extend(page);
            pages += 1;
            assert!(
                pages <= population + 1,
                "case {case:?}: the walk must terminate, got {pages} pages for {population} \
                 profiles"
            );
            token = answer.body["NextToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            walked, every_id,
            "case {case:?}: the walk covers every profile exactly once, in order, got \
             {walked:?}"
        );
    }
}

/// One request the store cannot serve a listing for: the instance label it addresses, the page
/// cursor it carries, and the refusal it must answer.
struct Refusal {
    case: String,
    instance: String,
    token: Option<String>,
    status: u16,
    error_code: &'static str,
    message: String,
}

/// RULE: a listing the store cannot serve is refused in the class of the cause — an instance
/// this account does not hold is the service's modelled 404 in its fixed not-found sentence, a
/// label of a form this service never mints is the modelled 400 naming the member, and a
/// cursor this service never issued is the modelled 400 in the invalid-token sentence —
/// never an empty page and never a 501.
#[tokio::test]
async fn a_listing_the_store_cannot_serve_is_refused() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("routing-listing-misses"))
        .await;
    let (retired_id, _retired_arn) = connect
        .create_instance(connect_managed("routing-listing-retired"))
        .await;
    let gone = connect
        .send_answer("DELETE", &format!("/instance/{retired_id}"), None)
        .await;
    assert_eq!(
        gone.status, 200,
        "the fixture's DeleteInstance must be served, got {} {}",
        gone.status, gone.body
    );

    // The rows differ along WHICH part of the request the store cannot act on: the instance
    // label (never allocated, retired by a delete, or of a form this service does not mint)
    // and the page cursor (text that is no token, an odd hex length, hex that decodes to
    // bytes which are not a position in the scan).
    let mut rows: Vec<Refusal> = vec![
        Refusal {
            case: "an instance identifier the account was never given".to_string(),
            instance: ABSENT_ID.to_string(),
            token: None,
            status: 404,
            error_code: "ResourceNotFoundException",
            message: RESOURCE_NOT_FOUND.to_string(),
        },
        Refusal {
            case: "an instance identifier a delete retired".to_string(),
            instance: retired_id.clone(),
            token: None,
            status: 404,
            error_code: "ResourceNotFoundException",
            message: RESOURCE_NOT_FOUND.to_string(),
        },
        Refusal {
            case: "a label of a form this service never mints".to_string(),
            instance: "not-an-identifier".to_string(),
            token: None,
            status: 400,
            error_code: "InvalidParameterException",
            message: "Invalid parameter: InstanceId".to_string(),
        },
    ];
    for token in ["not-a-token", "zz", "0", "ff"] {
        rows.push(Refusal {
            case: format!("a page cursor this service never issued ({token})"),
            instance: instance_id.clone(),
            token: Some(token.to_string()),
            status: 400,
            error_code: "InvalidParameterException",
            message: connect_state::INVALID_NEXT_TOKEN_MESSAGE.to_string(),
        });
    }

    for row in rows {
        let Refusal {
            case,
            instance,
            token,
            status,
            error_code,
            message,
        } = row;
        let answer = connect
            .list_routing_profiles(&instance, None, token.as_deref())
            .await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected HTTP {status}, got {} {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code, error_code,
            "case {case:?}: expected {error_code}, got {:?} {}",
            answer.error_code, answer.body
        );
        assert_eq!(
            answer.body["Message"].as_str(),
            Some(message.as_str()),
            "case {case:?}: expected the plane's sentence {message:?}, got {}",
            answer.body
        );
    }
}
