// SPDX-License-Identifier: CC0-1.0

//! Where one page of a FILTERED `GetTables` listing ends.
//!
//! RULE: `MaxResults` is "the maximum number of tables to RETURN in a single response"
//! (`GetTablesRequest$MaxResults`) and `Expression` selects "only those tables whose names match
//! the pattern" (`GetTablesRequest$Expression`), and RECORDED behaviour is that the two meet
//! this way round: the page size bounds how many of the database's tables one response READS, in
//! the catalog's own name order, and the pattern selects inside what was read. So a filtered
//! response carries the matches among the next `MaxResults` tables — fewer entries than the page
//! size whenever a table it passed over sits inside that window, and none at all when the window
//! holds no match — and a `NextToken` comes back while the database holds a table after the
//! window, whether or not any of the remaining tables matches. A walk therefore ends where the
//! database's TABLES run out rather than where the matches do, and no table is ever pulled
//! forward out of a later window onto this page.
//!
//! The rows differ along what the rule generalises over: how many tables are stored, where the
//! tables the pattern leaves out sit in the catalog's order (first, last, between two matches,
//! and alternating with them), the page size asked for (one, one that divides the window, one
//! that does not, one larger than the whole database), and the shape of the pattern (a suffix, a
//! prefix, an exact name, everything, nothing).
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok, table_names};

/// The database each row pages over.
const DATABASE: &str = "page_boundary_warehouse";

/// One row of the table below.
struct Boundary {
    /// What this row varies, named in every assertion it drives.
    case: &'static str,
    /// The tables the database holds, created in this order (the catalog keeps them in its
    /// own name order, which is the order a page window is cut from).
    stored: &'static [&'static str],
    /// The `Expression` the listing selects by.
    expression: &'static str,
    /// The `MaxResults` every call of the walk asks for.
    page_size: i64,
    /// The tables each response must report, in order: one entry per response of the walk, and
    /// an EMPTY entry for a response whose window held no match at all.
    pages: &'static [&'static [&'static str]],
}

/// The rows.
const BOUNDARIES: &[Boundary] = &[
    Boundary {
        case: "a non-matching table between two matches, one table read per response",
        stored: &["alpha_logs", "beta_sales", "gamma_logs"],
        expression: "*_logs",
        page_size: 1,
        // The second window holds `beta_sales` alone, which the pattern passes over: the
        // response is empty and still continues, because a table follows the window.
        pages: &[&["alpha_logs"], &[], &["gamma_logs"]],
    },
    Boundary {
        case: "a non-matching table between two matches, two tables read per response",
        stored: &["alpha_logs", "beta_sales", "gamma_logs"],
        expression: "*_logs",
        page_size: 2,
        pages: &[&["alpha_logs"], &["gamma_logs"]],
    },
    Boundary {
        case: "the non-matching tables first in the catalog's order",
        stored: &["aaa_sales", "bbb_sales", "ccc_logs", "ddd_logs"],
        expression: "*_logs",
        page_size: 2,
        pages: &[&[], &["ccc_logs", "ddd_logs"]],
    },
    Boundary {
        case: "the non-matching tables last in the catalog's order",
        stored: &["aaa_logs", "bbb_logs", "yyy_sales", "zzz_sales"],
        expression: "*_logs",
        page_size: 2,
        pages: &[&["aaa_logs", "bbb_logs"], &[]],
    },
    Boundary {
        case: "matches alternating with the tables left out, a window that divides them",
        stored: &[
            "a_logs", "b_sales", "c_logs", "d_sales", "e_logs", "f_sales",
        ],
        expression: "*_logs",
        page_size: 3,
        pages: &[&["a_logs", "c_logs"], &["e_logs"]],
    },
    Boundary {
        case: "matches alternating with the tables left out, a window that does not",
        stored: &[
            "a_logs", "b_sales", "c_logs", "d_sales", "e_logs", "f_sales",
        ],
        expression: "*_logs",
        page_size: 2,
        pages: &[&["a_logs"], &["c_logs"], &["e_logs"]],
    },
    Boundary {
        case: "a window larger than the whole database",
        stored: &["a_logs", "b_sales", "c_logs"],
        expression: "*_logs",
        page_size: 50,
        pages: &[&["a_logs", "c_logs"]],
    },
    Boundary {
        case: "a prefix pattern",
        stored: &["events_one", "events_two", "orders", "shipments"],
        expression: "events*",
        page_size: 2,
        pages: &[&["events_one", "events_two"], &[]],
    },
    Boundary {
        case: "an exact name",
        stored: &["events_one", "events_two", "orders"],
        expression: "orders",
        page_size: 3,
        pages: &[&["orders"]],
    },
    Boundary {
        case: "a pattern that selects everything",
        stored: &["events_one", "orders", "shipments"],
        expression: "*",
        page_size: 2,
        pages: &[&["events_one", "orders"], &["shipments"]],
    },
    Boundary {
        case: "a pattern that selects nothing",
        stored: &["events_one", "orders", "shipments"],
        expression: "sales*",
        page_size: 3,
        pages: &[&[]],
    },
];

/// Create `DATABASE` holding `stored`.
async fn given_tables(router: &MultiServiceRouter, stored: &[&str]) {
    ok(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    for table in stored {
        ok(
            router,
            "CreateTable",
            &json!({ "DatabaseName": DATABASE, "TableInput": { "Name": table } }),
        )
        .await;
    }
}

/// A response of a filtered listing holds the matches among the next `MaxResults` tables, and
/// carries a continuation token exactly while the database holds a table after that window.
#[tokio::test]
async fn a_filtered_page_holds_the_matches_of_the_window_it_read() {
    for Boundary {
        case,
        stored,
        expression,
        page_size,
        pages,
    } in BOUNDARIES
    {
        let router = emulator();
        given_tables(&router, stored).await;

        let mut token: Option<String> = None;
        let mut walked: Vec<String> = Vec::new();
        for (index, expected) in pages.iter().enumerate() {
            let mut body = json!({
                "DatabaseName": DATABASE,
                "Expression": expression,
                "MaxResults": page_size,
            });
            if let Some(cursor) = &token {
                body["NextToken"] = json!(cursor);
            }

            let answered = ok(&router, "GetTables", &body).await;
            let reported = table_names(&answered);
            assert_eq!(
                reported,
                expected
                    .iter()
                    .map(|name| (*name).to_string())
                    .collect::<Vec<String>>(),
                "case {case}: response {index} must report the matches of the window it read, \
                 got {answered}"
            );
            assert!(
                i64::try_from(reported.len()).unwrap_or(i64::MAX) <= *page_size,
                "case {case}: response {index} must hold at most {page_size} tables, got \
                 {reported:?}"
            );
            walked.extend(reported);

            token = answered
                .get("NextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            assert_eq!(
                token.is_some(),
                index + 1 < pages.len(),
                "case {case}: response {index} carries a NextToken exactly while the database \
                 has a table after the window it read, and this walk is {} response(s) long, \
                 got {answered}",
                pages.len()
            );
        }

        // The walk reported every matching table exactly once, and nothing the pattern left
        // out: the window moves records between responses, it never drops or repeats one.
        let selected: Vec<String> = pages
            .iter()
            .flat_map(|page| page.iter().map(|name| (*name).to_string()))
            .collect();
        assert_eq!(
            walked, selected,
            "case {case}: the walk must report the selection exactly once, in the catalog's \
             own order, got {walked:?}"
        );
    }
}
