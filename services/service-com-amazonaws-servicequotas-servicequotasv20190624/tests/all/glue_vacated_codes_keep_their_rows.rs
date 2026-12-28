// SPDX-License-Identifier: CC0-1.0

//! The `QuotaCode`s whose own published quota no source states: each keeps answering a row.
//!
//! THE RULE: every `QuotaCode` a service's default-quota catalog publishes keeps a row, and
//! a code whose own published quota no source states carries the row it has carried — when
//! a sourced binding took that plane to its own code, the plane that binding displaced. The
//! `QuotaCode` is the only key `GetAWSDefaultServiceQuota`, `GetServiceQuota`,
//! `RequestServiceQuotaIncrease` and `ListRequestedServiceQuotaChangeHistoryByQuota` take,
//! so a code that resolves to nothing makes a quota the service does have look
//! nonexistent; and a plane left with no code of its own is published under no row rather
//! than under a code minted for it.
//!
//! The codes pinned here are `apigateway`'s and `workspaces`': the `glue` catalog
//! this suite was first written for has none left, because the quota its last such code
//! publishes is now sourced (`L-2E9FB93F`, the concurrent observations generation runs of an
//! account), so the whole-catalog half of the rule is still asserted over `glue` below while
//! the per-row half is asserted on codes that still carry a displaced plane. The two `fsx`
//! codes it pinned before are sourced bindings now (`L-0CD18A5D` and `L-7D5FDD38` publish the
//! Lustre Persistent Intelligent-Tiering throughput capacity and the per-file-system OpenZFS
//! SSD capacity), and so is the `elasticloadbalancing` code it pinned after them
//! (`L-CE3125E5` publishes the registered instances of one Classic Load Balancer), so the
//! per-row half moved to codes whose own quota is still unsourced.
//!
//! The converse half — a quota whose own code no source states is published under NO code —
//! is asserted by `glue_default_rows_under_their_published_codes.rs` and
//! `glue_account_planes_under_their_published_codes.rs`, which own it; this suite owns the
//! half above, so each invariant lives in one place.
//!
//! The table spans what the rule generalises over rather than repeating one row: two codes
//! of two different services, carrying a COUNTED per-Region plane and a COUNTED
//! account-wide plane that two different sourced bindings displaced, read through BOTH
//! listings and BOTH code-keyed single reads and driven through the increase path, because
//! the code is what a client acts on.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `walk_pages`) is the one
//! `quota_workflow.rs` owns.

use serde_json::json;

use crate::quota_workflow::{client, default_quotas_by_code, emulator, walk_pages};

/// One code whose own quota no source states, and the row it keeps.
struct Vacated {
    service_code: &'static str,
    quota_code: &'static str,
    /// The quota the row carries: the plane the sourced binding displaced.
    quota_name: &'static str,
    value: f64,
    /// The sentence that plane has carried, or `None` where no source states one — in
    /// which case the row publishes none rather than one worded by this emulator.
    description: Option<&'static str>,
    /// The code whose sourced binding took the plane this code used to carry.
    took_by: &'static str,
    /// The quota that sourced binding publishes under `took_by`.
    took_by_quota_name: &'static str,
}

/// The codes this suite pins.
///
/// SOURCE: the recorded `ListAWSDefaultServiceQuotas` responses of `apigateway` and
/// of `workspaces` carry a row for each code below while naming no quota for it, and state
/// the quota published under `L-B97207D0` (the account's edge-optimized APIs) and
/// `L-34D55C89` (the account's `Graphics.g6f.4xlarge` WorkSpaces); each row below
/// is the
/// plane one of those bindings left without a code, at the limit and with the sentence this
/// catalog has
/// carried it under. So the row is not a claim that AWS publishes that plane under that code
/// — what is asserted here is that the code keeps resolving, and that the plane it carries is
/// published under exactly one code.
const VACATED: &[Vacated] = &[
    // A COUNTED plane of a Region, under a code whose own quota no
    // source states, carrying a plane the sourced `L-B97207D0` binding left without a code of
    // its own.
    Vacated {
        service_code: "apigateway",
        quota_code: "L-E8693075",
        quota_name: "WebSocket APIs per account per Region",
        value: 600.0,
        description: Some(
            "The maximum number of WebSocket APIs that you can create in this account in the \
             current region",
        ),
        took_by: "L-B97207D0",
        took_by_quota_name: "Edge-optimized APIs",
    },
    // A per-API RATE row of another service, the other direction of the same fault: the plane
    // the sourced `L-34D55C89` binding displaced. The recording reports a row carrying BOTH a
    // window and a usage metric under this code, which is why the plane it carries is the
    // displaced RATE rather than one of the displaced counted planes.
    Vacated {
        service_code: "workspaces",
        quota_code: "L-34278094",
        quota_name: "Rate of RebuildWorkspaces requests",
        value: 5.0,
        description: Some(
            "The maximum number of RebuildWorkspaces requests you can make per second in this \
             account in the current Region.",
        ),
        took_by: "L-34D55C89",
        took_by_quota_name: "Graphics.g6f.4xlarge WorkSpaces",
    },
];

/// A vacated code keeps a row: it is published in both listings and resolves through both
/// code-keyed single reads, carrying the plane the sourced binding displaced — while that
/// binding's own code still carries the quota a source states for it.
#[tokio::test]
async fn a_vacated_code_keeps_the_row_it_has_carried() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");

    for row in VACATED {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let catalog = default_quotas_by_code(&caller, row.service_code).await;
        // One walk of the applied listing: every published code must appear in it.
        let applied_listing = walk_pages(
            &caller,
            "ListServiceQuotas",
            &json!({"ServiceCode": row.service_code}),
            "Quotas",
            None,
        )
        .await;
        let pair = json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code});

        let listed = catalog.get(row.quota_code).unwrap_or_else(|| {
            panic!(
                "case {case}: every code this catalog publishes keeps a row, got the codes \
                 {:?}",
                catalog.keys().collect::<Vec<_>>()
            )
        });
        assert_eq!(
            listed["QuotaName"],
            json!(row.quota_name),
            "case {case}: expected the plane this code has carried, got {listed}"
        );
        assert_eq!(
            listed["Value"].as_f64(),
            Some(row.value),
            "case {case}: expected the limit this code has carried, got {listed}"
        );
        match row.description {
            Some(sentence) => assert_eq!(
                listed["Description"],
                json!(sentence),
                "case {case}: expected the sentence this row has carried, got {listed}"
            ),
            None => assert!(
                listed["Description"].as_str().is_none_or(str::is_empty),
                "case {case}: a row whose sentence no source states publishes none, got \
                 {listed}"
            ),
        }

        // Both code-keyed single reads resolve it, and the default read returns exactly the
        // record the listing carries.
        let read = caller.ok("GetAWSDefaultServiceQuota", pair.clone()).await["Quota"].clone();
        assert_eq!(
            &read, listed,
            "case {case}: the listing carries the record the single read returns, got {read} \
             and {listed}"
        );
        let applied = caller.ok("GetServiceQuota", pair.clone()).await["Quota"].clone();
        assert_eq!(
            (applied["QuotaName"].clone(), applied["Value"].as_f64()),
            (json!(row.quota_name), Some(row.value)),
            "case {case}: the applied plane resolves the same quota at its default value, \
             got {applied}"
        );

        // The APPLIED listing publishes the code too, so a client that walks either listing
        // finds it.
        assert!(
            applied_listing
                .iter()
                .any(|quota| quota["QuotaCode"] == json!(row.quota_code)),
            "case {case}: the applied listing publishes every code the default listing does"
        );

        // The sourced binding that took this code's former plane still publishes its own
        // quota: carrying a displaced plane here never overwrites a row a source states.
        let sourced = catalog
            .get(row.took_by)
            .unwrap_or_else(|| panic!("case {case}: expected {} to be published", row.took_by));
        assert_eq!(
            sourced["QuotaName"],
            json!(row.took_by_quota_name),
            "case {case}: {} must keep the quota a source states for it, got {sourced}",
            row.took_by
        );
    }
}

/// The plane a vacated code carries is published under exactly ONE code of the service, and
/// no code of the `glue` catalog — the catalog whose last vacated code is now a sourced
/// binding — resolves to nothing.
#[tokio::test]
async fn a_displaced_plane_a_vacated_code_carries_is_published_once() {
    let engine = emulator();
    let caller = client(&engine, "us-east-2");

    for row in VACATED {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let catalog = default_quotas_by_code(&caller, row.service_code).await;
        let carrying: Vec<&String> = catalog
            .iter()
            .filter(|(_, quota)| quota["QuotaName"] == json!(row.quota_name))
            .map(|(code, _)| code)
            .collect();
        assert_eq!(
            carrying,
            vec![&row.quota_code.to_string()],
            "case {case}: the plane this code carries is published under one code only, got \
             it under {carrying:?}"
        );
    }

    // The invariant over the WHOLE catalog, not only the table above: every code the
    // listing publishes resolves through the single read, and resolves the same quota.
    let catalog = default_quotas_by_code(&caller, "glue").await;
    for (code, listed) in &catalog {
        let read = caller
            .ok(
                "GetAWSDefaultServiceQuota",
                json!({"ServiceCode": "glue", "QuotaCode": code}),
            )
            .await["Quota"]
            .clone();
        assert_eq!(
            &read, listed,
            "case glue/{code}: every published code resolves the row the listing carries, \
             got {read}"
        );
    }
}

/// An increase requested by a vacated code is minted against the quota that code's row
/// carries, reads back in that code's history, and leaves the published default where it
/// was.
#[tokio::test]
async fn an_increase_requested_by_a_vacated_code_targets_its_row_s_quota() {
    let engine = emulator();
    let caller = client(&engine, "ap-south-1");

    for row in VACATED {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let pair = json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code});
        let desired = row.value * 2.0;

        let mut body = pair.clone();
        body["DesiredValue"] = json!(desired);
        let requested =
            caller.ok("RequestServiceQuotaIncrease", body).await["RequestedQuota"].clone();
        assert_eq!(
            (
                requested["QuotaCode"].clone(),
                requested["QuotaName"].clone(),
                requested["DesiredValue"].as_f64(),
            ),
            (
                json!(row.quota_code),
                json!(row.quota_name),
                Some(desired)
            ),
            "case {case}: an increase must be minted against the quota published under the \
             code it names, got {requested}"
        );

        let history = walk_pages(
            &caller,
            "ListRequestedServiceQuotaChangeHistoryByQuota",
            &pair,
            "RequestedQuotas",
            None,
        )
        .await;
        assert!(
            history.contains(&requested),
            "case {case}: the history of this quota carries the request made against it, got \
             {history:?}"
        );

        let after = caller.ok("GetAWSDefaultServiceQuota", pair).await["Quota"].clone();
        assert_eq!(
            (after["QuotaName"].clone(), after["Value"].as_f64()),
            (json!(row.quota_name), Some(row.value)),
            "case {case}: the published default is unchanged by a request, got {after}"
        );
    }
}
