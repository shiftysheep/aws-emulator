// SPDX-License-Identifier: CC0-1.0

//! Where a PARAMETER report resumes for the `Marker` a request carries.
//!
//! RULE under test: a `Marker` names a POSITION in the order the report serves its rows —
//! ascending `ParameterName` — and the page resumes at the first parameter whose name sits
//! BEYOND the key the token carries ("the response includes only records beyond the marker",
//! `DescribeDBParametersMessage$Marker`). So a token whose key is no parameter name at all
//! still names the stretch of the order after it and is SERVED, exactly as one naming a row
//! the report holds is; only a token this front door's codec could not have produced at all —
//! which names no position in any order — is refused, with the sentence those reports echo the
//! token in.
//!
//! `tests/all/db_parameters.rs` owns the page WINDOW and the walk across the markers a report
//! issues; what is pinned here is where a page resumes for a token whose key the report does
//! not hold, which no issued marker can show.
//!
//! The rows span a key the report holds, keys it does not hold at three places in its order
//! (before every row, between two rows, past every row), and a token that is no token; and the
//! unheld-key property is driven over a second report — the family-level engine defaults, whose
//! rows are the published catalogue rather than a caller's settings — so the rule is the
//! paginator's and not one operation's.
//!
//! Sources: `smithy_query(query="operation",operation="DescribeDBParameters,\
//! DescribeEngineDefaultParameters")` for the members and the paging contract, over
//! `services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json`.

use service_com_amazonaws_rds_amazonrdsv19::state::{encode_marker, MAX_PARAMETERS_PER_MODIFY};

use crate::db_instances::{call, emulator, expect_error, expect_ok, optional_text, text, REGION};
use crate::db_parameters::{create_group, describe, modify_in};
use crate::engine_default_parameters::reported;

/// The error code Amazon RDS answers a `Marker` it cannot place with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The smallest page `MaxRecords` admits ("Minimum 20, maximum 100"), so a row below is read
/// in as few pages as the model allows.
const SMALLEST_PAGE: usize = 20;

/// The sentence a parameter report refuses a token it could not have produced with.
fn invalid_marker_message(token: &str) -> String {
    format!(
        "Invalid marker: {token}. Please use the marker returned from the prior request or \
         omit the marker parameter."
    )
}

/// The parameter names the group under test holds, in the order the report serves them.
fn stored_names() -> Vec<String> {
    (0..SMALLEST_PAGE + 5)
        .map(|index| format!("p_{index:03}"))
        .collect()
}

/// RULE: the page a parameter report resumes is the rows BEYOND the key the `Marker` carries,
/// whether or not the report holds a row under that key.
#[tokio::test]
async fn a_parameter_report_resumes_beyond_the_key_its_marker_carries() {
    let router = emulator();
    // A family with no published catalogue, so the report is exactly what the group holds and
    // each row's place in the order is known.
    let group = create_group(&router, "marker placement", "marker-place-pg", "db2-se").await;
    let names = stored_names();
    for chunk in names.chunks(MAX_PARAMETERS_PER_MODIFY) {
        let settings: Vec<(&str, &str, Option<&str>)> = chunk
            .iter()
            .map(|name| (name.as_str(), "1", None))
            .collect();
        expect_ok(
            "filling the group",
            modify_in(&router, REGION, &group, &settings).await,
        );
    }

    // (the case, the key the token carries, the first row the page must open at)
    let rows: Vec<(&str, String, Option<&str>)> = vec![
        (
            "a key the report holds",
            names[3].clone(),
            Some(names[4].as_str()),
        ),
        (
            // Between two rows: no parameter is stored under it, and the order after it opens
            // at the same row the key before it resumes at.
            "a key between two rows the report holds",
            format!("{}0", names[3]),
            Some(names[4].as_str()),
        ),
        (
            "a key before every row",
            "a".to_string(),
            Some(names[0].as_str()),
        ),
        (
            // Past the last row: the order after it is empty, which is a page and not a
            // refusal.
            "a key past every row",
            "zzzzzzzz".to_string(),
            None,
        ),
    ];

    for (case, key, opens_at) in rows {
        let body = expect_ok(
            case,
            describe(
                &router,
                &group,
                &[("Marker", encode_marker(&key)), ("MaxRecords", SMALLEST_PAGE.to_string())],
            )
            .await,
        );
        let served: Vec<String> = reported(&body).into_iter().map(|row| row.name).collect();
        assert_eq!(
            served.first().map(String::as_str),
            opens_at,
            "case {case:?}: expected the page to open at {opens_at:?}, got {served:?}"
        );
        let expected: Vec<String> = names
            .iter()
            .filter(|name| **name > key)
            .take(SMALLEST_PAGE)
            .cloned()
            .collect();
        assert_eq!(
            served, expected,
            "case {case:?}: expected the rows beyond {key:?}, got {served:?}"
        );
    }
}

/// RULE (the other half): a token this front door's codec could not have produced names no
/// position in any order and is refused, with the token the request carried echoed back.
///
/// The rows span text outside the token alphabet, text inside it that cannot be a whole token,
/// and a token whose own characters are fine but whose length is not.
#[tokio::test]
async fn a_token_the_codec_could_not_have_produced_is_refused_naming_it() {
    let router = emulator();
    let group = create_group(&router, "marker refusal", "marker-refuse-pg", "db2-se").await;
    expect_ok(
        "one stored parameter, so the report holds a row at all",
        modify_in(&router, REGION, &group, &[("p_000", "1", None)]).await,
    );

    for token in ["not-a-marker-this-service-minted", "!!!!", "a"] {
        let case = format!("a token the codec could not have produced: {token:?}");
        let body = expect_error(
            &case,
            describe(&router, &group, &[("Marker", token.to_string())]).await,
            400,
            INVALID_PARAMETER_VALUE,
        );
        let expected = invalid_marker_message(token);
        assert_eq!(
            text(&body, "Message"),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            text(&body, "Message")
        );
    }
}

/// RULE over a SECOND report of the class: the family-level engine defaults resume from a key
/// no row of the published catalogue holds at the same place the issued marker before it
/// resumes at.
#[tokio::test]
async fn the_engine_default_report_places_a_key_it_holds_no_row_under() {
    let router = emulator();
    let family = "mysql8.0";
    let first = expect_ok(
        "the first page of the published catalogue",
        call(
            &router,
            "DescribeEngineDefaultParameters",
            &[
                ("DBParameterGroupFamily".to_string(), family.to_string()),
                ("MaxRecords".to_string(), SMALLEST_PAGE.to_string()),
            ],
        )
        .await,
    );
    let issued = optional_text(&first, "Marker")
        .expect("the published catalogue is longer than one page, so a Marker is owed");
    let last_served = reported(&first)
        .into_iter()
        .map(|row| row.name)
        .next_back()
        .expect("the first page carries rows");

    // The next page as the issued token resumes it, and as a key NO row is published under —
    // the name the page ended at with one character appended, which sorts between that row and
    // whatever follows it — resumes it: the same rows either way.
    let mut pages: Vec<Vec<String>> = Vec::new();
    for token in [issued, encode_marker(&format!("{last_served}\u{0}"))] {
        let body = expect_ok(
            "the page after the first",
            call(
                &router,
                "DescribeEngineDefaultParameters",
                &[
                    ("DBParameterGroupFamily".to_string(), family.to_string()),
                    ("MaxRecords".to_string(), SMALLEST_PAGE.to_string()),
                    ("Marker".to_string(), token),
                ],
            )
            .await,
        );
        pages.push(reported(&body).into_iter().map(|row| row.name).collect());
    }
    assert_eq!(
        pages[0], pages[1],
        "case {:?}: a key no row is published under resumes the report where the issued token \
         does, got {pages:?}",
        "an unheld key beside the issued token"
    );
    assert!(
        !pages[0].is_empty(),
        "case {:?}: the page after the first carries rows, got {pages:?}",
        "an unheld key beside the issued token"
    );
}
