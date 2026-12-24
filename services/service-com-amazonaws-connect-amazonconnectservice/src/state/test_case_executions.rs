// SPDX-License-Identifier: CC0-1.0

//! The test-case executions of an instance: the records a listing of them pages over, the
//! filters it applies, and the status values this service accepts for one.
//!
//! One concern, so one file. The store is keyed by execution id on the instance the
//! executions belong to, the same way every other resource that lives inside an instance is
//! kept, so an instance's delete drops its executions with it. `StartTestCaseExecution` —
//! still a scaffold of its own — is what writes a record here; until it does, an instance
//! holds none and a listing of a resolved instance reports an empty page, which is what its
//! store says.
//!
//! The accepted STATUS set is this module's other half, and it is wider than the model's own
//! enum: see [`TEST_CASE_EXECUTION_STATUS_VALUES`].

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::ops::types::TestCaseExecution;

use super::{to_date_time, InstanceRecord};

/// The `TestCaseExecutionStatus` values this service accepts and enumerates, in the order it
/// enumerates them.
///
/// The model's own enum carries five
/// (`smithy_query(query="shape",shape="TestCaseExecutionStatus")` -> INITIATED, PASSED,
/// FAILED, IN_PROGRESS, STOPPED), and the recorded refusal of an off-set value enumerates SIX
/// — these — so the on-disk enum is stale against the service's wire and `PROCESSING` is a
/// value a caller may filter by. The set is stated here, once, because it is both what the
/// filter accepts and what the refusal of a value outside it enumerates: a request carrying
/// one of these reaches the listing, and any other value is refused in the validation envelope
/// quoting this very list.
pub const TEST_CASE_EXECUTION_STATUS_VALUES: &[&str] = &[
    "IN_PROGRESS",
    "INITIATED",
    "STOPPED",
    "PASSED",
    "PROCESSING",
    "FAILED",
];

/// Whether `value` is one of the statuses this service accepts
/// ([`TEST_CASE_EXECUTION_STATUS_VALUES`]). Compared exactly: the model's enum values are
/// upper-case tokens and a differently-cased spelling is a different value.
#[must_use]
pub fn is_test_case_execution_status(value: &str) -> bool {
    TEST_CASE_EXECUTION_STATUS_VALUES.contains(&value)
}

/// The page size `ListTestCaseExecutions` uses when the caller sends no `MaxResults`: its
/// page-size member documents no default
/// (`smithy_query(query="operation",operation="ListTestCaseExecutions")` -> "The maximum
/// number of results to return per page."), so the modelled maximum of the shape it targets
/// stands in (`MaxResult100` -> range 1..100).
pub const LIST_TEST_CASE_EXECUTIONS_DEFAULT_PAGE_SIZE: usize = 100;

/// The `@length` maximum this plane APPLIES to a `TestCaseId`, which is narrower than the one its
/// member publishes.
///
/// The on-disk member declares `@length` max 500
/// (`smithy_query(query="shape",shape="TestCaseId")`), and the recorded refusals of this plane
/// state the clause at 256 — for the identifier a START addresses and for the one a LISTING
/// filters by alike — so 256 is the bound the service applies and the one its envelope names. A
/// value inside it satisfies the member either way, so nothing the model admits is refused that
/// the service accepts; the narrower bound is simply the one that is real.
pub const TEST_CASE_ID_APPLIED_MAX_LENGTH: usize = 256;

/// The member path this plane's refusal names a `TestCaseId` by, as the validation envelope spells
/// it: the member in lowerCamel, which is also its `@httpQuery` name where a request carries it in
/// the query string.
pub const TEST_CASE_ID_PARAMETER: &str = "testCaseId";

/// Whether `test_case_id` is longer than the bound this plane applies to it
/// ([`TEST_CASE_ID_APPLIED_MAX_LENGTH`]).
///
/// Counted in CHARACTERS, as a Smithy `@length` on a string is
/// (`aws_smithy_schema_server::constraints`), so the one rule reads the same here as it would at
/// the request boundary.
#[must_use]
pub fn test_case_id_past_its_bound(test_case_id: &str) -> bool {
    test_case_id.chars().count() > TEST_CASE_ID_APPLIED_MAX_LENGTH
}

/// The member path this plane's refusal names a `ClientToken` by, as the validation envelope
/// spells it: the member in lowerCamel, the same spelling [`TEST_CASE_ID_PARAMETER`] takes.
pub const CLIENT_TOKEN_PARAMETER: &str = "clientToken";

/// The `@length` MINIMUM this plane applies to a `ClientToken`, which is narrower than the one its
/// member publishes.
///
/// The on-disk member declares `@length` min 0 (`smithy_query(query="shape",shape="ClientToken")`
/// -> length min 0 max 500), and the recorded refusals of this plane state the clause at 1 — so the
/// idempotency token a START is validated with has to hold a character, and one holding none is
/// refused ahead of every lookup rather than read as no token at all. A value inside the bound
/// satisfies the member either way, so nothing the model admits is refused that the service
/// accepts.
pub const CLIENT_TOKEN_APPLIED_MIN_LENGTH: usize = 1;

/// The expression this plane applies to that same member, which its member publishes none of: the
/// union of the non-space and the space classes, repeated — so the expression admits every value
/// holding at least one character, whatever those characters are, and no other. The recorded
/// refusals of this plane state it beside the bound above, so a token holding no characters breaks
/// BOTH requirements and is refused in one envelope stating both clauses.
pub const CLIENT_TOKEN_APPLIED_PATTERN: &str = r"[\S\s]+";

/// The `@length` MAXIMUM this plane applies to that same member, which is narrower than the one it
/// publishes.
///
/// The on-disk member declares `@length` max 500, and the recorded refusals of this plane state the
/// clause at 256 — the same bound it applies to the identifier of a test case
/// ([`TEST_CASE_ID_APPLIED_MAX_LENGTH`]), so this plane holds the strings a START carries to one
/// length whichever member they travel in. A value inside it satisfies the member either way, so
/// nothing the model admits is refused that the service accepts; the narrower bound is simply the
/// one that is real, and it is applied here rather than at the request boundary
/// (`skip_validation` on `ClientToken` in `crate::ops::types`) so that a token past the published
/// 500 is refused with the bound the service states rather than the one the model declares.
pub const CLIENT_TOKEN_APPLIED_MAX_LENGTH: usize = 256;

/// The clauses this plane's validation states for the `client_token` a START carried, in the order
/// this service states a member's requirements in — the `@length` maximum, then its minimum, then
/// the expression (`crate::state::attribute_name_requirement` states the same three in that order)
/// — and none at all for a token that satisfies all of them.
///
/// A request that names NO token is held to the same two requirements, because the request type
/// this plane validates carries the token either way: `@idempotencyToken` is a member a CLIENT
/// fills in, so a request that reaches the service without one carries a token holding no
/// characters rather than no token at all, and the recorded refusals of this plane state both
/// clauses for it. The value that satisfies this member is therefore one holding at least one
/// character, and nothing else does.
///
/// Each clause is the shared envelope's ([`super::constraint_violation_clause`]) over the shared
/// requirement sentence for the rule it broke, so this states WHICH requirements the plane applies
/// and nothing about how a clause reads.
#[must_use]
pub fn client_token_clauses(client_token: Option<&str>) -> Vec<String> {
    let token = client_token.unwrap_or_default();
    let mut clauses = Vec::new();
    if token.chars().count() > CLIENT_TOKEN_APPLIED_MAX_LENGTH {
        clauses.push(super::constraint_violation_clause(
            CLIENT_TOKEN_PARAMETER,
            &super::length_at_most_rule(CLIENT_TOKEN_APPLIED_MAX_LENGTH),
        ));
    }
    if token.chars().count() < CLIENT_TOKEN_APPLIED_MIN_LENGTH {
        clauses.push(super::constraint_violation_clause(
            CLIENT_TOKEN_PARAMETER,
            &super::length_at_least_rule(CLIENT_TOKEN_APPLIED_MIN_LENGTH),
        ));
    }
    if !::service_common::unapplied_patterns::modelled_pattern_admits(
        CLIENT_TOKEN_APPLIED_PATTERN,
        token,
    ) {
        clauses.push(super::constraint_violation_clause(
            CLIENT_TOKEN_PARAMETER,
            &::service_common::validation_message::requirement(
                ::aws_smithy_schema_server::constraints::ViolationKind::Pattern(
                    CLIENT_TOKEN_APPLIED_PATTERN.to_string(),
                ),
            ),
        ));
    }
    clauses
}

/// The clauses this plane's validation states for the members of a START, in the order the model
/// declares those members — the identifier of the test case, then the idempotency token — or none
/// at all for a request whose members it admits.
///
/// ONE request is refused ONCE, however many requirements of however many members it broke, so the
/// clauses are gathered here and stated in one envelope: the caller is told everything it has to
/// correct rather than one thing per round trip. Both members are judged AHEAD of every lookup the
/// operation makes, because a request this layer refused never reached the service that would do
/// the looking up.
#[must_use]
pub fn start_test_case_execution_clauses(
    test_case_id: &str,
    client_token: Option<&str>,
) -> Vec<String> {
    let mut clauses = Vec::new();
    if test_case_id_past_its_bound(test_case_id) {
        clauses.push(super::constraint_violation_clause(
            TEST_CASE_ID_PARAMETER,
            &super::length_at_most_rule(TEST_CASE_ID_APPLIED_MAX_LENGTH),
        ));
    }
    clauses.extend(client_token_clauses(client_token));
    clauses
}

/// One test-case execution of an instance, as this service records it.
#[derive(Debug, Clone)]
pub struct TestCaseExecutionRecord {
    /// `TestCaseExecutionId`: this execution's identifier, and this record's key in the
    /// instance.
    pub id: String,
    /// `TestCaseId`: the test case this execution ran.
    pub test_case_id: String,
    /// The name of that test case, which a listing filters by (`TestCaseName`) and no output
    /// member reports.
    pub test_case_name: String,
    /// The execution's status, one of [`TEST_CASE_EXECUTION_STATUS_VALUES`].
    pub status: String,
    /// When the execution started — the instant both time filters compare against.
    pub started_at: SystemTime,
    /// When it finished, for an execution that has.
    pub ended_at: Option<SystemTime>,
    /// The execution's tags, in deterministic order.
    pub tags: BTreeMap<String, String>,
}

impl TestCaseExecutionRecord {
    /// This record as the modelled summary a listing reports.
    #[must_use]
    pub fn to_summary(&self) -> TestCaseExecution {
        TestCaseExecution {
            start_time: Some(to_date_time(self.started_at)),
            end_time: self.ended_at.map(to_date_time),
            test_case_execution_id: Some(self.id.clone()),
            test_case_id: Some(self.test_case_id.clone()),
            test_case_execution_status: Some(self.status.clone()),
            tags: super::tags_out(&self.tags),
        }
    }
}

/// The filters a listing of test-case executions narrows an instance's records by, as the
/// request carried them.
///
/// Every member is optional and each is applied independently, so a request that carries none
/// pages over every execution of the instance.
#[derive(Debug, Default, Clone, Copy)]
pub struct TestCaseExecutionFilters<'a> {
    /// `TestCaseId`: keep only the executions of that test case.
    pub test_case_id: Option<&'a str>,
    /// `TestCaseName`: keep only the executions of the test case with that name.
    pub test_case_name: Option<&'a str>,
    /// `StartTime`, in epoch milliseconds: keep only the executions that started AFTER this
    /// instant, as that member documents ("Filter executions that started after this time").
    pub started_after: Option<i64>,
    /// `EndTime`, in epoch milliseconds: keep only the executions that started BEFORE this
    /// instant, as that member documents ("Filter executions that started before this time").
    pub started_before: Option<i64>,
    /// `Status`: keep only the executions in that status.
    pub status: Option<&'a str>,
}

impl InstanceRecord {
    /// This instance's test-case executions that `filters` keeps, each paired with its
    /// execution id as the pagination key, in ascending id order.
    ///
    /// A pure read of the store: the page a listing reports is cut out of this by
    /// [`super::paginate`], and nothing here changes what a later caller sees.
    #[must_use]
    pub fn test_case_execution_entries(
        &self,
        filters: TestCaseExecutionFilters<'_>,
    ) -> Vec<(String, TestCaseExecution)> {
        self.test_case_executions
            .iter()
            .filter(|(_, record)| {
                filters
                    .test_case_id
                    .is_none_or(|wanted| record.test_case_id == wanted)
                    && filters
                        .test_case_name
                        .is_none_or(|wanted| record.test_case_name == wanted)
                    && filters.status.is_none_or(|wanted| record.status == wanted)
                    && filters
                        .started_after
                        .is_none_or(|after| epoch_milliseconds(record.started_at) > after)
                    && filters
                        .started_before
                        .is_none_or(|before| epoch_milliseconds(record.started_at) < before)
            })
            .map(|(id, record)| (id.clone(), record.to_summary()))
            .collect()
    }
}

/// `at` as the epoch milliseconds the modelled `EpochMilliseconds` filters are expressed in.
fn epoch_milliseconds(at: SystemTime) -> i64 {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The accepted set is the model's five plus the one the recorded refusal enumerates, and
    /// nothing else: a value of another spelling, or of another case, is not one of them.
    #[test]
    fn the_accepted_status_set_is_the_recorded_one() {
        for accepted in [
            "INITIATED",
            "PASSED",
            "FAILED",
            "IN_PROGRESS",
            "STOPPED",
            "PROCESSING",
        ] {
            assert!(
                is_test_case_execution_status(accepted),
                "case {accepted:?}: expected accepted, got refused"
            );
        }
        for refused in ["FINISHED", "processing", "In_Progress", "", "COMPLETED"] {
            assert!(
                !is_test_case_execution_status(refused),
                "case {refused:?}: expected refused, got accepted"
            );
        }
        assert_eq!(
            TEST_CASE_EXECUTION_STATUS_VALUES.len(),
            6,
            "the accepted set has six members, got {TEST_CASE_EXECUTION_STATUS_VALUES:?}"
        );
    }
}
