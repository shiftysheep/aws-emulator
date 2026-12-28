// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListQueueLimitAssociations`.
//!
//! The rules under test:
//!
//! * the listing reports the queue-limit associations of the farm in its path and no other
//!   farm's, each summary carrying exactly what the read of that association's own path
//!   reports;
//! * `queueId` and `limitId` are filters over that farm's associations, so each narrows the
//!   list to the associations it names; each names a resource of the farm, so a filter
//!   naming a queue or a limit the farm does not hold is a 404 naming that resource, while a
//!   queue and a limit the farm does hold but has not associated narrow the list to none;
//! * paging hands back every association exactly once in at most `maxResults` per page, in
//!   one stable order, and stops handing back a token at the end; a token this service never
//!   issued is a 400 `ValidationException`;
//! * an association hangs off its queue and a queue off its farm, so listing under a farm
//!   this emulator does not hold is a 404 naming the farm, and a farm holding no
//!   associations lists none;
//! * listing is a read: a second call answers the same, and a read of one association after
//!   it is unchanged.
//!
//! The harness (`Emulator`) and the association helpers are the ones the other suites drive
//! the service with, so these tests go through routing, deserialization, constraint
//! validation, the handler and serialization, exactly as the router does in production.

use serde_json::Value;

use crate::farm_queue_job::{absent_id, error_code, string_at, Emulator};
use crate::limit::create_limit;
use crate::queue_limit_association::{
    ask_for_status, associate_ok, create_association_path, limit_body, read_association,
};

/// Modeled `@range` bounds of `MaxResults`, the target of `maxResults` (`range 1..100`,
/// default 100), from
/// `smithy_query(query="operation", operation="ListQueueLimitAssociations")`.
const MIN_MAX_RESULTS: i64 = 1;
const MAX_MAX_RESULTS: i64 = 100;

/// The sentence this service refuses a token it never issued with
/// (`unissued_next_token_refusal` owns that rule).
const INVALID_NEXT_TOKEN: &str = "The provided next token is not valid.";

/// How a listing identifies one association: the model mints it no id, so its identity is
/// the pair of ids its own path nests.
type Pair = (String, String);

/// One row of the filter table: the case, the query string it reads with, and the
/// associations it expects back.
type FilterCase = (&'static str, String, Vec<Pair>);

/// One row of the per-farm table: the case, the farm it reads, and the associations it
/// expects back.
type FarmCase<'a> = (&'a str, &'a String, Vec<Pair>);

/// Collection path of the queue-limit association resource, from
/// `smithy_query(query="operation", operation="ListQueueLimitAssociations")`:
/// `GET /2023-10-12/farms/{farmId}/queue-limit-associations` — the same URI the create is
/// bound to with `PUT`.
fn associations_path(farm_id: &str) -> String {
    create_association_path(farm_id)
}

/// The `queueLimitAssociations` array of a successful answer.
fn associations_of(case: &str, body: &Value) -> Vec<Value> {
    body["queueLimitAssociations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a queueLimitAssociations list in {body}"))
        .clone()
}

/// The `(queueId, limitId)` pairs one answer reports, sorted so a comparison is about the
/// SET of associations and not about the order (`list_queue_limit_associations_pages_...`
/// owns the order).
fn pairs_of(case: &str, body: &Value) -> Vec<Pair> {
    let mut pairs: Vec<Pair> = associations_of(case, body)
        .iter()
        .map(|item| (string_at(item, "queueId"), string_at(item, "limitId")))
        .collect();
    pairs.sort();
    pairs
}

/// Read one page of the farm's associations, failing the test unless it was served.
async fn list(emulator: &Emulator, case: &str, farm_id: &str, query: &str) -> Value {
    let (status, body) = emulator
        .get(&format!("{}{query}", associations_path(farm_id)))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListQueueLimitAssociations to answer 200, got {status} with \
         {body}"
    );
    body
}

/// Walk every page of the farm's associations at `max_results` and return the pairs in the
/// order they were handed back.
async fn page_all(
    emulator: &Emulator,
    case: &str,
    farm_id: &str,
    max_results: i64,
) -> Vec<Pair> {
    let mut seen: Vec<Pair> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let query = match &token {
            Some(token) => format!("?maxResults={max_results}&nextToken={token}"),
            None => format!("?maxResults={max_results}"),
        };
        let body = list(emulator, case, farm_id, &query).await;
        let page = associations_of(case, &body);
        assert!(
            page.len() as i64 <= max_results,
            "case {case:?}: expected at most {max_results} associations on a page, got {}",
            page.len()
        );
        for item in &page {
            seen.push((string_at(item, "queueId"), string_at(item, "limitId")));
        }
        pages += 1;
        assert!(
            pages <= seen.len() + 2,
            "case {case:?}: paging did not terminate after {pages} pages"
        );
        match body.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    seen
}

#[tokio::test]
async fn list_queue_limit_associations_reports_what_each_create_stored() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Listing farm").await;
    let first_queue = emulator.queue(&farm_id, "first queue").await;
    let second_queue = emulator.queue(&farm_id, "second queue").await;
    let maya = create_limit(&emulator, &farm_id, limit_body("Maya", "amount.maya")).await;
    let nuke = create_limit(&emulator, &farm_id, limit_body("Nuke", "amount.nuke")).await;
    let unassociated = create_limit(
        &emulator,
        &farm_id,
        limit_body("Unassociated", "amount.blender"),
    )
    .await;

    // The rule: a summary carries what the read of that association's own path reports. The
    // rows differ along how the pairs fan out — one queue with several limits and one limit
    // on several queues.
    let cases: Vec<(&str, &String, &String)> = vec![
        ("the first limit of a queue", &first_queue, &maya),
        ("a second limit of the same queue", &first_queue, &nuke),
        ("the same limit on another queue", &second_queue, &maya),
    ];
    for (_, queue_id, limit_id) in &cases {
        associate_ok(&emulator, &farm_id, queue_id, limit_id).await;
    }

    let listed = list(&emulator, "every stored association", &farm_id, "").await;
    let items = associations_of("every stored association", &listed);
    assert_eq!(
        items.len(),
        cases.len(),
        "expected every created association on the default page, got {listed}"
    );
    assert!(
        listed.get("nextToken").is_none(),
        "expected no nextToken once the list is exhausted, got {listed}"
    );

    for (case, queue_id, limit_id) in &cases {
        let item = items
            .iter()
            .find(|item| {
                string_at(item, "queueId") == **queue_id && string_at(item, "limitId") == **limit_id
            })
            .unwrap_or_else(|| panic!("case {case:?}: expected {queue_id}/{limit_id} in {listed}"));
        assert_eq!(
            string_at(item, "status"),
            "ACTIVE",
            "case {case:?}: expected a freshly created association to be active, got {item}"
        );
        assert!(
            !string_at(item, "createdBy").is_empty(),
            "case {case:?}: expected a createdBy principal, got {item}"
        );
        assert!(
            // Modelled `@timestampFormat("date-time")`: an RFC 3339 string, never the
            // protocol-default epoch number (`date_time_wire_form` owns that rule).
            item.get("createdAt").and_then(Value::as_str).is_some(),
            "case {case:?}: expected createdAt as an RFC 3339 string, got {item}"
        );
        assert!(
            item.get("updatedAt").is_none() && item.get("updatedBy").is_none(),
            "case {case:?}: expected no updatedAt/updatedBy before an update, got {item}"
        );
        // `QueueLimitAssociationSummary` and the read of the association's own path carry the
        // same members, so a summary agrees with that read member for member.
        let got = read_association(&emulator, &farm_id, queue_id, limit_id).await;
        assert_eq!(
            *item, got,
            "case {case:?}: expected the summary to agree with GetQueueLimitAssociation, got \
             {item} against {got}"
        );
    }

    // A limit of this farm no queue was ever associated with is reported by no summary, which
    // is what makes the listing an assertion about stored state.
    assert!(
        items
            .iter()
            .all(|item| string_at(item, "limitId") != unassociated),
        "expected an unassociated limit to be listed by nothing, got {listed}"
    );

    // A read does not change what the next reader sees.
    let again = list(&emulator, "a second listing", &farm_id, "").await;
    assert_eq!(
        again, listed,
        "a second ListQueueLimitAssociations answered differently, got {again}"
    );
    let still = read_association(&emulator, &farm_id, &first_queue, &maya).await;
    assert_eq!(
        string_at(&still, "status"),
        "ACTIVE",
        "after the listings: expected the association to be untouched, got {still}"
    );
}

#[tokio::test]
async fn the_queue_and_limit_filters_narrow_the_listing() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Filtered farm").await;
    let first_queue = emulator.queue(&farm_id, "first queue").await;
    let second_queue = emulator.queue(&farm_id, "second queue").await;
    let bare_queue = emulator.queue(&farm_id, "a queue with no association").await;
    let maya = create_limit(&emulator, &farm_id, limit_body("Maya", "amount.maya")).await;
    let nuke = create_limit(&emulator, &farm_id, limit_body("Nuke", "amount.nuke")).await;

    let held: Vec<Pair> = vec![
        (first_queue.clone(), maya.clone()),
        (first_queue.clone(), nuke.clone()),
        (second_queue.clone(), maya.clone()),
    ];
    for (queue_id, limit_id) in &held {
        associate_ok(&emulator, &farm_id, queue_id, limit_id).await;
    }
    let mut all = held.clone();
    all.sort();

    let absent_queue = absent_id("queue", "000000000000000000000000000000a1");
    let absent_limit = absent_id("limit", "000000000000000000000000000000a2");

    // The rule: each filter narrows the farm's associations to the ones it names, and a
    // filter the farm holds no association for narrows them to none. The rows differ along
    // which filters a request carries and whether they name anything associated.
    let cases: Vec<FilterCase> = vec![
        ("no filter at all", String::new(), all.clone()),
        (
            "a queue holding two associations",
            format!("?queueId={first_queue}"),
            vec![
                (first_queue.clone(), maya.clone()),
                (first_queue.clone(), nuke.clone()),
            ],
        ),
        (
            "a queue holding one association",
            format!("?queueId={second_queue}"),
            vec![(second_queue.clone(), maya.clone())],
        ),
        (
            "a limit associated with two queues",
            format!("?limitId={maya}"),
            vec![
                (first_queue.clone(), maya.clone()),
                (second_queue.clone(), maya.clone()),
            ],
        ),
        (
            "a limit associated with one queue",
            format!("?limitId={nuke}"),
            vec![(first_queue.clone(), nuke.clone())],
        ),
        (
            "both filters naming an association the farm holds",
            format!("?queueId={second_queue}&limitId={maya}"),
            vec![(second_queue.clone(), maya.clone())],
        ),
        (
            "both filters naming a pair that is not associated",
            format!("?queueId={second_queue}&limitId={nuke}"),
            Vec::new(),
        ),
        (
            "a queue of this farm holding no association",
            format!("?queueId={bare_queue}"),
            Vec::new(),
        ),
    ];

    for (case, query, expected) in &cases {
        let body = list(&emulator, case, &farm_id, query).await;
        let mut want = expected.clone();
        want.sort();
        assert_eq!(
            pairs_of(case, &body),
            want,
            "case {case:?}: expected exactly {want:?}, got {body}"
        );
        assert!(
            body.get("nextToken").is_none(),
            "case {case:?}: expected no nextToken on a complete page, got {body}"
        );
    }

    // Filtering took nothing away: every association is still held afterwards.
    let body = list(&emulator, "after the filters", &farm_id, "").await;
    assert_eq!(
        pairs_of("after the filters", &body),
        all,
        "after the filtered listings: expected every association to still be held, got {body}"
    );

    // The rule: a filter names a resource of the farm, so a filter naming one the farm does
    // not hold is that resource missing rather than a filter matching nothing. The rows are
    // the ways a filter can name an absent resource: each filter alone, both at once, and a
    // filter naming a resource of ANOTHER farm, which this farm holds no more than an id it
    // never minted. The queue is resolved before the limit, so a request getting both wrong is
    // refused for the queue.
    let other_farm = emulator.farm("Another farm").await;
    let other_queue = emulator.queue(&other_farm, "another farm's queue").await;
    let other_limit = create_limit(
        &emulator,
        &other_farm,
        limit_body("Other", "amount.other"),
    )
    .await;
    let refusals: Vec<(&str, String, &str, &String)> = vec![
        (
            "a limit id this farm does not hold",
            format!("?limitId={absent_limit}"),
            "limit",
            &absent_limit,
        ),
        (
            "a queue id this farm does not hold",
            format!("?queueId={absent_queue}"),
            "queue",
            &absent_queue,
        ),
        (
            "both filters naming resources this farm does not hold",
            format!("?queueId={absent_queue}&limitId={absent_limit}"),
            "queue",
            &absent_queue,
        ),
        (
            "a held queue with a limit id this farm does not hold",
            format!("?queueId={first_queue}&limitId={absent_limit}"),
            "limit",
            &absent_limit,
        ),
        (
            "another farm's queue as a filter",
            format!("?queueId={other_queue}"),
            "queue",
            &other_queue,
        ),
        (
            "another farm's limit as a filter",
            format!("?limitId={other_limit}"),
            "limit",
            &other_limit,
        ),
    ];
    for (case, query, resource_type, resource_id) in &refusals {
        let (status, body) = emulator
            .get(&format!("{}{query}", associations_path(&farm_id)))
            .await;
        assert_eq!(
            (
                status,
                error_code(&body),
                string_at(&body, "message"),
                string_at(&body, "resourceType"),
                string_at(&body, "resourceId"),
            ),
            (
                404,
                "ResourceNotFoundException".to_string(),
                format!("Resource of type {resource_type} with id {resource_id} does not exist."),
                (*resource_type).to_string(),
                (*resource_id).clone(),
            ),
            "case {case:?}: expected a 404 naming the {resource_type} the filter asked about, got \
             {status} with {body}"
        );
    }

    // None of those refusals took an association away either.
    let body = list(&emulator, "after the refused filters", &farm_id, "").await;
    assert_eq!(
        pairs_of("after the refused filters", &body),
        all,
        "after the refused filters: expected every association to still be held, got {body}"
    );
}

#[tokio::test]
async fn list_queue_limit_associations_pages_over_every_association_exactly_once() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Paging farm").await;

    // Seven associations, fanned out over several queues and limits, so paging crosses the
    // queues the associations are stored under.
    let mut queues: Vec<String> = Vec::new();
    for index in 0..3 {
        queues.push(emulator.queue(&farm_id, &format!("page-queue-{index}")).await);
    }
    let mut limits: Vec<String> = Vec::new();
    for index in 0..3 {
        limits.push(
            create_limit(
                &emulator,
                &farm_id,
                limit_body(&format!("page-{index}"), &format!("amount.page{index}")),
            )
            .await,
        );
    }
    let mut want: Vec<Pair> = Vec::new();
    for (queue, limit) in [
        (0usize, 0usize),
        (0, 1),
        (0, 2),
        (1, 0),
        (1, 1),
        (2, 0),
        (2, 2),
    ] {
        associate_ok(&emulator, &farm_id, &queues[queue], &limits[limit]).await;
        want.push((queues[queue].clone(), limits[limit].clone()));
    }
    want.sort();

    // The rule: paging returns every association exactly once, in at most `maxResults` per
    // page, and stops handing back a token at the end. The rows are page sizes that divide
    // the set evenly, unevenly and exceed it, plus both published bounds of `maxResults`.
    for max_results in [MIN_MAX_RESULTS, 2, 3, 7, 50, MAX_MAX_RESULTS] {
        let case = format!("maxResults {max_results}");
        let seen = page_all(&emulator, &case, &farm_id, max_results).await;
        let mut sorted = seen.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(
            sorted, want,
            "case {case:?}: expected every association exactly once, got {seen:?}"
        );
        // Paging order is stable, so the same walk at the same page size repeats itself.
        let again = page_all(&emulator, &case, &farm_id, max_results).await;
        assert_eq!(
            again, seen,
            "case {case:?}: expected a stable paging order, got {again:?} after {seen:?}"
        );
    }

    // Every page size walks the set in one order: the order the default page reports.
    let listed = list(&emulator, "default page", &farm_id, "").await;
    let default_order: Vec<Pair> = associations_of("default page", &listed)
        .iter()
        .map(|item| (string_at(item, "queueId"), string_at(item, "limitId")))
        .collect();
    for max_results in [MIN_MAX_RESULTS, 3, MAX_MAX_RESULTS] {
        let case = format!("order at maxResults {max_results}");
        let seen = page_all(&emulator, &case, &farm_id, max_results).await;
        assert_eq!(
            seen, default_order,
            "case {case:?}: expected the same order as the unpaged list {default_order:?}, got \
             {seen:?}"
        );
    }
}

#[tokio::test]
async fn a_max_results_outside_the_modeled_range_and_an_unissued_token_are_refused() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Bounded paging farm").await;
    let queue_id = emulator.queue(&farm_id, "bounded").await;
    let limit_id = create_limit(&emulator, &farm_id, limit_body("Bounded", "amount.maya")).await;
    associate_ok(&emulator, &farm_id, &queue_id, &limit_id).await;

    // The rule: `maxResults` stays inside its modeled range, so a value outside it is a 400
    // `ValidationException` rather than a page. The values AT the published bounds are walked
    // by the paging table above.
    let cases: Vec<(&str, i64)> = vec![
        ("one below the modeled minimum", MIN_MAX_RESULTS - 1),
        ("one above the modeled maximum", MAX_MAX_RESULTS + 1),
    ];
    for (case, max_results) in &cases {
        let (status, body) = emulator
            .get(&format!(
                "{}?maxResults={max_results}",
                associations_path(&farm_id)
            ))
            .await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "ValidationException".to_string()),
            "case {case:?}: expected a 400 ValidationException, got {status} with {body}"
        );
    }

    // The rule: this listing pages with a token IT handed back, so a token it never issued is
    // refused with the service's own sentence rather than answered with a page. The rows are
    // the token forms a client could present.
    let zeroes = "0".repeat(32);
    let tokens: Vec<(&str, String)> = vec![
        ("a token fabricated by hand", "never-issued".to_string()),
        (
            "a token shaped like one half of an association's key",
            format!("queue-{zeroes}"),
        ),
        (
            "a token shaped like an association's key",
            format!("queue-{zeroes}/limit-{zeroes}"),
        ),
    ];
    for (case, token) in &tokens {
        let (status, body) = emulator
            .get(&format!(
                "{}?nextToken={token}",
                associations_path(&farm_id)
            ))
            .await;
        assert_eq!(
            (status, error_code(&body), string_at(&body, "message")),
            (
                400,
                "ValidationException".to_string(),
                INVALID_NEXT_TOKEN.to_string()
            ),
            "case {case:?}: expected a 400 ValidationException saying {INVALID_NEXT_TOKEN:?}, got \
             {status} with {body}"
        );
    }

    // None of those refusals took the association away.
    let body = list(&emulator, "after the refusals", &farm_id, "").await;
    assert_eq!(
        pairs_of("after the refusals", &body),
        vec![(queue_id, limit_id)],
        "after the refusals: expected the association to still be listed, got {body}"
    );
}

#[tokio::test]
async fn an_association_is_listed_only_under_its_own_farm() {
    let emulator = Emulator::new();
    let left = emulator.farm("Left farm").await;
    let right = emulator.farm("Right farm").await;
    let empty = emulator.farm("Empty farm").await;

    let left_queue = emulator.queue(&left, "left queue").await;
    let other_left_queue = emulator.queue(&left, "another left queue").await;
    let right_queue = emulator.queue(&right, "right queue").await;
    emulator.queue(&empty, "a queue with no limits").await;
    let left_limit = create_limit(&emulator, &left, limit_body("Left", "amount.maya")).await;
    let right_limit = create_limit(&emulator, &right, limit_body("Right", "amount.maya")).await;

    associate_ok(&emulator, &left, &left_queue, &left_limit).await;
    associate_ok(&emulator, &left, &other_left_queue, &left_limit).await;
    associate_ok(&emulator, &right, &right_queue, &right_limit).await;

    // The rule: an association hangs off its queue and a queue off its farm, so a listing
    // reports that farm's associations and no other farm's — a farm holding none lists none.
    let mut left_pairs = vec![
        (left_queue.clone(), left_limit.clone()),
        (other_left_queue.clone(), left_limit.clone()),
    ];
    left_pairs.sort();
    let cases: Vec<FarmCase> = vec![
        ("the farm holding two associations", &left, left_pairs),
        (
            "the farm holding one association",
            &right,
            vec![(right_queue.clone(), right_limit.clone())],
        ),
        ("a farm holding no association", &empty, Vec::new()),
    ];
    for (case, farm_id, expected) in &cases {
        let body = list(&emulator, case, farm_id, "").await;
        let mut want = expected.clone();
        want.sort();
        assert_eq!(
            pairs_of(case, &body),
            want,
            "case {case:?}: expected exactly this farm's associations {want:?}, got {body}"
        );
    }

    // Another farm's queue and limit are not this farm's resources at all, whichever filter
    // names them: a filter is resolved against the farm in the path, so it names a resource
    // that farm does not hold.
    for (case, farm_id, query, resource_type, resource_id) in [
        (
            "another farm's queue as a filter",
            &left,
            format!("?queueId={right_queue}"),
            "queue",
            &right_queue,
        ),
        (
            "another farm's limit as a filter",
            &left,
            format!("?limitId={right_limit}"),
            "limit",
            &right_limit,
        ),
    ] {
        let (status, body) = emulator
            .get(&format!("{}{query}", associations_path(farm_id)))
            .await;
        assert_eq!(
            (
                status,
                error_code(&body),
                string_at(&body, "resourceType"),
                string_at(&body, "resourceId"),
            ),
            (
                404,
                "ResourceNotFoundException".to_string(),
                resource_type.to_string(),
                resource_id.clone(),
            ),
            "case {case:?}: expected a 404 naming another farm's {resource_type}, got {status} \
             with {body}"
        );
    }

    // A listing under a farm this emulator does not hold names the farm in a 404.
    let absent_farm = absent_id("farm", "000000000000000000000000000000b1");
    let (status, body) = emulator.get(&associations_path(&absent_farm)).await;
    assert_eq!(
        (
            status,
            error_code(&body),
            string_at(&body, "message"),
            string_at(&body, "resourceType"),
            string_at(&body, "resourceId"),
        ),
        (
            404,
            "ResourceNotFoundException".to_string(),
            format!("Resource of type farm with id {absent_farm} does not exist."),
            "farm".to_string(),
            absent_farm.clone(),
        ),
        "an unheld farm: expected the 404 to name the farm, got {status} with {body}"
    );
}

#[tokio::test]
async fn a_listing_reports_the_status_and_stamps_an_update_left() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Updated farm").await;
    let queue_id = emulator.queue(&farm_id, "updated").await;

    // The statuses an update may ask an association for, from
    // `smithy_query(query="shape", shape="UpdateQueueLimitAssociationStatus")`: ACTIVE,
    // STOP_LIMIT_USAGE_AND_CANCEL_TASKS, STOP_LIMIT_USAGE_AND_COMPLETE_TASKS. A stop is a
    // wind-down the clock finishes at STOPPED, so an asked-for stop is reported as the status
    // asked for until then and as STOPPED afterwards.
    let asked: Vec<(&str, Vec<&str>)> = vec![
        ("an association nothing updated", vec!["ACTIVE"]),
        ("an association asked to stay active", vec!["ACTIVE"]),
        (
            "an association asked to stop and cancel its tasks",
            vec!["STOP_LIMIT_USAGE_AND_CANCEL_TASKS", "STOPPED"],
        ),
        (
            "an association asked to stop and complete its tasks",
            vec!["STOP_LIMIT_USAGE_AND_COMPLETE_TASKS", "STOPPED"],
        ),
    ];

    for (index, (case, allowed)) in asked.iter().enumerate() {
        let limit_id = create_limit(
            &emulator,
            &farm_id,
            limit_body(&format!("Limit {index}"), &format!("amount.s{index}")),
        )
        .await;
        associate_ok(&emulator, &farm_id, &queue_id, &limit_id).await;
        // The first row is the association nothing asked anything of; every other row is
        // asked for the first status its row allows.
        if index > 0 {
            let (status, body) =
                ask_for_status(&emulator, &farm_id, &queue_id, &limit_id, allowed[0]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected UpdateQueueLimitAssociation to answer 200, got {status} \
                 with {body}"
            );
        }

        let body = list(&emulator, case, &farm_id, &format!("?limitId={limit_id}")).await;
        let items = associations_of(case, &body);
        assert_eq!(
            items.len(),
            1,
            "case {case:?}: expected exactly the asked-about association, got {body}"
        );
        let item = &items[0];
        assert!(
            allowed.contains(&string_at(item, "status").as_str()),
            "case {case:?}: expected the status to be one of {allowed:?}, got {item}"
        );
        // An update stamps the association, and only an update does.
        let stamped = item.get("updatedBy").is_some() && item.get("updatedAt").is_some();
        assert_eq!(
            stamped,
            index > 0 && allowed[0] != "ACTIVE",
            "case {case:?}: expected updatedAt/updatedBy exactly where an update changed the \
             association, got {item}"
        );
    }
}
