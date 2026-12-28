// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for HOW `DescribeDBClusterGroupAutomatedBackups` serves its report, in
//! PAGES and over BOTH of its sources.
//!
//! RULE: the report "returns the automated backups of DB cluster groups, including retained
//! automated backups of deleted DB cluster groups" of the request's Region, in one stable
//! order keyed by the group's immutable `DBClusterGroupResourceId`, cut into pages of at most
//! `MaxRecords` entries; a page carries a `Marker` exactly while entries beyond it remain, and
//! a request carrying that `Marker` serves "only records beyond the marker"
//! (`DescribeDBClusterGroupAutomatedBackupsMessage$Marker`), so looping over the pages visits
//! every set of automated backups of the scope exactly once, in the order a single whole-report
//! read serves them. A `MaxRecords` outside the window the member publishes ("Constraints:
//! Minimum 20, maximum 100", which is also its own `@range`) and a `Marker` no page of this
//! report could have issued are both refused with the Query API's `InvalidParameterValue`. The
//! report is a READ: paging through it leaves what a later caller sees unchanged.
//!
//! The tables below span what the rule generalises over:
//!
//! * the source the paged entries come from: the groups this service still holds, whose
//!   backups go with them, and the `retained` records a delete that was asked to keep its
//!   backups left behind — mixed through one report, which is what a page is cut on;
//! * the page size: each bound `MaxRecords` publishes, a size that serves the whole scope in
//!   one FULL page (which therefore carries no `Marker`), and the member omitted, which takes
//!   its documented default;
//! * the scope the page is cut on: every set of backups of the Region, and the one set the
//!   immutable resource id narrows the report to;
//! * the page size one past each published bound, and well outside both;
//! * the shape of a token no page issued: punctuation, a word, one character, encoded bytes
//!   that are no key of this report, and characters the XML envelope has to escape.
//!
//! Every call goes over the wire through the harness `db_instances.rs` owns, so each assertion
//! reads the XML the emulator itself answered with.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    invalid_marker_message, DB_CLUSTER_GROUP_QUOTA_PER_REGION, DEFAULT_MAX_RECORDS,
    MAX_RECORDS_RANGE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_error, expect_ok, optional_text, subtrees, text};

/// The report this suite pages through.
const REPORT: &str = "DescribeDBClusterGroupAutomatedBackups";

/// The engines a DB cluster group runs, which the seeded groups vary over, so no page below
/// holds the groups of one engine only.
const ENGINES: [&str; 2] = ["aurora-mysql", "aurora-postgresql"];

/// How many DB cluster groups the paged report is seeded with: more than the smallest page
/// `MaxRecords` admits, so that size cuts the report into several pages, and well inside the
/// Region's own allowance ([`DB_CLUSTER_GROUP_QUOTA_PER_REGION`]).
const GROUPS: usize = 24;

/// Every `RETAIN_EVERY`th seeded group is deleted with its automated backups KEPT, so the
/// paged report is cut over both of its sources at once.
const RETAIN_EVERY: usize = 4;

/// The seeding stays inside the Region's own allowance of DB cluster groups, which is what
/// bounds how many sets of backups this report can hold at once.
const _: () = assert!(
    GROUPS <= DB_CLUSTER_GROUP_QUOTA_PER_REGION,
    "the seeding must stay inside the Region's DB cluster group allowance"
);

/// The most pages one read below ever asks for, so a report that kept handing back a token
/// fails the test instead of looping forever. Far above the pages the seeded report cuts into
/// at the smallest size the member admits.
const MAX_PAGES: usize = 8;

/// `DBClusterGroupAutomatedBackup$Status` for the backups of a group this service holds:
/// `creating` while the group itself is still coming up, `active` once it is there.
const LIVE_STATUSES: [&str; 2] = ["creating", "active"];

/// `DBClusterGroupAutomatedBackup$Status` after the group was deleted with its backups kept:
/// "`retained` - The DB cluster group was deleted and Amazon RDS kept its automated backups".
const RETAINED: &str = "retained";

/// The Query API common error a value outside its member's published window is refused with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The identifier of the `index`th seeded group. Zero-padded so the identifiers are stable
/// however many there are; the report's own order is the resource id's, not this one's.
fn group_name(index: usize) -> String {
    format!("emu-cgab-page-{index:02}")
}

/// One set of automated backups of the report, by the members that identify which group's
/// backups it is.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Reported {
    resource_id: String,
    identifier: String,
}

/// One row of the scope table: what the request asks for, and which sets of automated backups
/// of the whole report that scope holds, in the order the report serves them.
struct Scope {
    case: &'static str,
    params: Vec<(&'static str, String)>,
    holds: Vec<Reported>,
}

/// Every set of automated backups `body` reports, in the order it reports them.
fn reported(body: &str) -> Vec<Reported> {
    subtrees(body, "DBClusterGroupAutomatedBackup")
        .iter()
        .map(|backup| Reported {
            resource_id: text(backup, "DBClusterGroupResourceId"),
            identifier: text(backup, "DBClusterGroupIdentifier"),
        })
        .collect()
}

/// The `Status` each set of automated backups `body` reports, keyed by the resource id of the
/// group it belongs to.
fn statuses(body: &str) -> Vec<(String, String)> {
    subtrees(body, "DBClusterGroupAutomatedBackup")
        .iter()
        .map(|backup| {
            (
                text(backup, "DBClusterGroupResourceId"),
                text(backup, "Status"),
            )
        })
        .collect()
}

/// An emulator holding [`GROUPS`] DB cluster groups, every [`RETAIN_EVERY`]th of them deleted
/// with its automated backups kept: the sets of backups the whole report is expected to carry,
/// in the order it serves them, and which of them are the `retained` ones.
async fn seeded() -> (MultiServiceRouter, Vec<Reported>, Vec<String>) {
    let router = emulator();
    let mut expected: Vec<Reported> = Vec::new();
    let mut retained: Vec<String> = Vec::new();
    for index in 0..GROUPS {
        let identifier = group_name(index);
        let created = expect_ok(
            &format!("creating {identifier}"),
            call(
                &router,
                "CreateDBClusterGroup",
                &[
                    ("DBClusterGroupIdentifier", identifier.clone()),
                    ("Engine", ENGINES[index % ENGINES.len()].to_string()),
                ],
            )
            .await,
        );
        let resource_id = text(&created, "DBClusterGroupResourceId");
        // "The default is to remove the automated backups immediately after the DB cluster
        // group is deleted": the backups outlive the group only where the request asked for
        // exactly that, and from then on the retained record is the report's second source.
        if index % RETAIN_EVERY == 0 {
            expect_ok(
                &format!("deleting {identifier} with its automated backups kept"),
                call(
                    &router,
                    "DeleteDBClusterGroup",
                    &[
                        ("DBClusterGroupIdentifier", identifier.clone()),
                        ("DeleteAutomatedBackups", "false".to_string()),
                    ],
                )
                .await,
            );
            retained.push(resource_id.clone());
        }
        expected.push(Reported {
            resource_id,
            identifier,
        });
    }
    // The report is keyed by the group's immutable resource id, so a page boundary is a cursor
    // that cannot move when a group is deleted.
    expected.sort_by(|left, right| left.resource_id.cmp(&right.resource_id));
    (router, expected, retained)
}

/// Read the whole report of `scope` in one call, at the largest page the member admits.
async fn whole_report(
    router: &MultiServiceRouter,
    case: &str,
    scope: &[(&'static str, String)],
) -> Vec<Reported> {
    let mut params = scope.to_vec();
    params.push(("MaxRecords", MAX_RECORDS_RANGE.end().to_string()));
    let body = expect_ok(case, call(router, REPORT, &params).await);
    assert!(
        optional_text(&body, "Marker").is_none(),
        "case {case:?}: a report served whole issues no Marker, got {body}"
    );
    reported(&body)
}

/// Page through the report of `scope`, resuming from each `Marker` it issues, and hand back
/// what each page carried.
async fn pages_of(
    router: &MultiServiceRouter,
    case: &str,
    scope: &[(&'static str, String)],
    page_size: Option<usize>,
) -> Vec<Vec<Reported>> {
    let mut pages: Vec<Vec<Reported>> = Vec::new();
    let mut marker: Option<String> = None;
    loop {
        let mut params = scope.to_vec();
        if let Some(size) = page_size {
            params.push(("MaxRecords", size.to_string()));
        }
        if let Some(token) = &marker {
            params.push(("Marker", token.clone()));
        }
        let body = expect_ok(case, call(router, REPORT, &params).await);
        pages.push(reported(&body));
        marker = optional_text(&body, "Marker");
        if marker.is_none() {
            return pages;
        }
        assert!(
            pages.len() < MAX_PAGES,
            "case {case:?}: the report kept issuing a Marker after {} pages carrying {} sets of \
             backups",
            pages.len(),
            pages.iter().map(Vec::len).sum::<usize>()
        );
    }
}

#[tokio::test]
async fn the_report_pages_every_set_of_backups_of_its_scope_exactly_once_in_one_order() {
    let (router, expected, retained) = seeded().await;
    let case = "every set of backups of the region";
    let whole = whole_report(&router, case, &[]).await;
    assert_eq!(
        whole, expected,
        "case {case:?}: the report serves the backups of the groups this service holds and the \
         retained ones together, in resource-id order; expected {expected:#?}, got {whole:#?}"
    );

    // Both sources are in that one report, and each publishes the status its own source gives
    // it: a group this service holds is coming up or up, and a delete that kept its backups
    // left them `retained`.
    let body = expect_ok(
        case,
        call(
            &router,
            REPORT,
            &[("MaxRecords", MAX_RECORDS_RANGE.end().to_string())],
        )
        .await,
    );
    for (resource_id, status) in statuses(&body) {
        match retained.contains(&resource_id) {
            true => assert_eq!(
                status, RETAINED,
                "case {case:?}: the backups of the deleted group {resource_id} were kept, so they \
                 report {RETAINED:?}, got {status:?}"
            ),
            false => assert!(
                LIVE_STATUSES.contains(&status.as_str()),
                "case {case:?}: the backups of the held group {resource_id} report one of \
                 {LIVE_STATUSES:?}, got {status:?}"
            ),
        }
    }

    // The scopes a page is cut on: the whole Region, and the one set of backups the immutable
    // resource id narrows the report to.
    let narrowed = expected.first().expect("the seeding created groups").clone();
    let scopes = [
        Scope {
            case: "every set of backups of the region",
            params: Vec::new(),
            holds: expected.clone(),
        },
        Scope {
            case: "the one set of backups a resource id names",
            params: vec![("DBClusterGroupResourceId", narrowed.resource_id.clone())],
            holds: vec![narrowed],
        },
    ];

    // The page sizes each scope is paged at: each bound the member publishes, the size that
    // serves the seeded report in one FULL page, and the member omitted.
    let sizes: [(&str, Option<usize>); 4] = [
        (
            "the smallest page the member admits",
            Some(*MAX_RECORDS_RANGE.start() as usize),
        ),
        ("a page that serves the whole report full", Some(GROUPS)),
        (
            "the largest page the member admits",
            Some(*MAX_RECORDS_RANGE.end() as usize),
        ),
        ("no page size at all", None),
    ];

    for Scope {
        case: scope_case,
        params,
        holds: in_scope,
    } in scopes
    {
        let served_whole = whole_report(&router, scope_case, &params).await;
        assert_eq!(
            served_whole, in_scope,
            "case {scope_case:?}: expected {in_scope:#?}, got {served_whole:#?}"
        );

        for (size_case, page_size) in sizes {
            let case = format!("{scope_case} at {size_case}");
            let size = page_size.unwrap_or(DEFAULT_MAX_RECORDS);
            let pages = pages_of(&router, &case, &params, page_size).await;

            // Every page but the last is FULL, the last carries what is left, and the count of
            // pages is the scope cut at that size — so a page that serves everything left,
            // full or not, issues no Marker.
            let expected_pages = in_scope.len().div_ceil(size).max(1);
            assert_eq!(
                pages.len(),
                expected_pages,
                "case {case:?}: {} set(s) of backups at {size} per page is {expected_pages} \
                 page(s), got {} carrying {:?}",
                in_scope.len(),
                pages.len(),
                pages.iter().map(Vec::len).collect::<Vec<usize>>()
            );
            for (position, page) in pages.iter().enumerate() {
                let expected_len = match position + 1 == pages.len() {
                    true => in_scope.len() - position * size,
                    false => size,
                };
                assert_eq!(
                    page.len(),
                    expected_len,
                    "case {case:?}: page {position} must carry {expected_len} set(s) of backups, \
                     got {}",
                    page.len()
                );
            }

            // Concatenated, the pages are the scope's whole report: each set of backups once,
            // in the order one read serves them.
            let served: Vec<Reported> = pages.concat();
            assert_eq!(
                served, in_scope,
                "case {case:?}: expected {in_scope:#?}, got {served:#?}"
            );
        }
    }

    // Paging through a report is a READ: it moved nothing a later caller sees.
    let after = whole_report(&router, "the report after paging", &[]).await;
    assert_eq!(
        after, expected,
        "case {:?}: expected {expected:#?}, got {after:#?}",
        "the report after paging"
    );
}

#[tokio::test]
async fn a_marker_no_page_of_this_report_issued_is_refused() {
    let router = emulator();
    let identifier = group_name(0);
    expect_ok(
        "the group",
        call(
            &router,
            "CreateDBClusterGroup",
            &[
                ("DBClusterGroupIdentifier", identifier.clone()),
                ("Engine", ENGINES[0].to_string()),
            ],
        )
        .await,
    );

    for (case, token) in [
        ("punctuation only", "!!!!".to_string()),
        ("a word", "not-a-marker".to_string()),
        ("one character", "m".to_string()),
        ("encoded bytes that are no key", "/////w==".to_string()),
        (
            "characters the XML envelope has to escape",
            "a&b<c>\"d'".to_string(),
        ),
    ] {
        let body = expect_error(
            case,
            call(&router, REPORT, &[("Marker", token.clone())]).await,
            400,
            INVALID_PARAMETER_VALUE,
        );
        let message = text(&body, "Message");
        let expected = invalid_marker_message();
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // The refusal is about the TOKEN, not about the member: the report still serves a page
    // when no marker is sent at all.
    let served = whole_report(&router, "the report with no marker", &[]).await;
    assert_eq!(
        served.len(),
        1,
        "case {:?}: the one group's automated backups are reported, got {served:#?}",
        "the report with no marker"
    );
}

#[tokio::test]
async fn the_report_serves_only_the_page_sizes_its_member_publishes() {
    let router = emulator();
    expect_ok(
        "the group",
        call(
            &router,
            "CreateDBClusterGroup",
            &[
                ("DBClusterGroupIdentifier", group_name(0)),
                ("Engine", ENGINES[0].to_string()),
            ],
        )
        .await,
    );

    // "Constraints: Minimum 20, maximum 100" — each published bound is served, and a value one
    // past either of them, or well outside both, is refused.
    for size in [*MAX_RECORDS_RANGE.start(), *MAX_RECORDS_RANGE.end()] {
        let case = format!("MaxRecords {size}");
        let body = expect_ok(
            &case,
            call(&router, REPORT, &[("MaxRecords", size.to_string())]).await,
        );
        assert_eq!(
            reported(&body).len(),
            1,
            "case {case:?}: the one group's automated backups are reported, got {body}"
        );
    }
    // `DBClusterGroupMaxRecords` is bounded by the model (range 20..100), so a value outside
    // that window is refused before the handler runs — with AWS's constraint-violation clause,
    // naming the value, the member in its wire spelling and the bound it broke.
    // (case, the value, the requirement the clause states)
    let below = format!(
        "Member must have value greater than or equal to {}",
        MAX_RECORDS_RANGE.start()
    );
    let above = format!(
        "Member must have value less than or equal to {}",
        MAX_RECORDS_RANGE.end()
    );
    for (case, value, requirement) in [
        (
            "one below the published minimum",
            MAX_RECORDS_RANGE.start() - 1,
            &below,
        ),
        (
            "one above the published maximum",
            MAX_RECORDS_RANGE.end() + 1,
            &above,
        ),
        ("zero", 0, &below),
        ("a negative page size", -1, &below),
    ] {
        let body = expect_error(
            case,
            call(&router, REPORT, &[("MaxRecords", value.to_string())]).await,
            400,
            INVALID_PARAMETER_VALUE,
        );
        let expected = format!(
            "1 validation error detected: Value '{value}' at 'maxRecords' failed to satisfy \
             constraint: {requirement}"
        );
        let message = text(&body, "Message");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}
