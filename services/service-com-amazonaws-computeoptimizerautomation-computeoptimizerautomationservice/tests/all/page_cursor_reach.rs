// SPDX-License-Identifier: CC0-1.0

//! Which cursors a paginated listing of this service REACHES, and the one it
//! refuses.
//!
//! The rule: a listing whose sequence is ordered by a key its items carry, or by
//! the positions the store gave them, mints a `nextToken` naming the ITEM its
//! page stopped after, and every such cursor is SERVED the suffix of the
//! sequence after that key — whatever became of the item itself, down to an
//! empty page and no `nextToken` once nothing sorts after it. What those
//! listings refuse is the other cursor: one naming no item at all, which can
//! only resume by a count off the front, and so is refused exactly when the
//! sequence ends before that count — a count no page of the listing ever stopped
//! that far into, and therefore a token it never issued. A listing that pages by
//! count alone mints exactly that cursor and is refused on the same boundary:
//! the count at the end of the sequence is reached and serves the empty
//! remainder, the one past it is not.
//!
//! The rows are every listing of this service that mints a token at a page of
//! one — eight whose cursor names an item and one whose cursor names a count,
//! which is the contrast the rule turns on. The two listings that report a
//! single aggregate row mint no token at any page size, so no cursor of their
//! own query exists to resume with; [`crate::page_token_refusals`] drives the
//! tokens they do refuse. What a walk reports while its sequence is written to
//! or shrinks under it is [`crate::page_walk_across_writes`] and
//! [`crate::page_walk_across_a_removal`]; this suite is about the cursors
//! themselves, at and past the end of what a sequence reaches.
//!
//! Every case drives the service the way a client does — an awsJson1_0 `POST /`
//! through the same [`MultiServiceRouter`] the emulator binary mounts.

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizerautomation_computeoptimizerautomationservice::state::{
    self, PageCursor,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::automation_rule_lifecycle::{call, call_ok, member};
use crate::page_token_refusals::{assert_token_refused, unissued_requirement};
use crate::shared_page_walk::{comparable_items, emulator_with_a_fixture, listings, WHOLE_LISTING};

/// What the cursor in a listing's `nextToken` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CursorNames {
    /// One ITEM of the sequence: the key it is ordered on, or the position the
    /// store gave it (`state::resume_keyed_page`,
    /// `state::resume_positioned_page`).
    AnItem,
    /// A COUNT of the items the walk has already served, and no item at all
    /// (`state::resume_page`).
    ACount,
}

/// Every paginated listing that mints a token at a page of one, and what the
/// cursor of that token names.
///
/// Read off the handlers' own walks: the listings ordered by a member of their
/// items (accounts by account id, organization nodes by their rank and id,
/// organization enrollment configurations by target id, event summaries by the
/// status they group on) and the ones a store holds in the order it received
/// their items (rules, events, recommended actions and the preview over them)
/// name an item; an event's steps are a fixed sequence of one event and are
/// paged by count.
const CURSOR_SHAPE: [(&str, CursorNames); 9] = [
    ("ListAccounts", CursorNames::AnItem),
    ("ListOrganizationalUnits", CursorNames::AnItem),
    (
        "ListOrganizationEnrollmentConfigurations",
        CursorNames::AnItem,
    ),
    ("ListAutomationEventSummaries", CursorNames::AnItem),
    ("ListAutomationRules", CursorNames::AnItem),
    ("ListAutomationEvents", CursorNames::AnItem),
    ("ListRecommendedActions", CursorNames::AnItem),
    ("ListAutomationRulePreview", CursorNames::AnItem),
    ("ListAutomationEventSteps", CursorNames::ACount),
];

/// A key every key these listings mint sorts BEFORE: each of them is an account
/// id or a store position (decimal digits), an organization node key (a rank
/// digit ahead of an `r-…`/`ou-…` id), a configuration's target id, or a modelled
/// `EventStatus` value, so every one begins with a character below `z`. A cursor
/// carrying this key therefore names a key the sequence does not hold and has
/// nothing after it.
const BEYOND_EVERY_KEY: &str = "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz";

/// A count no sequence this fixture leaves reaches, well past the end of all of
/// them.
const FAR_PAST_THE_END: usize = 10_000;

/// One listing's own walk, as the cases below resume it: the sequence it reports
/// whole, the cursor a page of one really minted, and the request that selects
/// it.
struct Walk {
    operation: &'static str,
    request: Value,
    items: &'static str,
    /// Every item the listing reports, in order, as the two calls of one case
    /// are compared on them.
    sequence: Vec<Value>,
    /// The cursor the first page of a walk at `maxResults` of one minted.
    cursor: PageCursor,
}

/// Drive `operation` with `cursor` spliced in as its `nextToken`, at a page of
/// `max_results`.
async fn resume_with(
    router: &MultiServiceRouter,
    walk: &Walk,
    cursor: &PageCursor,
    max_results: i32,
) -> (u16, Value) {
    let mut request = walk.request.clone();
    request["maxResults"] = json!(max_results);
    request["nextToken"] = json!(state::encode_page_token(cursor));
    call(router, walk.operation, &request).await
}

/// Walk each listing of [`CURSOR_SHAPE`] far enough to mint one cursor, and
/// assert that cursor names what the table says it does.
async fn walks(router: &MultiServiceRouter, event_id: &str) -> Vec<Walk> {
    let mut walks = Vec::with_capacity(CURSOR_SHAPE.len());
    for listing in listings(event_id) {
        let Some((_, names)) = CURSOR_SHAPE
            .iter()
            .find(|(operation, _)| *operation == listing.operation)
        else {
            continue;
        };
        let case = listing.operation;

        let mut whole_request = listing.request.clone();
        whole_request["maxResults"] = json!(WHOLE_LISTING);
        let whole = call_ok(router, listing.operation, &whole_request, case).await;
        let sequence = comparable_items(&whole, listing.items);
        assert!(
            sequence.len() > 1,
            "case {case:?}: the fixture must leave this listing more than one item, so a page of \
             one mints a cursor; got {whole}"
        );
        assert!(
            member(&whole, "nextToken").is_null(),
            "case {case:?}: the fixture must leave this listing fewer than {WHOLE_LISTING} items, \
             so one request reports the whole sequence; got {whole}"
        );

        let mut smallest = listing.request.clone();
        smallest["maxResults"] = json!(1);
        let first = call_ok(router, listing.operation, &smallest, case).await;
        let token = member(&first, "nextToken")
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: a page of one must mint a token, got {first}")
            })
            .to_string();
        let cursor = state::decode_page_token(&token).unwrap_or_else(|| {
            panic!("case {case:?}: a token this listing minted must decode, got {token:?}")
        });
        assert_eq!(
            cursor.resume_after.is_some(),
            *names == CursorNames::AnItem,
            "case {case:?}: this listing's cursor must name {names:?}, got {cursor:?}"
        );

        walks.push(Walk {
            operation: listing.operation,
            request: listing.request,
            items: listing.items,
            sequence,
            cursor,
        });
    }
    assert_eq!(
        walks.len(),
        CURSOR_SHAPE.len(),
        "every listing of the table must be one of this service's paginated listings, got {:?}",
        walks.iter().map(|walk| walk.operation).collect::<Vec<_>>()
    );
    walks
}

/// A cursor that names an ITEM is served the suffix after that item's key: the
/// key its own page stopped at resumes the walk, and a key the sequence does not
/// hold at all — one sorting after every item of it — is served that sequence's
/// empty remainder with no `nextToken`, rather than refused.
#[tokio::test]
async fn a_cursor_naming_an_item_is_served_the_suffix_after_its_key() {
    let (router, event_id) = emulator_with_a_fixture().await;

    for walk in walks(&router, &event_id).await {
        let Some(key) = walk.cursor.resume_after.clone() else {
            continue;
        };
        let operation = walk.operation;

        // The cursor the walk itself minted: the items after the one it names.
        let case = format!("{operation}-its-own-key");
        let (status, resumed) = resume_with(&router, &walk, &walk.cursor, WHOLE_LISTING).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a cursor naming {key:?} resumes this walk, got {status} and {resumed}"
        );
        let served = comparable_items(&resumed, walk.items);
        assert_eq!(
            served,
            walk.sequence[1..].to_vec(),
            "case {case:?}: the cursor names the first item, so the resumed page must be the rest \
             of the sequence; expected {:?}, got {served:?}",
            &walk.sequence[1..]
        );

        // A key the sequence does not hold, sorting after every key it does: the
        // suffix after it is empty, which is the end of the walk and not a
        // refusal.
        let case = format!("{operation}-a-key-the-sequence-does-not-hold");
        let beyond = PageCursor {
            resume_after: Some(BEYOND_EVERY_KEY.to_string()),
            ..walk.cursor.clone()
        };
        let (status, resumed) = resume_with(&router, &walk, &beyond, WHOLE_LISTING).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a cursor naming a key this sequence does not hold is served its \
             remainder, got {status} and {resumed}"
        );
        let served = comparable_items(&resumed, walk.items);
        assert!(
            served.is_empty(),
            "case {case:?}: nothing sorts after {BEYOND_EVERY_KEY:?}, so the remainder is empty, \
             got {served:?}"
        );
        assert!(
            member(&resumed, "nextToken").is_null(),
            "case {case:?}: a page with nothing after it carries no token, got {resumed}"
        );
    }
}

/// A cursor that names NO item resumes by a count off the front, and is refused
/// exactly when the sequence ends before that count: the count at the end of the
/// sequence is reached and serves its empty remainder, every count past it is a
/// token the listing never issued.
///
/// Every row is driven at the front of the sequence, at its last item, exactly at
/// its end, one past it and far past it — the bounds of what such a cursor can
/// name — whether the listing pages by count itself or names an item and so can
/// only be handed this cursor by a caller.
#[tokio::test]
async fn a_cursor_naming_no_item_is_refused_only_past_the_end_of_the_sequence() {
    let (router, event_id) = emulator_with_a_fixture().await;

    for walk in walks(&router, &event_id).await {
        let operation = walk.operation;
        let length = walk.sequence.len();
        let requirement = unissued_requirement(operation);
        let counted = |offset: usize| PageCursor {
            offset,
            filter_fingerprint: walk.cursor.filter_fingerprint.clone(),
            resume_after: None,
        };

        // Inside the sequence: the slice that starts at the count.
        for offset in [0, length - 1] {
            let case = format!("{operation}-counted-at-{offset}-of-{length}");
            let (status, resumed) =
                resume_with(&router, &walk, &counted(offset), WHOLE_LISTING).await;
            assert_eq!(
                status, 200,
                "case {case:?}: this sequence reaches {offset}, so the page is served, got \
                 {status} and {resumed}"
            );
            let served = comparable_items(&resumed, walk.items);
            assert_eq!(
                served,
                walk.sequence[offset..].to_vec(),
                "case {case:?}: expected the items from {offset} on, {:?}, got {served:?}",
                &walk.sequence[offset..]
            );
        }

        // Exactly at the end: reached, and its remainder is empty.
        let case = format!("{operation}-counted-at-the-end-{length}");
        let (status, resumed) = resume_with(&router, &walk, &counted(length), WHOLE_LISTING).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the end of a sequence is a count it reaches, got {status} and {resumed}"
        );
        let served = comparable_items(&resumed, walk.items);
        assert!(
            served.is_empty(),
            "case {case:?}: the remainder at the end of the sequence is empty, got {served:?}"
        );
        assert!(
            member(&resumed, "nextToken").is_null(),
            "case {case:?}: a page with nothing after it carries no token, got {resumed}"
        );

        // Past the end: a count no page of this listing stopped that far into.
        for offset in [length + 1, FAR_PAST_THE_END] {
            let case = format!("{operation}-counted-past-the-end-at-{offset}-of-{length}");
            let mut request = walk.request.clone();
            request["maxResults"] = json!(WHOLE_LISTING);
            assert_token_refused(
                &router,
                operation,
                &request,
                &state::encode_page_token(&counted(offset)),
                &requirement,
                &case,
            )
            .await;
        }
    }
}
