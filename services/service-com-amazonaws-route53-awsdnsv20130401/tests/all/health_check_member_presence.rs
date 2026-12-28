// SPDX-License-Identifier: CC0-1.0

//! Whether a request SPECIFIED a `HealthCheckConfig` member, as against what that member's
//! value NAMES.
//!
//! The rule under test: a member whose string shape admits the empty string — `SearchString`,
//! `ResourcePath` and `FullyQualifiedDomainName` are each `@length` 0..255
//! (`smithy_query(query="shape",shape="SearchString")`) — carries the empty string as a VALUE,
//! so a request that carries the member has specified it whatever it put in it. Every rule
//! about which members a `Type` has therefore reads the member's PRESENCE: a string-match check
//! carrying an empty `SearchString` has specified the string to search for and is created, one
//! carrying no `SearchString` element at all has not and is refused, and a member a `Type` has
//! no behaviour for is refused for being there at all rather than for what it holds.
//!
//! The rows span the members the rule covers, the types each is required by or foreign to, and
//! both operations that persist a configuration — the create and the update — so a
//! configuration one of them serves is not one the other refuses.
//!
//! The harness (`router`, `call`, `Reply`) comes from the suite that owns it.

use smithy_server_runtime::MultiServiceRouter;

use crate::health_checks::{create_health_check, get_health_check, health_check_id};
use crate::hosted_zone_records::{call, router, Reply};

/// The wire error code this service states every input-level refusal under.
const INVALID_INPUT: &str = "InvalidInput";

/// `UpdateHealthCheck` for one health check, carrying `elements`.
async fn update_health_check(
    router: &MultiServiceRouter,
    health_check_id: &str,
    elements: &str,
) -> Reply {
    call(
        router,
        "POST",
        &format!("/2013-04-01/healthcheck/{health_check_id}"),
        &format!(
            "<UpdateHealthCheckRequest xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
             {elements}</UpdateHealthCheckRequest>"
        ),
    )
    .await
}

/// One configuration a string-match check can be created with, and the search string the
/// stored check must then report.
struct SearchStringRow {
    case: &'static str,
    /// The `HealthCheckConfig` the create carries.
    config: &'static str,
    /// The text `HealthCheckConfig/SearchString` must report afterwards: the empty string for a
    /// member carried empty, which the response spells as an empty element.
    reported: &'static str,
}

/// The table: a search string at each end of its own length facet, on both of the types that
/// search a response body.
const SEARCH_STRINGS: &[SearchStringRow] = &[
    SearchStringRow {
        // The facet's own minimum: `SearchString` is `@length` min 0, so the empty string is
        // inside it and names the string this check searches for.
        case: "an HTTP_STR_MATCH check carrying an empty SearchString",
        config: "<Type>HTTP_STR_MATCH</Type><IPAddress>192.0.2.70</IPAddress><Port>443</Port>\
                 <ResourcePath>/</ResourcePath><SearchString></SearchString>",
        reported: "",
    },
    SearchStringRow {
        case: "an HTTPS_STR_MATCH check carrying an empty SearchString",
        config: "<Type>HTTPS_STR_MATCH</Type>\
                 <FullyQualifiedDomainName>empty-string.example.com</FullyQualifiedDomainName>\
                 <SearchString></SearchString>",
        reported: "",
    },
    SearchStringRow {
        case: "an HTTP_STR_MATCH check carrying a SearchString of one character",
        config: "<Type>HTTP_STR_MATCH</Type><IPAddress>192.0.2.72</IPAddress><Port>80</Port>\
                 <SearchString>K</SearchString>",
        reported: "K",
    },
    SearchStringRow {
        // The facet's own maximum, 255 characters, so the other end of the range is a row too.
        case: "an HTTP_STR_MATCH check carrying a SearchString at the length maximum",
        config: "<Type>HTTP_STR_MATCH</Type><IPAddress>192.0.2.73</IPAddress><Port>80</Port>\
                 <SearchString>\
                 KKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKK\
                 KKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKK\
                 KKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKK\
                 KKK</SearchString>",
        reported: "KKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKK\
                   KKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKK\
                   KKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKK\
                   KKK",
    },
];

#[tokio::test]
async fn a_string_match_check_carrying_an_empty_search_string_is_created() {
    let router = router();

    for (index, row) in SEARCH_STRINGS.iter().enumerate() {
        let case = row.case;
        let created =
            create_health_check(&router, &format!("search-string-{index}"), row.config).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: expected 201, got {} with body {}",
            created.status, created.body
        );
        assert!(
            created.location.is_some(),
            "case {case:?}: a created health check is announced at a Location; body {}",
            created.body
        );
        // Read back through the reader, so the create is proved by what the store holds.
        let id = health_check_id(&created, case);
        let read = get_health_check(&router, &id).await;
        assert_eq!(
            read.first("HealthCheckConfig/SearchString").unwrap_or(""),
            row.reported,
            "case {case:?}: the stored check must report the search string it was created \
             with; body {}",
            read.body
        );
    }
}

#[tokio::test]
async fn a_string_match_check_carrying_no_search_string_at_all_is_refused() {
    // The other half of the rule: PRESENCE is what the requirement reads, so a configuration
    // that carries no `SearchString` element has not specified one. The rows are the two types
    // that search a body, which share one sentence because it is about their class.
    let router = router();
    let rows = [
        (
            "an HTTP_STR_MATCH check with no SearchString",
            "<Type>HTTP_STR_MATCH</Type><IPAddress>192.0.2.74</IPAddress><Port>80</Port>",
        ),
        (
            "an HTTPS_STR_MATCH check with no SearchString",
            "<Type>HTTPS_STR_MATCH</Type>\
             <FullyQualifiedDomainName>no-string.example.com</FullyQualifiedDomainName>",
        ),
    ];

    for (index, (case, config)) in rows.iter().enumerate() {
        let refused =
            create_health_check(&router, &format!("no-search-string-{index}"), config).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected 400, got {} with body {}",
            refused.status, refused.body
        );
        assert_eq!(
            (refused.error_code(), refused.first("Error/Message")),
            (
                INVALID_INPUT,
                Some("String match health checks must have a search string specified.")
            ),
            "case {case:?}: expected the missing-search-string refusal; body {}",
            refused.body
        );
    }
}

#[tokio::test]
async fn a_member_carried_empty_is_still_a_member_the_type_must_have_a_behaviour_for() {
    // A member a `Type` has no behaviour for is refused for BEING THERE, so carrying it empty
    // is carrying it. The rows span the members whose shape admits the empty string and the
    // types each of them is foreign to.
    let router = router();
    let rows = [
        (
            "a TCP check carrying an empty ResourcePath",
            "<Type>TCP</Type><IPAddress>192.0.2.75</IPAddress><Port>22</Port>\
             <ResourcePath></ResourcePath>",
            "TCP health checks must not have a resource path specified.",
        ),
        (
            "an HTTP check carrying an empty SearchString",
            "<Type>HTTP</Type><IPAddress>192.0.2.76</IPAddress><Port>80</Port>\
             <SearchString></SearchString>",
            "HTTP health checks must not have a search string specified.",
        ),
        (
            "a CALCULATED check carrying an empty FullyQualifiedDomainName",
            "<Type>CALCULATED</Type><HealthThreshold>0</HealthThreshold>\
             <FullyQualifiedDomainName></FullyQualifiedDomainName>",
            "Calculated health checks must not have a fully qualified domain name specified.",
        ),
    ];

    for (index, (case, config, message)) in rows.iter().enumerate() {
        let refused =
            create_health_check(&router, &format!("empty-foreign-{index}"), config).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected 400, got {} with body {}",
            refused.status, refused.body
        );
        assert_eq!(
            (refused.error_code(), refused.first("Error/Message")),
            (INVALID_INPUT, Some(*message)),
            "case {case:?}: expected the foreign-member refusal; body {}",
            refused.body
        );
    }
}

#[tokio::test]
async fn an_update_may_clear_the_search_string_of_a_string_match_check() {
    // The rule belongs to the configuration, so the update that would leave an empty search
    // string behind is served exactly as the create that persists one is — and the cleared
    // string is what the check reports afterwards. The rows walk a search string to empty and
    // back, which is the documented way a client stops matching on a particular body.
    let router = router();
    let created = create_health_check(
        &router,
        "search-string-updated",
        "<Type>HTTP_STR_MATCH</Type><IPAddress>192.0.2.77</IPAddress><Port>80</Port>\
         <SearchString>SERVING</SearchString>",
    )
    .await;
    assert_eq!(
        created.status, 201,
        "creating the health check: expected 201, got {} with body {}",
        created.status, created.body
    );
    let id = health_check_id(&created, "the health check that is updated");

    for (case, sent, expected) in [
        ("cleared to the empty string", "<SearchString></SearchString>", ""),
        ("set back to a string", "<SearchString>READY</SearchString>", "READY"),
        ("cleared again", "<SearchString></SearchString>", ""),
    ] {
        let updated = update_health_check(&router, &id, sent).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected 200, got {} with body {}",
            updated.status, updated.body
        );
        let read = get_health_check(&router, &id).await;
        assert_eq!(
            read.first("HealthCheckConfig/SearchString").unwrap_or(""),
            expected,
            "case {case:?}: the stored check must report the search string the update left \
             behind; body {}",
            read.body
        );
    }
}
