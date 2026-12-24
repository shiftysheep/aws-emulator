// SPDX-License-Identifier: CC0-1.0

//! The GAP the applied class closes, pinned on this model's own expression.
//!
//! [`super::whole_value_patterns`] states the class CloudTrail's validator holds an OPAQUE
//! member to, because the expression the model publishes for one (`.*`) merely generalises it.
//! The rows here pin the two halves of that difference through the shared reader's own public
//! answers: the request boundary COMPILES that expression (so it is applied there at all), and
//! its search admits every value — a line terminator among them — which is why the class is
//! stated beside it.
//!
//! It is this service's share of that rule, as `super::rpc_target` is of the target rule: the
//! rule itself lives in `service_common::unapplied_patterns`, and what is pinned here is the
//! answer for the expression this model declares — so a model refresh that changed it would
//! fail here rather than silently change which requests are refused.

/// The expression this model gives its opaque members, quoted from the model
/// (`smithy_query(query="shape", shape="PaginationToken")`).
const OPEN_EXPRESSION: &str = ".*";

/// RULE: the boundary compiles this model's open expression, so the boundary APPLIES it — and
/// its search admits every value, line terminators included, which is exactly what the class
/// stated beside it refuses.
///
/// The rows span where a line terminator sits in the value, which terminator it is, and a
/// value carrying none, so what is pinned is the difference between the two readings rather
/// than one value's answer.
#[test]
fn the_boundarys_search_admits_what_the_applied_class_refuses() {
    assert!(
        ::service_common::unapplied_patterns::applied_at_the_boundary(OPEN_EXPRESSION),
        "case \"the open expression\": the boundary must compile {OPEN_EXPRESSION:?}, since what \
         it decides differently is the CLASS and not whether it decides at all"
    );

    // (case, the value)
    let rows = [
        ("a line feed inside the value", "zq7\nmw4p"),
        ("a line feed leading the value", "\nzq7mw4p"),
        ("a line feed closing the value", "zq7mw4p\n"),
        ("a carriage return inside the value", "zq7\rmw4p"),
        ("line feeds alone", "\n\n\n\n"),
        ("no line terminator at all", "zq7mw4p"),
    ];
    for (case, value) in rows {
        assert!(
            ::service_common::unapplied_patterns::modelled_pattern_admits(OPEN_EXPRESSION, value),
            "case {case:?}: the boundary's SEARCH admits every value for {OPEN_EXPRESSION:?}, \
             got a refusal for {value:?}"
        );
    }
}
