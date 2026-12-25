// SPDX-License-Identifier: CC0-1.0

//! WHAT the identity a `BatchGetInvoiceProfile` request carries admits on its own, driven end to
//! end over this service's wire protocol (`POST /` with
//! `X-Amz-Target: Invoicing.BatchGetInvoiceProfile` and an awsJson1_0 body, through the same
//! `MultiServiceRouter` the production router uses).
//!
//! RULE: **the accounts a requester may be answered an invoice profile for are the account its
//! request is SIGNED FOR together with the accounts a stored configuration of this service LINKS
//! into that requester's organization; a batch naming any other well-formed account id is refused
//! WHOLE with the modelled `AccessDeniedException` (HTTP 403) naming the requester and the FIRST
//! such id in request order.** The operation is documented "This gets the invoice profile
//! associated with a set of accounts. The accounts must be linked accounts under the requester
//! management account organization" (`smithy_query(query="doc",
//! shape="BatchGetInvoiceProfile")`), which scopes the read to the requester's own organization —
//! which the account its request is signed for is inside whatever this service holds, no
//! operation of this model linking it there — so that one account needs no configuration while
//! every other id waits for one.
//!
//! The rows span what the rule generalises over: WHAT this service holds when the read runs
//! (nothing at all, a configuration naming other accounts, one naming the caller's own account,
//! one that named it and was deleted again, the caller's own id as a `BillSourceAccounts` entry
//! only) and the SHAPE of the batch (the caller's own id alone, repeated, beside a linked
//! account in either order, and beside an id the organization does not contain in either order).
//!
//! The wire harness is the one `wire_envelope_and_error_detail.rs` builds; `tests/all/main.rs`
//! picks this file up, so it is reached through `crate::<suite>`.

use serde_json::{json, Value};
use smithy_server_runtime::multi_service_router::MultiServiceRouter;

use crate::wire_envelope_and_error_detail::{call, emulator, Answer};

/// The account the caller authenticates as: what an SDK client resolves through
/// `sts:GetCallerIdentity` before its first invoicing call, read from the one source of truth for
/// the identity this emulator presents rather than spelled as a literal.
fn own_account() -> String {
    engine::emulator_account_id().to_string()
}

/// An account id of the modelled `AccountIdString` form (`@pattern ^\d{12}$`,
/// `smithy_query(query="shape", shape="AccountIdString")`), derived from a row index. The offset
/// keeps every generated id distinct from the caller's own account, which is all zeroes.
fn account(index: usize) -> String {
    format!("{:012}", 200 + index)
}

/// `BatchGetInvoiceProfile` for `accounts`.
async fn batch_get(router: &MultiServiceRouter, accounts: &[String]) -> Answer {
    call(
        router,
        "BatchGetInvoiceProfile",
        &json!({"AccountIds": accounts}),
    )
    .await
}

/// The same call, asserting it succeeded, and answering its body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let answer = call(router, operation, body).await;
    assert_eq!(
        answer.status, 200,
        "case {operation} {body}: expected HTTP 200, got {answer:?}"
    );
    answer.body
}

/// Create one invoice unit naming `receiver`, linking `linked` and naming `bill_source` as
/// bill-source accounts, answering its ARN.
async fn create_unit(
    router: &MultiServiceRouter,
    name: &str,
    receiver: &str,
    linked: &[String],
    bill_source: &[String],
) -> String {
    let mut rule = serde_json::Map::new();
    if !linked.is_empty() {
        rule.insert("LinkedAccounts".to_string(), json!(linked));
    }
    if !bill_source.is_empty() {
        rule.insert("BillSourceAccounts".to_string(), json!(bill_source));
    }
    let created = ok(
        router,
        "CreateInvoiceUnit",
        &json!({
            "Name": name,
            "InvoiceReceiver": receiver,
            "TaxInheritanceDisabled": false,
            "Rule": Value::Object(rule),
            "ClientToken": format!("identity-admits-{name}"),
        }),
    )
    .await;
    created
        .get("InvoiceUnitArn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected an InvoiceUnitArn in {created}"))
        .to_string()
}

/// What this service holds when the read runs. Each row names the caller's own account in a
/// different way — or not at all — which is what the rule says decides nothing about it.
#[derive(Debug, Clone, Copy)]
enum Stored {
    /// A freshly booted emulator: the state a client's very first call meets.
    NothingAtAll,
    /// A configuration linking other accounts only.
    OtherAccountsOnly,
    /// A configuration linking the caller's own account as well.
    TheOwnAccountLinked,
    /// A configuration that linked the caller's own account and was deleted again, which takes
    /// the accounts it named with it.
    TheOwnAccountInADeletedUnit,
    /// The caller's own account named only as a `BillSourceAccounts` entry, which the model
    /// documents as possibly a payer account of ANOTHER organization.
    TheOwnAccountAsBillSourceOnly,
}

/// Every row, so the class is stated in one place.
const STORED: [Stored; 5] = [
    Stored::NothingAtAll,
    Stored::OtherAccountsOnly,
    Stored::TheOwnAccountLinked,
    Stored::TheOwnAccountInADeletedUnit,
    Stored::TheOwnAccountAsBillSourceOnly,
];

/// Put this service into `stored`, answering the account a stored configuration LINKS beside the
/// caller's own, if the row has one.
async fn arrange(router: &MultiServiceRouter, stored: Stored) -> Option<String> {
    let own = own_account();
    match stored {
        Stored::NothingAtAll => None,
        Stored::OtherAccountsOnly => {
            create_unit(router, "others-only", &account(1), &[account(2)], &[]).await;
            Some(account(2))
        }
        Stored::TheOwnAccountLinked => {
            create_unit(
                router,
                "links-the-own-account",
                &account(1),
                &[own, account(2)],
                &[],
            )
            .await;
            Some(account(2))
        }
        Stored::TheOwnAccountInADeletedUnit => {
            let arn = create_unit(
                router,
                "retired-unit",
                &account(3),
                std::slice::from_ref(&own),
                &[],
            )
            .await;
            create_unit(router, "surviving-unit", &account(1), &[account(2)], &[]).await;
            ok(
                router,
                "DeleteInvoiceUnit",
                &json!({"InvoiceUnitArn": arn, "ClientToken": "identity-admits-retire"}),
            )
            .await;
            Some(account(2))
        }
        Stored::TheOwnAccountAsBillSourceOnly => {
            create_unit(
                router,
                "own-as-bill-source",
                &account(1),
                &[account(2)],
                std::slice::from_ref(&own),
            )
            .await;
            Some(account(2))
        }
    }
}

/// Assert `requested` was answered with one profile per account asked about, in the order the
/// request first names it.
async fn assert_reported(router: &MultiServiceRouter, case: &str, requested: &[String]) {
    let answer = batch_get(router, requested).await;
    assert_eq!(
        answer.status,
        200,
        "case {case}: expected HTTP 200 for {} account ids, got {answer:?}",
        requested.len()
    );
    let mut expected: Vec<String> = Vec::new();
    for id in requested {
        if !expected.contains(id) {
            expected.push(id.clone());
        }
    }
    let actual: Vec<String> = answer
        .body
        .get("Profiles")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case}: expected a Profiles list, got {answer:?}"))
        .iter()
        .map(|profile| {
            profile
                .get("AccountId")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case}: expected an AccountId in {profile}"))
                .to_string()
        })
        .collect();
    assert_eq!(
        actual, expected,
        "case {case}: expected profiles for {expected:?}, got {actual:?}"
    );
}

/// Assert `requested` was refused WHOLE with the modelled 403 naming the requester and `refused`.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    requested: &[String],
    refused: &str,
) {
    let answer = batch_get(router, requested).await;
    assert_eq!(
        answer.status,
        403,
        "case {case}: expected HTTP 403 for {} account ids, got {answer:?}",
        requested.len()
    );
    assert_eq!(
        answer.error_code(),
        "AccessDeniedException",
        "case {case}: expected the modelled AccessDeniedException, got {answer:?}"
    );
    let expected = format!(
        "Account {} is not authorized to access resources for account {refused}",
        own_account()
    );
    let actual = answer
        .body
        .get("message")
        .or_else(|| answer.body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        actual, expected,
        "case {case}: expected the message {expected:?}, got {actual:?}"
    );
    assert!(
        answer.body.get("Profiles").is_none(),
        "case {case}: a refused batch reports no profiles, got {answer:?}"
    );
}

/// RULE: the account the request is signed for is answered whatever this service holds, and an
/// account id the organization does not contain is the 403 — in every arrangement and every
/// batch shape.
#[tokio::test]
async fn the_signed_for_account_is_answered_and_an_id_outside_the_organization_is_refused() {
    let own = own_account();
    // An id no row's configuration names, so it is outside the organization in every one of
    // them.
    let outside = account(9);

    for stored in STORED {
        let router = emulator();
        let linked = arrange(&router, stored).await;

        // The self read, in the shapes a batch of one account takes. `AccountIdList` carries no
        // `@uniqueItems`, so a repeat is admitted and answers one profile per account asked
        // about.
        for (shape, requested) in [
            ("alone", vec![own.clone()]),
            ("repeated", vec![own.clone(); 3]),
        ] {
            assert_reported(&router, &format!("{stored:?}, the own account {shape}"), &requested)
                .await;
        }

        // Beside an account a configuration really links, in either order: both are readable, so
        // the batch is answered whole.
        if let Some(linked) = &linked {
            for (shape, requested) in [
                ("after a linked account", vec![linked.clone(), own.clone()]),
                ("before a linked account", vec![own.clone(), linked.clone()]),
            ] {
                assert_reported(
                    &router,
                    &format!("{stored:?}, the own account {shape}"),
                    &requested,
                )
                .await;
            }
        }

        // Beside an id the organization does not contain, wherever it sits: the batch is refused
        // whole, naming that id rather than the caller's own.
        let mut rows: Vec<(&str, Vec<String>)> = vec![
            ("the outside id alone", vec![outside.clone()]),
            (
                "the outside id after the own account",
                vec![own.clone(), outside.clone()],
            ),
            (
                "the outside id before the own account",
                vec![outside.clone(), own.clone()],
            ),
            (
                "the outside id among repeats of the own account",
                vec![own.clone(), own.clone(), outside.clone(), own.clone()],
            ),
        ];
        if let Some(linked) = &linked {
            rows.push((
                "the outside id after the own account and a linked account",
                vec![own.clone(), linked.clone(), outside.clone()],
            ));
        }
        for (shape, requested) in rows {
            assert_refused(&router, &format!("{stored:?}, {shape}"), &requested, &outside).await;
        }

        // The refusals taught the service nothing: the invoice units are what the writes left,
        // and the self read answers exactly as it did.
        let units = ok(&router, "ListInvoiceUnits", &json!({})).await;
        assert_reported(
            &router,
            &format!("{stored:?}, the own account after the refusals"),
            std::slice::from_ref(&own),
        )
        .await;
        assert_eq!(
            units,
            ok(&router, "ListInvoiceUnits", &json!({})).await,
            "case {stored:?}: reading a profile must leave the invoice units alone, got {units}"
        );
    }
}
