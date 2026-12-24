// SPDX-License-Identifier: CC0-1.0

//! The INSTANTS an integration's answer carries, and the form a `Task` state's result
//! reports each of them in.
//!
//! An `awsJson` answer carries a timestamp as epoch SECONDS with a fractional part, which
//! is not the form either client a task's call is made with reports: the OPTIMIZED
//! integration's result is the literal SDK response of the call, whose date type is whole
//! epoch MILLISECONDS, while the AWS SDK integration family renders the instant itself, as
//! the millisecond-precision ISO 8601 text every other instant this service writes into a
//! string is rendered in ([`crate::state::asl::iso_at_millis`]). So the two families report
//! one answer's instant in two forms, and WHICH members of an answer are instants at all is
//! the invoked model's own fact, stated per integration ([`INSTANT_MEMBERS`]).
//!
//! Pure: the conversion is the answer's own value in another form, so it is pinned by this
//! module's own tests and by [`super::tests`].

use super::*;

/// The members of an integration's RESPONSE that carry an INSTANT, named by the
/// spelling the invoked model gives them.
///
/// The members are the invoked model's own, which this crate cannot read for another
/// service, so there is one entry per integration and a later entry is added beside
/// them rather than guessed at; an integration with no entry converts nothing, and its
/// answer's instants reach the result in the form that service's own wire protocol carried
/// them in. Keyed by
/// the service's ARN namespace and the action a `Resource` names, which both families
/// spell the same way, because what a member of an answer HOLDS is the invoked
/// operation's own fact however the `Resource` that named it was written.
const INSTANT_MEMBERS: &[(&str, &[&str])] = &[
    // `StartExecution`'s output is `executionArn` and `startDate`, "the date the
    // execution is started", a Timestamp
    // (`smithy_query(query="operation",operation="StartExecution,DescribeExecution,
    // StartSyncExecution")` on this crate's own model, which carries the three entries
    // below).
    ("states:startExecution", &["startDate"]),
    // `DescribeExecution` reports the instants the run began and ended at and the one a
    // redrive of it began at: `startDate`, `stopDate` and `redriveDate`, each a Timestamp.
    (
        "states:describeExecution",
        &["startDate", "stopDate", "redriveDate"],
    ),
    // `StartSyncExecution` answers the run it performed, which began and ended inside the
    // call: `startDate` and `stopDate`.
    ("states:startSyncExecution", &["startDate", "stopDate"]),
    // `StopExecution`'s output is the `stopDate` alone, "the date the execution is
    // stopped".
    ("states:stopExecution", &["stopDate"]),
];

/// The members of the integration `integration`'s answer that carry an instant
/// ([`INSTANT_MEMBERS`]); empty for an integration no entry names.
pub(super) fn instant_members(integration: &str) -> &'static [&'static str] {
    members_of(INSTANT_MEMBERS, integration)
}

/// `document` with each of `members` reported as the family `family` renders an instant.
///
/// The instant is the ANSWER's own either way: only the form it is written in differs,
/// and a member the answer did not carry — or carried as something other than a number
/// this can read as an instant — is left exactly as it came back.
#[must_use]
pub fn in_instants(document: Value, members: &[&str], family: Family) -> Value {
    if members.is_empty() {
        return document;
    }
    let Value::Object(mut carried) = document else {
        return document;
    };
    for member in members {
        // The member is read under both spellings a response may carry it in, as the
        // request's own members are ([`MemberCase`]).
        for spelling in [
            MemberCase::LowerCamel.spell(member),
            MemberCase::Pascal.spell(member),
        ] {
            let Some(seconds) = carried.get(&spelling).and_then(Value::as_f64) else {
                continue;
            };
            let Some(millis) = epoch_millis(seconds) else {
                continue;
            };
            carried.insert(spelling, rendered(millis, family));
        }
    }
    Value::Object(carried)
}

/// The instant `millis` milliseconds after the epoch, as the client serving `family`
/// renders one.
fn rendered(millis: i64, family: Family) -> Value {
    match family {
        // The literal SDK response of the call, whose date type is whole epoch
        // milliseconds.
        Family::Optimized => Value::Number(millis.into()),
        // The instant itself, in the one millisecond-precision ISO 8601 rendering this
        // service writes an instant into a string with.
        Family::AwsSdk => Value::String(crate::state::asl::iso_at_millis(millis)),
    }
}

/// The whole number of MILLISECONDS the wire figure `seconds` names, or `None` for a
/// figure that names no instant this can report — one past the range an exact integer
/// covers ([`MAX_EPOCH_MILLIS`]), and one that is not finite at all: such a value is
/// left exactly as the answer carried it rather than reported as an instant it is not.
fn epoch_millis(seconds: f64) -> Option<i64> {
    let millis = (seconds * MILLIS_PER_SECOND).round();
    (millis.is_finite() && millis.abs() < MAX_EPOCH_MILLIS).then_some(millis as i64)
}

/// How many milliseconds one second holds, which is the whole of the conversion
/// between the wire form of a timestamp and the SDK's.
const MILLIS_PER_SECOND: f64 = 1_000.0;

/// The largest figure of milliseconds this conversion reports: 2^53, the last integer
/// a double holds exactly, so a value past it is left as it came back rather than
/// reported as an integer it is not. It is some 285 000 years from the epoch, far past
/// any instant a service answers.
const MAX_EPOCH_MILLIS: f64 = 9_007_199_254_740_992.0;

#[cfg(test)]
mod tests {
    use super::*;

    /// One row: what a failing assertion calls it, the members to convert, the answer as
    /// it came back, and what each family's result reports.
    type Row = (
        &'static str,
        &'static [&'static str],
        Value,
        Value,
        Value,
    );

    /// RULE: a member the entry names is reported as the instant it is — whole epoch
    /// milliseconds for the optimized integration's SDK response, and the
    /// millisecond-precision ISO 8601 text for the AWS SDK family — and every other
    /// member, and every value that is no instant, exactly as the answer carried it.
    ///
    /// The rows differ along what the rule generalises over: a fractional figure, a whole
    /// one, the epoch itself, both spellings the member may come back under, several
    /// members at once, a member the answer does not carry, one carrying something that is
    /// not a number, and a figure past the range an exact integer covers.
    #[test]
    fn each_instant_is_reported_in_the_form_its_family_renders() {
        let rows: [Row; 9] = [
            (
                "a timestamp carrying a fractional second",
                &["startDate"],
                ::serde_json::json!({"executionArn": "arn:e", "startDate": 1_793_241_840.725}),
                ::serde_json::json!({"executionArn": "arn:e", "startDate": 1_793_241_840_725i64}),
                ::serde_json::json!({
                    "executionArn": "arn:e",
                    "startDate": "2026-10-29T02:44:00.725Z",
                }),
            ),
            (
                "a whole number of seconds",
                &["startDate"],
                ::serde_json::json!({"startDate": 1_793_241_840i64}),
                ::serde_json::json!({"startDate": 1_793_241_840_000i64}),
                ::serde_json::json!({"startDate": "2026-10-29T02:44:00.000Z"}),
            ),
            (
                "the epoch itself",
                &["startDate"],
                ::serde_json::json!({"startDate": 0}),
                ::serde_json::json!({"startDate": 0}),
                ::serde_json::json!({"startDate": "1970-01-01T00:00:00.000Z"}),
            ),
            (
                "the member under the integration's own spelling",
                &["startDate"],
                ::serde_json::json!({"StartDate": 1.5}),
                ::serde_json::json!({"StartDate": 1_500i64}),
                ::serde_json::json!({"StartDate": "1970-01-01T00:00:01.500Z"}),
            ),
            (
                "several members of one answer",
                &["startDate", "stopDate"],
                ::serde_json::json!({"StartDate": 1.5, "StopDate": 2.25}),
                ::serde_json::json!({"StartDate": 1_500i64, "StopDate": 2_250i64}),
                ::serde_json::json!({
                    "StartDate": "1970-01-01T00:00:01.500Z",
                    "StopDate": "1970-01-01T00:00:02.250Z",
                }),
            ),
            (
                "a member the answer does not carry",
                &["startDate"],
                ::serde_json::json!({"executionArn": "arn:e"}),
                ::serde_json::json!({"executionArn": "arn:e"}),
                ::serde_json::json!({"executionArn": "arn:e"}),
            ),
            (
                "a member carrying something that is not a number",
                &["startDate"],
                ::serde_json::json!({"startDate": "2026-10-28T20:13:41Z"}),
                ::serde_json::json!({"startDate": "2026-10-28T20:13:41Z"}),
                ::serde_json::json!({"startDate": "2026-10-28T20:13:41Z"}),
            ),
            (
                "a figure past the range an exact integer covers",
                &["startDate"],
                ::serde_json::json!({"startDate": 1.0e300}),
                ::serde_json::json!({"startDate": 1.0e300}),
                ::serde_json::json!({"startDate": 1.0e300}),
            ),
            (
                "an integration whose entry names no member",
                &[],
                ::serde_json::json!({"startDate": 1.5}),
                ::serde_json::json!({"startDate": 1.5}),
                ::serde_json::json!({"startDate": 1.5}),
            ),
        ];

        for (case, members, answer, optimized, sdk) in rows {
            for (family, expected) in [
                (Family::Optimized, &optimized),
                (Family::AwsSdk, &sdk),
            ] {
                let reported = in_instants(answer.clone(), members, family);
                assert_eq!(
                    reported, *expected,
                    "case {case:?} ({family:?}): expected {expected}, got {reported}"
                );
            }
        }
    }

    /// RULE: the catalogue names the instants of each operation of this service a task's
    /// result carries, under the key both families spell the action by.
    ///
    /// The rows are the operations of this service the catalogue carries, plus one
    /// integration it names no instant for.
    #[test]
    fn the_catalogue_names_each_operations_own_instants() {
        let rows: [(&str, &str, &[&str]); 5] = [
            ("the start of a nested execution", "states:startExecution", &["startDate"]),
            (
                "the read of one, which also reports when it stopped",
                "states:describeExecution",
                &["startDate", "stopDate", "redriveDate"],
            ),
            (
                "the synchronous start, which answers the run it performed",
                "states:startSyncExecution",
                &["startDate", "stopDate"],
            ),
            (
                "the stop of one, whose answer is the instant it stopped",
                "states:stopExecution",
                &["stopDate"],
            ),
            ("an integration whose answer carries no instant", "events:putEvents", &[]),
        ];
        for (case, integration, expected) in rows {
            let named = instant_members(integration);
            assert_eq!(
                named, expected,
                "case {case:?}: expected {expected:?}, got {named:?}"
            );
        }
    }
}
