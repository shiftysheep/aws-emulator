// SPDX-License-Identifier: CC0-1.0

//! RULE: a run the host's own bound stopped ENDS — the code it stopped cannot keep the engine
//! thread alive by catching what the engine raises at it — so the run slot that code held
//! comes back and later callers are still served.
//!
//! The bound is enforced from outside the guest: the engine asks the host's latch as it works
//! (`crate::state::function_runtime`'s interrupt handler), and the latch stays breached once
//! it is breached, so every later check answers "over" too. What a function does with the
//! exception the engine raises on such a check therefore cannot change the run's ANSWER — the
//! latch is host state no guest reaches — and it cannot change the run's END either: the
//! engine's stop is not a catchable failure of the guest's own, so a `catch` or a `finally`
//! around the code that was stopped does not resume it.
//!
//! That is the property this suite pins, because the run SLOT is owned by the engine thread:
//! only a run that ends gives its slot back, and the slots are shared by every function of the
//! process. A stop a guest could swallow would hold one for the life of the process, so a
//! handful of such calls would answer every later caller with a run that did not happen. The
//! rows differ along WHERE the guest tries to swallow the stop — a catch around the loop, a
//! catch inside a loop that starts over, a `finally` that loops again, and a catch that
//! re-enters the engine through another frame — and the suite then drives more such runs than
//! the module holds slots before asserting an ordinary function is still served.

use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::emulator;
use crate::function_lifecycle::{create_function, Create};
use crate::function_test_run::{test_function, VIEWER_REQUEST_EVENT};

/// More runs than `crate::state::function_runtime`'s `MAX_CONCURRENT_RUNS` (4) slots, so the
/// table alone would exhaust them if a stopped run never gave its slot back.
const ESCAPING_RUNS: usize = 5;

/// The document a result reports for a run that produced no event object.
const EMPTY_EVENT_OBJECT: &str = "{}";

/// Create the function `name` with `code` and answer the version token of its `DEVELOPMENT`
/// stage, which is the version a test of that stage is checked against.
async fn created(router: &MultiServiceRouter, name: &str, code: &str) -> String {
    let answer = create_function(
        router,
        &Create {
            case: "a function that tries to outlive its bound",
            name: name.to_string(),
            comment: "runs under test".to_string(),
            runtime: "cloudfront-js-2.0",
            code: code.as_bytes().to_vec(),
            associations: Vec::new(),
            tags: Vec::new(),
        }
        .xml(),
    )
    .await;
    assert_eq!(
        answer.status, 201,
        "the create of {name} must answer HTTP 201, got {} with {}",
        answer.status, answer.raw
    );
    answer.header("etag").to_string()
}

/// The ways a function can try to swallow the engine's stop, each of them code that never
/// returns on its own.
fn escaping_code() -> [(&'static str, &'static str); ESCAPING_RUNS] {
    [
        (
            "a catch around a loop that never returns",
            "function handler(event) { try { while (true) { } } catch (e) { } }\n",
        ),
        (
            "a catch inside a loop that starts the loop over",
            "function handler(event) {\n\
             \x20   for (;;) { try { while (true) { } } catch (e) { } }\n\
             }\n",
        ),
        (
            "a finally that loops again",
            "function handler(event) {\n\
             \x20   try { while (true) { } } finally { while (true) { } }\n\
             }\n",
        ),
        (
            "a catch that re-enters the engine through another frame",
            "function handler(event) {\n\
             \x20   var spin = function () { while (true) { } };\n\
             \x20   for (;;) { try { spin(); } catch (e) { try { spin(); } catch (e2) { } } }\n\
             }\n",
        ),
        (
            "a catch that swallows the stop and keeps allocating",
            "function handler(event) {\n\
             \x20   var held = [];\n\
             \x20   for (;;) { try { held.push(new Array(1000).fill(7)); } catch (e) { } }\n\
             }\n",
        ),
    ]
}

/// The `FunctionErrorMessage` and `FunctionOutput` one test reported.
async fn tested(router: &MultiServiceRouter, name: &str, etag: &str, case: &str) -> (String, String) {
    let answer = test_function(router, name, None, VIEWER_REQUEST_EVENT.as_bytes(), etag).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected HTTP 200 from the test, got {} with {}",
        answer.status, answer.raw
    );
    let result = answer.root();
    let message = result
        .text_at("FunctionErrorMessage")
        .unwrap_or_else(|| panic!("case {case}: the result carries no FunctionErrorMessage: {}", answer.raw))
        .to_string();
    let output = result
        .text_at("FunctionOutput")
        .unwrap_or_else(|| panic!("case {case}: the result carries no FunctionOutput: {}", answer.raw))
        .to_string();
    (message, output)
}

#[tokio::test]
async fn a_run_the_bound_stopped_ends_and_gives_its_slot_back() {
    let router = emulator();

    for (index, (case, code)) in escaping_code().into_iter().enumerate() {
        let name = format!("escaping_{index}");
        let etag = created(&router, &name, code).await;
        let (message, output) = tested(&router, &name, &etag, case).await;
        // The run's answer is the host's latch, whatever the guest did with the exception:
        // the function is reported as stopped and it produced no event object.
        assert!(
            message.contains("stopped"),
            "case {case}: expected the run to be reported as stopped, got {message:?}"
        );
        assert_eq!(
            output, EMPTY_EVENT_OBJECT,
            "case {case}: a stopped run produces no event object, got {output}"
        );
    }

    // Every one of those runs ended, so the slots they held came back: an ordinary function
    // is served, rather than answered as a run that could not happen.
    let case = "an ordinary function after the runs that tried to outlive their bound";
    let etag = created(
        &router,
        "served_after",
        "function handler(event) { event.request.uri = '/new'; return event.request; }\n",
    )
    .await;
    let (message, output) = tested(&router, "served_after", &etag, case).await;
    assert_eq!(
        message, "",
        "case {case}: expected a served run to report no error, got {message:?}"
    );
    assert!(
        output.contains("/new"),
        "case {case}: expected the event object the handler returned, got {output}"
    );
}
