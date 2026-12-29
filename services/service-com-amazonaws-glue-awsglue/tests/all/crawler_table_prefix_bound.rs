// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the crawler's `TablePrefix`: the bound a create holds it to, and the
//! name the table a crawl registers carries under it.
//!
//! The rule under test: `TablePrefix` is "the table prefix used for catalog tables that are
//! created", a string of 0 to 128 characters (`smithy_query(query="shape",
//! shape="TablePrefix")`, `length 0..128`) — a value past that bound names no crawler the
//! service writes, so the create is refused, and a value inside it is stored and every table
//! a crawl of that crawler registers is named the prefix followed by the dataset the crawl
//! found, whatever the length of either.
//!
//! The rows differ along what the rule generalises over: the LENGTH of the prefix, taken at
//! each published bound (the empty prefix and the 128-character one), inside it and one past
//! it.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, and the objects
//! the crawl reads are staged through Amazon S3's own `PutObject`. The due instant the owed
//! finish falls at is moved THROUGH THE STORE ([`crate::crawler_runs::set_due_instant`]), so
//! nothing here waits on the wall clock.

use serde_json::json;

use crate::crawler_runs::{
    already_past, emulator_with_s3, given_database, set_due_instant, stage, DATABASE, ROLE,
};
use crate::wire::{call, ok, table_names};

/// The folder the crawl walks, which is the dataset's own name: a dataset is named after the
/// last folder level of the include path, and the prefix is written in front of that.
const DATASET: &str = "rows";

/// The longest prefix the model admits (`TablePrefix`, `length 0..128`).
const MAX_PREFIX: usize = 128;

/// A prefix of `length` characters, built out of a repeating alphabet so a name the catalog
/// holds can be told apart from a truncation of it.
fn prefix_of(length: usize) -> String {
    "abcdefghij".chars().cycle().take(length).collect()
}

/// A crawl under a prefix inside the bound registers the dataset it found under the prefix
/// followed by the dataset's name — at the empty bound, inside the range and at the
/// 128-character bound alike.
#[tokio::test]
async fn a_crawl_names_its_table_after_the_table_prefix() {
    let cases: [(&str, usize); 4] = [
        ("the empty prefix, the lower bound", 0),
        ("a short prefix", 2),
        ("one character below the bound", MAX_PREFIX - 1),
        ("the longest prefix the model admits", MAX_PREFIX),
    ];
    let (router, engine) = emulator_with_s3();
    given_database(&router, DATABASE).await;
    for (case, length) in cases {
        let prefix = prefix_of(length);
        let bucket = format!("crawl-prefix-{length}");
        let crawler = format!("crawler-prefix-{length}");
        stage(
            &router,
            &bucket,
            &[(
                &format!("{DATASET}/part.csv"),
                "id,name\n1,alpha\n",
            )],
        )
        .await;
        let mut body = json!({
            "Name": crawler,
            "Role": ROLE,
            "DatabaseName": DATABASE,
            "Targets": { "S3Targets": [{ "Path": format!("s3://{bucket}/{DATASET}/") }] },
        });
        body["TablePrefix"] = json!(prefix);
        let (status, parsed) = call(&router, "CreateCrawler", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a prefix of {length} characters is inside the bound, so the create \
             must be served, got {status} with {parsed}"
        );
        ok(&router, "StartCrawler", &json!({ "Name": crawler })).await;
        set_due_instant(&engine, already_past());
        // The finish the clock now owes is materialised by a read of the crawler, which is
        // where the crawl writes what it found.
        ok(&router, "GetCrawler", &json!({ "Name": crawler })).await;

        let page = ok(
            &router,
            "GetTables",
            &json!({ "DatabaseName": DATABASE, "Expression": format!("{prefix}{DATASET}") }),
        )
        .await;
        let names = table_names(&page);
        let expected = format!("{prefix}{DATASET}");
        assert_eq!(
            names,
            vec![expected.clone()],
            "case {case:?}: the crawl must register one table named {expected:?} \
             ({} characters), got {names:?}",
            expected.len()
        );
    }
}

/// A prefix PAST the bound names no crawler the service writes, so the create is refused and
/// nothing is stored for it.
#[tokio::test]
async fn a_table_prefix_past_the_bound_is_refused() {
    let cases: [(&str, usize); 2] = [
        ("one character past the bound", MAX_PREFIX + 1),
        ("far past the bound", MAX_PREFIX * 2),
    ];
    let (router, _engine) = emulator_with_s3();
    given_database(&router, DATABASE).await;
    for (case, length) in cases {
        let crawler = format!("crawler-over-bound-{length}");
        let body = json!({
            "Name": crawler,
            "Role": ROLE,
            "DatabaseName": DATABASE,
            "Targets": { "S3Targets": [{ "Path": "s3://crawl-prefix-bound/rows/" }] },
            "TablePrefix": prefix_of(length),
        });
        let (status, parsed) = call(&router, "CreateCrawler", &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a prefix of {length} characters is past the 128 the model admits, \
             so the create must be refused, got {status} with {parsed}"
        );
        let (status, parsed) = call(&router, "GetCrawler", &json!({ "Name": crawler })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: nothing is stored for a refused create, so the crawler must not be \
             readable, got {status} with {parsed}"
        );
    }
}
