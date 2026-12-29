// SPDX-License-Identifier: CC0-1.0

//! The ORDER the clauses about ONE custom-key-store member are stated in, driven end-to-end
//! over the awsJson1_1 wire.
//!
//! # The rule under test
//!
//! When one submitted value breaks BOTH the expression its member is held to and a `@length`
//! bound that member declares, the refusal is ONE `ValidationException` of two clauses, and
//! the clause about the EXPRESSION is stated before the clause about the bound — at every
//! member of the custom-key-store operations, whichever bound the value broke and whether the
//! expression is one the model declares or a character class the front door publishes
//! (`crate::service::stated_clause_order`,
//! `crate::service::published_character_classes`).
//!
//! The rows differ along what the rule generalises over: the operation that carries the
//! member, the member and the shape it targets, whether its expression is the model's own
//! `@pattern` or a published class, which bound the value broke (the floor and the ceiling),
//! and how many members one request breaks at once. The members' constraints are the model's
//! (`smithy_query(query="shape",shape="CustomKeyStoreNameType,CustomKeyStoreIdType,\
//! CloudHsmClusterIdType")`: `@length(1..256)` with no `@pattern`, `@length(1..64)` with no
//! `@pattern`, and `@length(19..24)` with `@pattern("^cluster-[2-7a-zA-Z]{11,16}$")`).

use serde_json::{json, Value};

use super::harness::{call, error_code, error_message, one_violation, router, REGION};

/// A custom key store id of a legal length naming no store this account holds: a row whose
/// subject member is some OTHER member carries it, so the refusal under test is the one the
/// row is about and nothing is looked up.
const STORE_ID: &str = "cks-1234567890abcdef0";

/// The expression a clause quotes for a custom key store's NAME: printable ASCII, the class
/// the front door publishes for `CustomKeyStoreNameType`.
const NAME_CLASS: &str = "[ -~]+";

/// The expression a clause quotes for a custom key store's ID: ASCII, the class the front
/// door publishes for `CustomKeyStoreIdType`.
const ID_CLASS: &str = r"^\p{ASCII}+$";

/// The expression a clause quotes for a CloudHSM cluster id: the model's own `@pattern`,
/// published without the whole-value pair.
const CLUSTER_EXPRESSION: &str = "cluster-[2-7a-zA-Z]{11,16}";

/// A cluster id one character under the 19 its shape admits, whose eleven-to-sixteen
/// character tail is only ten characters long — so it breaks the floor and the expression at
/// once.
const SHORT_CLUSTER_ID: &str = "cluster-ABCDEFGHIJ";

/// The clause a refusal states for a value outside an expression.
fn pattern_clause(value: &str, member: &str, expression: &str) -> String {
    format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: Member must satisfy \
         regular expression pattern: {expression}"
    )
}

/// The clause a refusal states for a value shorter or longer than a bound.
fn length_clause(value: &str, member: &str, requirement: &str) -> String {
    format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: Member must have \
         {requirement}"
    )
}

/// The aggregate envelope `clauses` are counted and joined in.
fn stated(clauses: &[String]) -> String {
    if let [only] = clauses {
        return one_violation(only);
    }
    format!(
        "{} validation errors detected: {}",
        clauses.len(),
        clauses.join("; ")
    )
}

/// A value breaking a member's expression and one of its `@length` bounds is refused with the
/// expression clause first and the bound clause second.
#[tokio::test]
async fn an_expression_clause_precedes_the_bound_clause_of_the_same_member() {
    let router = router();

    // A new name one character past the 256 its shape admits, every character of which is
    // outside the printable-ASCII class too, so it breaks the ceiling and the class at once.
    let long_name = "\u{7f}".repeat(257);
    let short_cluster = SHORT_CLUSTER_ID;
    // A name holding a tab: inside both bounds, outside the class — the contrast row, so a
    // clause about the class is shown to stand on its own rather than only beside a bound.
    let tabbed_name = "a\tstore";

    // (case, the operation, the request, the clauses in the order the refusal states them)
    let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            "an empty new name: the class, then its floor",
            "UpdateCustomKeyStore",
            json!({"CustomKeyStoreId": STORE_ID, "NewCustomKeyStoreName": ""}),
            vec![
                pattern_clause("", "newCustomKeyStoreName", NAME_CLASS),
                length_clause("", "newCustomKeyStoreName", "length greater than or equal to 1"),
            ],
        ),
        (
            // The CEILING of the same member falls behind the class as well, so the order is
            // the member's and not the bound's.
            "a new name past its ceiling: the class, then its ceiling",
            "UpdateCustomKeyStore",
            json!({"CustomKeyStoreId": STORE_ID, "NewCustomKeyStoreName": &long_name}),
            vec![
                pattern_clause(&long_name, "newCustomKeyStoreName", NAME_CLASS),
                length_clause(
                    &long_name,
                    "newCustomKeyStoreName",
                    "length less than or equal to 256",
                ),
            ],
        ),
        (
            // The SAME shape at the OTHER operation and under the member name a create
            // spells it: the order belongs to the member, not to one operation.
            "an empty name a store is created under: the class, then its floor",
            "CreateCustomKeyStore",
            json!({"CustomKeyStoreName": ""}),
            vec![
                pattern_clause("", "customKeyStoreName", NAME_CLASS),
                length_clause("", "customKeyStoreName", "length greater than or equal to 1"),
            ],
        ),
        (
            "a name holding a tab: the class alone",
            "CreateCustomKeyStore",
            json!({"CustomKeyStoreName": tabbed_name}),
            vec![pattern_clause(tabbed_name, "customKeyStoreName", NAME_CLASS)],
        ),
        (
            // A MODELLED expression rather than a published class, broken together with the
            // member's floor.
            "a cluster id under its floor: the modelled expression, then its floor",
            "UpdateCustomKeyStore",
            json!({"CustomKeyStoreId": STORE_ID, "CloudHsmClusterId": short_cluster}),
            vec![
                pattern_clause(short_cluster, "cloudHsmClusterId", CLUSTER_EXPRESSION),
                length_clause(
                    short_cluster,
                    "cloudHsmClusterId",
                    "length greater than or equal to 19",
                ),
            ],
        ),
        (
            "the same cluster id on a create, which carries the same member",
            "CreateCustomKeyStore",
            json!({"CustomKeyStoreName": "a key store", "CloudHsmClusterId": short_cluster}),
            vec![
                pattern_clause(short_cluster, "cloudHsmClusterId", CLUSTER_EXPRESSION),
                length_clause(
                    short_cluster,
                    "cloudHsmClusterId",
                    "length greater than or equal to 19",
                ),
            ],
        ),
        (
            "an empty store id on an update: the class, then its floor",
            "UpdateCustomKeyStore",
            json!({"CustomKeyStoreId": ""}),
            vec![
                pattern_clause("", "customKeyStoreId", ID_CLASS),
                length_clause("", "customKeyStoreId", "length greater than or equal to 1"),
            ],
        ),
        (
            "an empty store id on a connect",
            "ConnectCustomKeyStore",
            json!({"CustomKeyStoreId": ""}),
            vec![
                pattern_clause("", "customKeyStoreId", ID_CLASS),
                length_clause("", "customKeyStoreId", "length greater than or equal to 1"),
            ],
        ),
        (
            "an empty store id on a disconnect",
            "DisconnectCustomKeyStore",
            json!({"CustomKeyStoreId": ""}),
            vec![
                pattern_clause("", "customKeyStoreId", ID_CLASS),
                length_clause("", "customKeyStoreId", "length greater than or equal to 1"),
            ],
        ),
        (
            "an empty store id on a delete",
            "DeleteCustomKeyStore",
            json!({"CustomKeyStoreId": ""}),
            vec![
                pattern_clause("", "customKeyStoreId", ID_CLASS),
                length_clause("", "customKeyStoreId", "length greater than or equal to 1"),
            ],
        ),
    ];

    for (case, operation, request, clauses) in rows {
        let (status, payload) = call(&router, REGION, operation, &request).await;
        assert_eq!(
            (status, error_code(&payload).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {payload}"
        );
        let expected = stated(&clauses);
        assert_eq!(
            error_message(&payload),
            expected,
            "case {case:?}: expected {expected:?}, got {payload}"
        );
    }
}

/// A request breaking THREE members at once keeps the pairing: every clause is stated exactly
/// once and each member's expression clause still precedes that member's bound clause,
/// wherever the members themselves fall in the message.
#[tokio::test]
async fn each_members_expression_clause_leads_its_own_bound_clause() {
    let router = router();
    let short_cluster = SHORT_CLUSTER_ID;

    let (status, payload) = call(
        &router,
        REGION,
        "UpdateCustomKeyStore",
        &json!({"CustomKeyStoreId": "", "NewCustomKeyStoreName": "",
                "CloudHsmClusterId": short_cluster}),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload).as_str()),
        (400, "ValidationException"),
        "case three broken members: expected 400 ValidationException, got {status} with \
         {payload}"
    );

    let message = error_message(&payload);
    let prefix = "6 validation errors detected: ";
    let body = message.strip_prefix(prefix).unwrap_or_else(|| {
        panic!("case three broken members: expected the message to open {prefix:?}, got {message:?}")
    });
    let clauses: Vec<&str> = body.split("; ").collect();
    assert_eq!(
        clauses.len(),
        6,
        "case three broken members: expected six clauses, got {clauses:?}"
    );

    // (the member, its expression clause, its bound clause)
    let members = [
        (
            "customKeyStoreId",
            pattern_clause("", "customKeyStoreId", ID_CLASS),
            length_clause("", "customKeyStoreId", "length greater than or equal to 1"),
        ),
        (
            "newCustomKeyStoreName",
            pattern_clause("", "newCustomKeyStoreName", NAME_CLASS),
            length_clause("", "newCustomKeyStoreName", "length greater than or equal to 1"),
        ),
        (
            "cloudHsmClusterId",
            pattern_clause(short_cluster, "cloudHsmClusterId", CLUSTER_EXPRESSION),
            length_clause(
                short_cluster,
                "cloudHsmClusterId",
                "length greater than or equal to 19",
            ),
        ),
    ];

    for (member, expression, bound) in members {
        let at = |clause: &str| {
            clauses
                .iter()
                .position(|stated| *stated == clause)
                .unwrap_or_else(|| {
                    panic!("case {member:?}: expected the clause {clause:?}, got {clauses:?}")
                })
        };
        let (expression_at, bound_at) = (at(&expression), at(&bound));
        assert!(
            expression_at < bound_at,
            "case {member:?}: expected the expression clause ahead of the bound clause, got \
             them at {expression_at} and {bound_at} in {clauses:?}"
        );
    }
}
