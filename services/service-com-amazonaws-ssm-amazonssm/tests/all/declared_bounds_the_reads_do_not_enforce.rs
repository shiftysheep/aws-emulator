// SPDX-License-Identifier: CC0-1.0

//! Three bounds this service's MODEL declares and the live service does not enforce
//! server-side, end to end over the awsJson1_1 wire.
//!
//! RULE 1 under test: **a maintenance-window read is not bounded by the NUMBER of filters it
//! carries.** `MaintenanceWindowFilterList` declares `@length` 0..5
//! (`smithy_query(query="operation",operation="DescribeMaintenanceWindows")`), and the live
//! service serves a read carrying MORE filters than that — the page it asked for, narrowed by
//! every filter it stated — rather than refusing it against the list's declared maximum. So the
//! count is bounded nowhere: not by the boundary walk, which enforces a declared length whole or
//! not at all, and not by the handler either, while each filter still NARROWS the result and a
//! key outside the documented set is still refused.
//!
//! RULE 2 under test: **a patch-property read is bounded by the FLOOR of its page size alone.**
//! `DescribePatchProperties$MaxResults` declares `@range` 1..50
//! (`smithy_query(query="operation",operation="DescribePatchProperties")`), and the live service
//! serves a `MaxResults` above that maximum at the size it asked for — the whole value set in one
//! page — while a `MaxResults` under the floor is no page at all and is refused
//! `ValidationException`. It is the rule the sibling patch read of this service already follows
//! for its own page size (`DescribeAvailablePatches`).
//!
//! RULE 3 under test: **the effective-patch read of a patch baseline is bounded the same way.**
//! `DescribeEffectivePatchesForPatchBaselineRequest$MaxResults` targets
//! `PatchBaselineMaxResults`, `@range` 1..100, and the live service serves a page size past that
//! maximum at the size it asked for while refusing one under the floor — the same band the
//! sibling read whose `MaxResults` targets that very shape (`DescribeAvailablePatches`) is held
//! to.
//!
//! Why both matter: a client paging at a documented edge gets its page rather than a hard 400, so
//! an inventory walk does not abort and report an account as holding nothing.
//!
//! The rows differ along what each rule generalises over: for the filter count, WHICH of the six
//! reads that carry `MaintenanceWindowFilterList` is called, how many filters it carries (none,
//! one, the declared maximum, one past it, twice past it) and whether those filters select the
//! records the window holds; for each page size, how far from each published bound the figure
//! sits. Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router — so nothing reaches into the state struct and every read
//! follows the writes that populated it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call_in_region, error_code, error_message, router, REGION};

/// The wire error code every boundary refusal of this service travels with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The declared maximum of `MaintenanceWindowFilterList`, written out here rather than read
/// from the crate so the bound itself is what the assertions are about.
const MAX_DECLARED_FILTERS: usize = 5;

/// The filter counts every read of rule 1 is exercised at: none, one, the declared maximum,
/// one past it — the smallest count that breaks the declared length — and twice past it, so
/// "served past the bound" is not pinned to the one count a recording happened to carry.
const FILTER_COUNTS: [usize; 5] = [
    0,
    1,
    MAX_DECLARED_FILTERS,
    MAX_DECLARED_FILTERS + 1,
    2 * MAX_DECLARED_FILTERS + 1,
];

/// A `MaintenanceWindowExecutionId` of the 8-4-4-4-12 hexadecimal form its shape fixes that no
/// run of a window has minted: a read of its tasks reports an empty page.
const UNKNOWN_EXECUTION_ID: &str = "00000000-0000-0000-0000-000000000000";

/// The longest value one filter may carry (`MaintenanceWindowFilterValue`, `@length` 1..256 —
/// `smithy_query(query="shape",shape="MaintenanceWindowFilterValues")`), written out here rather
/// than read from the crate so the bound itself is what the assertions are about.
const MAX_FILTER_VALUE_CHARS: usize = 256;

/// How a clause states the position inside the filter list the member it is about sits at, which
/// is the shape of a clause only the walk over a filter's OWN members states: the handler's own
/// refusal of an undocumented key names the key instead.
const FILTER_MEMBER_PATH: &str = "at 'filters.";

/// A `MaintenanceWindowTaskId` of the same form that no register has minted.
const UNKNOWN_TASK_ID: &str = "11111111-1111-1111-1111-111111111111";

/// A `WindowTargetId` of the same form that no register has minted.
const UNKNOWN_TARGET_ID: &str = "22222222-2222-2222-2222-222222222222";

/// One read of rule 1's table: the operation, the output member it answers its page in, the
/// members the request must carry beside `Filters`, a filter every record the read reports
/// matches, a filter none of them matches, and how many records each of those two answers.
struct FilteredRead {
    /// The operation name, as `X-Amz-Target` spells it.
    operation: &'static str,
    /// The output member the page is reported in.
    items: &'static str,
    /// The members the model makes required, beside the filters.
    addressed: Value,
    /// A filter whose key the read narrows by and whose values every record it reports carries.
    matching: Value,
    /// A filter whose key the read narrows by and whose values no record carries.
    excluding: Value,
    /// How many records the read reports when every filter matches.
    matched: usize,
    /// An extra value that keeps [`FilteredRead::matching`] matching while making one copy of it
    /// DISTINCT from the next: a filter's values UNION, so a value no record carries widens the
    /// filter without narrowing it. A read whose documented keys select by an instant takes a
    /// padding that is one.
    padding: fn(usize) -> String,
}

/// Padding for a read whose filter values are matched as text.
fn padding_text(index: usize) -> String {
    format!("no-record-carries-this-{index}")
}

/// Padding for a read whose documented keys select by an instant: one far enough back that it
/// selects nothing this suite created.
fn padding_instant(index: usize) -> String {
    format!("1970-01-01T00:00:{index:02}Z")
}

/// Padding for a read that judges its filter VALUES against the statuses an invocation can hold:
/// a status it reports none of, so each copy is widened by a value the read accepts and the
/// copies differ by how many of them they carry.
fn padding_status(_index: usize) -> String {
    "CANCELLED".to_string()
}

/// Create a maintenance window at [`REGION`]'s endpoint and answer the id it minted.
async fn window(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, response) = call_in_region(
        router,
        REGION,
        "CreateMaintenanceWindow",
        &json!({
            "Name": name,
            "Schedule": "cron(0 3 ? * SUN *)",
            "Duration": 2,
            "Cutoff": 1,
            "AllowUnassociatedTargets": false,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the window every read of this case addresses must be created, got \
         {status} {response}"
    );
    response["WindowId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a create reports a WindowId, got {response}"))
        .to_string()
}

/// Register one target with `window_id` and answer the id the service minted for it.
async fn target(router: &MultiServiceRouter, case: &str, window_id: &str, owner: &str) -> String {
    let (status, response) = call_in_region(
        router,
        REGION,
        "RegisterTargetWithMaintenanceWindow",
        &json!({
            "WindowId": window_id,
            "ResourceType": "INSTANCE",
            "OwnerInformation": owner,
            "Targets": [{ "Key": "InstanceIds", "Values": ["i-0123456789abcdef0"] }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the target the filtered read reports must be registered, got {status} \
         {response}"
    );
    response["WindowTargetId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: a register reports a WindowTargetId, got {response}")
        })
        .to_string()
}

/// `count` copies of `filter`, which is a filter list of exactly that length: the filters of one
/// read INTERSECT, so repeating a matching filter leaves what the read reports unchanged and
/// only the COUNT differs between the rows.
fn repeated(filter: &Value, count: usize) -> Value {
    Value::Array((0..count).map(|_| filter.clone()).collect())
}

/// `count` DISTINCT filters that all match: `filter` with values appended from `padding`, one
/// more of them per position. A filter's values union, so the extra values widen each copy
/// without narrowing it, while no two copies are the same filter — so a read that reads a
/// repeated filter once still has every one of these to match its records against.
/// `MaintenanceWindowFilterValues` bounds each VALUE (1..256 characters) and not their number
/// (`smithy_query(query="shape",shape="MaintenanceWindowFilterValues")`), so the appended values
/// break nothing the model declares.
fn distinct(filter: &Value, count: usize, padding: fn(usize) -> String) -> Value {
    Value::Array(
        (0..count)
            .map(|index| {
                let mut one = filter.clone();
                let values = one["Values"]
                    .as_array_mut()
                    .expect("a filter of this table states its values");
                for _ in 0..=index {
                    values.push(json!(padding(index)));
                }
                one
            })
            .collect(),
    )
}

/// One read with `filters`, asserting it was SERVED and answering the records it reported.
async fn served(
    router: &MultiServiceRouter,
    case: &str,
    read: &FilteredRead,
    filters: Value,
) -> Vec<Value> {
    let mut body = read.addressed.clone();
    body["Filters"] = filters;
    let (status, response) = call_in_region(router, REGION, read.operation, &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {} must serve {body}, got {status} {response}",
        read.operation
    );
    let reported = response[read.items].as_array().cloned().unwrap_or_else(|| {
        panic!(
            "case {case:?}: {} answers its page in {}, got {response}",
            read.operation, read.items
        )
    });
    assert!(
        response["NextToken"].is_null() || !reported.is_empty(),
        "case {case:?}: a token is handed out only where a record is waiting past the page, \
         got {response}"
    );
    reported
}

/// RULE 1: every read that carries `MaintenanceWindowFilterList` serves a request whose filter
/// list is longer than the list's declared maximum, answering its page in the output member —
/// and the filters past that maximum still narrow the result.
#[tokio::test]
async fn a_window_read_serves_more_filters_than_the_list_declares() {
    let router = router();
    let case = "the filter-count table";
    let window_name = "filter-count-window";
    let window_id = window(&router, case, window_name).await;
    let owner = "platform";
    target(&router, case, &window_id, owner).await;

    let reads = [
        FilteredRead {
            operation: "DescribeMaintenanceWindows",
            items: "WindowIdentities",
            addressed: json!({}),
            matching: json!({ "Key": "Name", "Values": [window_name] }),
            excluding: json!({ "Key": "Name", "Values": ["no-window-carries-this-name"] }),
            matched: 1,
            padding: padding_text,
        },
        FilteredRead {
            operation: "DescribeMaintenanceWindowTargets",
            items: "Targets",
            addressed: json!({ "WindowId": window_id }),
            matching: json!({ "Key": "OwnerInformation", "Values": [owner] }),
            excluding: json!({ "Key": "WindowTargetId", "Values": [UNKNOWN_TARGET_ID] }),
            matched: 1,
            padding: padding_text,
        },
        FilteredRead {
            operation: "DescribeMaintenanceWindowTasks",
            items: "Tasks",
            addressed: json!({ "WindowId": window_id }),
            // Nothing has been registered as a task of this window, so both filters report the
            // empty page the read answers for a window holding none.
            matching: json!({ "Key": "TaskType", "Values": ["RUN_COMMAND"] }),
            excluding: json!({ "Key": "WindowTaskId", "Values": [UNKNOWN_TASK_ID] }),
            matched: 0,
            padding: padding_text,
        },
        FilteredRead {
            operation: "DescribeMaintenanceWindowExecutions",
            items: "WindowExecutions",
            addressed: json!({ "WindowId": window_id }),
            // The window's schedule has opened no run yet, so the page is empty either way.
            matching: json!({ "Key": "ExecutedAfter", "Values": ["2000-01-01T00:00:00Z"] }),
            excluding: json!({ "Key": "ExecutedBefore", "Values": ["2000-01-01T00:00:00Z"] }),
            matched: 0,
            padding: padding_instant,
        },
        FilteredRead {
            operation: "DescribeMaintenanceWindowExecutionTasks",
            items: "WindowExecutionTaskIdentities",
            addressed: json!({ "WindowExecutionId": UNKNOWN_EXECUTION_ID }),
            matching: json!({ "Key": "STATUS", "Values": ["SUCCESS"] }),
            excluding: json!({ "Key": "STATUS", "Values": ["FAILED"] }),
            matched: 0,
            // The sibling read below judges its `STATUS` values against the statuses an
            // invocation can hold, so both pad with a status these reads accept.
            padding: padding_status,
        },
        FilteredRead {
            operation: "DescribeMaintenanceWindowExecutionTaskInvocations",
            items: "WindowExecutionTaskInvocationIdentities",
            addressed: json!({
                "WindowExecutionId": UNKNOWN_EXECUTION_ID,
                "TaskId": UNKNOWN_TASK_ID,
            }),
            matching: json!({ "Key": "STATUS", "Values": ["SUCCESS"] }),
            excluding: json!({ "Key": "STATUS", "Values": ["FAILED"] }),
            matched: 0,
            padding: padding_status,
        },
    ];

    for read in &reads {
        for count in FILTER_COUNTS {
            let case = format!("{} narrowed by {count} filter(s)", read.operation);
            let reported = served(&router, &case, read, repeated(&read.matching, count)).await;
            assert_eq!(
                reported.len(),
                read.matched,
                "case {case:?}: expected {} record(s) in {}, got {reported:?}",
                read.matched,
                read.items
            );
        }

        // The same counts in DISTINCT filters, so a read that collapses the repetition above
        // still has every one of them to match its records against.
        for count in FILTER_COUNTS {
            let case = format!("{} narrowed by {count} distinct filter(s)", read.operation);
            let filters = distinct(&read.matching, count, read.padding);
            let reported = served(&router, &case, read, filters).await;
            assert_eq!(
                reported.len(),
                read.matched,
                "case {case:?}: expected {} record(s) in {}, got {reported:?}",
                read.matched,
                read.items
            );
        }

        // Past the declared maximum the filters are still APPLIED, not waved through: one
        // filter that selects nothing empties a page the same count of matching filters fills.
        let case = format!(
            "{} narrowed past the declared maximum by a filter that selects nothing",
            read.operation
        );
        let mut filters = repeated(&read.matching, MAX_DECLARED_FILTERS);
        filters
            .as_array_mut()
            .expect("the repeated filters are a list")
            .push(read.excluding.clone());
        let reported = served(&router, &case, read, filters).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: expected an empty {}, got {reported:?}",
            read.items
        );

        // And a key outside the documented set is still refused, however long the list is: the
        // COUNT is what the read no longer judges, not the filters themselves.
        let case = format!(
            "{} narrowed past the declared maximum by a key it does not take",
            read.operation
        );
        let mut filters = repeated(&read.matching, MAX_DECLARED_FILTERS);
        filters
            .as_array_mut()
            .expect("the repeated filters are a list")
            .push(json!({ "Key": "NotAKey", "Values": ["anything"] }));
        let mut body = read.addressed.clone();
        body["Filters"] = filters;
        let (status, response) = call_in_region(&router, REGION, read.operation, &body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: expected 400 {VALIDATION_EXCEPTION}, got {status} {response}"
        );

        // And so are the filter's OWN members: only the list's COUNT came off the boundary, so a
        // value past the longest one `MaintenanceWindowFilterValue` admits and a key shorter
        // than the shortest `MaintenanceWindowFilterKey` admits are each still refused — stated
        // at the position inside the list the member sits at, which is the clause only the walk
        // over the filter's own shape states.
        for (what, broken) in [
            (
                "a filter value past the longest the model admits",
                json!({
                    "Key": read.matching["Key"].clone(),
                    "Values": ["v".repeat(MAX_FILTER_VALUE_CHARS + 1)],
                }),
            ),
            (
                "a filter key shorter than the shortest the model admits",
                json!({ "Key": "", "Values": ["anything"] }),
            ),
        ] {
            let case = format!("{} narrowed past the declared maximum by {what}", read.operation);
            let mut filters = repeated(&read.matching, MAX_DECLARED_FILTERS);
            filters
                .as_array_mut()
                .expect("the repeated filters are a list")
                .push(broken);
            let mut body = read.addressed.clone();
            body["Filters"] = filters;
            let (status, response) = call_in_region(&router, REGION, read.operation, &body).await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, VALIDATION_EXCEPTION),
                "case {case:?}: expected 400 {VALIDATION_EXCEPTION}, got {status} {response}"
            );
            assert!(
                error_message(&response).contains(FILTER_MEMBER_PATH),
                "case {case:?}: expected the clause to be stated at the filter's own position, \
                 got {response}"
            );
        }
    }
}

/// The published floor of `DescribePatchProperties$MaxResults`, written out here rather than
/// read from the crate for the same reason as [`MAX_DECLARED_FILTERS`].
const MAX_RESULTS_FLOOR: i64 = 1;

/// The published ceiling of the same member.
const MAX_RESULTS_CEILING: i64 = 50;

/// The values Windows patches carry for the Microsoft Security Response Center severity, which
/// is a property whose whole value set is shorter than either bound — so a page size at or past
/// the ceiling serves all of it at once.
const MSRC_SEVERITY: &str = "MSRC_SEVERITY";

/// RULE 2: a patch-property read serves every page size from its published floor upwards,
/// including figures past the published ceiling, and refuses only the figures under the floor —
/// which are no page at all.
#[tokio::test]
async fn a_patch_property_read_is_bounded_by_its_page_size_floor_alone() {
    let router = router();
    let body = json!({ "OperatingSystem": "WINDOWS", "Property": MSRC_SEVERITY });

    // The whole value set, read with no page size at all, is what a page past the ceiling must
    // carry in one go.
    let (status, response) = call_in_region(&router, REGION, "DescribePatchProperties", &body).await;
    assert_eq!(
        status, 200,
        "case \"unpaged\": the read must be served, got {status} {response}"
    );
    let whole = response["Properties"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case \"unpaged\": the read reports Properties, got {response}"));
    assert!(
        !whole.is_empty(),
        "case \"unpaged\": this property publishes values, got {response}"
    );

    // Each published bound, one past the ceiling — the smallest figure that breaks the declared
    // range — and figures well past it.
    for max_results in [
        MAX_RESULTS_FLOOR,
        MAX_RESULTS_CEILING,
        MAX_RESULTS_CEILING + 1,
        2 * MAX_RESULTS_CEILING,
        1_000,
    ] {
        let case = format!("MaxResults={max_results}");
        let mut paged = body.clone();
        paged["MaxResults"] = json!(max_results);
        let (status, response) =
            call_in_region(&router, REGION, "DescribePatchProperties", &paged).await;
        assert_eq!(
            status, 200,
            "case {case:?}: this read serves the page size, got {status} {response}"
        );
        let reported = response["Properties"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the read reports Properties, got {response}"));
        let served = usize::try_from(max_results).expect("the page sizes above are positive");
        assert_eq!(
            reported.len(),
            whole.len().min(served),
            "case {case:?}: a page holds at most MaxResults values and no more than the \
             property publishes, got {reported:?} against {whole:?}"
        );
        if served >= whole.len() {
            assert_eq!(
                reported, whole,
                "case {case:?}: a page at least as large as the value set carries all of it, \
                 got {reported:?} against {whole:?}"
            );
            assert!(
                response["NextToken"].is_null(),
                "case {case:?}: nothing is waiting past a page that carried the whole value \
                 set, got {response}"
            );
        }
    }

    // Under the floor there is no page to serve.
    for max_results in [MAX_RESULTS_FLOOR - 1, -1, i64::from(i32::MIN)] {
        let case = format!("MaxResults={max_results}");
        let mut paged = body.clone();
        paged["MaxResults"] = json!(max_results);
        let (status, response) =
            call_in_region(&router, REGION, "DescribePatchProperties", &paged).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: expected 400 {VALIDATION_EXCEPTION}, got {status} {response}"
        );
        assert!(
            response["Properties"].is_null(),
            "case {case:?}: a refusal reports no values, got {response}"
        );
    }
}

/// The published ceiling of `DescribeEffectivePatchesForPatchBaselineRequest$MaxResults`
/// (`PatchBaselineMaxResults`, `@range` 1..100 —
/// `smithy_query(query="operation",operation="DescribeEffectivePatchesForPatchBaseline")`),
/// written out here rather than read from the crate for the same reason as
/// [`MAX_DECLARED_FILTERS`]. Its floor is [`MAX_RESULTS_FLOOR`], the same figure.
const EFFECTIVE_PATCH_CEILING: i64 = 100;

/// RULE 3, the same bound on the effective-patch read of a patch baseline: the live service
/// serves every page size from the published floor upwards, figures past the published ceiling
/// included, and refuses only the figures under the floor. It is the rule the sibling patch
/// reads of this service already follow for their own page sizes (`DescribeAvailablePatches`,
/// whose `MaxResults` targets the SAME shape, and `DescribePatchProperties` above).
#[tokio::test]
async fn an_effective_patch_read_is_bounded_by_its_page_size_floor_alone() {
    let router = router();
    // The baseline the pages are read from is created through the service's own write, so the
    // patches it makes effective are computed from what that create persisted.
    let (status, created) = call_in_region(
        &router,
        REGION,
        "CreatePatchBaseline",
        &json!({
            "Name": "EffectivePatches.PageSize",
            "OperatingSystem": "WINDOWS",
            "ApprovedPatches": ["KB2042456"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the baseline the pages are read from must be created, got {status} {created}"
    );
    let baseline_id = created["BaselineId"]
        .as_str()
        .unwrap_or_else(|| panic!("a create reports a BaselineId, got {created}"))
        .to_string();
    let body = json!({ "BaselineId": baseline_id });

    // How many patches the baseline makes effective at all, read with no page size: a page at
    // or past that count carries every one of them.
    let (status, response) = call_in_region(
        &router,
        REGION,
        "DescribeEffectivePatchesForPatchBaseline",
        &body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"unpaged\": the read must be served, got {status} {response}"
    );
    let whole = response["EffectivePatches"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_else(|| {
            panic!("case \"unpaged\": the read reports EffectivePatches, got {response}")
        });

    // Each published bound, one past the ceiling — the smallest figure that breaks the declared
    // range — and figures well past it.
    for max_results in [
        MAX_RESULTS_FLOOR,
        EFFECTIVE_PATCH_CEILING,
        EFFECTIVE_PATCH_CEILING + 1,
        2 * EFFECTIVE_PATCH_CEILING,
        10_000,
    ] {
        let case = format!("MaxResults={max_results}");
        let mut paged = body.clone();
        paged["MaxResults"] = json!(max_results);
        let (status, response) = call_in_region(
            &router,
            REGION,
            "DescribeEffectivePatchesForPatchBaseline",
            &paged,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: this read serves the page size, got {status} {response}"
        );
        let reported = response["EffectivePatches"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_else(|| {
                panic!("case {case:?}: the read reports EffectivePatches, got {response}")
            });
        let served = usize::try_from(max_results).expect("the page sizes above are positive");
        assert_eq!(
            reported,
            whole.min(served),
            "case {case:?}: a page holds at most MaxResults patches and no more than the \
             baseline makes effective ({whole}), got {reported}"
        );
        if served >= whole {
            assert!(
                response["NextToken"].is_null(),
                "case {case:?}: nothing is waiting past a page that carried every effective \
                 patch, got {}",
                response["NextToken"]
            );
        }
    }

    // Under the floor there is no page to serve, and the clause states the floor the member
    // declares rather than the ceiling it does not enforce.
    for max_results in [MAX_RESULTS_FLOOR - 1, -1, i64::from(i32::MIN)] {
        let case = format!("MaxResults={max_results}");
        let mut paged = body.clone();
        paged["MaxResults"] = json!(max_results);
        let (status, response) = call_in_region(
            &router,
            REGION,
            "DescribeEffectivePatchesForPatchBaseline",
            &paged,
        )
        .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: expected 400 {VALIDATION_EXCEPTION}, got {status} {response}"
        );
        let message = error_message(&response);
        assert!(
            message.contains("greater than or equal to 1") && !message.contains("less than"),
            "case {case:?}: expected the floor clause alone, got {message:?}"
        );
        assert!(
            response["EffectivePatches"].is_null(),
            "case {case:?}: a refusal reports no patches, got {response}"
        );
    }
}
