// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS the refusal of a read whose scope reaches past the
//! caller's own account — driven end-to-end over the wire (`awsJson1_0`)
//! through the same multi-service router the emulator boots.
//!
//! The rule under test: the `message` of the 403 `AccessDeniedException` an
//! organization-scoped reader answers names the data THAT operation serves
//! ("Cannot get <the operation's data> for member accounts of the
//! organization."), followed by the one reason clause the refusal class shares —
//! the caller's account is not the organization's management account. A refused
//! read is never told it cannot get data a DIFFERENT operation of this service
//! serves.
//!
//! The three readers that refuse for this missing view are the ones that declare
//! the modelled `AccessDeniedException` and resolve a scope over accounts
//! (`smithy_query(query="operation",
//! operation="ListEnrollmentStatuses,ListRecommendations,ListRecommendationSummaries")`),
//! and each serves its own data: the enrollment statuses of an organization's
//! accounts, a list of recommendations, and a concise representation of savings
//! estimates — the summaries of those recommendations.
//!
//! The table's rows differ in which operation is called and so which data is
//! asked for, in the member the scope reaches past the caller with (an account
//! id, the organization flag, one other account, two, or the caller's own
//! account beside another's), and in what else the request sets beside it.

use serde_json::{json, Value};

use crate::cost_optimization_hub::{
    call, error_code, management_account_router, member_account_router, router,
};

/// Accounts of the organization that are not the caller: twelve digits, which is
/// what the `AccountId` shape's `^[0-9]{12}$` pattern admits.
const OTHER_ACCOUNT: &str = "444455556666";
const SECOND_OTHER_ACCOUNT: &str = "777788889999";

/// The refusal each reader words, written out here as a client reads it off the
/// wire: the data that operation serves, then the shared reason clause.
const ENROLLMENT_STATUSES_DENIAL: &str =
    "Cannot get enrollment statuses for member accounts of the organization. This is because your \
     account is not the management account of the organization.";
const RECOMMENDATIONS_DENIAL: &str =
    "Cannot get recommendations for member accounts of the organization. This is because your \
     account is not the management account of the organization.";
const RECOMMENDATION_SUMMARIES_DENIAL: &str =
    "Cannot get recommendation summaries for member accounts of the organization. This is because \
     your account is not the management account of the organization.";

/// The clause every refusal of this class shares: the reason the caller cannot
/// have the data, which is the same whichever data was asked for.
const SHARED_REASON: &str =
    "This is because your account is not the management account of the organization.";

/// The data each reader serves, as its own refusal names it — so a refusal can
/// be checked for naming data that belongs to another reader.
const DATA_NOUNS: [(&str, &str); 3] = [
    ("ListEnrollmentStatuses", "enrollment statuses"),
    ("ListRecommendations", "recommendations"),
    ("ListRecommendationSummaries", "recommendation summaries"),
];

/// One refused read: the request, and the sentence the service answers it with.
struct Case {
    /// What the row is called in every assertion about it.
    name: &'static str,
    /// The operation called.
    operation: &'static str,
    /// The request body, whose scope reaches past the caller's own account.
    body: Value,
    /// The whole `message` the 403 carries.
    expected: &'static str,
}

/// Every refused read of the table, for a caller whose account is `caller`.
fn cases(caller: &str) -> Vec<Case> {
    vec![
        Case {
            name: "the organization's enrollment statuses",
            operation: "ListEnrollmentStatuses",
            body: json!({"includeOrganizationInfo": true}),
            expected: ENROLLMENT_STATUSES_DENIAL,
        },
        Case {
            name: "another account's enrollment status",
            operation: "ListEnrollmentStatuses",
            body: json!({"accountId": OTHER_ACCOUNT, "maxResults": 10}),
            expected: ENROLLMENT_STATUSES_DENIAL,
        },
        Case {
            name: "another account's recommendations",
            operation: "ListRecommendations",
            body: json!({"filter": {"accountIds": [OTHER_ACCOUNT]}}),
            expected: RECOMMENDATIONS_DENIAL,
        },
        Case {
            name: "two other accounts' recommendations",
            operation: "ListRecommendations",
            body: json!({
                "filter": {"accountIds": [OTHER_ACCOUNT, SECOND_OTHER_ACCOUNT]},
                "includeAllRecommendations": true,
                "maxResults": 25
            }),
            expected: RECOMMENDATIONS_DENIAL,
        },
        Case {
            name: "the caller's own account beside another's recommendations",
            operation: "ListRecommendations",
            body: json!({"filter": {"accountIds": [caller, OTHER_ACCOUNT]}}),
            expected: RECOMMENDATIONS_DENIAL,
        },
        Case {
            name: "another account's recommendation summaries",
            operation: "ListRecommendationSummaries",
            body: json!({"groupBy": "Region", "filter": {"accountIds": [OTHER_ACCOUNT]}}),
            expected: RECOMMENDATION_SUMMARIES_DENIAL,
        },
        Case {
            name: "two other accounts' recommendation summaries, with a metric",
            operation: "ListRecommendationSummaries",
            body: json!({
                "groupBy": "AccountId",
                "filter": {"accountIds": [OTHER_ACCOUNT, SECOND_OTHER_ACCOUNT]},
                "metrics": ["SavingsPercentage"]
            }),
            expected: RECOMMENDATION_SUMMARIES_DENIAL,
        },
        Case {
            name: "the caller's own account beside another's recommendation summaries",
            operation: "ListRecommendationSummaries",
            body: json!({
                "groupBy": "ActionType",
                "filter": {"accountIds": [caller, OTHER_ACCOUNT]}
            }),
            expected: RECOMMENDATION_SUMMARIES_DENIAL,
        },
    ]
}

/// RULE: each refusal names the data the REFUSED operation serves, and no other
/// operation's data, beside the one reason clause the class shares.
///
/// Asserted for the two ways a caller is not the organization's management
/// account: a store that records no organization at all, which is where every
/// client of a freshly booted emulator starts, and one that records the caller
/// as a member of an organization managed by another account.
#[tokio::test]
async fn every_organization_view_refusal_names_the_data_its_own_operation_serves() {
    let caller = engine::emulator_account_id();
    for (role, router) in [
        ("no organization recorded", router()),
        ("a member of another's organization", member_account_router()),
    ] {
        for case in cases(caller) {
            let name = case.name;
            let operation = case.operation;
            let (status, payload) = call(&router, operation, &case.body).await;
            assert_eq!(
                status, 403,
                "case {role} / {name:?} {operation}: expected HTTP 403, got {status} with \
                 {payload}"
            );
            let code = error_code(&payload);
            assert_eq!(
                code, "AccessDeniedException",
                "case {role} / {name:?} {operation}: expected AccessDeniedException, got {code:?} \
                 in {payload}"
            );
            let message = payload["message"].as_str().unwrap_or_default();
            assert_eq!(
                message, case.expected,
                "case {role} / {name:?} {operation}: expected the refusal {:?}, got {message:?}",
                case.expected
            );
            // The half that names the data is this operation's own: a refused
            // read is never told it cannot get another operation's data.
            for (other_operation, other_data) in DATA_NOUNS {
                if other_operation == operation {
                    continue;
                }
                assert!(
                    !message.contains(other_data),
                    "case {role} / {name:?} {operation}: expected a refusal naming no \
                     {other_operation} data, got {other_data:?} in {message:?}"
                );
            }
            // And the half that gives the reason is the class's one wording.
            assert!(
                message.ends_with(SHARED_REASON),
                "case {role} / {name:?} {operation}: expected the refusal to end with \
                 {SHARED_REASON:?}, got {message:?}"
            );
        }
    }
}

/// RULE (the same one from the other side): the management account of the
/// organization is SERVED these very reads, so the wording above is the refusal
/// of a missing permission and not a refusal every caller meets.
#[tokio::test]
async fn the_management_account_is_served_the_reads_the_refusal_words() {
    let router = management_account_router();
    for case in cases(engine::emulator_account_id()) {
        let (status, payload) = call(&router, case.operation, &case.body).await;
        assert_eq!(
            status, 200,
            "case {:?} {}: expected the management account served, got {status} with {payload}",
            case.name, case.operation
        );
    }
}
