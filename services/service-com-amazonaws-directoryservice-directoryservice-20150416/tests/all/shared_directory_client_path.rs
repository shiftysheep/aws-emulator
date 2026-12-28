// SPDX-License-Identifier: CC0-1.0

//! The client path that ADOPTS a Managed Microsoft AD by its domain name, driven end to end
//! over HTTP.
//!
//! RULE: a Managed Microsoft AD a client reaches by walking the paginated
//! `DescribeDirectories` listing for its `Name` — creating it with `CreateMicrosoftAD` when
//! the listing holds none — presents a SETTLED `Stage` of `Active` to a client whose only
//! readiness signal is polling `DescribeDirectories(DirectoryIds=[<id>])`, however the client
//! pages that listing and whether the directory was adopted or freshly created; and once it
//! has settled, the configuration behind that gate answers: `CreateConditionalForwarder`
//! answers HTTP 200 with an EMPTY body and `DescribeConditionalForwarders` gives the
//! submitted `DnsIpAddrs` back element-for-element in the SUBMITTED order.
//!
//! Why the listing walk is part of the rule: `CreateMicrosoftAD` reports a `DirectoryId` and
//! nothing else (`smithy_query(query="operation",operation="CreateMicrosoftAD")`), so a
//! client that wants the directory of a given domain has only the paginated listing to find
//! it by — a walk that does not terminate, or a page that omits the directory, leaves that
//! client without an id at all, and a stage that never settles leaves it unable to configure
//! the directory it did find.
//!
//! The rows differ along what the rule generalises over: the page size the client walks the
//! listing with (one entry per page, two, and the operation's own default), whether the
//! directory was ADOPTED from the listing or created because the listing held none —
//! including a name whose previous directory has been torn down, so the listing holds none
//! again — and the address list the one forwarder behind that gate carries (deliberately
//! unsorted).
//!
//! "Shared" here is a directory several clients reach by its DOMAIN NAME, not the modelled
//! directory-SHARING feature `shared_directories` owns. Neighbours, so no rule is pinned
//! twice: `managed_ad_client_path`, `polled_lifecycles` and `conditional_forwarders` own the
//! forwarder surface and the whole table of address orders it round-trips, and
//! `directory_build_stages` owns the transient legs of the walk itself; what this suite
//! asserts about a forwarder is only that the gate OPENS — that the directory the client
//! ADOPTED serves one such write and the read of it behind its settled stage.
//!
//! Every state a case waits for is POLLED for through the API the way a client's waiter
//! polls — never slept through — so no case depends on how fast the host runs. Nothing here
//! reaches into the state struct: a response that is not computed from persisted state
//! cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    delete_directory_and_wait, ok, poll_until_in_service, reported_stage, service, string,
    STAGE_ACTIVE,
};

/// The administrator password every create below is made with: one the service's own password
/// rule admits.
const PASSWORD: &str = "Passw0rd!2345";

/// The edition the adopted directory is created with when the listing holds none, the one the
/// documented client path asks for (`CreateMicrosoftADRequest$Edition`: "Managed Microsoft AD
/// is available in two editions: Standard and Enterprise").
const EDITION: &str = "Standard";

/// The `DirectoryType` the adopted directory must report
/// (`smithy_query(query="shape",shape="DirectoryType")`).
const TYPE_MICROSOFT_AD: &str = "MicrosoftAD";

/// The only value the modelled `ReplicationScope` enum declares
/// (`smithy_query(query="shape",shape="ReplicationScope")`), which every stored forwarder
/// reports.
const REPLICATION_SCOPE_DOMAIN: &str = "Domain";

/// A bound on how many pages a client's walk of the listing may take before the case calls it
/// unterminated: far more pages than any row's store can fill at the smallest page size a row
/// walks with, so a walk that terminates can never reach it.
const MAX_PAGES: usize = 64;

/// A well-formed `CreateMicrosoftAD` body for the domain `name`, as the documented client path
/// sends it.
fn create_body(name: &str) -> Value {
    json!({
        "Name": name,
        "Password": PASSWORD,
        "Edition": EDITION,
        "VpcSettings": {
            "VpcId": "vpc-0a1b2c3d",
            "SubnetIds": ["subnet-0a1b2c3d", "subnet-1a2b3c4d"]
        }
    })
}

/// Walk the whole paginated `DescribeDirectories` listing with `limit` entries per page (the
/// operation's own default where `limit` is `None`) and answer every directory it reports, in
/// the order the pages reported them.
///
/// The walk is the one a client looking a directory up by its domain name makes: it follows
/// `NextToken` until a page carries none, which is also what makes the walk terminate.
async fn walk_listing(
    router: &MultiServiceRouter,
    limit: Option<i64>,
    case: &str,
) -> Vec<Value> {
    let mut reported: Vec<Value> = Vec::new();
    let mut next_token: Option<String> = None;
    for page_number in 0..MAX_PAGES {
        let mut body = json!({});
        if let Some(limit) = limit {
            body["Limit"] = json!(limit);
        }
        if let Some(token) = &next_token {
            body["NextToken"] = json!(token);
        }
        let answer = ok(router, "DescribeDirectories", body, case).await;
        let page = answer["DirectoryDescriptions"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected DirectoryDescriptions on page {page_number}, got {answer}")
            })
            .clone();
        if let Some(limit) = limit {
            let allowed = usize::try_from(limit).unwrap_or(usize::MAX);
            assert!(
                page.len() <= allowed,
                "case {case:?}: expected page {page_number} to carry at most {allowed} entries, \
                 got {got}",
                got = page.len()
            );
        }
        reported.extend(page);
        next_token = answer["NextToken"].as_str().map(str::to_string);
        if next_token.is_none() {
            return reported;
        }
    }
    panic!(
        "case {case:?}: expected the listing walk to end within {MAX_PAGES} pages, it reported \
         {got} directories and a further token",
        got = reported.len()
    );
}

/// The id of the directory the listing reports under the domain `name`, or `None` when it
/// reports none — the lookup half of the adopt-or-create path.
async fn id_named(
    router: &MultiServiceRouter,
    name: &str,
    limit: Option<i64>,
    case: &str,
) -> Option<String> {
    let found: Vec<String> = walk_listing(router, limit, case)
        .await
        .into_iter()
        .filter(|described| described["Name"] == json!(name))
        .map(|described| string(&described, "DirectoryId", case))
        .collect();
    assert!(
        found.len() <= 1,
        "case {case:?}: expected at most one directory named {name}, got {found:?}"
    );
    found.into_iter().next()
}

/// The directory of the domain `name`: the one the listing already reports, else one
/// `CreateMicrosoftAD` makes. Answers its id and whether this call created it.
async fn adopt_or_create(
    router: &MultiServiceRouter,
    name: &str,
    limit: Option<i64>,
    case: &str,
) -> (String, bool) {
    if let Some(adopted) = id_named(router, name, limit, case).await {
        return (adopted, false);
    }
    let answer = ok(router, "CreateMicrosoftAD", create_body(name), case).await;
    (string(&answer, "DirectoryId", case), true)
}

/// One row of the forwarder table: the remote domain a forwarder points at and the addresses
/// the request carries for it, in the order it carries them.
struct ForwarderRow {
    case: &'static str,
    remote_domain_name: &'static str,
    dns_ip_addrs: &'static [&'static str],
}

/// `DescribeConditionalForwarders` narrowed to `remote_domain_name`.
async fn forwarders_named(
    router: &MultiServiceRouter,
    directory_id: &str,
    remote_domain_name: &str,
    case: &str,
) -> Vec<Value> {
    let answer = ok(
        router,
        "DescribeConditionalForwarders",
        json!({
            "DirectoryId": directory_id,
            "RemoteDomainNames": [remote_domain_name],
        }),
        case,
    )
    .await;
    answer["ConditionalForwarders"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected ConditionalForwarders, got {answer}"))
        .clone()
}

/// Write ONE forwarder to `directory_id` and read it back, asserting that the gate the settled
/// stage opens really is open: the write is accepted with the empty body its output shape
/// declares and the read gives the submitted representation back.
async fn assert_forwarders_round_trip(router: &MultiServiceRouter, directory_id: &str, case: &str) {
    // One row, a deliberately unsorted address list: the whole table of address orders, repeats
    // and lengths belongs to `managed_ad_client_path` and `conditional_forwarders`, and what
    // this suite is about is that an ADOPTED directory serves the write and the read at all.
    let rows: [ForwarderRow; 1] = [ForwarderRow {
        case: "unsorted",
        remote_domain_name: "unsorted.example.com",
        dns_ip_addrs: &["198.51.100.11", "198.51.100.5", "198.51.100.200"],
    }];

    for row in rows {
        let row_case = format!("{case}: {row}", row = row.case);
        let row_case = row_case.as_str();
        let created = ok(
            router,
            "CreateConditionalForwarder",
            json!({
                "DirectoryId": directory_id,
                "RemoteDomainName": row.remote_domain_name,
                "DnsIpAddrs": row.dns_ip_addrs,
            }),
            row_case,
        )
        .await;
        // The operation's output shape declares no member at all, so its 200 carries an empty
        // document (`smithy_query(query="operation",operation="CreateConditionalForwarder")`).
        assert_eq!(
            created,
            json!({}),
            "case {row_case:?}: expected CreateConditionalForwarder to answer an empty body, got \
             {created}"
        );

        let reported = forwarders_named(router, directory_id, row.remote_domain_name, row_case).await;
        assert_eq!(
            reported.len(),
            1,
            "case {row_case:?}: expected exactly one forwarder for {domain}, got {reported:?}",
            domain = row.remote_domain_name
        );
        let forwarder = &reported[0];
        assert_eq!(
            forwarder["RemoteDomainName"],
            json!(row.remote_domain_name),
            "case {row_case:?}: expected the submitted RemoteDomainName back, got {forwarder}"
        );
        assert_eq!(
            forwarder["DnsIpAddrs"],
            json!(row.dns_ip_addrs),
            "case {row_case:?}: expected DnsIpAddrs in the submitted order {submitted:?}, got {got}",
            submitted = row.dns_ip_addrs,
            got = forwarder["DnsIpAddrs"]
        );
        assert_eq!(
            forwarder["ReplicationScope"],
            json!(REPLICATION_SCOPE_DOMAIN),
            "case {row_case:?}: expected the modelled ReplicationScope, got {forwarder}"
        );
    }
}

/// RULE: a directory a client reaches through the paginated listing — adopted from it, or
/// created because it held none — settles on `Active` for a client that does nothing but poll
/// the scoped read, and then serves the configuration behind that gate with its submitted
/// address order intact.
#[tokio::test]
async fn a_directory_adopted_by_name_settles_in_service_and_serves_its_forwarders() {
    let router = service();

    // The directories the account already holds when the walk runs, so the listing the client
    // pages is one with several entries rather than one: the walk has to report every entry,
    // whatever page size it asks with.
    let shared_name = "shared.sim2real.test";
    for name in ["first.sim2real.test", "second.sim2real.test"] {
        ok(&router, "CreateMicrosoftAD", create_body(name), name).await;
    }

    // (case, the page size the client walks the listing with, whether that row is the one that
    // has to CREATE the directory) — one entry per page, two, and the operation's own default.
    for (case, limit, creates) in [
        ("one entry per page", Some(1), true),
        ("two entries per page", Some(2), false),
        ("the operation's own page size", None, false),
    ] {
        let (directory_id, created) = adopt_or_create(&router, shared_name, limit, case).await;
        // The first row finds no directory of that domain and creates one; every later row
        // adopts the very directory the first created, which is the path a shared fixture
        // takes and the one the rule is about.
        assert_eq!(
            created, creates,
            "case {case:?}: expected the shared directory to be created exactly once and adopted \
             afterwards, got created={created}"
        );

        // Nothing but the scoped read is used to decide readiness: that is all
        // `CreateMicrosoftAD`'s output affords a client.
        poll_until_in_service(&router, &directory_id, case).await;
        let settled = reported_stage(&router, &directory_id, case).await;
        assert_eq!(
            settled.as_deref(),
            Some(STAGE_ACTIVE),
            "case {case:?}: expected {directory_id} to report a settled {STAGE_ACTIVE}, got \
             {settled:?}"
        );

        // The walk the client made is the one that found the id, so the listing and the scoped
        // read have to agree about the directory they both report.
        let listed = id_named(&router, shared_name, limit, case).await;
        assert_eq!(
            listed.as_deref(),
            Some(directory_id.as_str()),
            "case {case:?}: expected the listing to report {directory_id} under {shared_name}, \
             got {listed:?}"
        );
        let described = reported_stage(&router, &directory_id, case).await;
        assert_eq!(
            described.as_deref(),
            Some(STAGE_ACTIVE),
            "case {case:?}: expected a second look to report the same settled stage, got \
             {described:?}"
        );
    }

    // The directory every row adopted, with the whole gated contract driven against it.
    let directory_id = id_named(&router, shared_name, None, "the gated body")
        .await
        .expect("the shared directory is in the listing");
    let described = ok(
        &router,
        "DescribeDirectories",
        json!({ "DirectoryIds": [&directory_id] }),
        "the gated body",
    )
    .await;
    let described = described["DirectoryDescriptions"][0].clone();
    assert_eq!(
        described["Type"],
        json!(TYPE_MICROSOFT_AD),
        "case \"the gated body\": expected the adopted directory to be a {TYPE_MICROSOFT_AD}, got \
         {described}"
    );
    assert_eq!(
        described["Edition"],
        json!(EDITION),
        "case \"the gated body\": expected the edition the create asked for, got {described}"
    );
    assert_forwarders_round_trip(&router, &directory_id, "the gated body").await;
}

/// RULE (the same one after a teardown): a domain whose directory has been torn down holds
/// none in the listing again, so the same adopt-or-create path creates a fresh directory under
/// that name — and that one settles on `Active` for a polling client and serves the gated
/// configuration exactly as the first did.
#[tokio::test]
async fn a_domain_whose_directory_was_torn_down_is_adoptable_again() {
    let router = service();
    let case = "re-created after a teardown";
    let name = "recreated.sim2real.test";

    let (first, created) = adopt_or_create(&router, name, Some(1), case).await;
    assert!(created, "case {case:?}: expected the first call to create {name}");
    poll_until_in_service(&router, &first, case).await;

    // The teardown is waited OUT through the API: the directory leaves the listing only once
    // the chain a delete owes has run out, which is the condition the next adopt depends on.
    delete_directory_and_wait(&router, &first, case).await;
    let after_teardown = id_named(&router, name, Some(1), case).await;
    assert_eq!(
        after_teardown, None,
        "case {case:?}: expected the listing to hold no directory under {name} once its teardown \
         had run out, got {after_teardown:?}"
    );

    let (second, created) = adopt_or_create(&router, name, Some(1), case).await;
    assert!(
        created,
        "case {case:?}: expected a fresh directory to be created under {name}, it adopted \
         {second}"
    );
    assert_ne!(
        second, first,
        "case {case:?}: expected the fresh directory to carry an identifier of its own"
    );
    poll_until_in_service(&router, &second, case).await;
    let settled = reported_stage(&router, &second, case).await;
    assert_eq!(
        settled.as_deref(),
        Some(STAGE_ACTIVE),
        "case {case:?}: expected the re-created directory to report a settled {STAGE_ACTIVE}, got \
         {settled:?}"
    );
    assert_forwarders_round_trip(&router, &second, case).await;
}
