// SPDX-License-Identifier: CC0-1.0

//! `AssociateQueueQuickConnects` over the quick connects one queue is associated with, driven
//! over HTTP through the same `MultiServiceRouter` the emulator serves with.
//!
//! The rule under test: associating quick connects with a queue stores the UNION of the
//! identifiers the queue already holds and the ones the request names — so one named twice, or
//! one an earlier call already associated, leaves exactly one association behind — after
//! resolving the instance, every quick connect inside it and the queue, with the service's one
//! not-found sentence when any of them is a resource this account does not hold, and with its
//! one limit sentence when the set would grow past what a queue keeps.
//!
//! Each rule is asserted over a TABLE rather than one recorded call:
//!
//! * the association sets a queue ends up with, from one identifier through several, the same
//!   one twice, two calls in a row and every quick connect the instance holds — each queue in
//!   ONE store, so a call that wrote another queue's associations fails here;
//! * the resources a call names: held, of the minted form but naming nothing (the instance, the
//!   queue, a quick connect, a quick connect of ANOTHER instance, and one named beside
//!   identifiers that do resolve), each refused in the sentence of the resource that was
//!   addressed, and of no form this service mints;
//! * the bound a queue's association set keeps, at it, one past it, and re-associating at it.

use serde_json::json;
use service_com_amazonaws_connect_amazonconnectservice::state;

use super::harness::{connect_managed, Answer, Connect, ABSENT_ID, RESOURCE_NOT_FOUND};

/// The sentence every `LimitExceededException` of this service carries, written out here rather
/// than read off the implementation so the suite pins the text itself.
const LIMIT_EXCEEDED: &str = "The API has throttled due to throttling limit exceeded";

/// `AssociateQueueQuickConnects`: `POST
/// /queues/{InstanceId}/{QueueId}/associate-quick-connects`, the `http` binding the model gives
/// it (`smithy_query(query="operation",operation="AssociateQueueQuickConnects")`).
async fn associate(
    connect: &Connect,
    instance_id: &str,
    queue_id: &str,
    quick_connect_ids: &[String],
) -> Answer {
    connect
        .send_answer(
            "POST",
            &format!("/queues/{instance_id}/{queue_id}/associate-quick-connects"),
            Some(json!({ "QuickConnectIds": quick_connect_ids })),
        )
        .await
}

/// `ListQueueQuickConnects`: `GET /queues/{InstanceId}/{QueueId}/quick-connects` — the read this
/// suite proves every association through.
async fn list(connect: &Connect, instance_id: &str, queue_id: &str) -> Answer {
    connect
        .send_answer(
            "GET",
            &format!("/queues/{instance_id}/{queue_id}/quick-connects"),
            None,
        )
        .await
}

/// The `Message` of a refusal, or the whole body when it carries none.
fn message_of(answer: &Answer) -> String {
    answer.body["message"]
        .as_str()
        .or_else(|| answer.body["Message"].as_str())
        .map_or_else(|| answer.body.to_string(), str::to_string)
}

/// The identifiers a listing reported, in the order it reported them.
fn listed_ids(answer: &Answer) -> Vec<String> {
    answer.body["QuickConnectSummaryList"]
        .as_array()
        .unwrap_or_else(|| panic!("a QuickConnectSummaryList, got {}", answer.body))
        .iter()
        .map(|entry| {
            entry["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("an Id on every summary, got {entry}"))
                .to_string()
        })
        .collect()
}

/// The associations `queue_id` carries, read back through `ListQueueQuickConnects`, in the
/// ascending identifier order that listing reports.
async fn associations(connect: &Connect, case: &str, instance_id: &str, queue_id: &str) -> Vec<String> {
    let answer = list(connect, instance_id, queue_id).await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: ListQueueQuickConnects expected HTTP 200, got {} {}",
        answer.status,
        message_of(&answer)
    );
    listed_ids(&answer)
}

/// `CreateQuickConnect` of a `PHONE_NUMBER` destination, handing back its identifier. The
/// destination member follows the type the model documents as requiring it
/// (`smithy_query(query="shape",shape="QuickConnectConfig")`); which type a quick connect
/// carries is beside the point for an association, which names identifiers alone.
async fn create_quick_connect(connect: &Connect, instance_id: &str, name: &str) -> String {
    let created = connect
        .send_answer(
            "PUT",
            &format!("/quick-connects/{instance_id}"),
            Some(json!({
                "Name": name,
                "QuickConnectConfig": {
                    "QuickConnectType": "PHONE_NUMBER",
                    "PhoneConfig": { "PhoneNumber": "+12065550133" },
                },
            })),
        )
        .await;
    assert_eq!(
        created.status,
        200,
        "setup: CreateQuickConnect {name:?} got {} {}",
        created.status,
        message_of(&created)
    );
    created.body["QuickConnectId"]
        .as_str()
        .unwrap_or_else(|| panic!("a QuickConnectId for {name:?}, got {}", created.body))
        .to_string()
}

/// `CreateQueue` with no associations at all, handing back the queue's identifier.
async fn create_queue(connect: &Connect, instance_id: &str, name: &str) -> String {
    let created = connect
        .send_answer(
            "PUT",
            &format!("/queues/{instance_id}"),
            Some(json!({ "Name": name, "HoursOfOperationId": ABSENT_ID })),
        )
        .await;
    assert_eq!(
        created.status,
        200,
        "setup: CreateQueue {name:?} got {} {}",
        created.status,
        message_of(&created)
    );
    created.body["QueueId"]
        .as_str()
        .unwrap_or_else(|| panic!("a QueueId for {name:?}, got {}", created.body))
        .to_string()
}

/// One instance holding `count` quick connects, by creation order.
async fn instance_with_quick_connects(alias: &str, count: usize) -> (Connect, String, Vec<String>) {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed(alias)).await;
    let mut ids = Vec::new();
    for index in 0..count {
        ids.push(create_quick_connect(&connect, &instance_id, &format!("destination-{index}")).await);
    }
    (connect, instance_id, ids)
}

/// An association that has to be served, with the modelled empty response body.
async fn associated(
    connect: &Connect,
    case: &str,
    instance_id: &str,
    queue_id: &str,
    quick_connect_ids: &[String],
) {
    let answer = associate(connect, instance_id, queue_id, quick_connect_ids).await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: expected HTTP 200, got {} {}",
        answer.status,
        message_of(&answer)
    );
    // The operation's output targets `smithy.api#Unit`, so a served call reports no member at
    // all.
    assert!(
        answer.body.is_null() || answer.body == json!({}),
        "case {case:?}: the modelled output carries no member, got {}",
        answer.body
    );
}

/// `ids` de-duplicated and sorted: what a listing of the queue those identifiers were
/// associated with reports, in the ascending identifier order it reports them in.
fn as_a_set(ids: &[String]) -> Vec<String> {
    let mut set: Vec<String> = ids.to_vec();
    set.sort();
    set.dedup();
    set
}

/// RULE: the call stores the UNION of the identifiers the queue already holds and the ones it
/// names, so every one named is associated exactly once however many times, and in however many
/// calls, it was named.
///
/// The rows walk the call sequences that reach one set — one identifier, several at once, the
/// same one twice in one call, two calls in a row, a call that re-associates one already held,
/// and every quick connect the instance holds — each on its own queue in ONE store, so a call
/// that wrote another queue's associations (or the instance's own records) fails here.
#[tokio::test]
async fn an_association_stores_the_union_of_what_the_queue_holds_and_what_it_names() {
    let (connect, instance_id, ids) = instance_with_quick_connects("qcassociate", 4).await;
    let of = |picks: &[usize]| -> Vec<String> { picks.iter().map(|at| ids[*at].clone()).collect() };
    let cases: [(&str, Vec<Vec<String>>); 6] = [
        ("one quick connect", vec![of(&[0])]),
        ("three in one call", vec![of(&[0, 1, 2])]),
        ("the same quick connect twice in one call", vec![of(&[1, 1])]),
        ("two calls, one identifier each", vec![of(&[2]), of(&[3])]),
        (
            "a second call that re-associates one already held",
            vec![of(&[0, 1]), of(&[1, 2])],
        ),
        (
            "every quick connect the instance holds",
            vec![of(&[0, 1, 2, 3])],
        ),
    ];

    for (case, calls) in cases {
        let queue_id = create_queue(&connect, &instance_id, &format!("queue-for-{case}")).await;
        assert!(
            associations(&connect, case, &instance_id, &queue_id)
                .await
                .is_empty(),
            "case {case:?}: a queue created with no associations holds none"
        );
        let mut named: Vec<String> = Vec::new();
        for call in &calls {
            associated(&connect, case, &instance_id, &queue_id, call).await;
            named.extend(call.iter().cloned());
            // The union is readable after EVERY call, not only after the last one.
            let actual = associations(&connect, case, &instance_id, &queue_id).await;
            let expected = as_a_set(&named);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?} after {} call(s), got {actual:?}",
                calls.len()
            );
        }
    }

    // A queue no association named holds none of them: the calls above wrote the queue they
    // addressed and nothing else of the instance.
    let untouched = create_queue(&connect, &instance_id, "untouched").await;
    let actual = associations(
        &connect,
        "a queue no association named",
        &instance_id,
        &untouched,
    )
    .await;
    assert!(
        actual.is_empty(),
        "case a queue no association named: expected none, got {actual:?}"
    );
}

/// One row of the table below: the resources a call names and the reply it has to get.
struct Row {
    case: &'static str,
    /// The `InstanceId` path label the call addresses.
    instance_label: String,
    /// The `QueueId` path label the call addresses.
    queue_label: String,
    /// The `QuickConnectIds` the call names.
    named: Vec<String>,
    status: u16,
    /// The `x-amzn-errortype` of the modelled refusal, empty on the served row.
    error_code: &'static str,
    /// The sentence that refusal carries, empty on the served row.
    message: String,
}

/// RULE: every resource the call names — the instance, each quick connect inside it and the
/// queue the associations are written to — is resolved BEFORE anything is written: a label this
/// service could never have minted is the bad parameter it is (HTTP 400, naming the member), one
/// of the minted form that names nothing is this service's one not-found sentence (HTTP 404),
/// and a refused call leaves the queue's associations exactly as they were.
#[tokio::test]
async fn the_resources_an_association_names_are_resolved_before_anything_is_written() {
    let (connect, instance_id, ids) = instance_with_quick_connects("qcassocscope", 2).await;
    let queue_id = create_queue(&connect, &instance_id, "addressed").await;
    // Another instance of the same account, with a quick connect of its own: a quick connect is
    // the INSTANCE's resource, so one of another instance names nothing inside this one.
    let other_instance = {
        let (id, _) = connect
            .create_instance(connect_managed("qcassocscope-other"))
            .await;
        id
    };
    let foreign = create_quick_connect(&connect, &other_instance, "elsewhere").await;

    // The queue starts out associated with one quick connect, so a refused row is visible as the
    // set it left behind rather than only as an empty page.
    associated(
        &connect,
        "the association under test",
        &instance_id,
        &queue_id,
        &ids[0..1],
    )
    .await;

    let resolves = || ids[1..2].to_vec();
    let cases: [Row; 9] = [
        Row {
            case: "the instance, queue and quick connect this account holds",
            instance_label: instance_id.clone(),
            queue_label: queue_id.clone(),
            named: resolves(),
            status: 200,
            error_code: "",
            message: String::new(),
        },
        Row {
            case: "an instance label of no form this service mints",
            instance_label: "not-an-instance".to_string(),
            queue_label: queue_id.clone(),
            named: resolves(),
            status: 400,
            error_code: "InvalidParameterException",
            message: "Invalid parameter: InstanceId".to_string(),
        },
        Row {
            case: "an instance label past the modelled length bound",
            instance_label: "z".repeat(101),
            queue_label: queue_id.clone(),
            named: resolves(),
            status: 400,
            error_code: "InvalidParameterException",
            message: "Invalid parameter: InstanceId".to_string(),
        },
        Row {
            case: "a queue label one group short of the minted form",
            instance_label: instance_id.clone(),
            queue_label: "11111111-2222-3333-4444".to_string(),
            named: resolves(),
            status: 400,
            error_code: "InvalidParameterException",
            message: "Invalid parameter: QueueId".to_string(),
        },
        Row {
            case: "an instance of the minted form that names nothing",
            instance_label: ABSENT_ID.to_string(),
            queue_label: queue_id.clone(),
            named: resolves(),
            status: 404,
            error_code: "ResourceNotFoundException",
            message: RESOURCE_NOT_FOUND.to_string(),
        },
        Row {
            case: "a queue of the minted form that names nothing",
            instance_label: instance_id.clone(),
            queue_label: ABSENT_ID.to_string(),
            named: resolves(),
            status: 404,
            error_code: "ResourceNotFoundException",
            message: format!("Queue not found: {ABSENT_ID}"),
        },
        Row {
            case: "a quick connect of the minted form that names nothing",
            instance_label: instance_id.clone(),
            queue_label: queue_id.clone(),
            named: vec![ABSENT_ID.to_string()],
            status: 404,
            error_code: "ResourceNotFoundException",
            message: RESOURCE_NOT_FOUND.to_string(),
        },
        Row {
            case: "a quick connect that names nothing beside one that resolves",
            instance_label: instance_id.clone(),
            queue_label: queue_id.clone(),
            named: vec![ids[1].clone(), ABSENT_ID.to_string()],
            status: 404,
            error_code: "ResourceNotFoundException",
            message: RESOURCE_NOT_FOUND.to_string(),
        },
        Row {
            case: "a quick connect of another instance of this account",
            instance_label: instance_id.clone(),
            queue_label: queue_id.clone(),
            named: vec![foreign.clone()],
            status: 404,
            error_code: "ResourceNotFoundException",
            message: RESOURCE_NOT_FOUND.to_string(),
        },
    ];

    for Row {
        case,
        instance_label,
        queue_label,
        named,
        status,
        error_code,
        message,
    } in cases
    {
        let answer = associate(&connect, &instance_label, &queue_label, &named).await;
        assert_eq!(
            answer.status,
            status,
            "case {case:?}: expected HTTP {status}, got {} {}",
            answer.status,
            message_of(&answer)
        );
        if status == 200 {
            // The served row associated the second quick connect beside the one the queue
            // already held, so from here on the queue holds both.
            let actual = associations(&connect, case, &instance_id, &queue_id).await;
            let expected = as_a_set(&ids);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            continue;
        }
        assert_eq!(
            answer.error_code, error_code,
            "case {case:?}: expected the modelled {error_code}, got {}",
            answer.error_code
        );
        let actual = message_of(&answer);
        assert_eq!(
            actual, message,
            "case {case:?}: expected message {message:?}, got {actual:?}"
        );
    }

    // Every refusal above wrote nothing: the queue is associated with what the two served calls
    // left it with — the instance's own two quick connects — and with neither the identifier
    // that named nothing nor the quick connect of the other instance.
    let expected = as_a_set(&ids);
    let actual = associations(&connect, "after the refusals", &instance_id, &queue_id).await;
    assert_eq!(
        actual, expected,
        "case after the refusals: expected {expected:?}, got {actual:?}"
    );
    assert!(
        !actual.contains(&foreign) && !actual.iter().any(|id| id == ABSENT_ID),
        "case after the refusals: no refused identifier was associated, got {actual:?}"
    );
}

/// Fill `instance`'s quick connects to `total` records, each with its own identifier, and hand
/// back every identifier it then holds. The bound a queue's association set keeps is what is
/// under test, not the fifty creates that would reach it, so the filler records go straight into
/// the SHARED store the handlers read.
fn fill_quick_connects(instance: &mut state::InstanceRecord, total: usize) -> Vec<String> {
    let seed = instance
        .quick_connects
        .values()
        .next()
        .cloned()
        .expect("the instance holds a quick connect to fill from");
    let mut serial = 0_usize;
    while instance.quick_connects.len() < total {
        let id = format!("ffffffff-0000-4000-8000-{serial:012}");
        let arn = instance.transfer_destination_arn(&id);
        let mut record = seed.clone();
        record.id.clone_from(&id);
        record.name = format!("filler-{serial}");
        record.arn = arn;
        instance.quick_connects.insert(id, record);
        serial += 1;
    }
    assert_eq!(
        instance.quick_connects.len(),
        total,
        "the instance is filled to {total} quick connects"
    );
    instance.quick_connects.keys().cloned().collect()
}

/// RULE: a queue's association set is bounded — a call that would take it past the bound is
/// refused with this service's one limit sentence (HTTP 429) and writes nothing, while a call
/// that lands exactly ON the bound, and one that re-associates what is already held at it, are
/// served.
#[tokio::test]
async fn the_associations_a_queue_keeps_are_bounded() {
    let quota = state::QUICK_CONNECTS_PER_QUEUE_QUOTA;
    let (connect, instance_id, _) = instance_with_quick_connects("qcassocbound", 1).await;
    let queue_id = create_queue(&connect, &instance_id, "bounded").await;
    let held = {
        let state = state::service_state(connect.engine()).expect("the Amazon Connect store");
        let mut store = state.lock();
        let instance = store
            .instances
            .get_mut(&instance_id)
            .expect("the created instance");
        fill_quick_connects(instance, quota + 1)
    };

    // Exactly the bound: served, and every one of them is associated.
    associated(&connect, "exactly the bound", &instance_id, &queue_id, &held[..quota]).await;
    let actual = associations(&connect, "exactly the bound", &instance_id, &queue_id).await;
    assert_eq!(
        actual.len(),
        quota,
        "case exactly the bound: expected {quota} associations, got {}",
        actual.len()
    );

    // One past it: refused, in the one sentence this service states for an exceeded limit, and
    // the queue keeps the set it already had.
    let refused = associate(&connect, &instance_id, &queue_id, &held[quota..]).await;
    assert_eq!(
        refused.status,
        429,
        "case one past the bound: expected HTTP 429, got {} {}",
        refused.status,
        message_of(&refused)
    );
    assert_eq!(
        refused.error_code, "LimitExceededException",
        "case one past the bound: expected the modelled LimitExceededException, got {}",
        refused.error_code
    );
    let message = message_of(&refused);
    assert_eq!(
        message, LIMIT_EXCEEDED,
        "case one past the bound: expected message {LIMIT_EXCEEDED:?}, got {message:?}"
    );
    let after = associations(&connect, "one past the bound", &instance_id, &queue_id).await;
    assert_eq!(
        after, actual,
        "case one past the bound: the refused call wrote nothing, got {} associations",
        after.len()
    );

    // At the bound, a call naming only what is already held adds nothing, so it is no failure:
    // the set does not grow, so it cannot grow past the bound.
    associated(
        &connect,
        "re-associating at the bound",
        &instance_id,
        &queue_id,
        &held[..1],
    )
    .await;
    let again = associations(&connect, "re-associating at the bound", &instance_id, &queue_id).await;
    assert_eq!(
        again, actual,
        "case re-associating at the bound: expected the same {quota} associations, got {}",
        again.len()
    );
}
