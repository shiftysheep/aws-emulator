// SPDX-License-Identifier: CC0-1.0

//! What `ListDataSources` answers for a project it holds no data source for.
//!
//! The RULE under test: `projectIdentifier` is bound to the QUERY STRING (smithy_query
//! operation="ListDataSources"), so it NARROWS the data sources the addressed domain holds
//! rather than naming a resource the request addresses — a value nothing matches is the
//! empty page the output's required `items` carries (HTTP 200), never a not-found. The
//! resource this request DOES address is the domain in its path, so a domain this store
//! serves nothing of is still refused.
//!
//! The rows span what the rule generalises over: the FORM of the project identifier (the
//! shortest and the longest its modelled pattern admits, digits only, mixed case, a mix of
//! hyphens and underscores), whether the project exists at all (one the domain holds with no
//! data sources, one it has no record of, and one belonging to ANOTHER domain), and the
//! other filters carried beside it. The contrast row matters as much: the project that DOES
//! have a data source is still reported, so the rule is not "report nothing".

use crate::data_sources::{create, list, listed_ids, DEFAULT_ENVIRONMENT};
use crate::harness::Emulator;
use serde_json::json;

/// Project identifiers this domain holds no data source for, each satisfying `ProjectId`'s
/// modelled pattern `^[a-zA-Z0-9_-]{1,36}$` (smithy_query shape="ProjectId") so that nothing
/// refuses them before the handler runs. The rows differ along what that pattern leaves
/// open.
fn project_identifiers_with_no_data_source() -> Vec<(&'static str, String)> {
    vec![
        ("the shortest identifier the pattern admits", "p".to_string()),
        ("the longest identifier the pattern admits", "x".repeat(36)),
        ("digits only", "80085".to_string()),
        ("mixed case letters", "NoSuchProject".to_string()),
        (
            "a mix of hyphens, underscores and digits",
            "no-such_project_2".to_string(),
        ),
    ]
}

/// The filters a row may carry beside the project, so the rule is asserted for a narrowed
/// listing as well as for a bare one. Each is a query fragment appended to the required
/// `projectIdentifier` (smithy_query operation="ListDataSources").
const EXTRA_FILTERS: &[(&str, &str)] = &[
    ("no other filter", ""),
    ("a type filter", "&type=GLUE"),
    ("a page size", "&maxResults=1"),
    ("an environment filter", "&environmentIdentifier=env-default"),
];

#[tokio::test]
async fn a_project_with_no_data_sources_is_an_empty_page_rather_than_a_miss() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-source-project-filter").await;
    let served_project = dz.project(&domain, "data source project filter").await;
    let empty_project = dz.project(&domain, "data source project filter empty").await;

    // One data source in the served project, so an empty page is the filter's doing and not
    // an empty store.
    let created = create(
        &dz,
        &domain,
        json!({
            "name": "filter-source",
            "projectIdentifier": served_project,
            "type": "GLUE",
            "environmentIdentifier": DEFAULT_ENVIRONMENT,
        }),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "creating the data source expected 201, got {} {:?}",
        created.status, created.body
    );
    let data_source = created.s("id");

    // Another domain with a project of its own: that project is not this domain's, so
    // listing it THROUGH this domain reports nothing.
    let other_domain = dz.available_domain("data-source-project-filter-other").await;
    let other_project = dz
        .project(&other_domain, "data source project filter other")
        .await;

    let mut cases = project_identifiers_with_no_data_source();
    cases.push((
        "a project of this domain holding no data source",
        empty_project.clone(),
    ));
    cases.push(("a project of another domain", other_project.clone()));

    for (label, project) in cases {
        for (filters, query) in EXTRA_FILTERS {
            let answer = list(&dz, &domain, &project, query).await;
            assert_eq!(
                (answer.status, listed_ids(&answer.body)),
                (200, Vec::<String>::new()),
                "case {label:?} with {filters:?}: expected 200 and an empty items list, got {} {:?}",
                answer.status,
                answer.body
            );
            assert_eq!(
                answer.body.get("items"),
                Some(&json!([])),
                "case {label:?} with {filters:?}: the output requires items, got {:?}",
                answer.body
            );
            assert!(
                answer.body.get("nextToken").is_none(),
                "case {label:?} with {filters:?}: an empty page expected no token, got {:?}",
                answer.body
            );
        }
    }

    // The contrast: the project that DOES hold a data source still reports it, so the empty
    // pages above are the filter narrowing and not the listing reporting nothing.
    let served = list(&dz, &domain, &served_project, "").await;
    assert_eq!(
        (served.status, listed_ids(&served.body)),
        (200, vec![data_source]),
        "the project holding a data source expected it reported, got {} {:?}",
        served.status,
        served.body
    );

    // And the resource the request ADDRESSES is the domain in its path: one this store
    // serves nothing of is still refused rather than answered with an empty page.
    let unknown_domain = list(&dz, "dzd_nosuchdomainatall", &served_project, "").await;
    assert_eq!(
        (unknown_domain.status, unknown_domain.error_code.as_str()),
        (403, "AccessDeniedException"),
        "a domain this store serves none of expected a 403, got {} {:?}",
        unknown_domain.status,
        unknown_domain.body
    );
}
