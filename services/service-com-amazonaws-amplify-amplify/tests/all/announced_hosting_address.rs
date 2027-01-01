// SPDX-License-Identifier: CC0-1.0

//! The DOMAIN an app's hosting is announced under: `App$defaultDomain`, whether a resolver of
//! this emulator answers the host a client composes from it, and whether the emulator serves the
//! site there.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `amplify` signing name, then a plain unsigned `GET` of the site
//! — so what is asserted is what a client that was told where its site is sees.
//!
//! The rule under test, one level above the recorded case (one `CreateApp` through a client
//! configured with this emulator's own endpoint):
//!
//! > `App$defaultDomain` is "the default domain for the Amplify app"
//! > (`smithy_query(query="doc",shape="App",member="defaultDomain")`) and
//! > `Branch$displayName` "is used as the default domain prefix"
//! > (`(shape="Branch",member="displayName")`), so a client composes a site's host on the
//! > member and asks a resolver about what it composed. The member therefore carries a bare,
//! > port-free DNS NAME led by the APP's own id — with no scheme, no userinfo and no path — in a
//! > zone the resolvers of this emulator answer for, so a client that composed a host from the
//! > two members both recovers the app's identity from it and resolves it: to the addresses this
//! > emulator publishes for that app's hosting, while a label under the app's domain that names
//! > no branch of it does not exist. What a host cannot carry — which port this emulator answers
//! > on — is carried by the PATH the plane serves the same site under, so the complete address
//! > of one branch's site is composable from what the API hands back.
//!
//! The table below spans the class that rule generalises over: every spelling of the
//! emulator's own endpoint a client is configured with (the IPv4 loopback address, the
//! loopback name, a bracketed IPv6 literal, each on its own port, and one naming no port),
//! and a host naming this service beside them — the caller that resolves AWS's own hostnames.
//! None of them moves the announced name, because the zone it sits in is read off the endpoint
//! this emulator is SERVED at. Each row asserts all three
//! halves — the domain reported, what the composed host resolves to, and that a `GET` of the
//! site address built from it is answered by the site that branch deployed — because the three
//! together are what a client told the domain can do.
//!
//! The suite's last two tests assert the FORM of the announced domain over a table of app
//! names, and that every app of one emulator is announced under a domain of its own, so a host
//! composed from one app's domain names that app's site and no other's.
//!
//! The harness (`Emulator`) and the deployment driver (`Hosted`) are the ones
//! `app_branch_lifecycle` and `hosted_branch_site` already drive.

use std::sync::Arc;

use serde_json::{json, Value};

use service_common::published_resource_names::{
    PublishedNameAnswer, PublishedResourceNameRegister,
};

use crate::app_branch_lifecycle::{
    announced_domain, list_member, string_member, Emulator, HOSTING_LABEL, REGION,
};
use crate::hosted_branch_site::{Hosted, SUCCEED};
use crate::published_hosting_addresses::resolved_hosting_addresses;

/// The root document the rows deploy, so a `GET` of the site has something to answer with.
const ROOT_DOCUMENT: &str = "index.html";

/// The path prefix an app's sites are served under on the endpoint it is reached at: the
/// reserved data-plane marker and the label naming the hosting plane. Written here
/// independently of the service, so the suite pins the address and not the code.
const LOCAL_MARKER: &str = "/_aws/amplify";

/// One row: the endpoint a client was pointed at, and what an app created through it
/// announces — the class the rule generalises over.
struct Row {
    /// What the row is, named in every assertion.
    case: &'static str,
    /// The `Host` the control-plane calls address.
    endpoint: &'static str,
}

/// The rows: every addressing a client of this emulator uses, and a host naming this
/// service beside them.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the IPv4 loopback address with a port",
            endpoint: "127.0.0.1:44285",
        },
        Row {
            case: "the loopback name with another port",
            endpoint: "localhost:9297",
        },
        Row {
            case: "a bracketed IPv6 loopback",
            endpoint: "[::1]:38199",
        },
        Row {
            case: "the loopback address naming no port",
            endpoint: "127.0.0.1",
        },
        Row {
            case: "a client that resolves AWS's own hosts: this service's published host",
            endpoint: "amplify.us-east-1.amazonaws.com",
        },
    ]
}

/// The `app` record `GetApp` reports, addressed at `endpoint`.
async fn read_app(emulator: &Emulator, endpoint: &str, app_id: &str) -> Value {
    let reply = emulator
        .call_at(endpoint, "GET", &format!("/apps/{app_id}"), None)
        .await;
    assert_eq!(
        reply.status, 200,
        "app {app_id:?}: expected HTTP 200 from GetApp, got {reply:?}"
    );
    reply.member("app")
}

/// Assert `announced` is a bare, port-free DNS NAME led by `app_id` and nothing else: the name a
/// client prefixes a branch's label to and asks a resolver about, carrying no scheme, no
/// userinfo, no query, no path and no port.
fn assert_is_a_reachable_address(case: &str, announced: &str, app_id: &str) {
    assert!(
        !announced.is_empty(),
        "case {case:?}: every app announces a domain, got {announced:?}"
    );
    for carried in ["://", " ", "@", "?", "/", ":"] {
        assert!(
            !announced.contains(carried),
            "case {case:?}: a host carries no {carried:?}, got {announced:?}"
        );
    }
    let labels: Vec<&str> = announced.split('.').collect();
    assert_eq!(
        labels.first().copied().unwrap_or_default(),
        app_id,
        "case {case:?}: an app's hosting is announced under a name led by its own id, so a client \
         handed one recovers the app from it, got {announced:?}"
    );
    assert!(
        labels.len() >= 3 && labels.contains(&HOSTING_LABEL),
        "case {case:?}: expected a multi-label domain carrying the hosting label \
         {HOSTING_LABEL:?}, got {announced:?}"
    );
    assert!(
        announced.parse::<std::net::IpAddr>().is_err(),
        "case {case:?}: expected a domain name rather than an address literal, got {announced:?}"
    );
}

/// What a resolver of this emulator answers for `name`, read out of the register every one of
/// them asks (`service_common::published_resource_names`).
fn answered(engine: &Arc<engine::InMemoryEngine>, name: &str) -> Option<PublishedNameAnswer> {
    PublishedResourceNameRegister::of(&**engine)
        .expect("the engine vends the register")
        .answer(name)
}

/// Rule: an app's hosting is announced under a DNS name the resolvers of this emulator answer —
/// the host a client composes from it resolves to the addresses this emulator serves that app's
/// sites at — and the site of a branch of that app is served at the addresses a client composes
/// from what the API reported: the composed host, and the path that names the app and the branch
/// on this emulator's own endpoint.
#[tokio::test]
async fn an_app_announces_a_domain_the_resolvers_of_this_emulator_answer() {
    for row in rows() {
        let case = row.case;
        let (emulator, engine) = Emulator::with_state();
        let created = emulator
            .call_at(
                row.endpoint,
                "POST",
                "/apps",
                Some(&json!({ "name": format!("hosting-{case}") })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 from CreateApp, got {created:?}"
        );
        let app = created.member("app");
        let app_id = string_member(&app, "appId");
        let reported = string_member(&app, "defaultDomain");

        let expected = announced_domain(&app_id);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the announced domain {expected:?}, got {reported:?}"
        );
        assert_is_a_reachable_address(case, &reported, &app_id);

        // The same value is reported by every reader, and by one addressed somewhere
        // else: it is the app's record, resolved once by the create, not a function of the
        // reading request.
        let read_back = read_app(&emulator, row.endpoint, &app_id).await;
        assert_eq!(
            string_member(&read_back, "defaultDomain"),
            reported,
            "case {case:?}: GetApp must report the app's domain, got {read_back:?}"
        );
        let elsewhere = read_app(&emulator, &format!("amplify.{REGION}.amazonaws.com"), &app_id)
            .await;
        assert_eq!(
            string_member(&elsewhere, "defaultDomain"),
            reported,
            "case {case:?}: a read addressed elsewhere must report the same domain, got \
             {elsewhere:?}"
        );
        let listed = emulator.list_apps("").await;
        let first = list_member(&listed.body, "apps")
            .iter()
            .find(|listed| listed.get("appId").and_then(Value::as_str) == Some(app_id.as_str()))
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: ListApps must report the created app"));
        assert_eq!(
            string_member(&first, "defaultDomain"),
            reported,
            "case {case:?}: ListApps must report the app's domain, got {first:?}"
        );

        // The address a client composes from what the API reported is the address the
        // hosting edge serves: a branch of that app, deployed to, answers there.
        let display_name = "main";
        let hosted = Hosted::adopt(
            emulator,
            app_id.clone(),
            &json!({ "branchName": display_name }),
        )
        .await;
        let body = format!("<html>{case}</html>").into_bytes();
        let status = hosted
            .deploy(case, &[(ROOT_DOCUMENT, body.as_slice())])
            .await;
        assert_eq!(
            status, SUCCEED,
            "case {case:?}: the deployment must succeed, got {status}"
        );

        // The composed host RESOLVES: a resolver of this emulator answers it with the
        // addresses this emulator publishes for that app's hosting — globally routable unicast
        // addresses, the class a hosting edge is published at, asserted by the reading the
        // sibling suite holds every published hosting name to
        // (`crate::published_hosting_addresses`) — and a label under the app's own domain that
        // names no branch does not exist, answered with that domain's own authority rather than
        // with an address.
        let composed = format!("{display_name}.{reported}");
        let expected_addresses = resolved_hosting_addresses(&engine, case, &composed);
        // The spellings a resolver may be handed the same name in.
        for spelling in [
            format!("{composed}."),
            composed.to_ascii_uppercase(),
        ] {
            assert_eq!(
                answered(&engine, &spelling),
                Some(PublishedNameAnswer::Addresses(expected_addresses.clone())),
                "case {case:?}: {spelling:?} is the same name and resolves the same"
            );
        }
        for absent in [
            format!("another-branch.{reported}"),
            reported.clone(),
            format!("{display_name}x.{reported}"),
        ] {
            let read = answered(&engine, &absent);
            let authority = match read {
                Some(PublishedNameAnswer::Nonexistent(authority)) => authority,
                other => panic!(
                    "case {case:?}: {absent:?} names no branch of the app, so it must not \
                     exist, got {other:?}"
                ),
            };
            // The zone a negative answer is stated by is the announced value as a NAME: a zone
            // is asked about without the port the announced address carries, read through the
            // workspace's one reading of a host
            // (`service_common::data_plane_addressing::host_only`).
            let zone = ::service_common::data_plane_addressing::host_only(&reported);
            assert_eq!(
                authority.zone, zone,
                "case {case:?}: the absence of {absent:?} is stated by the app's own domain, \
                 got {authority:?}"
            );
            assert!(
                authority.ttl > 0 && !authority.start_of_authority.is_empty(),
                "case {case:?}: a negative answer carries a cacheable authority, got \
                 {authority:?}"
            );
        }
        // A name under no app's domain at all is nobody's: this service decides nothing
        // about it.
        assert_eq!(
            answered(&engine, &format!("{display_name}.no-app-of-this-emulator.invalid")),
            None,
            "case {case:?}: a name under no app's domain is not this service's to answer"
        );

        // BOTH addressings answer, whatever endpoint the app was created at: the PATH that
        // names the app and the branch on this emulator's endpoint, and the host a client
        // composes by prefixing the branch's label to the announced domain.
        let addressings = vec![
            (
                "the path this plane serves the site under",
                row.endpoint.to_string(),
                format!("{LOCAL_MARKER}/{app_id}/{display_name}/"),
                row.endpoint.to_string(),
                format!("{LOCAL_MARKER}/{app_id}/another-branch/"),
            ),
            (
                "the host composed from the two members",
                composed.clone(),
                "/".to_string(),
                format!("another-branch.{reported}"),
                "/".to_string(),
            ),
        ];
        for (addressing, visited_host, visited_path, other_host, other_path) in addressings {
            let visited = hosted
                .visit_host("GET", &visited_host, &visited_path)
                .await;
            assert_eq!(
                visited.status, 200,
                "case {case:?} via {addressing:?}: a GET of {visited_host:?}{visited_path:?} \
                 must be answered, got {visited:?}"
            );
            assert_eq!(
                visited.body, body,
                "case {case:?} via {addressing:?}: expected the deployed document, got {:?}",
                String::from_utf8_lossy(&visited.body)
            );

            // And nothing else is served there: a branch label this app has no branch
            // under is not served at all, so the edge answers for the branch the address
            // names rather than for the app. What such a request earns instead is the
            // framework's, and depends on the endpoint it was addressed at, so what is
            // pinned here is that the site was not served.
            let missed = hosted.visit_host("GET", &other_host, &other_path).await;
            assert_ne!(
                missed.status, 200,
                "case {case:?} via {addressing:?}: a branch this app does not have must not \
                 be served, got {missed:?}"
            );
            assert_ne!(
                missed.body, body,
                "case {case:?} via {addressing:?}: a branch this app does not have must not \
                 answer this site's document"
            );
        }

        // The announced domain ITSELF names no branch, so the site is not served there:
        // the control plane keeps answering at the address it answered the create at.
        let apex = hosted.visit_host("GET", &reported, "/").await;
        assert_ne!(
            apex.body, body,
            "case {case:?}: the announced domain names no branch, so no site is served at \
             its root, got {apex:?}"
        );
    }
}

/// Rule: the announced domain is composed from the app's own id and the zone this emulator
/// announces its own names in, so it follows neither the app's name nor anything else the create
/// stated — and it stays a bare DNS name: labels only, with no scheme, userinfo, port or path.
///
/// The rows differ along the one thing a request can vary that the member might have
/// followed — the app's `name` (a plain one, one carrying digits, hyphens and mixed case,
/// the shortest and the longest the member allows) — crossed with the endpoint the create
/// was addressed at, which it does not follow either.
#[tokio::test]
async fn an_apps_announced_domain_follows_its_id_and_not_the_request() {
    // "The name of the Amplify app" is `length 1..255`
    // (`smithy_query(query="shape",shape="CreateAppRequest")`), so the rows below are the
    // ends of that range beside two ordinary names.
    let names: Vec<(&str, String)> = vec![
        ("a plain name", "hosting-plain".to_string()),
        (
            "a name carrying digits, hyphens and mixed case",
            "Hosting-2nd-App-9".to_string(),
        ),
        ("the shortest name a request may send", "a".to_string()),
        ("the longest name a request may send", "n".repeat(255)),
    ];
    for (name_case, name) in names {
        for row in rows() {
            let case = format!("{name_case} at {}", row.endpoint);
            let emulator = Emulator::new();
            let created = emulator
                .call_at(row.endpoint, "POST", "/apps", Some(&json!({ "name": name })))
                .await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: expected HTTP 200 from CreateApp, got {created:?}"
            );
            let app = created.member("app");
            let app_id = string_member(&app, "appId");
            let reported = string_member(&app, "defaultDomain");

            // The app's own id, in the zone this emulator announces its own names in, whatever
            // else the request carried and wherever it was addressed.
            let expected = announced_domain(&app_id);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the announced domain {expected:?}, got {reported:?}"
            );
            assert_is_a_reachable_address(&case, &reported, &app_id);
            // ROUND TRIP: the same domain is what a later read of the app reports.
            let read_back = read_app(&emulator, row.endpoint, &app_id).await;
            assert_eq!(
                string_member(&read_back, "defaultDomain"),
                reported,
                "case {case:?}: GetApp must report the app's own domain, got {read_back:?}"
            );
        }
    }
}

/// Rule, read the other way: the announced domain carries the APP's own id, so every app of one
/// emulator is announced under a domain of its own — and a host composed from one app's domain
/// names that app's branch and no other's, even where two apps of the emulator hold a branch
/// under the same label.
#[tokio::test]
async fn each_app_is_announced_under_a_domain_of_its_own() {
    let endpoint = "127.0.0.1:44285";
    let display_name = "main";
    let (emulator, engine) = Emulator::with_state();
    let first = emulator
        .call_at(
            endpoint,
            "POST",
            "/apps",
            Some(&json!({ "name": "hosting-sibling" })),
        )
        .await;
    assert_eq!(
        first.status, 200,
        "case \"the first app\": expected HTTP 200 from CreateApp, got {first:?}"
    );
    let first_app = first.member("app");
    let first_id = string_member(&first_app, "appId");
    let announced = string_member(&first_app, "defaultDomain");
    assert_eq!(
        announced,
        announced_domain(&first_id),
        "case \"the first app\": expected the domain led by the app's own id, got {announced:?}"
    );

    let hosted = Hosted::adopt(
        emulator,
        first_id.clone(),
        &json!({ "branchName": display_name }),
    )
    .await;
    let body = b"<html>the first app</html>".to_vec();
    let status = hosted.deploy("the first app", &[(ROOT_DOCUMENT, body.as_slice())]).await;
    assert_eq!(
        status, SUCCEED,
        "case \"the first app\": the deployment must succeed, got {status}"
    );

    let composed = format!("{display_name}.{announced}");
    let visited = hosted.visit_host("GET", &composed, "/").await;
    assert_eq!(
        visited.status, 200,
        "case \"the first app's composed host\": a GET of {composed:?} must be answered, got \
         {visited:?}"
    );
    assert_eq!(
        visited.body, body,
        "case \"the first app's composed host\": expected the deployed document, got {:?}",
        String::from_utf8_lossy(&visited.body)
    );

    // A SECOND app of the same emulator is announced under a domain of ITS own — the domain
    // carries the app's id — and its branch carries the same label as the first app's.
    let second = hosted
        .emulator
        .call_at(
            endpoint,
            "POST",
            "/apps",
            Some(&json!({ "name": "hosting-sibling" })),
        )
        .await;
    assert_eq!(
        second.status, 200,
        "case \"the second app\": expected HTTP 200 from CreateApp, got {second:?}"
    );
    let second_app = second.member("app");
    let second_id = string_member(&second_app, "appId");
    let second_announced = string_member(&second_app, "defaultDomain");
    assert_ne!(
        second_id, first_id,
        "case \"the second app\": expected a second app, got one id twice"
    );
    assert_eq!(
        second_announced,
        announced_domain(&second_id),
        "case \"the second app\": every app is announced under the domain its own id leads, got \
         {second_app:?}"
    );
    assert_ne!(
        second_announced, announced,
        "case \"the second app\": two apps of one emulator are announced under two domains"
    );
    let branched = hosted
        .emulator
        .call_at(
            endpoint,
            "POST",
            &format!("/apps/{second_id}/branches"),
            Some(&json!({ "branchName": display_name })),
        )
        .await;
    assert_eq!(
        branched.status, 200,
        "case \"the second app's branch\": expected HTTP 200 from CreateBranch, got {branched:?}"
    );

    // The first app's composed host still resolves — to the addresses this emulator publishes
    // for the hosting of the app whose record answers it, which are the class a hosting edge is
    // published at (`crate::published_hosting_addresses`) — and still serves the FIRST app's
    // site: the domain names the app, so a second app holding a branch under the same label
    // takes nothing away from it.
    resolved_hosting_addresses(&engine, "the first app's composed host", &composed);
    let still_served = hosted.visit_host("GET", &composed, "/").await;
    assert_eq!(
        still_served.body, body,
        "case \"the first app's composed host\": a host under the first app's own domain names \
         its branch whatever the second app holds, got {still_served:?}"
    );
    // And the SECOND app's composed host is a different host, which never answers the first
    // app's document: nothing has been deployed to its branch at all.
    let siblings_host = format!("{display_name}.{second_announced}");
    let siblings = hosted.visit_host("GET", &siblings_host, "/").await;
    assert_ne!(
        siblings.body, body,
        "case \"the second app's composed host\": another app's site must never answer this \
         app's document, got {siblings:?}"
    );
    // The PATH names the app too, so each app's site has a second address of its own: the first
    // app's path answers its document, and the second app's path — the same branch label under
    // its own id — never does.
    let by_path = hosted
        .visit_host(
            "GET",
            endpoint,
            &format!("{LOCAL_MARKER}/{first_id}/{display_name}/"),
        )
        .await;
    assert_eq!(
        by_path.status, 200,
        "case \"the first app's own path\": a GET of its site path must be answered, got \
         {by_path:?}"
    );
    assert_eq!(
        by_path.body, body,
        "case \"the first app's own path\": expected the deployed document, got {:?}",
        String::from_utf8_lossy(&by_path.body)
    );
    let others_path = hosted
        .visit_host(
            "GET",
            endpoint,
            &format!("{LOCAL_MARKER}/{second_id}/{display_name}/"),
        )
        .await;
    assert_ne!(
        others_path.body, body,
        "case \"the second app's own path\": another app's site must never answer this app's \
         document, got {others_path:?}"
    );
}
