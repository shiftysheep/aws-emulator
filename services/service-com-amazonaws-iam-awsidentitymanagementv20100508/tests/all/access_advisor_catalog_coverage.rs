// SPDX-License-Identifier: CC0-1.0

//! A published prefix a service-last-accessed report does not enumerate, read through the
//! operation that reports on ONE service.
//!
//! RULE: the prefixes a report enumerates are the subset access-advisor data covers, not the
//! set IAM publishes — so a published prefix the data does not cover still NAMES a service, and
//! a read that takes a single `ServiceNamespace` answers for it instead of refusing it as a
//! namespace naming nothing.
//!
//! The table's rows differ along what the rule generalises over: whether the data covers the
//! prefix at all, whether it is a capability prefix published beside its own service's prefix
//! or a service's own, and where in the ascending order it sits.
//!
//! What the sibling suites own and this one does not repeat: WHICH prefixes the data covers and
//! the display name bound to each, plus the same acceptance read through the operation that
//! takes a LIST of namespaces (`tests/all/access_advisor_covered_services.rs`, whose `COVERED`
//! and `UNCOVERED` tables are the catalog rows); the POSITION of each entry
//! (`tests/all/access_advisor_reported_membership.rs`); the refusal a namespace naming no
//! published service is answered with (`tests/all/service_last_accessed_details.rs`); and the
//! report's job lifecycle and paging (`tests/all/service_last_accessed_details.rs`).
//!
//! The awsQuery harness (`router`, `call`, `element`, `await_completed_report`) is the one
//! `tests/all/user_lifecycle.rs` owns and every suite in this crate shares.

use crate::user_lifecycle::{await_completed_report, call, element, router};

/// A grant reaching every service, so the report the read below names is about a principal
/// every covered service is in reach of.
const EVERY_ACTION: &str =
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"*","Resource":"*"}]}"#;

/// Prefixes the read below names, with whether access-advisor data covers them.
///
/// SOURCE: the Service Authorization Reference's prefixes, as the catalog publishes them
/// (`tests/all/access_advisor_covered_services.rs` carries the display name each is published
/// under). The rows span prefixes the data does NOT cover — one product's cases capability, the
/// activation and support prefixes of one
/// appliance family, a data-interchange service — and prefixes it does, including a database's
/// elastic-cluster deployment option, two of the
/// same appliance family and services from other letters of the order, so the read is asserted
/// over both sides of the subset.
const NAMED_PREFIXES: &[(&str, bool)] = &[
    ("b2bi", false),
    ("cases", false),
    ("cassandra", true),
    ("docdb-elastic", false),
    ("elemental-activations", false),
    ("elemental-appliances-software", true),
    ("elemental-inference", true),
    ("elemental-support-cases", false),
    ("elemental-support-content", false),
    ("emr-serverless", true),
    ("iam", true),
];

/// RULE: a read that names ONE service answers for every prefix IAM publishes, whether or not a
/// report enumerates an entry for it.
#[tokio::test]
async fn a_read_naming_one_service_accepts_every_published_prefix() {
    let router = router();
    let case = "the published prefixes";
    let user_name = "advisor-single-namespace-read";

    let (status, body) = call(&router, "CreateUser", &[("UserName", user_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateUser must succeed, got {status}: {body}"
    );
    let arn = element(&body, "Arn");
    let (status, body) = call(
        &router,
        "PutUserPolicy",
        &[
            ("UserName", user_name),
            ("PolicyName", "reaches-everything"),
            ("PolicyDocument", EVERY_ACTION),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutUserPolicy must succeed, got {status}: {body}"
    );
    let (status, body) = call(
        &router,
        "GenerateServiceLastAccessedDetails",
        &[("Arn", arn.as_str())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GenerateServiceLastAccessedDetails must succeed, got {status}: {body}"
    );
    let job_id = element(&body, "JobId");
    await_completed_report(&router, case, &job_id).await;

    for (namespace, covered) in NAMED_PREFIXES {
        let (status, body) = call(
            &router,
            "GetServiceLastAccessedDetailsWithEntities",
            &[("JobId", job_id.as_str()), ("ServiceNamespace", namespace)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {namespace:?} (covered={covered}): a published prefix names a service this \
             read reports on, got {status}: {body}"
        );
        assert_eq!(
            element(&body, "JobStatus"),
            service_com_amazonaws_iam_awsidentitymanagementv20100508::state::JOB_STATUS_COMPLETED,
            "case {namespace:?} (covered={covered}): expected the completed report, got {body}"
        );
    }
}
