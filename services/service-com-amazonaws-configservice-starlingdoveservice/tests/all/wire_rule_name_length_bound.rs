// SPDX-License-Identifier: CC0-1.0

//! The length bound the wire applies to a value naming ONE Config rule, end to end.
//!
//! The rule pinned here: a member of this API that names a Config rule admits a value up to
//! the PUBLISHED bound of such a name — `ConfigRuleName`'s own `@length(1, 128)`
//! (`smithy_query(query="shape", shape="ConfigRuleName")`) — whatever narrower alias the
//! model carries that member against, so
//!
//! * a name longer than the alias admits and inside the published bound is ACCEPTED and
//!   RESOLVED, answered with the operation's own not-found rather than with a constraint
//!   refusal, and a name that resolves is served;
//! * a name past the published bound is refused with THAT bound in the clause, since the
//!   clause is the only place the API tells a caller the limit.
//!
//! The table spans what the rule generalises over: which operation carries the name and
//! whether it carries it directly or as an element of the conformance-pack rule-name FILTER
//! (both member positions the model carries against `StringWithCharLimit64`,
//! `@length(1, 64)` — `smithy_query(query="operation",
//! operation="GetComplianceDetailsByConfigRule,DeleteEvaluationResults")` and
//! `smithy_query(query="shape", shape="ConformancePackConfigRuleNames")`), and how long the
//! submitted name is: one past the alias, well past it, AT the published bound, one past the
//! published bound and well past it.
//!
//! Every case drives the emulator the way a client does — an `awsJson1_1` `POST /` through
//! the same `MultiServiceRouter` the production router builds — reusing the `Emulator`
//! harness `config_setup_and_rule_loop` defines.

use serde_json::{json, Value};

use crate::config_setup_and_rule_loop::{managed_rule, with_recorder_and_channel, Emulator};

/// The `@length` maximum of the alias this model carries those members against
/// (`smithy_query(query="shape", shape="StringWithCharLimit64")`: `@length(1, 64)`), which
/// the wire does not apply.
const ALIAS_MAX: usize = 64;

/// The published bound of a Config rule NAME, which the wire does apply
/// (`smithy_query(query="shape", shape="ConfigRuleName")`: `@length(1, 128)`).
const PUBLISHED_MAX: usize = 128;

/// The conformance pack none of these cases creates, so a request whose filter the wire
/// admits is answered about the PACK.
const ABSENT_PACK: &str = "no-such-pack";

/// The set an element of the conformance-pack rule-name filter has to satisfy, as the clause
/// about that member nests it: the published bound, the smallest length the set bounds, the
/// character rule and the requirement that an element be present.
const FILTER_ELEMENT_SET: &str =
    "Member must satisfy constraint: [Member must have length less than or equal to 128, \
     Member must have length greater than or equal to 0, Member must satisfy regular \
     expression pattern: [A-Za-z0-9-_]+, Member must not be null]";

/// Where one operation carries the rule name, and what the operation answers for a name the
/// wire admits that names nothing.
#[derive(Clone, Copy)]
enum Carried {
    /// Directly, at the operation's own `ConfigRuleName` member.
    AtTheNameMember,
    /// As an element of `Filters.ConfigRuleNames`, beside the pack the read is about.
    InTheConformancePackFilter,
}

/// One operation of the table: its name, where it carries the rule name, and the error code
/// and message a name the wire ADMITS is answered with.
struct Surface {
    operation: &'static str,
    carried: Carried,
    resolved_code: &'static str,
}

/// Every operation whose rule-name member the model carries against the narrower alias.
const SURFACES: [Surface; 4] = [
    Surface {
        operation: "GetComplianceDetailsByConfigRule",
        carried: Carried::AtTheNameMember,
        resolved_code: "NoSuchConfigRuleException",
    },
    Surface {
        operation: "DeleteEvaluationResults",
        carried: Carried::AtTheNameMember,
        resolved_code: "NoSuchConfigRuleException",
    },
    Surface {
        operation: "DescribeConformancePackCompliance",
        carried: Carried::InTheConformancePackFilter,
        resolved_code: "NoSuchConformancePackException",
    },
    Surface {
        operation: "GetConformancePackComplianceDetails",
        carried: Carried::InTheConformancePackFilter,
        resolved_code: "NoSuchConformancePackException",
    },
];

impl Surface {
    /// One request of this operation naming `name` as its Config rule.
    fn naming(&self, name: &str) -> Value {
        match self.carried {
            Carried::AtTheNameMember => json!({ "ConfigRuleName": name }),
            Carried::InTheConformancePackFilter => json!({
                "ConformancePackName": ABSENT_PACK,
                "Filters": { "ConfigRuleNames": [name] },
            }),
        }
    }

    /// The message a name the wire ADMITS is answered with: the operation's own not-found,
    /// about the rule the request named or about the pack the read is of.
    fn resolved_message(&self, name: &str) -> String {
        match self.carried {
            Carried::AtTheNameMember => format!(
                "The ConfigRule '{name}' provided in the request is invalid. Please check the \
                 configRule name."
            ),
            Carried::InTheConformancePackFilter => {
                format!("No such conformance pack exists. Conformance Pack(s): {ABSENT_PACK}")
            }
        }
    }

    /// The clause a name PAST the published bound is refused with: the value and the member
    /// where the name is carried directly, and the whole element set at the filter member.
    fn refusal_message(&self, name: &str) -> String {
        match self.carried {
            Carried::AtTheNameMember => format!(
                "1 validation error detected: Value '{name}' at 'configRuleName' failed to \
                 satisfy constraint: Member must have length less than or equal to \
                 {PUBLISHED_MAX}"
            ),
            Carried::InTheConformancePackFilter => format!(
                "1 validation error detected: Value '[{name}]' at 'filters.configRuleNames' \
                 failed to satisfy constraint: {FILTER_ELEMENT_SET}"
            ),
        }
    }
}

/// Call `operation` and read back the status, the error code and the message.
async fn answered(emulator: &Emulator, operation: &str, body: &Value) -> (u16, String, String) {
    let (status, parsed) = emulator.call(operation, body).await;
    let code = parsed
        .get("__type")
        .and_then(Value::as_str)
        .map(|wire| wire.rsplit('#').next().unwrap_or(wire))
        .unwrap_or("<none>")
        .to_string();
    let message = parsed
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<none>")
        .to_string();
    (status, code, message)
}

/// A rule name of `length` characters, written with characters Config writes rule names
/// with.
fn name_of(length: usize) -> String {
    "r".repeat(length)
}

#[tokio::test]
async fn a_rule_name_inside_the_published_bound_is_resolved_rather_than_refused() {
    // Lengths the wire admits: one past the alias, well past it, and exactly at the
    // published bound.
    let admitted: [(&str, usize); 3] = [
        ("one character past the alias", ALIAS_MAX + 1),
        ("well past the alias", ALIAS_MAX + 29),
        ("at the published bound", PUBLISHED_MAX),
    ];

    let emulator = Emulator::new();
    for surface in &SURFACES {
        for (case, length) in admitted {
            let case = format!("{} with a name {case}", surface.operation);
            let name = name_of(length);
            let (status, code, message) =
                answered(&emulator, surface.operation, &surface.naming(&name)).await;
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (
                    400,
                    surface.resolved_code,
                    surface.resolved_message(&name).as_str()
                ),
                "case {case:?}: expected the name to be resolved rather than refused, got \
                 {status} {code} with {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_rule_name_past_the_published_bound_is_refused_stating_that_bound() {
    // Lengths past the bound: one character past it, and well past it.
    let refused: [(&str, usize); 2] = [
        ("one character past the published bound", PUBLISHED_MAX + 1),
        ("well past the published bound", PUBLISHED_MAX + 97),
    ];

    let emulator = Emulator::new();
    for surface in &SURFACES {
        for (case, length) in refused {
            let case = format!("{} with a name {case}", surface.operation);
            let name = name_of(length);
            let (status, code, message) =
                answered(&emulator, surface.operation, &surface.naming(&name)).await;
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (
                    400,
                    "ValidationException",
                    surface.refusal_message(&name).as_str()
                ),
                "case {case:?}: expected the clause to state the bound the wire applies, got \
                 {status} {code} with {message:?}"
            );
            // The alias's own maximum is never what the clause advertises.
            assert!(
                !message.contains(&format!("equal to {ALIAS_MAX}")),
                "case {case:?}: expected the published bound rather than the alias's, got \
                 {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_rule_carrying_such_a_name_is_read_back_through_the_compliance_read() {
    // The other half of "accepted": a rule whose name is longer than the alias admits is
    // created and then READ through the very operation whose member carries the alias, so
    // the name is admitted rather than merely refused in another way.
    let emulator = Emulator::new();
    with_recorder_and_channel(&emulator).await;
    for (case, length) in [
        ("one character past the alias", ALIAS_MAX + 1),
        ("at the published bound", PUBLISHED_MAX),
    ] {
        let name = name_of(length);
        emulator.ok("PutConfigRule", &managed_rule(&name)).await;

        let reported = emulator
            .ok(
                "GetComplianceDetailsByConfigRule",
                &json!({ "ConfigRuleName": &name }),
            )
            .await;
        assert_eq!(
            reported["EvaluationResults"],
            json!([]),
            "case {case:?}: expected the created rule to be readable by its own name, got \
             {reported}"
        );

        // And the delete of its results reaches the rule rather than a refusal.
        let deleted = emulator
            .ok(
                "DeleteEvaluationResults",
                &json!({ "ConfigRuleName": &name }),
            )
            .await;
        assert_eq!(
            deleted,
            json!({}),
            "case {case:?}: expected the delete to reach the rule, got {deleted}"
        );
    }
}

#[tokio::test]
async fn nothing_else_about_those_members_is_relaxed() {
    let emulator = Emulator::new();

    // The member's `@length` MINIMUM keeps its refusal.
    let (status, code, message) = answered(
        &emulator,
        "DeleteEvaluationResults",
        &json!({ "ConfigRuleName": "" }),
    )
    .await;
    let expected = "1 validation error detected: Value '' at 'configRuleName' failed to \
                    satisfy constraint: Member must have length greater than or equal to 1";
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (400, "ValidationException", expected),
        "case \"an empty rule name\": expected the minimum to stand, got {status} {code} with \
         {message:?}"
    );

    // So does the bound on HOW MANY names the conformance-pack filter may carry
    // (`smithy_query(query="shape", shape="ConformancePackConfigRuleNames")`:
    // `@length(0, 10)`), which is a bound on the list rather than on a name.
    const FILTER_NAMES_MAX: usize = 10;
    let names: Vec<String> = (0..=FILTER_NAMES_MAX)
        .map(|index| format!("rule-{index}"))
        .collect();
    let (status, code, message) = answered(
        &emulator,
        "DescribeConformancePackCompliance",
        &json!({
            "ConformancePackName": ABSENT_PACK,
            "Filters": { "ConfigRuleNames": names },
        }),
    )
    .await;
    let expected = format!(
        "1 validation error detected: Value '[{}]' at 'filters.configRuleNames' failed to \
         satisfy constraint: Member must have length less than or equal to {FILTER_NAMES_MAX}",
        names.join(", "),
    );
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (400, "ValidationException", expected.as_str()),
        "case \"one name past the filter's own maximum\": expected the list bound to stand, \
         got {status} {code} with {message:?}"
    );

    // And a bound on ANOTHER member of the same request keeps its own maximum: the pack
    // name is bounded at 256 (`smithy_query(query="shape", shape="ConformancePackName")`).
    let long_pack = format!("p{}", "a".repeat(256));
    let (status, code, message) = answered(
        &emulator,
        "DescribeConformancePackCompliance",
        &json!({ "ConformancePackName": long_pack }),
    )
    .await;
    let expected = format!(
        "1 validation error detected: Value '{long_pack}' at 'conformancePackName' failed to \
         satisfy constraint: Member must have length less than or equal to 256"
    );
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (400, "ValidationException", expected.as_str()),
        "case \"a pack name past its own maximum\": expected that member's own bound, got \
         {status} {code} with {message:?}"
    );
}
