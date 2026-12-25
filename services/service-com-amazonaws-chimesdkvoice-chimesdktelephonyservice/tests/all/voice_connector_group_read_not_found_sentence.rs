// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the SENTENCES `GetVoiceConnectorGroup` states when the group id
//! in its URI label resolves to no stored group.
//!
//! The rule pinned here: the read refuses every such id 404 `NotFoundException` with `Code`
//! `NotFound`, and its `Message` reports WHICH miss it was — an id this account HELD a group
//! under until a delete removed it is reported with the id labelled `Id` and a colon
//! (`Could not find VoiceConnectorGroup for Id: '<VoiceConnectorGroupId>'`), and an id no
//! create of this account ever minted a group under is reported with the id named by the words
//! the input member's own documentation uses for it, lower-cased and with no colon
//! (`Could not find VoiceConnectorGroup for voice connector group id
//! '<VoiceConnectorGroupId>'`). Both sentences quote the id and carry it from the request's URI
//! label as their ONLY variable part. Which of the two a read states is settled by the store's
//! record of the id and by nothing else: not by the id's form, not by the request, and not by
//! what the group once routed to — so every id of one class is reported alike, and reading one
//! twice states the same sentence both times.
//!
//! The rows differ along what the rule generalises over: the id's FORM (the two lengths this
//! emulator mints, the UUID form, a dashed word, a digits-only id and the shortest id
//! `NonEmptyString`/`\S` admits —
//! `smithy_query(query="operation", operation="GetVoiceConnectorGroup")`), and the HISTORY of
//! the id (never minted; minted and deleted straight away; minted with one member, refused a
//! delete, emptied and then deleted; minted with the per-group maximum of members and then
//! emptied and deleted; an id whose former member connector was itself deleted afterwards; and
//! an id whose group had its ROUTING rewritten by updates — priorities replaced at either bound
//! the service enforces, members cut back, connectors swapped for ones it never held — before it
//! was emptied and deleted). One row of each class carries the SAME 21-character form, so the
//! two sentences cannot be told apart by the shape of the id.
//!
//! The harness is the sibling suite's (`crate::voice_connector_lifecycle`): one shared engine,
//! the service, and the router dispatching signed restJson1 requests to it, so routing,
//! deserialization, the modelled constraints, the handler and the response envelope are all
//! exercised.

use serde_json::json;
use smithy_server_runtime::multi_service_router::MultiServiceRouter;

use crate::voice_connector_group_deletion::{create_group, seed_connectors};
use crate::voice_connector_group_item_priority::items;
use crate::voice_connector_lifecycle::{call, emulator};

/// The class the read is refused under (`smithy_query(query="operation",
/// operation="GetVoiceConnectorGroup")` lists `NotFoundException`, `@httpError 404`).
const NOT_FOUND_CLASS: &str = "NotFoundException";

/// The `Code` it carries: the `NotFound` value of the model's `ErrorCode` enum
/// (`smithy_query(query="shape", shape="ErrorCode")`).
const NOT_FOUND_CODE: &str = "NotFound";

/// The fixed text the read states for an id this account NEVER held a group under, up to the
/// opening quote.
const NEVER_HELD_PREFIX: &str = "Could not find VoiceConnectorGroup for voice connector group id '";

/// The fixed text the read states for an id a group HELD until a delete removed it, up to the
/// opening quote.
const DELETED_PREFIX: &str = "Could not find VoiceConnectorGroup for Id: '";

/// What closes either sentence after the id.
const MESSAGE_SUFFIX: &str = "'";

/// Which of the two misses a row drives, and so which sentence it expects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Absence {
    /// No create of this account ever minted a group under the id.
    NeverHeld,
    /// A group existed under the id and a delete removed it.
    Deleted,
}

impl Absence {
    /// The fixed text the read states for this miss, up to the opening quote.
    fn prefix(self) -> &'static str {
        match self {
            Absence::NeverHeld => NEVER_HELD_PREFIX,
            Absence::Deleted => DELETED_PREFIX,
        }
    }
}

/// The sentence a read of `voice_connector_group_id` is refused with for this miss.
fn expected_message(voice_connector_group_id: &str, absence: Absence) -> String {
    format!(
        "{}{voice_connector_group_id}{MESSAGE_SUFFIX}",
        absence.prefix()
    )
}

/// Read `id` and assert the whole refusal: the status, the class, the `x-amzn-errortype`
/// header, the `Code`, the sentence worded for `absence`, and that the only thing between that
/// sentence's fixed halves is the requested id. Hands the sentence back so a case can compare
/// two of them.
async fn assert_read_is_refused(
    router: &MultiServiceRouter,
    case: &str,
    id: &str,
    absence: Absence,
) -> String {
    let path = format!("/voice-connector-groups/{id}");
    let reply = call(router, "GET", &path, None).await;
    assert_eq!(
        reply.status,
        404,
        "case {case:?}: expected HTTP 404, got {} with body {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    let class = reply.error_code(case);
    assert_eq!(
        class, NOT_FOUND_CLASS,
        "case {case:?}: expected the {NOT_FOUND_CLASS} class, got {class:?}"
    );
    assert_eq!(
        reply.error_type.as_deref(),
        Some(NOT_FOUND_CLASS),
        "case {case:?}: expected x-amzn-errortype {NOT_FOUND_CLASS}, got {:?}",
        reply.error_type
    );
    let body = reply.json(case);
    assert_eq!(
        body["Code"],
        json!(NOT_FOUND_CODE),
        "case {case:?}: expected the {NOT_FOUND_CODE} code, got {body}"
    );
    let message = body["Message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a Message member, got {body}"))
        .to_string();
    let expected = expected_message(id, absence);
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
    let slot = message
        .strip_prefix(absence.prefix())
        .and_then(|rest| rest.strip_suffix(MESSAGE_SUFFIX));
    assert_eq!(
        slot,
        Some(id),
        "case {case:?}: expected the sentence's only variable part to be the requested id \
         {id:?}, got {slot:?} in {message:?}"
    );
    message
}

/// Id forms a group id can take that no group in a fresh store ever held, as `(case, id)`. The
/// member is `NonEmptyString` with pattern `\S`
/// (`smithy_query(query="operation", operation="GetVoiceConnectorGroup")`), so any non-blank
/// string is well formed.
const NEVER_MINTED_IDS: [(&str, &str); 6] = [
    ("the 21-character minted form", "mn4p6r8t0v2x4z6b8d0f2"),
    ("the 22-character minted form", "mn4p6r8t0v2x4z6b8d0f2h"),
    ("the uuid form", "9a8b7c6d-5e4f-3a2b-1c0d-9e8f7a6b5c4d"),
    ("a dashed word", "no-group-answers-to-this"),
    ("a digits-only id", "908070605040302010908"),
    ("the shortest id the pattern admits", "q"),
];

/// One way a group id stops resolving: the routing the group is created with, an optional
/// routing an update REPLACES that by, whether the replacement routes to connectors the group
/// never held, and whether the connectors it routed to are deleted after the group is.
#[derive(Debug, Clone, Copy)]
struct History {
    /// What the row is called in an assertion.
    case: &'static str,
    /// The priority each member the group is CREATED with carries, one per member; empty for a
    /// group that routes nowhere. A group's routing admits priorities from 1 to the documented
    /// per-group item ceiling of 3 (`smithy_query(query="shape", shape="VoiceConnectorItem")`,
    /// pinned by `crate::voice_connector_group_item_priority`), and at most that many members.
    created: &'static [i64],
    /// The routing an update REPLACES the created one by before the group is emptied, if any.
    replaced: Option<&'static [i64]>,
    /// Whether that replacement routes to connectors the group never held.
    other_connectors: bool,
    /// Whether the connectors the group routed to are deleted after the group is.
    drop_connectors: bool,
}

/// Mint a group, bring it to the state `history` describes and delete it; hands back the id the
/// emulator minted for it, which by then names no stored group.
///
/// The histories mirror the ways a group id stops resolving: a group that never routed
/// anywhere and is deleted at once, a group whose delete is first REFUSED because it still
/// routes to a connector and is accepted once an update has emptied it, a group whose routing an
/// update REWROTE before that, and one whose former member connectors are deleted after the
/// group is.
async fn absent_after(router: &MultiServiceRouter, history: History) -> String {
    let case = history.case;
    let held = history.created.len();
    let replacement = history.replaced.unwrap_or(&[]);
    let connectors = seed_connectors(router, held + replacement.len()).await;
    let (id, _) = create_group(
        router,
        case,
        json!({
            "Name": "read-miss",
            "VoiceConnectorItems": items(&connectors[..held], history.created),
        }),
    )
    .await;
    let path = format!("/voice-connector-groups/{id}");

    if held > 0 {
        // A group that still routes to a connector is refused the delete, and survives it.
        let refused = call(router, "DELETE", &path, None).await;
        assert_eq!(
            refused.status,
            400,
            "case {case:?}: expected the delete of a group with {held} member(s) to be \
             refused with HTTP 400, got {} with body {:?}",
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );
        let still_there = call(router, "GET", &path, None).await;
        assert_eq!(
            still_there.status,
            200,
            "case {case:?}: expected the refused delete to leave the group readable, got {}",
            still_there.status
        );
    }

    if let Some(replaced) = history.replaced {
        // An update REPLACES the routing wholesale — to other priorities, to fewer members, or
        // to connectors the group never held — and the id still resolves to the group.
        let source = if history.other_connectors {
            &connectors[held..]
        } else {
            &connectors[..held]
        };
        let requested = items(source, replaced);
        let rewritten = call(
            router,
            "PUT",
            &path,
            Some(json!({ "Name": "read-miss-rewritten", "VoiceConnectorItems": requested })),
        )
        .await;
        assert_eq!(
            rewritten.status,
            202,
            "case {case:?}: expected the replacing update to answer HTTP 202, got {} with body \
             {:?}",
            rewritten.status,
            String::from_utf8_lossy(&rewritten.body)
        );
        let reported = rewritten.json(case)["VoiceConnectorGroup"]["VoiceConnectorItems"].clone();
        let requested = items(source, replaced);
        assert_eq!(
            reported, requested,
            "case {case:?}: expected the update to report the routing it stated {requested}, got \
             {reported}"
        );
        let still_there = call(router, "GET", &path, None).await;
        assert_eq!(
            still_there.status,
            200,
            "case {case:?}: expected the rewritten group to stay readable, got {}",
            still_there.status
        );
    }

    if held > 0 || !replacement.is_empty() {
        let emptied = call(
            router,
            "PUT",
            &path,
            Some(json!({ "Name": "read-miss-emptied", "VoiceConnectorItems": [] })),
        )
        .await;
        assert_eq!(
            emptied.status,
            202,
            "case {case:?}: expected the emptying update to answer HTTP 202, got {} with body \
             {:?}",
            emptied.status,
            String::from_utf8_lossy(&emptied.body)
        );
    }

    let deleted = call(router, "DELETE", &path, None).await;
    assert_eq!(
        deleted.status,
        204,
        "case {case:?}: expected the delete of the emptied group to answer HTTP 204, got {} \
         with body {:?}",
        deleted.status,
        String::from_utf8_lossy(&deleted.body)
    );

    if history.drop_connectors {
        for connector in &connectors {
            let path = format!("/voice-connectors/{connector}");
            let gone = call(router, "DELETE", &path, None).await;
            assert_eq!(
                gone.status,
                204,
                "case {case:?}: expected the former member connector {connector:?} to delete, \
                 got {}",
                gone.status
            );
        }
    }

    id
}

/// The histories after which a group id names nothing again. The per-group maximum is 3
/// (`DeleteVoiceConnectorGroup`'s documented limit, pinned by
/// `crate::voice_connector_group_deletion`).
const DELETED_HISTORIES: [History; 4] = [
    History {
        case: "minted and deleted with no members",
        created: &[],
        replaced: None,
        other_connectors: false,
        drop_connectors: false,
    },
    History {
        case: "minted with one member, emptied, deleted",
        created: &[1],
        replaced: None,
        other_connectors: false,
        drop_connectors: false,
    },
    History {
        case: "minted with the per-group maximum, emptied, deleted",
        created: &[1, 2, 3],
        replaced: None,
        other_connectors: false,
        drop_connectors: false,
    },
    History {
        case: "minted with one member, deleted, then the member deleted",
        created: &[1],
        replaced: None,
        other_connectors: false,
        drop_connectors: true,
    },
];

/// The histories whose group had its ROUTING rewritten by an update before it was emptied and
/// deleted. They differ in how many members the group held and holds after the rewrite (one,
/// two, the per-group maximum, cut back), in the priorities those members carry (both bounds the
/// service enforces and one between them) and in whether the rewrite routes to the same
/// connectors or to ones the group never held.
const REWRITTEN_ROUTINGS: [History; 5] = [
    History {
        case: "one member, its priority raised from the floor to the ceiling",
        created: &[1],
        replaced: Some(&[3]),
        other_connectors: false,
        drop_connectors: false,
    },
    History {
        case: "two members, their priorities swapped",
        created: &[1, 2],
        replaced: Some(&[2, 1]),
        other_connectors: false,
        drop_connectors: false,
    },
    History {
        case: "the per-group maximum of members, cut back to one at the highest priority",
        created: &[3, 2, 1],
        replaced: Some(&[1]),
        other_connectors: false,
        drop_connectors: false,
    },
    History {
        case: "one member, replaced by a connector the group never held",
        created: &[2],
        replaced: Some(&[1]),
        other_connectors: true,
        drop_connectors: false,
    },
    History {
        case: "two members, replaced by other connectors at the ceiling and the floor",
        created: &[1, 2],
        replaced: Some(&[3, 1]),
        other_connectors: true,
        drop_connectors: true,
    },
];

/// Every id this account never held a group under is refused with the SAME sentence, whatever
/// the id's form, and the requested id is its only variable part.
#[tokio::test]
async fn an_id_no_group_was_ever_held_under_is_named_by_the_members_prose_words() {
    let router = emulator();

    for (case, id) in NEVER_MINTED_IDS {
        let case = format!("a never-held id: {case}");
        let message = assert_read_is_refused(&router, &case, id, Absence::NeverHeld).await;
        // A refused read writes nothing, so asking again states the same sentence — and in
        // particular does not make the id one the store remembers holding.
        let repeated = assert_read_is_refused(&router, &case, id, Absence::NeverHeld).await;
        assert_eq!(
            repeated, message,
            "case {case:?}: expected a second read to state {message:?}, got {repeated:?}"
        );
    }
}

/// Every id a group was HELD under and a delete removed is refused with the SAME sentence,
/// however the group came to be deleted, and the requested id is its only variable part.
#[tokio::test]
async fn an_id_a_delete_removed_is_labelled_id_however_the_group_was_deleted() {
    let router = emulator();

    for history in DELETED_HISTORIES {
        let case = format!("an id the emulator minted: {}", history.case);
        let id = absent_after(&router, history).await;
        let message = assert_read_is_refused(&router, &case, &id, Absence::Deleted).await;
        let repeated = assert_read_is_refused(&router, &case, &id, Absence::Deleted).await;
        assert_eq!(
            repeated, message,
            "case {case:?}: expected a second read to state {message:?}, got {repeated:?}"
        );
    }
}

/// Which sentence a read states follows the STORE's record of the id, not the id's form: a
/// 21-character id the emulator minted and a delete removed is labelled `Id:`, while a
/// hand-written id of the very same form, which no create ever minted, is named by the
/// member's prose words.
#[tokio::test]
async fn the_sentence_follows_the_stores_record_of_the_id_and_not_its_form() {
    let router = emulator();

    let deleted = absent_after(
        &router,
        History {
            case: "a minted group a delete removed",
            created: &[1],
            replaced: None,
            other_connectors: false,
            drop_connectors: false,
        },
    )
    .await;
    let (never_held_case, never_held) = NEVER_MINTED_IDS
        .iter()
        .find(|(_, id)| id.len() == deleted.len())
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: expected a never-held row of the minted id's form ({} characters), \
                 got {NEVER_MINTED_IDS:?}",
                "one form, two histories",
                deleted.len()
            )
        });

    let deleted_message = assert_read_is_refused(
        &router,
        "a minted group a delete removed",
        &deleted,
        Absence::Deleted,
    )
    .await;
    let never_held_message = assert_read_is_refused(
        &router,
        &format!("a never-held id of {never_held_case}"),
        never_held,
        Absence::NeverHeld,
    )
    .await;
    assert_ne!(
        deleted_message.replace(&deleted, "<id>"),
        never_held_message.replace(never_held, "<id>"),
        "case {:?}: expected the two misses to be reported with different fixed text, got \
         {deleted_message:?} and {never_held_message:?}",
        "one form, two histories"
    );
}

/// Each sentence is a TEMPLATE with the id substituted and nothing else varying: two ids of the
/// same class, differing in form, in the name their group carried and in what it routed to, are
/// reported with sentences that differ ONLY where their ids do.
#[tokio::test]
async fn each_sentence_is_the_same_fixed_text_with_the_id_substituted() {
    let router = emulator();

    let plain = absent_after(
        &router,
        History {
            case: "a group that routed nowhere",
            created: &[],
            replaced: None,
            other_connectors: false,
            drop_connectors: false,
        },
    )
    .await;
    let populated = absent_after(
        &router,
        History {
            case: "a group that routed to two connectors",
            created: &[1, 2],
            replaced: None,
            other_connectors: false,
            drop_connectors: false,
        },
    )
    .await;

    let mut rows: Vec<(String, String, Absence)> = vec![
        (
            "a group that routed nowhere".to_string(),
            plain,
            Absence::Deleted,
        ),
        (
            "a group that routed to two connectors".to_string(),
            populated,
            Absence::Deleted,
        ),
    ];
    rows.extend(
        NEVER_MINTED_IDS
            .iter()
            .map(|(case, id)| (format!("a never-held id: {case}"), (*id).to_string(), Absence::NeverHeld)),
    );

    for (case, id, absence) in rows {
        let message = assert_read_is_refused(&router, &case, &id, absence).await;
        let normalised = message.replace(&id, "<id>");
        let template = expected_message("<id>", absence);
        assert_eq!(
            normalised, template,
            "case {case:?}: expected the fixed text {template:?} with the id substituted, got \
             {message:?}"
        );
    }
}

/// Neither of the read's sentences is a sibling's: the update and the delete word the same miss
/// each in their own way, for both classes of miss.
#[tokio::test]
async fn the_reads_sentences_are_none_of_the_sibling_operations() {
    let router = emulator();

    let deleted = absent_after(
        &router,
        History {
            case: "an id minted with one member and deleted",
            created: &[1],
            replaced: None,
            other_connectors: false,
            drop_connectors: false,
        },
    )
    .await;
    let mut rows: Vec<(String, String, Absence)> = NEVER_MINTED_IDS
        .iter()
        .map(|(case, id)| {
            (
                format!("a never-held id: {case}"),
                (*id).to_string(),
                Absence::NeverHeld,
            )
        })
        .collect();
    rows.push((
        "an id minted with one member, emptied and deleted".to_string(),
        deleted,
        Absence::Deleted,
    ));

    for (case, id, absence) in rows {
        let message = assert_read_is_refused(&router, &case, &id, absence).await;
        let path = format!("/voice-connector-groups/{id}");

        for (sibling, method, body) in [
            (
                "the group update",
                "PUT",
                Some(json!({ "Name": "read-sentence-probe", "VoiceConnectorItems": [] })),
            ),
            ("the group delete", "DELETE", None),
        ] {
            let sibling_case = format!("{case}, compared with {sibling}");
            let reply = call(&router, method, &path, body).await;
            assert_eq!(
                reply.status,
                404,
                "case {sibling_case:?}: expected HTTP 404, got {} with body {:?}",
                reply.status,
                String::from_utf8_lossy(&reply.body)
            );
            let other = reply.json(&sibling_case)["Message"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {sibling_case:?}: expected a Message member, got {}",
                        reply.json(&sibling_case)
                    )
                })
                .to_string();
            assert_ne!(
                other, message,
                "case {sibling_case:?}: expected {sibling} to word the miss its own way, got the \
                 read's sentence {other:?}"
            );
        }
    }
}

/// RULE: which sentence the read states for a group id that resolves to no stored group is
/// settled by the one fact that this account HELD a group under the id until an accepted delete
/// removed it, so the labelled sentence follows every such delete however the group's routing
/// was rewritten on the way there — priorities replaced at either bound the service enforces,
/// members cut back, or the connectors routed to swapped for ones the group never held — while
/// before that delete the very same id is still read 200.
#[tokio::test]
async fn the_labelled_sentence_follows_a_delete_however_the_routing_was_replaced() {
    for history in REWRITTEN_ROUTINGS {
        let router = emulator();
        let case = history.case;
        let id = absent_after(&router, history).await;
        let message = assert_read_is_refused(&router, case, &id, Absence::Deleted).await;
        let repeated = assert_read_is_refused(&router, case, &id, Absence::Deleted).await;
        assert_eq!(
            repeated, message,
            "case {case:?}: expected a second read to state {message:?}, got {repeated:?}"
        );
    }
}
