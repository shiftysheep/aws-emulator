// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ONE paging rule every paginated listing of this slice cuts its
//! pages by.
//!
//! RULE under test: a listing builds the ordered view its own rules define, and from there
//! the paging is one rule for every listing — a page carries at most `MaxResults` rows taken
//! from the resume position, a `NextToken` comes back exactly while the view holds rows
//! beyond the page and names the page's LAST row, and the next call resumes at the row AFTER
//! the one the token names, so walking a listing under its own tokens reports the whole view
//! exactly once, in the view's own order, at any page size. A token whose cursor the view no
//! longer holds resumes nothing and is refused HTTP 400 `BadRequestException`, with the noun
//! the listing reports its rows as; a token presented to a request whose view-selecting
//! parameters are not the ones it was issued under is refused HTTP 400 `ValidationException`,
//! naming the operation it was presented to.
//!
//! Every case drives real HTTP through the production router, and the table spans the whole
//! paginated surface this crate serves — all eleven listings, the app-instance-scoped ones,
//! the channel-scoped ones, the flow-scoped one and the search — against the page sizes that
//! divide a view differently. The expected rows are never written down: each walk is
//! compared with the listing's OWN unpaged answer, so a listing that pages its view
//! differently from the way it reports it cannot pass.

use serde_json::{json, Value};

// ONE bearer-aware harness, ONE percent-encoder and ONE elastic-channel creator per test
// binary: this suite drives `channel_membership.rs`'s `Emulator`, `channel_messaging.rs`'s
// `@httpLabel` encoder and query assembler, and `sub_channels.rs`'s channel helpers rather
// than copying any of them.
use crate::channel_membership::{Emulator, Reply, APP_INSTANCE, CREATOR};
use crate::channel_messaging::{encode, query};
use crate::sub_channels::{add_member, channel, configuration, member};

/// The Lambda a seeded channel flow's processor names.
const PROCESSOR_LAMBDA: &str = "arn:aws:lambda:us-east-1:111122223333:function:redact-profanity";

/// How many rows of each seeded collection the walks below page: enough that a page size of
/// one, two and three each divide the view differently and leave a partial page.
const SEEDED_ROWS: usize = 4;

/// One paginated listing, as a request this suite can ask for any page of.
struct Listing {
    /// The operation, as a failing case names it.
    label: &'static str,
    method: &'static str,
    /// The route's path, with the ARNs it carries already encoded.
    path: String,
    /// The query parameters the route and the VIEW are selected by — everything but the
    /// page size and the token.
    fixed: Vec<(&'static str, String)>,
    /// The request body, for the one listing the model binds to `POST`.
    body: Option<Value>,
    /// The output member the rows arrive in.
    rows: &'static str,
    /// Where inside a row the value that identifies it sits.
    identity: &'static [&'static str],
}

/// Ask `listing` for the page `extra` names (a page size, a token, or neither).
async fn ask(emulator: &Emulator, listing: &Listing, extra: &[(&'static str, String)]) -> Reply {
    let mut params = listing.fixed.clone();
    params.extend(extra.iter().cloned());
    emulator
        .call(
            CREATOR,
            listing.method,
            &format!("{}{}", listing.path, query(&params)),
            listing.body.as_ref(),
        )
        .await
}

/// The rows one answer reports, each reduced to the value that identifies it.
fn rows_of(listing: &Listing, reply: &Reply, case: &str) -> Vec<String> {
    assert_eq!(
        reply.status,
        200,
        "case {case}: {} must answer 200, got {} {:?}",
        listing.label,
        reply.status,
        reply.body
    );
    reply.body[listing.rows]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case}: the answer must carry {:?}, got {:?}",
                listing.rows, reply.body
            )
        })
        .iter()
        .map(|row| {
            let mut value = row;
            for key in listing.identity {
                value = &value[*key];
            }
            value
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case}: a row must carry {:?}, got {row:?}",
                        listing.identity
                    )
                })
                .to_string()
        })
        .collect()
}

/// Create a channel flow of one processor under [`APP_INSTANCE`] and answer its ARN.
async fn channel_flow(emulator: &Emulator, name: &str, token: &str) -> String {
    let reply = emulator
        .call(
            CREATOR,
            "POST",
            "/channel-flows",
            Some(&json!({
                "AppInstanceArn": APP_INSTANCE,
                "Name": name,
                "ClientRequestToken": token,
                "Processors": [{
                    "Name": name,
                    "ExecutionOrder": 1,
                    "FallbackAction": "ABORT",
                    "Configuration": { "Lambda": {
                        "ResourceArn": PROCESSOR_LAMBDA,
                        "InvocationType": "ASYNC",
                    } },
                }],
            })),
        )
        .await;
    assert_eq!(
        reply.status, 201,
        "seeding the channel flow {name:?}: CreateChannelFlow must answer 201, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["ChannelFlowArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "seeding {name:?}: expected a ChannelFlowArn, got {:?}",
                reply.body
            )
        })
        .to_string()
}

/// Seed one app instance with enough of every resource for each listing to have more rows
/// than the largest page below, and answer the eleven listings that page them.
async fn seed(emulator: &Emulator) -> Vec<Listing> {
    // The hub channel, whose own sub-resources the channel-scoped listings page.
    let hub = channel(
        emulator,
        "paged-hub",
        "paged-hub-token",
        "RESTRICTED",
        "PUBLIC",
        None,
    )
    .await;
    // The channels the app-instance-scoped listings page, and that the first channel flow
    // is associated with.
    let mut associated: Vec<String> = Vec::new();
    for index in 0..SEEDED_ROWS {
        associated.push(
            channel(
                emulator,
                &format!("paged-{index}"),
                &format!("paged-token-{index}"),
                "RESTRICTED",
                "PUBLIC",
                None,
            )
            .await,
        );
    }

    // The hub's members, moderators and bans, on DISTINCT identities so a ban never names a
    // member. The creator is already the channel's first member and first moderator, so
    // three of each beside it make four rows.
    for index in 0..SEEDED_ROWS - 1 {
        let added = add_member(emulator, CREATOR, &hub, &member(index)).await;
        assert_eq!(
            added.status, 201,
            "seeding member {index}: CreateChannelMembership must answer 201, got {} {:?}",
            added.status, added.body
        );
    }
    for index in SEEDED_ROWS..2 * SEEDED_ROWS - 1 {
        let promoted = emulator
            .call(
                CREATOR,
                "POST",
                &format!("/channels/{}/moderators", encode(&hub)),
                Some(&json!({ "ChannelModeratorArn": member(index) })),
            )
            .await;
        assert_eq!(
            promoted.status, 201,
            "seeding moderator {index}: CreateChannelModerator must answer 201, got {} {:?}",
            promoted.status, promoted.body
        );
    }
    for index in 2 * SEEDED_ROWS..3 * SEEDED_ROWS {
        let banned = emulator
            .call(
                CREATOR,
                "POST",
                &format!("/channels/{}/bans", encode(&hub)),
                Some(&json!({ "MemberArn": member(index) })),
            )
            .await;
        assert_eq!(
            banned.status, 201,
            "seeding ban {index}: CreateChannelBan must answer 201, got {} {:?}",
            banned.status, banned.body
        );
    }
    // The hub carries no channel flow, so its messages are SENT rather than held in
    // processing, and the message listing pages all of them.
    for index in 0..SEEDED_ROWS {
        let sent = emulator
            .call(
                CREATOR,
                "POST",
                &format!("/channels/{}/messages", encode(&hub)),
                Some(&json!({
                    "Content": format!("message {index}"),
                    "Type": "STANDARD",
                    "Persistence": "PERSISTENT",
                    "ClientRequestToken": format!("paged-message-{index}"),
                })),
            )
            .await;
        assert_eq!(
            sent.status, 201,
            "seeding message {index}: SendChannelMessage must answer 201, got {} {:?}",
            sent.status, sent.body
        );
    }

    // The app instance's channel flows, the first of which every channel beside the hub is
    // associated with.
    let mut flows: Vec<String> = Vec::new();
    for index in 0..SEEDED_ROWS {
        let name = format!("flow-{index}");
        flows.push(channel_flow(emulator, &name, &format!("flow-token-{index}")).await);
    }
    for channel_arn in &associated {
        let associated = emulator
            .call(
                CREATOR,
                "PUT",
                &format!("/channels/{}/channel-flow", encode(channel_arn)),
                Some(&json!({ "ChannelFlowArn": flows[0] })),
            )
            .await;
        assert_eq!(
            associated.status, 200,
            "seeding the association of {channel_arn}: AssociateChannelFlow must answer 200, got \
             {} {:?}",
            associated.status, associated.body
        );
    }

    // An ELASTIC channel whose members fill four sub-channels: two members per sub-channel
    // is the target its configuration sets.
    let elastic = channel(
        emulator,
        "paged-elastic",
        "paged-elastic-token",
        "RESTRICTED",
        "PUBLIC",
        Some(configuration(SEEDED_ROWS, 2)),
    )
    .await;
    for index in 3 * SEEDED_ROWS..5 * SEEDED_ROWS {
        let added = add_member(emulator, CREATOR, &elastic, &member(index)).await;
        assert_eq!(
            added.status, 201,
            "seeding elastic member {index}: CreateChannelMembership must answer 201, got {} {:?}",
            added.status, added.body
        );
    }

    vec![
        Listing {
            label: "ListChannels",
            method: "GET",
            path: "/channels".to_string(),
            fixed: vec![
                ("app-instance-arn", APP_INSTANCE.to_string()),
                ("privacy", "PUBLIC".to_string()),
            ],
            body: None,
            rows: "Channels",
            identity: &["ChannelArn"],
        },
        Listing {
            label: "SearchChannels",
            method: "POST",
            path: "/channels".to_string(),
            fixed: vec![("operation", "search".to_string())],
            body: Some(json!({ "Fields": [
                { "Key": "MEMBERS", "Values": [CREATOR], "Operator": "INCLUDES" },
            ] })),
            rows: "Channels",
            identity: &["ChannelArn"],
        },
        Listing {
            label: "ListChannelsModeratedByAppInstanceUser",
            method: "GET",
            path: "/channels".to_string(),
            fixed: vec![
                ("scope", "app-instance-user-moderated-channels".to_string()),
                ("app-instance-user-arn", CREATOR.to_string()),
            ],
            body: None,
            rows: "Channels",
            identity: &["ChannelSummary", "ChannelArn"],
        },
        Listing {
            label: "ListChannelMembershipsForAppInstanceUser",
            method: "GET",
            path: "/channels".to_string(),
            fixed: vec![
                ("scope", "app-instance-user-memberships".to_string()),
                ("app-instance-user-arn", CREATOR.to_string()),
            ],
            body: None,
            rows: "ChannelMemberships",
            identity: &["ChannelSummary", "ChannelArn"],
        },
        Listing {
            label: "ListChannelsAssociatedWithChannelFlow",
            method: "GET",
            path: "/channels".to_string(),
            fixed: vec![
                ("scope", "channel-flow-associations".to_string()),
                ("channel-flow-arn", flows[0].clone()),
            ],
            body: None,
            rows: "Channels",
            identity: &["ChannelArn"],
        },
        Listing {
            label: "ListChannelFlows",
            method: "GET",
            path: "/channel-flows".to_string(),
            fixed: vec![("app-instance-arn", APP_INSTANCE.to_string())],
            body: None,
            rows: "ChannelFlows",
            identity: &["ChannelFlowArn"],
        },
        Listing {
            label: "ListChannelMemberships",
            method: "GET",
            path: format!("/channels/{}/memberships", encode(&hub)),
            fixed: Vec::new(),
            body: None,
            rows: "ChannelMemberships",
            identity: &["Member", "Arn"],
        },
        Listing {
            label: "ListChannelModerators",
            method: "GET",
            path: format!("/channels/{}/moderators", encode(&hub)),
            fixed: Vec::new(),
            body: None,
            rows: "ChannelModerators",
            identity: &["Moderator", "Arn"],
        },
        Listing {
            label: "ListChannelBans",
            method: "GET",
            path: format!("/channels/{}/bans", encode(&hub)),
            fixed: Vec::new(),
            body: None,
            rows: "ChannelBans",
            identity: &["Member", "Arn"],
        },
        Listing {
            label: "ListChannelMessages",
            method: "GET",
            path: format!("/channels/{}/messages", encode(&hub)),
            fixed: Vec::new(),
            body: None,
            rows: "ChannelMessages",
            identity: &["MessageId"],
        },
        Listing {
            label: "ListSubChannels",
            method: "GET",
            path: format!("/channels/{}/subchannels", encode(&elastic)),
            fixed: Vec::new(),
            body: None,
            rows: "SubChannels",
            identity: &["SubChannelId"],
        },
    ]
}

#[tokio::test]
async fn every_paginated_listing_walks_its_whole_view_once_under_its_own_tokens() {
    let emulator = Emulator::new();
    let listings = seed(&emulator).await;

    for listing in &listings {
        // The view as the listing itself reports it unpaged: what every paged walk below is
        // compared with, so no expected row is written down here.
        let whole = rows_of(
            listing,
            &ask(&emulator, listing, &[]).await,
            &format!("{}, unpaged", listing.label),
        );
        assert!(
            whole.len() >= SEEDED_ROWS,
            "case {}: the seed must leave at least {SEEDED_ROWS} rows to page, got {whole:?}",
            listing.label
        );

        for page_size in [1_usize, 2, 3] {
            let case = format!("{} at max-results={page_size}", listing.label);
            let mut walked: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            let mut reached_the_end = false;
            // A page carries at least one row, so a walk of this view can never need more
            // pages than the view has rows: one more request than that would mean a token
            // resumed where it should not have.
            for _ in 0..=whole.len() {
                let mut extra: Vec<(&'static str, String)> =
                    vec![("max-results", page_size.to_string())];
                if let Some(token) = &token {
                    extra.push(("next-token", token.clone()));
                }
                let reply = ask(&emulator, listing, &extra).await;
                let page = rows_of(listing, &reply, &case);
                assert!(
                    page.len() <= page_size,
                    "case {case}: a page must hold at most {page_size} rows, got {page:?}"
                );
                walked.extend(page);
                match reply.body["NextToken"].as_str() {
                    Some(next) => {
                        assert!(
                            walked.len() < whole.len(),
                            "case {case}: a NextToken must come back only while rows remain, got \
                             {walked:?} of {whole:?}"
                        );
                        token = Some(next.to_string());
                    }
                    None => {
                        reached_the_end = true;
                        break;
                    }
                }
            }
            assert!(
                reached_the_end,
                "case {case}: the walk must reach a page carrying no NextToken, got {walked:?}"
            );
            assert_eq!(
                walked, whole,
                "case {case}: walking the pages must report the whole view exactly once, in the \
                 view's own order"
            );
        }
    }
}

/// One row of the replayed-token table: a token a listing issues for ONE of its views,
/// presented to ANOTHER view of the same listing.
struct ReplayCase {
    label: &'static str,
    /// The listing the token is issued by, and the view-selecting parameters it is issued
    /// under.
    issuing: &'static str,
    issuing_view: Vec<(&'static str, String)>,
    /// The listing the token is presented to, and the view-selecting parameters that request
    /// asks for.
    presented: &'static str,
    presented_view: Vec<(&'static str, String)>,
    /// Whether the row the token names sits in the presented view too — true for the rows
    /// where the two views hold the same row at different positions, which is what makes
    /// resuming on it repeat and skip rows, and false where the other view selects rows of
    /// its own.
    cursor_in_presented_view: bool,
    /// The operation the refusal has to name: the one the token was PRESENTED to.
    operation: &'static str,
}

/// The sentence a `NextToken` presented to a view other than the one it was issued for is
/// refused with, as AWS words it: the fixed pagination-token prefix, the operation the token
/// was presented to, and the reason — the request's view-selecting parameters are not the
/// ones the token was issued under. No ARN, identity, filter or token value appears in it.
fn filters_changed(operation: &str) -> String {
    format!("Pagination token exception in operation '{operation}': filter parameters changed in the request")
}

/// The `message` a refusal carries under either spelling: a modelled error shape of this
/// service names the member `Message`, the framework-level pagination refusal names it
/// `message`.
fn refusal_message(reply: &Reply) -> &str {
    reply
        .body
        .get("Message")
        .or_else(|| reply.body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// The listing of `listings` the case names.
fn listing_of<'a>(listings: &'a [Listing], label: &str) -> &'a Listing {
    listings
        .iter()
        .find(|listing| listing.label == label)
        .unwrap_or_else(|| panic!("case {label}: the seed must carry this listing"))
}

/// RULE: a continuation token resumes only the view it was ISSUED for, so one presented to a
/// request whose view-selecting parameters are not the ones it was issued under is refused
/// with HTTP 400 `ValidationException` and the message
/// `Pagination token exception in operation '<OperationName>': filter parameters changed in
/// the request`, naming the operation the token was presented to and nothing else of the
/// request.
///
/// The rows span the ways two views of one listing differ and the operations that page them:
/// the same rows in the other order (both directions), the same order under a filter the
/// other request does not ask for, another value of a filter that selects rows of its own,
/// and the same kind of rows in another resource's collection.
#[tokio::test]
async fn a_next_token_replayed_against_another_view_of_the_same_listing_is_refused() {
    let emulator = Emulator::new();
    let mut listings = seed(&emulator).await;

    // A SECOND channel banning the hub's banned members and one more, so the same member ARN
    // sits at a different position in each channel's ordered bans: the case where the two
    // views are two collections of the same KIND of row rather than two shapes of one
    // collection.
    let twin = channel(
        &emulator,
        "paged-twin",
        "paged-twin-token",
        "RESTRICTED",
        "PUBLIC",
        None,
    )
    .await;
    for index in (2 * SEEDED_ROWS - 1)..3 * SEEDED_ROWS {
        let banned = emulator
            .call(
                CREATOR,
                "POST",
                &format!("/channels/{}/bans", encode(&twin)),
                Some(&json!({ "MemberArn": member(index) })),
            )
            .await;
        assert_eq!(
            banned.status, 201,
            "seeding the twin channel's ban {index}: CreateChannelBan must answer 201, got {} {:?}",
            banned.status, banned.body
        );
    }
    listings.push(Listing {
        label: "ListChannelBans (twin channel)",
        method: "GET",
        path: format!("/channels/{}/bans", encode(&twin)),
        fixed: Vec::new(),
        body: None,
        rows: "ChannelBans",
        identity: &["Member", "Arn"],
    });

    // The same `ListChannelMemberships` route over ANOTHER channel's membership set.
    listings.push(Listing {
        label: "ListChannelMemberships (twin channel)",
        method: "GET",
        path: format!("/channels/{}/memberships", encode(&twin)),
        fixed: Vec::new(),
        body: None,
        rows: "ChannelMemberships",
        identity: &["Member", "Arn"],
    });

    // A SECOND elastic channel, so the sub-channel listing has another resource's collection
    // to present a token to.
    let twin_elastic = channel(
        &emulator,
        "paged-twin-elastic",
        "paged-twin-elastic-token",
        "RESTRICTED",
        "PUBLIC",
        Some(configuration(SEEDED_ROWS, 2)),
    )
    .await;
    listings.push(Listing {
        label: "ListSubChannels (twin elastic)",
        method: "GET",
        path: format!("/channels/{}/subchannels", encode(&twin_elastic)),
        fixed: Vec::new(),
        body: None,
        rows: "SubChannels",
        identity: &["SubChannelId"],
    });

    // The ways two views of ONE listing differ: the same rows in the other order (both
    // directions), the same order under a filter the other request does not ask for, another
    // value of a filter that selects rows of its own, and the same kind of rows in another
    // resource's collection — against four of the operations that page them, so a refusal
    // naming one operation cannot pass for another.
    let cases = [
        ReplayCase {
            label: "an ascending message token presented to the descending view",
            issuing: "ListChannelMessages",
            issuing_view: vec![("sort-order", "ASCENDING".to_string())],
            presented: "ListChannelMessages",
            presented_view: vec![("sort-order", "DESCENDING".to_string())],
            cursor_in_presented_view: true,
            operation: "ListChannelMessages",
        },
        ReplayCase {
            label: "a descending message token presented to the ascending view",
            issuing: "ListChannelMessages",
            issuing_view: vec![("sort-order", "DESCENDING".to_string())],
            presented: "ListChannelMessages",
            presented_view: vec![("sort-order", "ASCENDING".to_string())],
            cursor_in_presented_view: true,
            operation: "ListChannelMessages",
        },
        ReplayCase {
            label: "a message token presented to the same order under a timestamp bound",
            issuing: "ListChannelMessages",
            issuing_view: vec![("sort-order", "ASCENDING".to_string())],
            presented: "ListChannelMessages",
            presented_view: vec![
                ("sort-order", "ASCENDING".to_string()),
                ("not-before", "1970-01-01T00:00:00Z".to_string()),
            ],
            cursor_in_presented_view: true,
            operation: "ListChannelMessages",
        },
        ReplayCase {
            label: "a ban token presented to another channel's bans",
            issuing: "ListChannelBans (twin channel)",
            issuing_view: Vec::new(),
            presented: "ListChannelBans",
            presented_view: Vec::new(),
            cursor_in_presented_view: true,
            operation: "ListChannelBans",
        },
        ReplayCase {
            label: "a membership token presented to another channel's memberships",
            issuing: "ListChannelMemberships",
            issuing_view: Vec::new(),
            presented: "ListChannelMemberships (twin channel)",
            presented_view: Vec::new(),
            cursor_in_presented_view: false,
            operation: "ListChannelMemberships",
        },
        ReplayCase {
            label: "a sub-channel token presented to another elastic channel's sub-channels",
            issuing: "ListSubChannels",
            issuing_view: Vec::new(),
            presented: "ListSubChannels (twin elastic)",
            presented_view: Vec::new(),
            cursor_in_presented_view: false,
            operation: "ListSubChannels",
        },
    ];

    for case in &cases {
        let issuing = listing_of(&listings, case.issuing);
        let presented = listing_of(&listings, case.presented);

        // The first page of two rows of the view the token is issued for, whose token names
        // the SECOND of them.
        let mut asked = case.issuing_view.clone();
        asked.push(("max-results", "2".to_string()));
        let first = ask(&emulator, issuing, &asked).await;
        let page = rows_of(issuing, &first, case.label);
        let cursor = page
            .last()
            .unwrap_or_else(|| panic!("case {}: the first page must carry rows", case.label))
            .clone();
        let token = first.body["NextToken"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {}: a partial view must hand out a NextToken, got {:?}",
                    case.label, first.body
                )
            })
            .to_string();

        // Where the two views hold the same row, it is in the OTHER view too, so nothing but
        // the view the token was issued for can be what refuses it below.
        if case.cursor_in_presented_view {
            let other = rows_of(
                presented,
                &ask(&emulator, presented, &case.presented_view).await,
                case.label,
            );
            assert!(
                other.contains(&cursor),
                "case {}: the row {cursor} the token names must be in the other view too, got \
                 {other:?}",
                case.label
            );
        }

        let mut replayed = case.presented_view.clone();
        replayed.push(("max-results", "2".to_string()));
        replayed.push(("next-token", token.clone()));
        let resumed = ask(&emulator, presented, &replayed).await;
        let expected = filters_changed(case.operation);
        assert_eq!(
            (
                resumed.status,
                resumed.error_code(),
                refusal_message(&resumed)
            ),
            (400, "ValidationException", expected.as_str()),
            "case {}: expected HTTP 400 ValidationException {expected:?}, got {} {:?}",
            case.label,
            resumed.status,
            resumed.body
        );

        // The token still resumes the view it WAS issued for: the refusal above is about the
        // request's own view, and nothing about the token was consumed by it.
        let mut resuming = case.issuing_view.clone();
        resuming.push(("max-results", "2".to_string()));
        resuming.push(("next-token", token));
        let own = ask(&emulator, issuing, &resuming).await;
        let rows = rows_of(issuing, &own, case.label);
        assert!(
            !rows.contains(&cursor),
            "case {}: the issuing view must still resume after {cursor}, got {rows:?}",
            case.label
        );
    }
}

#[tokio::test]
async fn a_search_token_resumes_only_the_field_set_it_was_issued_for() {
    let emulator = Emulator::new();
    // Three channels the creator belongs to, so a search of its own memberships holds more
    // rows than one page.
    for index in 0..3_usize {
        channel(
            &emulator,
            &format!("searched-{index}"),
            &format!("searched-token-{index}"),
            "RESTRICTED",
            "PUBLIC",
            None,
        )
        .await;
    }

    // The listing, asked for with one set of `Fields` — the only member of this request that
    // shapes the view beside the caller's own scope. The model admits one field per
    // `SearchFieldKey` (`MEMBERS`) and both `SearchFieldOperator` values, so what one request
    // can ask for and another cannot is the OPERATOR and the values it compares.
    let searching = |operator: &str| Listing {
        label: "SearchChannels",
        method: "POST",
        path: "/channels".to_string(),
        fixed: vec![("operation", "search".to_string())],
        body: Some(json!({ "Fields": [
            { "Key": "MEMBERS", "Values": [CREATOR], "Operator": operator },
        ] })),
        rows: "Channels",
        identity: &["ChannelArn"],
    };
    let including = searching("INCLUDES");
    let equalling = searching("EQUALS");

    // The whole view those fields select, as the search itself reports it unpaged.
    let whole = rows_of(
        &including,
        &ask(&emulator, &including, &[]).await,
        "the searched memberships, unpaged",
    );
    assert!(
        whole.len() >= 2,
        "the seed must leave at least two channels to page, got {whole:?}"
    );

    let asked = vec![("max-results", "1".to_string())];
    let first = ask(&emulator, &including, &asked).await;
    assert_eq!(
        rows_of(&including, &first, "the first page"),
        whole[..1].to_vec(),
        "the first page must be the view's first row"
    );
    let token = first.body["NextToken"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "a partial view must hand out a NextToken, got {:?}",
                first.body
            )
        })
        .to_string();

    // The same fields resume it, at the row after the one the token names.
    let mut resuming = asked.clone();
    resuming.push(("next-token", token));
    let resumed = ask(&emulator, &including, &resuming).await;
    assert_eq!(
        rows_of(&including, &resumed, "the same fields"),
        whole[1..2].to_vec(),
        "case the same fields: the token must resume the view at its next row, got {:?}",
        resumed.body
    );

    // A field set that searches on another OPERATOR is another view, and the token was not
    // issued under the filters this request asks for.
    let refused = ask(&emulator, &equalling, &resuming).await;
    let expected = filters_changed("SearchChannels");
    assert_eq!(
        (
            refused.status,
            refused.error_code(),
            refusal_message(&refused)
        ),
        (400, "ValidationException", expected.as_str()),
        "case another search operator: expected HTTP 400 ValidationException {expected:?}, got \
         {} {:?}",
        refused.status,
        refused.body
    );
}

#[tokio::test]
async fn each_sort_order_of_the_message_listing_pages_its_own_view_once() {
    let emulator = Emulator::new();
    let listings = seed(&emulator).await;
    let listing = listing_of(&listings, "ListChannelMessages");

    // The two orders the model declares for this listing, each view read unpaged first, so no
    // expected row is written down here.
    let mut whole: Vec<(&str, Vec<String>)> = Vec::new();
    for sort_order in ["ASCENDING", "DESCENDING"] {
        let view = rows_of(
            listing,
            &ask(
                &emulator,
                listing,
                &[("sort-order", sort_order.to_string())],
            )
            .await,
            &format!("{sort_order}, unpaged"),
        );
        assert_eq!(
            view.len(),
            SEEDED_ROWS,
            "case {sort_order}: the seed must leave {SEEDED_ROWS} messages to page, got {view:?}"
        );
        whole.push((sort_order, view));
    }
    assert_eq!(
        whole[1].1,
        whole[0]
            .1
            .iter()
            .rev()
            .cloned()
            .collect::<Vec<String>>(),
        "the descending view must be the ascending one reversed, got {:?} and {:?}",
        whole[0].1,
        whole[1].1
    );

    for (sort_order, view) in &whole {
        for page_size in [1_usize, 2, 3] {
            let case = format!("{sort_order} at max-results={page_size}");
            let mut walked: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            // A page carries at least one row, so a walk of this view can never need more
            // pages than the view has rows.
            for _ in 0..=view.len() {
                let mut asked = vec![
                    ("sort-order", sort_order.to_string()),
                    ("max-results", page_size.to_string()),
                ];
                if let Some(token) = &token {
                    asked.push(("next-token", token.clone()));
                }
                let reply = ask(&emulator, listing, &asked).await;
                walked.extend(rows_of(listing, &reply, &case));
                match reply.body["NextToken"].as_str() {
                    Some(next) => token = Some(next.to_string()),
                    None => break,
                }
            }
            assert_eq!(
                &walked, view,
                "case {case}: walking the pages must report this order's whole view exactly \
                 once, in its own order"
            );
        }
    }
}

#[tokio::test]
async fn a_next_token_whose_row_left_the_view_is_refused_on_the_view() {
    let emulator = Emulator::new();
    let listings = seed(&emulator).await;

    // (the listing, how the row the token names leaves the view, the noun the refusal calls
    // a row) — one listing per KIND of row that can leave a view: a membership, a moderator
    // and a ban deleted from the channel, and a channel that no longer carries the flow its
    // association listing pages.
    let cases: [(&str, &str, &str); 4] = [
        ("ListChannelMemberships", "memberships", "membership"),
        ("ListChannelModerators", "moderators", "moderator"),
        ("ListChannelBans", "bans", "ban"),
        (
            "ListChannelsAssociatedWithChannelFlow",
            "channel-flow",
            "channel",
        ),
    ];
    for (label, collection, noun) in cases {
        let listing = listings
            .iter()
            .find(|listing| listing.label == label)
            .unwrap_or_else(|| panic!("case {label}: the seed must carry this listing"));

        // The first page of two rows, whose token names the SECOND of them.
        let extra = vec![("max-results", "2".to_string())];
        let first = ask(&emulator, listing, &extra).await;
        let page = rows_of(listing, &first, label);
        let cursor = page
            .last()
            .unwrap_or_else(|| panic!("case {label}: the first page must carry rows"))
            .clone();
        let token = first.body["NextToken"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {label}: a partial listing must hand out a NextToken, got {:?}",
                    first.body
                )
            })
            .to_string();

        // The row the token names leaves the view: a sub-resource is deleted from its
        // channel, and the channel of an association listing is disassociated from the flow.
        let removed = if collection == "channel-flow" {
            emulator
                .call(
                    CREATOR,
                    "DELETE",
                    &format!(
                        "/channels/{}/channel-flow/{}",
                        encode(&cursor),
                        encode(&listing.fixed[1].1)
                    ),
                    None,
                )
                .await
        } else {
            emulator
                .call(
                    CREATOR,
                    "DELETE",
                    &format!("{}/{}", listing.path, encode(&cursor)),
                    None,
                )
                .await
        };
        assert!(
            (200..300).contains(&removed.status),
            "case {label}: removing {cursor} from the view must succeed, got {} {:?}",
            removed.status,
            removed.body
        );
        assert!(
            !rows_of(
                listing,
                &ask(&emulator, listing, &[]).await,
                &format!("{label}, after the removal"),
            )
            .contains(&cursor),
            "case {label}: {cursor} must have left the view"
        );

        // The token still decodes — this store sealed it — but it names a position this view
        // no longer has, so it resumes nothing.
        let resumed = ask(
            &emulator,
            listing,
            &[("max-results", "2".to_string()), ("next-token", token)],
        )
        .await;
        let expected =
            format!("NextToken does not resume this view: the {noun} it names is no longer in it");
        assert_eq!(
            (
                resumed.status,
                resumed.error_code(),
                resumed.error_message()
            ),
            (400, "BadRequestException", expected.as_str()),
            "case {label}: expected HTTP 400 BadRequestException {expected:?}, got {} {:?}",
            resumed.status,
            resumed.body
        );
    }
}
