// SPDX-License-Identifier: CC0-1.0

//! The `LicenseType` value a workspace can no longer be given: what `AssociateLicense` does
//! when a request names the Grafana Enterprise free trial.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes. The harness is the parent suite's ([`super`]), so these cases drive the
//! same operations against the same store through the same helpers.
//!
//! THE RULE UNDER TEST: a `licenseType` the service no longer supports is a parameter value
//! the operation cannot honour, so it is refused with the modelled 400 `ValidationException`
//! — naming the member at fault — and nothing is written, whatever licence the workspace it
//! names holds, whatever the `Grafana-Token` header carries and whether or not any workspace
//! of that id exists at all. Source: the note
//! `smithy_query(query="doc",shape="AssociateLicenseRequest",member="licenseType")` carries,
//! repeated on `WorkspaceDescription$licenseType`, `$freeTrialConsumed` and
//! `$freeTrialExpiration`.
//!
//! The table spans what the rule generalises over: the licence record the workspace starts
//! from (none, the full licence, the full licence under another token), the optional
//! `Grafana-Token` header (absent, present, at each published bound of its length) and the
//! lifecycle the workspace is in when the call arrives (settled, or a change still in
//! flight). The ids that name no workspace are a case of their own, because the value is
//! refused before any workspace is read.

use super::*;

/// The sentence the model states the fact in, on every member a free trial would be
/// reported through. Source:
/// `smithy_query(query="doc",shape="AssociateLicenseRequest",member="licenseType")`.
const FREE_TRIAL_NO_LONGER_SUPPORTED: &str =
    "Amazon Managed Grafana workspaces no longer support Grafana Enterprise free trials.";

/// One row of the refusal table: the licence record the workspace starts from, whether it
/// has settled by the time the refused call arrives, and the token that call carries.
struct RefusalRow {
    case: &'static str,
    /// The licence and Grafana Labs token the case associates before the one under test.
    prior: Option<(&'static str, Option<&'static str>)>,
    /// Whether the case waits for the workspace to settle before the refused call, so the
    /// rows cover a workspace at rest and one with a change still in flight.
    settled: bool,
    /// The `Grafana-Token` header the refused request carries, if any.
    token: Option<&'static str>,
}

fn refusal_rows() -> Vec<RefusalRow> {
    vec![
        RefusalRow {
            case: "a workspace holding no licence, naming no token",
            prior: None,
            settled: true,
            token: None,
        },
        RefusalRow {
            case: "a workspace holding no licence, carrying a Grafana Labs token",
            prior: None,
            settled: true,
            token: Some(FIRST_GRAFANA_TOKEN),
        },
        RefusalRow {
            case: "a workspace already holding the full enterprise licence",
            prior: Some((ENTERPRISE, Some(FIRST_GRAFANA_TOKEN))),
            settled: true,
            token: None,
        },
        RefusalRow {
            case: "a workspace holding the full licence, under another token",
            prior: Some((ENTERPRISE, Some(FIRST_GRAFANA_TOKEN))),
            settled: true,
            token: Some(SECOND_GRAFANA_TOKEN),
        },
        RefusalRow {
            case: "a workspace whose upgrade is still in flight",
            prior: Some((ENTERPRISE, Some(FIRST_GRAFANA_TOKEN))),
            settled: false,
            token: Some(FIRST_GRAFANA_TOKEN),
        },
        RefusalRow {
            case: "a token of the shortest published length",
            prior: None,
            settled: true,
            token: Some(SHORTEST_GRAFANA_TOKEN),
        },
        RefusalRow {
            case: "a token of the longest published length",
            prior: None,
            settled: true,
            token: Some(LONGEST_GRAFANA_TOKEN),
        },
    ]
}

/// THE RULE: the free trial is a `licenseType` the service no longer supports, so every
/// association naming it is refused with the modelled 400 `ValidationException` and writes
/// nothing — no licence record, no reported trial, no change to the workspace at all.
#[tokio::test]
async fn a_free_trial_association_is_refused_and_writes_nothing() {
    for row in refusal_rows() {
        // A fresh store per row: no row can pass on another's write.
        let emulator = emulator();
        let id = active_workspace(&emulator).await;
        if let Some((license_type, token)) = row.prior {
            let first = associate(&emulator, &id, license_type, token).await;
            assert_eq!(
                first.status, 202,
                "case {:?}: the licence this case starts from must be associated, got {} \
                 with {:?}",
                row.case, first.status, first.body
            );
            if row.settled {
                await_status(&emulator, &id, "ACTIVE").await;
            }
        }
        let before = describe(&emulator, &id).await;

        let refused = associate(&emulator, &id, ENTERPRISE_FREE_TRIAL, row.token).await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, "ValidationException"),
            "case {:?}: expected 400 ValidationException, got {} with {:?}",
            row.case,
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.message(),
            FREE_TRIAL_NO_LONGER_SUPPORTED,
            "case {:?}: expected the refusal to report that free trials are no longer \
             supported, got {:?}",
            row.case,
            refused.message()
        );
        assert_eq!(
            (
                refused.body["reason"].as_str(),
                refused.body["fieldList"][0]["name"].as_str(),
            ),
            (Some("FIELD_VALIDATION_FAILED"), Some("licenseType")),
            "case {:?}: expected the refusal to name the member at fault, got {:?}",
            row.case,
            refused.body
        );

        // NOTHING WRITTEN: the stored record and every read of it are what they were.
        assert_eq!(
            stored_license_type(&emulator, &id).as_deref(),
            row.prior.map(|(license_type, _)| license_type),
            "case {:?}: a refused association must leave the stored licence as it was",
            row.case
        );
        assert_eq!(
            stored_grafana_token(&emulator, &id).as_deref(),
            row.prior.and_then(|(_, token)| token),
            "case {:?}: a refused association must leave the stored token as it was",
            row.case
        );
        let after = describe(&emulator, &id).await;
        assert_eq!(
            after.workspace(),
            before.workspace(),
            "case {:?}: a refused association must write nothing at all",
            row.case
        );
        assert_eq!(
            (after.free_trial_consumed(), after.free_trial_expiration()),
            (Some(false), None),
            "case {:?}: a workspace refused a free trial is in none and has used none, \
             got {:?}",
            row.case,
            after.body
        );

        // A repeat is refused the same way: what is refused is the value, not the first
        // attempt at it.
        let again = associate(&emulator, &id, ENTERPRISE_FREE_TRIAL, row.token).await;
        assert_eq!(
            (again.status, again.message()),
            (400, FREE_TRIAL_NO_LONGER_SUPPORTED),
            "case {:?}: expected a repeated association to be refused the same way, got {} \
             with {:?}",
            row.case,
            again.status,
            again.body
        );
    }
}

/// THE RULE where no workspace is named at all: the licence is a value of the REQUEST, so it
/// is refused before any workspace is read — an id that names no workspace is answered with
/// the same 400 `ValidationException`, while the licence the service does support is the one
/// that reaches the lookup and is answered 404 for that same id.
#[tokio::test]
async fn the_free_trial_is_refused_before_any_workspace_is_read() {
    let account = ::engine::emulator_account_id();
    let emulator = emulator();
    let gone = active_workspace(&emulator).await;
    assert_eq!(
        control(&emulator, "DELETE", &format!("/workspaces/{gone}"), None)
            .await
            .status,
        202,
        "the delete this case needs must be accepted"
    );
    await_removed(&emulator, &gone).await;
    // (case, the id that names no workspace)
    let unknown: [(&str, &str); 2] = [
        ("an id no create ever minted", UNMINTED_WORKSPACE_ID),
        ("the id of a workspace already removed", gone.as_str()),
    ];

    for (case, id) in unknown {
        let refused = associate(&emulator, id, ENTERPRISE_FREE_TRIAL, None).await;
        assert_eq!(
            (refused.status, refused.error_code(), refused.message()),
            (400, "ValidationException", FREE_TRIAL_NO_LONGER_SUPPORTED),
            "case {case:?}: expected the licence value to be refused before the workspace \
             is looked for, got {} with {:?}",
            refused.status,
            refused.body
        );

        // The licence the service DOES support reaches the lookup, so the same id answers
        // 404 for it: the refusal above is about the value, not about the id.
        for license_type in granted_license_types() {
            let looked_up = associate(&emulator, id, license_type, Some(FIRST_GRAFANA_TOKEN)).await;
            assert_eq!(
                (looked_up.status, looked_up.error_code()),
                (404, "ResourceNotFoundException"),
                "case {case:?} / {license_type:?}: expected the supported licence to reach \
                 the workspace lookup, got {} with {:?}",
                looked_up.status,
                looked_up.body
            );
            assert_eq!(
                looked_up.message(),
                format!("Workspace with id={id} of account={account} does not exist."),
                "case {case:?} / {license_type:?}: expected the refusal to name the \
                 workspace it looked for, got {:?}",
                looked_up.message()
            );
        }
    }
}
