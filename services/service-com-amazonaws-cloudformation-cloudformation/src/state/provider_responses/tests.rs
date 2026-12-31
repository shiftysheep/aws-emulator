// SPDX-License-Identifier: CC0-1.0

//! The unit tests of [`super`]: what becomes of a custom resource provider's answer that
//! reaches this store BEFORE the deployment that sent the request has written down the wait
//! that answer releases.
//!
//! RULE under test: **the custom resource protocol is asynchronous in both directions — the
//! request is handed to the provider while the deployment walk is still going, and the
//! provider may answer the moment it has it — so the answer to a request this service sent
//! settles that resource WHENEVER it arrives, before or after the wait for it is written
//! down, and only a write presenting the signature of the `ResponseURL` published for that
//! request answers it at all.**
//!
//! The rows differ along what the rule generalises over: the ORDER the answer and the wait
//! reach the store in, what the answer SAYS (a success, a failure with its reason, the
//! `Data` it carries), which request and resource the write names, the signature it presents,
//! and how many answers for unopened waits one stack is holding.

use super::*;
use crate::state::provisioning::custom_resource;
use crate::state::provisioning::Stabilising;
use crate::state::stabilising::Awaited;
use crate::state::stack::StoredStack;

/// The Region every stack of these tests lives in, and the account its ARNs name.
const REGION: &str = "us-east-1";
const ACCOUNT: &str = "000000000000";

/// The `ResourceType` a custom resource of these tests is declared with, and the state a
/// resource is reported in while its provider has not answered.
const CUSTOM_TYPE: &str = "Custom::Probe";
const IN_PROGRESS: &str = "CREATE_IN_PROGRESS";

/// The signature the `ResponseURL` of a request is published under, and one a write may
/// present instead of it.
const PUBLISHED_SIGNATURE: &str = "0123456789abcdef0123456789abcdef";
const ANOTHER_SIGNATURE: &str = "fedcba9876543210fedcba9876543210";

/// A stack ARN of this Region, which is what a response target names the stack by.
fn stack_id(name: &str) -> String {
    format!("arn:aws:cloudformation:{REGION}:{ACCOUNT}:stack/{name}/0123")
}

/// The `ResponseURL` published for one request, in the shape this service publishes one: the
/// plane's own path, and the signing query whose `X-Amz-Signature` is what the write is held
/// to.
fn response_url(stack: &str, logical_id: &str, request_id: &str, signature: &str) -> String {
    format!(
        "https://127.0.0.1:9297{path}?X-Amz-Algorithm=AWS4-HMAC-SHA256&\
         {signature_parameter}={signature}",
        path = custom_resource::response_path(&stack_id(stack), logical_id, request_id),
        signature_parameter = custom_resource::SIGNATURE_PARAMETER,
    )
}

/// One answer a provider PUTs: the status it reports, the physical id it names the resource
/// by, the reason a failure carries and the name-value pairs it publishes.
fn answer(status: &str, physical_id: &str, reason: Option<&str>, data: &[(&str, &str)]) -> ProviderResponse {
    ProviderResponse {
        status: status.to_string(),
        physical_resource_id: physical_id.to_string(),
        reason: reason.map(str::to_string),
        data: data
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect(),
        unread: false,
    }
}

/// The wait one custom resource's create opens, carrying the request its answer releases.
fn wait_for(logical_id: &str, request_id: &str, response_url: &str) -> Stabilising {
    Stabilising {
        awaited: Awaited::Ready,
        logical_id: logical_id.to_string(),
        resource_type: CUSTOM_TYPE.to_string(),
        physical_resource_id: String::new(),
        reported_state: IN_PROGRESS.to_string(),
        provider_request: Some(ProviderRequest {
            request_type: custom_resource::request_type::CREATE.to_string(),
            request_id: request_id.to_string(),
            physical_resource_id: None,
            properties: ::serde_json::json!({}),
            old_properties: None,
            response_url: response_url.to_string(),
        }),
        awaited_operation: None,
    }
}

/// A store holding one stack of this Region, under the ARN [`stack_id`] gives it.
fn store_holding(name: &str) -> ComAmazonawsCloudformationCloudformationState {
    let mut state = ComAmazonawsCloudformationCloudformationState::default();
    state.stacks.push(StoredStack::new(
        stack_id(name),
        name.to_string(),
        None,
        ::std::time::SystemTime::now(),
    ));
    state
}

/// The target one write names.
fn target(stack: &str, logical_id: &str, request_id: &str) -> ResponseTarget {
    ResponseTarget {
        stack_id: stack_id(stack),
        logical_resource_id: logical_id.to_string(),
        request_id: request_id.to_string(),
    }
}

/// The answer the barrier for `logical_id` carries, for a store that holds one stack.
fn carried(
    state: &ComAmazonawsCloudformationCloudformationState,
    stack: &str,
    logical_id: &str,
) -> Option<ProviderResponse> {
    state
        .resolve(REGION, &stack_id(stack))
        .expect("the stack is in the store")
        .stabilisations
        .iter()
        .find(|barrier| barrier.logical_id == logical_id)
        .expect("the wait was written down")
        .provider_response
        .clone()
}

/// One row of the ORDER table: what the provider answered, and whether its answer reached the
/// store before or after the wait it releases was written down.
struct Row {
    case: &'static str,
    logical_id: &'static str,
    request_id: &'static str,
    /// Whether the wait is written down BEFORE the answer arrives, which is the order a
    /// provider that takes its time answers in.
    wait_first: bool,
    answered: ProviderResponse,
}

fn order_rows() -> Vec<Row> {
    vec![
        Row {
            case: "a success that arrives before the wait is written down",
            logical_id: "EarlySuccess",
            request_id: "11111111-2222-3333-4444-555555555555",
            wait_first: false,
            answered: answer("SUCCESS", "probe-early", None, &[("Key", "value")]),
        },
        Row {
            case: "a failure, with its reason, that arrives before the wait is written down",
            logical_id: "EarlyFailure",
            request_id: "22222222-3333-4444-5555-666666666666",
            wait_first: false,
            answered: answer("FAILED", "probe-failed", Some("the provider refused"), &[]),
        },
        Row {
            case: "a success carrying several name-value pairs, before the wait",
            logical_id: "EarlyData",
            request_id: "33333333-4444-5555-6666-777777777777",
            wait_first: false,
            answered: answer(
                "SUCCESS",
                "probe-data",
                None,
                &[("First", "one"), ("Second", "two"), ("Third", "three")],
            ),
        },
        Row {
            case: "a success that arrives after the wait is written down",
            logical_id: "LateSuccess",
            request_id: "44444444-5555-6666-7777-888888888888",
            wait_first: true,
            answered: answer("SUCCESS", "probe-late", None, &[]),
        },
        Row {
            case: "a failure that arrives after the wait is written down",
            logical_id: "LateFailure",
            request_id: "55555555-6666-7777-8888-999999999999",
            wait_first: true,
            answered: answer("FAILED", "probe-late-failed", Some("refused later"), &[]),
        },
    ]
}

/// RULE: whichever order the answer and the wait reach the store in, the wait ends up
/// carrying the provider's own answer — so the resource settles on what the provider said
/// rather than running its window out.
#[test]
fn an_answer_settles_its_wait_whichever_order_the_two_arrive_in() {
    for row in order_rows() {
        let stack = "order-of-arrival";
        let mut state = store_holding(stack);
        let url = response_url(stack, row.logical_id, row.request_id, PUBLISHED_SIGNATURE);
        let wait = wait_for(row.logical_id, row.request_id, &url);
        let target = target(stack, row.logical_id, row.request_id);
        let now = ::std::time::SystemTime::now();
        let expected_outcome = if row.wait_first {
            ResponseOutcome::Recorded
        } else {
            ResponseOutcome::Held
        };
        if row.wait_first {
            state
                .resolve_mut(REGION, &stack_id(stack))
                .expect("the stack is in the store")
                .record_stabilisations(::std::slice::from_ref(&wait), now);
        }
        let outcome = state.record_provider_response(
            REGION,
            &target,
            row.answered.clone(),
            Some(PUBLISHED_SIGNATURE),
        );
        assert_eq!(
            outcome, expected_outcome,
            "case {:?}: expected the write to be {expected_outcome:?}, got {outcome:?}",
            row.case
        );
        if !row.wait_first {
            state
                .resolve_mut(REGION, &stack_id(stack))
                .expect("the stack is in the store")
                .record_stabilisations(&[wait], now);
        }
        assert_eq!(
            carried(&state, stack, row.logical_id),
            Some(row.answered.clone()),
            "case {:?}: the wait must carry the provider's answer, got {:?}",
            row.case,
            carried(&state, stack, row.logical_id)
        );
    }
}

/// One row of the ADDRESSING table: a write that arrives before the wait is written down and
/// names something other than the request that wait is for, or presents another signature.
struct Misaddressed {
    case: &'static str,
    /// What the write names, against the wait's own `("Resource", request id)`.
    written_logical_id: &'static str,
    written_request_id: &'static str,
    /// The signature the write presents, or `None` for a write presenting none.
    presented: Option<&'static str>,
}

fn misaddressed_rows() -> Vec<Misaddressed> {
    vec![
        Misaddressed {
            case: "another request of the same resource",
            written_logical_id: "Resource",
            written_request_id: "99999999-9999-9999-9999-999999999999",
            presented: Some(PUBLISHED_SIGNATURE),
        },
        Misaddressed {
            case: "the same request id under another resource",
            written_logical_id: "OtherResource",
            written_request_id: "66666666-7777-8888-9999-000000000000",
            presented: Some(PUBLISHED_SIGNATURE),
        },
        Misaddressed {
            case: "the request's own address under another signature",
            written_logical_id: "Resource",
            written_request_id: "66666666-7777-8888-9999-000000000000",
            presented: Some(ANOTHER_SIGNATURE),
        },
        Misaddressed {
            case: "the request's own address under no signature at all",
            written_logical_id: "Resource",
            written_request_id: "66666666-7777-8888-9999-000000000000",
            presented: None,
        },
    ]
}

/// RULE: only the answer to THAT request, presented under the signature its own `ResponseURL`
/// was published with, releases a wait — so a write naming another request, another resource,
/// or carrying another signature leaves the wait exactly as unanswered as it was.
#[test]
fn a_write_that_is_not_that_requests_own_answer_releases_nothing() {
    const AWAITED_REQUEST: &str = "66666666-7777-8888-9999-000000000000";
    for row in misaddressed_rows() {
        let stack = "misaddressed";
        let mut state = store_holding(stack);
        let url = response_url(stack, "Resource", AWAITED_REQUEST, PUBLISHED_SIGNATURE);
        let written = target(stack, row.written_logical_id, row.written_request_id);
        let outcome = state.record_provider_response(
            REGION,
            &written,
            answer("SUCCESS", "forged", None, &[]),
            row.presented,
        );
        assert_eq!(
            outcome,
            ResponseOutcome::Held,
            "case {:?}: a write for a wait nothing has written down is held, got {outcome:?}",
            row.case
        );
        state
            .resolve_mut(REGION, &stack_id(stack))
            .expect("the stack is in the store")
            .record_stabilisations(
                &[wait_for("Resource", AWAITED_REQUEST, &url)],
                ::std::time::SystemTime::now(),
            );
        let carried = carried(&state, stack, "Resource");
        assert!(
            carried.is_none(),
            "case {:?}: the wait must still be unanswered, got {carried:?}",
            row.case
        );
    }
}

/// RULE: what one stack holds for waits nobody has written down is bounded, and the answers
/// it is still holding are the newest of them — so a flood of writes about requests no wait
/// carries cannot size this store, and the answer to a request a walk is about to write down
/// is still there for it.
#[test]
fn what_is_held_for_unopened_waits_is_bounded_and_keeps_the_newest() {
    let stack = "bounded-hold";
    let mut state = store_holding(stack);
    let flood = MAX_HELD_RESPONSES + 8;
    for index in 0..flood {
        let request_id = format!("00000000-0000-0000-0000-{index:012}");
        let outcome = state.record_provider_response(
            REGION,
            &target(stack, "Resource", &request_id),
            answer("SUCCESS", &format!("held-{index}"), None, &[]),
            Some(PUBLISHED_SIGNATURE),
        );
        assert_eq!(
            outcome,
            ResponseOutcome::Held,
            "write {index}: a write for a wait nothing has written down is held, got {outcome:?}"
        );
    }
    let held = state
        .resolve(REGION, &stack_id(stack))
        .expect("the stack is in the store")
        .held_provider_responses
        .len();
    assert!(
        held <= MAX_HELD_RESPONSES,
        "the hold is bounded at {MAX_HELD_RESPONSES}, got {held}"
    );
    // The waits are written down afterwards, newest request first: the newest answers are the
    // ones still held, and the oldest fell off.
    for index in 0..flood {
        let request_id = format!("00000000-0000-0000-0000-{index:012}");
        let logical_id = format!("Resource{index}");
        let url = response_url(stack, "Resource", &request_id, PUBLISHED_SIGNATURE);
        // The wait is written under its own logical id so the answers can be told apart; the
        // write that is matched is the one naming `Resource`, which is what the held entries
        // carry, so only the request id tells them apart here.
        let mut wait = wait_for("Resource", &request_id, &url);
        wait.logical_id = "Resource".to_string();
        let taken = state
            .resolve_mut(REGION, &stack_id(stack))
            .expect("the stack is in the store")
            .take_held_provider_response(
                "Resource",
                wait.provider_request.as_ref().expect("the wait carries its request"),
            );
        let newest = index >= flood - MAX_HELD_RESPONSES;
        assert_eq!(
            taken.is_some(),
            newest,
            "{logical_id}: an answer of write {index} is {} held, got {taken:?}",
            if newest { "still" } else { "no longer" }
        );
    }
}
