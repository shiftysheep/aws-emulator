// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `queryDefinitionNamePrefix` a `DescribeQueryDefinitions` request
//! narrows its answer with.
//!
//! The rule under test: a saved query definition's name puts it in a FOLDER —
//! `PutQueryDefinition$name`: "You can use the name to create a folder structure for your
//! queries. To create a folder, use a forward slash (/) to prefix your query name with a
//! folder name" — so the prefix a read narrows by is read as folder names joined by that
//! slash. A prefix that opens with one, closes with one, or runs two of them together names a
//! folder with no name, and is refused `InvalidParameterException` rather than matched as a
//! plain string.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a
//! response a handler does not actually compute cannot pass.
//!
//! The table spans what the rule generalises over: where in the prefix the slash falls, how
//! many folder segments it names, and the prefixes with slashes INSIDE them that a read
//! narrows by normally.

use serde_json::json;

use crate::harness::{without_sdk_envelope, Logs};

/// The operations under test.
const DESCRIBE: &str = "DescribeQueryDefinitions";
const PUT: &str = "PutQueryDefinition";

/// The error a refused prefix travels under, as the model declares it for this read, and the
/// HTTP status it carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";
const REFUSAL_STATUS: u16 = 400;

/// The sentence the refusal carries, before the clause the AWS SDK closes a CloudWatch Logs
/// refusal with.
const PREFIX_NOT_A_FOLDER_PATH: &str = "QueryNamePrefix parameter can not starts or ends with \
     '/' and must not contains consecutive '/'";

/// The names one read reports.
async fn named(logs: &Logs, prefix: Option<&str>) -> Vec<String> {
    let mut body = json!({});
    if let Some(prefix) = prefix {
        body["queryDefinitionNamePrefix"] = json!(prefix);
    }
    let page = logs.ok(DESCRIBE, &body).await;
    let mut names: Vec<String> = page["queryDefinitions"]
        .as_array()
        .unwrap_or_else(|| panic!("{DESCRIBE} reports a queryDefinitions list, got {page}"))
        .iter()
        .map(|definition| {
            definition["name"]
                .as_str()
                .unwrap_or_else(|| panic!("a query definition carries a name, got {definition}"))
                .to_string()
        })
        .collect();
    names.sort();
    names
}

/// Save one query definition under `name`.
async fn save(logs: &Logs, name: &str) {
    logs.ok(
        PUT,
        &json!({"name": name, "queryString": "fields @timestamp, @message"}),
    )
    .await;
}

/// A prefix that is not a folder path is refused, whichever slash makes it one, and the read
/// reports nothing for it.
#[tokio::test]
async fn a_prefix_that_is_not_a_folder_path_is_refused() {
    const FOLDER: &str = "ops";

    let logs = Logs::new();
    save(&logs, &format!("{FOLDER}/errors")).await;
    save(&logs, &format!("{FOLDER}/latency/p99")).await;

    // Each row: the case and the prefix. Every one of them names a folder with no name.
    let rows: Vec<(&str, String)> = vec![
        ("leading-slash", format!("/{FOLDER}")),
        ("trailing-slash", format!("{FOLDER}/")),
        ("leading-and-trailing-slash", format!("/{FOLDER}/")),
        ("consecutive-slashes", format!("{FOLDER}//errors")),
        ("consecutive-slashes-deeper", format!("{FOLDER}/latency//p99")),
        ("a-slash-alone", "/".to_string()),
        ("two-slashes-alone", "//".to_string()),
    ];

    for (case, prefix) in rows {
        let (code, message) = logs
            .refusal(DESCRIBE, &json!({"queryDefinitionNamePrefix": prefix}))
            .await;
        assert_eq!(
            code, INVALID_PARAMETER,
            "case {case}: expected {INVALID_PARAMETER} for {prefix:?}, got {code}: {message}"
        );
        // The service closes this refusal with the clause the AWS SDK appends, naming this
        // response's own request; the sentence is what is left once that clause is taken off.
        let sentence = without_sdk_envelope(case, &message, REFUSAL_STATUS, INVALID_PARAMETER);
        assert_eq!(
            sentence, PREFIX_NOT_A_FOLDER_PATH,
            "case {case}: expected the folder-path sentence, got {message}"
        );
    }
}

/// A prefix that IS a folder path narrows the read the way the member documents, so what the
/// rows above refuse is the shape of the prefix and not the slash in it.
#[tokio::test]
async fn a_folder_path_prefix_narrows_the_read() {
    let logs = Logs::new();
    for name in ["ops/errors", "ops/latency/p99", "security/audit", "plain"] {
        save(&logs, name).await;
    }

    // Each row: the case, the prefix the read narrows by, and the names it reports. A prefix
    // is read as a folder PATH, so none of these ends with the separator.
    let rows: Vec<(&str, Option<&str>, Vec<&str>)> = vec![
        (
            "no-prefix",
            None,
            vec!["ops/errors", "ops/latency/p99", "plain", "security/audit"],
        ),
        ("a-folder-name", Some("ops"), vec!["ops/errors", "ops/latency/p99"]),
        ("a-nested-folder", Some("ops/latency"), vec!["ops/latency/p99"]),
        ("a-whole-name", Some("security/audit"), vec!["security/audit"]),
        ("no-folder-at-all", Some("plain"), vec!["plain"]),
        ("a-folder-nothing-is-in", Some("unused"), vec![]),
    ];

    for (case, prefix, expected) in rows {
        // A prefix a row narrows by is only refused when it is not a folder path, which is
        // what the rows above cover; these are read.
        let got = named(&logs, prefix).await;
        let wanted: Vec<String> = expected.iter().map(|name| (*name).to_string()).collect();
        assert_eq!(
            got, wanted,
            "case {case}: expected the definitions under {prefix:?}, got {got:?}"
        );
    }
}

/// The refusal is about the prefix alone: a definition SAVED under a name a refused prefix
/// would match is still there to be read by a prefix that is a folder path.
#[tokio::test]
async fn a_refused_prefix_reports_nothing_and_changes_nothing() {
    const NAME: &str = "ops/errors";

    let logs = Logs::new();
    save(&logs, NAME).await;

    let before = named(&logs, None).await;
    let code = logs
        .err(DESCRIBE, &json!({"queryDefinitionNamePrefix": "/ops"}))
        .await;
    assert_eq!(
        code, INVALID_PARAMETER,
        "case refused: expected {INVALID_PARAMETER}, got {code}"
    );
    let after = named(&logs, None).await;
    assert_eq!(
        after, before,
        "case refused: a refused read changes nothing, got {after:?}"
    );
    assert_eq!(
        after,
        vec![NAME.to_string()],
        "case refused: the saved definition is still there, got {after:?}"
    );
}
