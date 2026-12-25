// SPDX-License-Identifier: CC0-1.0

//! A refusal's SENTENCE is Amazon Redshift's own, end to end over the awsQuery
//! wire.
//!
//! The RULE every case here asserts: an error message is part of the contract —
//! its fixed text is reproduced exactly as Amazon Redshift words it for that
//! error class, and only the parts the class makes variable are substituted, each
//! taken from the REQUEST or from the store. So a refusal names the members the
//! constraint is about, reports a length as a number rather than echoing the
//! value it measured, and carries nothing else of the request.
//!
//! Four classes are covered, each over a TABLE whose rows differ along what the
//! class generalises over:
//!
//! * a `Marker` no page of this service handed out — refused rather than served
//!   as an empty page, over the operations the shared pager serves and over the
//!   FORM and LENGTH of the forged cursor;
//! * two members an operation accepts only one of — the sentence names both, over
//!   the operations that publish such a constraint;
//! * a `ClusterVersion` outside the published catalog — over the ways a version
//!   can miss it;
//! * a tag key or value outside its published length bounds — over both halves of
//!   the pair, several lengths past each bound, multi-byte text, and the
//!   operations that take a `TagList`.
//!
//! Every expected sentence is spelled out HERE rather than taken from the crate
//! under test, so wording that drifts fails this suite.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::{assert_refusal, Answer, Emulator};

/// The Region the shared harness signs every request for.
const REGION: &str = "us-west-2";

/// The code this service answers a parameter it cannot honour with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The code this service answers a COMBINATION of parameters it cannot honour
/// with.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";

/// The modelled fault a tag set this API will not store earns.
const INVALID_TAG: &str = "InvalidTagFault";

/// POST one action with owned parameters.
async fn call(emulator: &Emulator, action: &str, params: &[(String, String)]) -> Answer {
    let borrowed: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    emulator.call(action, &borrowed).await
}

#[tokio::test]
async fn a_marker_no_page_handed_out_is_refused_with_the_cursor_it_carried() {
    let emulator = Emulator::new();

    // The rows differ along the FORM of the forgery — a word, a bare offset, an
    // offset under a tag the pager did not write, a digest — and along the
    // length, from a handful of characters to the kilobytes a corrupted or
    // foreign cursor can carry.
    let forged = [
        ("not a cursor at all", "nonsense".to_string()),
        ("a bare offset", "7".to_string()),
        ("an offset with a forged tag", "7.deadbeef".to_string()),
        ("a digest", "2a13edda77ba6298".repeat(4)),
        ("a cursor of several kilobytes", "b792c425a18119e9".repeat(256)),
    ];

    // The pager serves every paginated read, so the rule is asserted across the
    // operations it refuses a cursor for. `DescribeClusters` pages under its own
    // window, where such a cursor is served as the sequence's empty end
    // (`crate::describe_clusters_identifier_filter`).
    for action in [
        "DescribeReservedNodes",
        "DescribeClusterVersions",
        "DescribeSnapshotCopyGrants",
        "DescribeEventSubscriptions",
    ] {
        for (why, cursor) in &forged {
            let case = format!("{action} with {why}");
            let answer = emulator.call(action, &[("Marker", cursor)]).await;
            assert_refusal(
                &case,
                &answer,
                400,
                INVALID_PARAMETER_VALUE,
                &format!(
                    "Invalid marker: {cursor}. Please use the marker returned from the prior \
                     request or omit the marker parameter."
                ),
            );
        }

        // The same read carrying no cursor is served, so the refusals above are
        // the member and not the operation.
        let served = emulator.call(action, &[]).await;
        assert_eq!(
            served.status, 200,
            "case {action} with no cursor: expected 200, got {} with body {}",
            served.status, served.body
        );
    }
}

#[tokio::test]
async fn a_cursor_a_page_handed_out_still_resumes_the_sequence() {
    let emulator = Emulator::new();

    // The pager refuses what it cannot place, so the cursor it DOES hand out has
    // to keep resuming: a page is walked here to prove the refusal above is about
    // forged cursors and not about cursors.
    let total = usize::try_from(state::MAX_RECORDS_MIN).expect("the window's minimum is positive") + 3;
    for index in 0..total {
        let created = emulator.create_minimal(&format!("pager-{index:02}")).await;
        assert_eq!(
            created.status, 200,
            "case seed cluster {index}: expected 200, got {} with body {}",
            created.status, created.body
        );
    }

    let page_size = state::MAX_RECORDS_MIN.to_string();
    let first = emulator
        .call("DescribeClusters", &[("MaxRecords", &page_size)])
        .await;
    let cursor = first
        .text("Marker")
        .expect("a page with records left over hands back a cursor");
    let resumed = emulator
        .call(
            "DescribeClusters",
            &[("MaxRecords", &page_size), ("Marker", &cursor)],
        )
        .await;
    assert_eq!(
        (resumed.status, resumed.text("Marker")),
        (200, None),
        "case resume the issued cursor: expected the last page, got {} / {:?} with body {}",
        resumed.status,
        resumed.error_code(),
        resumed.body
    );
}

#[tokio::test]
async fn two_members_an_operation_takes_only_one_of_are_refused_naming_both() {
    let emulator = Emulator::new();

    let created = emulator.create_minimal("exclusive-cluster").await;
    assert_eq!(
        created.status, 200,
        "case seed cluster: expected 200, got {} with body {}",
        created.status, created.body
    );

    // Each row is an operation whose documented constraint admits either the
    // selector or the cursor, with the member names in the order the constraint
    // states them.
    let rows = [
        ("DescribeClusters", "ClusterIdentifier", "exclusive-cluster"),
        (
            "DescribeClusterDbRevisions",
            "ClusterIdentifier",
            "exclusive-cluster",
        ),
        (
            "DescribeSnapshotCopyGrants",
            "SnapshotCopyGrantName",
            "some-grant",
        ),
    ];
    for (action, member, value) in rows {
        // The COMBINATION is decided before either member is: the selector names a
        // cluster that exists on one row and a grant that does not on another, and
        // the cursor is one no page handed out — yet every row earns the same
        // combination refusal rather than the not-found or invalid-marker one.
        let params = vec![
            (member.to_string(), value.to_string()),
            ("Marker".to_string(), "0.00000000".to_string()),
        ];
        let answer = call(&emulator, action, &params).await;
        assert_refusal(
            &format!("{action} with {member} and Marker"),
            &answer,
            400,
            INVALID_PARAMETER_COMBINATION,
            &format!("{member} and Marker cannot both be provided."),
        );
    }
}

#[tokio::test]
async fn a_cluster_version_outside_the_catalog_is_refused_by_the_version_alone() {
    let emulator = Emulator::new();

    // The rows differ along HOW the value misses the catalog, and the sentence a
    // row earns follows from that: a value SPELLED as an engine version was
    // looked up and not found, while a value that is no version at all never
    // named one. Each row carries the whole sentence it must be refused with.
    let outside: Vec<(String, String)> = vec![
        ("2.0".to_string(), "Cannot find Cluster version 2.0".to_string()),
        ("0.9".to_string(), "Cannot find Cluster version 0.9".to_string()),
        (
            "10.47".to_string(),
            "Cannot find Cluster version 10.47".to_string(),
        ),
        ("1".to_string(), "Cannot find version 1".to_string()),
        ("1.0.1".to_string(), "Cannot find version 1.0.1".to_string()),
        ("1.x".to_string(), "Cannot find version 1.x".to_string()),
        ("latest".to_string(), "Cannot find version latest".to_string()),
        {
            let oversized = format!("1.0{}", "9f3c2a".repeat(64));
            let sentence = format!("Cannot find version {oversized}");
            (oversized, sentence)
        },
    ];
    for (version, sentence) in &outside {
        let answer = emulator
            .call(
                "DescribeOrderableClusterOptions",
                &[("ClusterVersion", version)],
            )
            .await;
        assert_refusal(
            &format!("DescribeOrderableClusterOptions with {version}"),
            &answer,
            400,
            INVALID_PARAMETER_COMBINATION,
            sentence,
        );
    }

    // A version the catalog does offer selects options instead of refusing, so
    // the refusals above are the value and not the member.
    let offered = emulator.call("DescribeClusterVersions", &[]).await;
    let version = offered
        .text("ClusterVersion")
        .expect("the catalog offers at least one engine version");
    let served = emulator
        .call(
            "DescribeOrderableClusterOptions",
            &[("ClusterVersion", &version)],
        )
        .await;
    assert_eq!(
        served.status, 200,
        "case DescribeOrderableClusterOptions with the offered {version}: expected 200, got {} \
         with body {}",
        served.status, served.body
    );
}

/// The form parameters carrying one tag on a request that takes a `TagList`.
fn tag_params(key: &str, value: &str) -> Vec<(String, String)> {
    vec![
        ("Tags.Tag.1.Key".to_string(), key.to_string()),
        ("Tags.Tag.1.Value".to_string(), value.to_string()),
    ]
}

#[tokio::test]
async fn a_tag_past_its_length_bound_is_refused_by_the_length_it_carried() {
    let emulator = Emulator::new();
    let created = emulator.create_minimal("tag-sentence-cluster").await;
    assert_eq!(
        created.status, 200,
        "case seed cluster: expected 200, got {} with body {}",
        created.status, created.body
    );
    let arn = state::cluster_arn("tag-sentence-cluster", REGION);

    // Each row is a tag past one of the two published bounds and the sentence it
    // earns: the bounds the guide publishes and the LENGTH of what the request
    // sent, which is counted in Unicode characters — so a multi-byte key is
    // measured by what it spells rather than by how UTF-8 encodes it. The rows
    // differ along which half of the pair breaks its bound, how far past it the
    // value is, and whether the text is ASCII or multi-byte.
    let key_rows: Vec<(String, usize)> = vec![
        ("k".repeat(state::TAG_KEY_MAX_LEN + 1), state::TAG_KEY_MAX_LEN + 1),
        ("k".repeat(state::TAG_KEY_MAX_LEN + 72), state::TAG_KEY_MAX_LEN + 72),
        ("k".repeat(1_000), 1_000),
        ("é".repeat(state::TAG_KEY_MAX_LEN + 1), state::TAG_KEY_MAX_LEN + 1),
    ];
    for (key, length) in &key_rows {
        let mut params = vec![("ResourceName".to_string(), arn.clone())];
        params.extend(tag_params(key, "v"));
        let answer = call(&emulator, "CreateTags", &params).await;
        assert_refusal(
            &format!("CreateTags with a key of {length} characters"),
            &answer,
            400,
            INVALID_TAG,
            &format!(
                "Tag key(s) must have a length of 1 to {} unicode characters. Received key of \
                 length {length}.",
                state::TAG_KEY_MAX_LEN
            ),
        );
        assert!(
            !answer.body.contains(key.as_str()),
            "case CreateTags with a key of {length} characters: the refusal must report the \
             length rather than echo the key, got body {}",
            answer.body
        );
    }

    let value_rows: Vec<(String, usize)> = vec![
        (
            "v".repeat(state::TAG_VALUE_MAX_LEN + 1),
            state::TAG_VALUE_MAX_LEN + 1,
        ),
        ("v".repeat(2_048), 2_048),
        (
            "é".repeat(state::TAG_VALUE_MAX_LEN + 1),
            state::TAG_VALUE_MAX_LEN + 1,
        ),
    ];
    for (value, length) in &value_rows {
        let mut params = vec![("ResourceName".to_string(), arn.clone())];
        params.extend(tag_params("in-bounds-key", value));
        let answer = call(&emulator, "CreateTags", &params).await;
        assert_refusal(
            &format!("CreateTags with a value of {length} characters"),
            &answer,
            400,
            INVALID_TAG,
            &format!(
                "Tag value(s) are allowed a max length of {} unicode characters. Received value \
                 of length {length}.",
                state::TAG_VALUE_MAX_LEN
            ),
        );
        assert!(
            !answer.body.contains(value.as_str()),
            "case CreateTags with a value of {length} characters: the refusal must report the \
             length rather than echo the value, got body {}",
            answer.body
        );
    }

    // A tag AT each bound is stored, so the refusals above are the length and not
    // the operation.
    let mut params = vec![("ResourceName".to_string(), arn.clone())];
    params.extend(tag_params(
        &"k".repeat(state::TAG_KEY_MAX_LEN),
        &"v".repeat(state::TAG_VALUE_MAX_LEN),
    ));
    let answer = call(&emulator, "CreateTags", &params).await;
    assert_eq!(
        answer.status, 200,
        "case CreateTags at both bounds: expected 200, got {} with body {}",
        answer.status, answer.body
    );
}

#[tokio::test]
async fn every_operation_that_takes_tags_reports_the_same_length_sentence() {
    let emulator = Emulator::new();
    let too_long_key = "k".repeat(state::TAG_KEY_MAX_LEN + 1);
    let expected = format!(
        "Tag key(s) must have a length of 1 to {} unicode characters. Received key of length {}.",
        state::TAG_KEY_MAX_LEN,
        state::TAG_KEY_MAX_LEN + 1
    );

    // One validator serves every operation that carries a `TagList`, so the same
    // tag earns the same sentence whichever write refuses it.
    let rows: Vec<(&str, Vec<(String, String)>)> = vec![
        (
            "CreateSnapshotSchedule",
            vec![(
                "ScheduleIdentifier".to_string(),
                "tagged-schedule".to_string(),
            )],
        ),
        (
            "CreateSnapshotCopyGrant",
            vec![(
                "SnapshotCopyGrantName".to_string(),
                "tagged-grant".to_string(),
            )],
        ),
        (
            "CreateHsmClientCertificate",
            vec![(
                "HsmClientCertificateIdentifier".to_string(),
                "tagged-certificate".to_string(),
            )],
        ),
    ];
    for (action, base) in rows {
        let mut params = base;
        params.extend(tag_params(&too_long_key, "v"));
        let answer = call(&emulator, action, &params).await;
        assert_refusal(
            &format!("{action} with a key one past its bound"),
            &answer,
            400,
            INVALID_TAG,
            &expected,
        );
    }
}
