// SPDX-License-Identifier: CC0-1.0

//! The FORM of the domain an app's hosting is ANNOUNCED under: `App$defaultDomain`, whichever
//! projection reports it and whatever address the create was reached at.
//!
//! RULE: a member that publishes the DOMAIN a resource's hosting is announced under carries a
//! DNS hostname led by that resource's own id — a multi-label NAME, never an address literal —
//! stated bare: no scheme, no userinfo, no port and no URI path in it. `App$defaultDomain` is
//! "the default domain for the Amplify app"
//! (`smithy_query(query="doc",shape="App",member="defaultDomain")`) and
//! `Branch$displayName` "is used as the default domain prefix"
//! (`(shape="Branch",member="displayName")`), so a client composes
//! `https://<displayName>.<defaultDomain>/` on the member, asks a resolver about the host it
//! composed and reads the app's id back off the name it holds: a value carrying a port or a path
//! does not come out a host at all once a label is prefixed to it, an address literal carries no
//! app identity and is no domain name to prefix a label to, and a value in a zone AWS itself
//! serves resolves at AWS's own hosting edge rather than anywhere near this process.
//!
//! So the value is `<appId>.<hosting label>.<the zone this emulator announces its own names in>`.
//! It is the APP's record rather than the minting call's: every later read reports the same
//! string, whatever address that read was addressed at. What the name cannot carry — which port
//! this emulator answers on — is carried in the PATH this plane also serves every site under.
//!
//! The rows span the class the rule generalises over:
//!
//! * the endpoint the create was REACHED at — the IPv4 loopback address, the loopback name and a
//!   bracketed IPv6 literal, each on a port of its own, and this service's published host, which
//!   is the caller that resolves AWS's own hostnames — none of which moves the announced name,
//!   because the zone is read off the endpoint this emulator is SERVED at;
//! * the PROJECTION the value is read from — `CreateApp`'s own answer, `GetApp` read at the
//!   create's endpoint and at another, and `ListApps`;
//! * the app `name` the request carried, which the value follows in no way at all.
//!
//! What the composed host RESOLVES to, and that the site really answers there, is
//! [`crate::announced_hosting_address`]'s; what this suite pins is the FORM of the value the
//! control plane reports and that every projection reports the one value.
//!
//! The harness is [`crate::app_branch_lifecycle`]'s, reused rather than copied.

use serde_json::{json, Value};

use crate::app_branch_lifecycle::{
    announced_domain, list_member, string_member, Emulator, HOSTING_LABEL, REGION,
};

/// The endpoints a row's create is addressed at: every spelling of the emulator's own endpoint a
/// client is configured with, and this service's published host beside them.
fn endpoints() -> Vec<(&'static str, String)> {
    vec![
        (
            "the IPv4 loopback address with a port",
            "127.0.0.1:44285".to_string(),
        ),
        (
            "the loopback name with another port",
            "localhost:9297".to_string(),
        ),
        ("a bracketed IPv6 loopback", "[::1]:38199".to_string()),
        (
            "this service's published host",
            format!("amplify.{REGION}.amazonaws.com"),
        ),
    ]
}

/// The app names a row creates under: a plain one, one carrying digits, hyphens and mixed case,
/// and the ends of the member's own `length 1..255`
/// (`smithy_query(query="shape",shape="CreateAppRequest")`).
fn names() -> Vec<(&'static str, String)> {
    vec![
        ("a plain name", "announced-domain-plain".to_string()),
        (
            "a name carrying digits, hyphens and mixed case",
            "Announced-Domain-2nd-9".to_string(),
        ),
        ("the shortest name a request may send", "a".to_string()),
        ("the longest name a request may send", "n".repeat(255)),
    ]
}

/// Assert `reported` is a bare, port-free DNS NAME led by `app_id` — the name a client prefixes a
/// branch's label to — and names no zone this emulator does not serve.
fn assert_is_a_bare_reachable_authority(case: &str, reported: &str, app_id: &str) {
    assert!(
        !reported.is_empty(),
        "case {case}: every app announces a domain, got {reported:?}"
    );
    for carried in ["://", "/", "?", "#", " ", "@"] {
        assert!(
            !reported.contains(carried),
            "case {case}: a host a branch's label is prefixed to carries no {carried:?}, got \
             {reported:?}"
        );
    }
    // Port-free: the colons of a bracketed IPv6 literal are the address's own, and a port would
    // follow the bracket that closes it.
    let after_the_host = match reported.find(']') {
        Some(end) => &reported[end + 1..],
        None => reported,
    };
    assert!(
        !after_the_host.contains(':'),
        "case {case}: a host a branch's label is prefixed to carries no port, got {reported:?}"
    );
    // A DOMAIN NAME led by the app's own id, and not an address literal: a client composes every
    // branch URL on it and recovers the app's identity from what it composed.
    let labels: Vec<&str> = reported.split('.').collect();
    assert_eq!(
        labels.first().copied().unwrap_or_default(),
        app_id,
        "case {case}: the app's own id leads the domain it is announced under, got {reported:?}"
    );
    assert!(
        labels.len() >= 3,
        "case {case}: expected a multi-label domain name, got {reported:?}"
    );
    assert!(
        labels.contains(&HOSTING_LABEL),
        "case {case}: expected the hosting label {HOSTING_LABEL:?} in {reported:?}"
    );
    assert!(
        reported.parse::<std::net::IpAddr>().is_err(),
        "case {case}: expected a domain name rather than an address literal, got {reported:?}"
    );
    // Not a name in a zone AWS serves — which resolves at AWS's own hosting edge rather than
    // anywhere near this process.
    for aws_zone in [".amazonaws.com", ".amplifyapp.com"] {
        assert!(
            !reported.to_ascii_lowercase().ends_with(aws_zone),
            "case {case}: expected a name in a zone this emulator answers for rather than one of \
             AWS's own, got {reported:?}"
        );
    }
}

/// Every `CreateApp` announces the app's hosting under a bare, port-free DNS name led by the
/// app's own id, whatever address it was reached at and whatever the request carried — and every
/// projection of the app reports that one value.
#[tokio::test]
async fn every_app_announces_its_hosting_at_a_bare_address_this_emulator_answers_on() {
    for (name_case, name) in names() {
        for (endpoint_case, endpoint) in endpoints() {
            let case = format!("{name_case} at {endpoint_case}");
            // One emulator per row: the rows differ in the endpoint the create is reached at.
            let emulator = Emulator::new();
            let created = emulator
                .call_at(&endpoint, "POST", "/apps", Some(&json!({ "name": name })))
                .await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: expected HTTP 200 from CreateApp, got {created:?}"
            );
            let app = created.member("app");
            let app_id = string_member(&app, "appId");
            let reported = string_member(&app, "defaultDomain");

            assert_is_a_bare_reachable_authority(&case, &reported, &app_id);
            let expected = announced_domain(&app_id);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the app's own hosting domain ({expected:?}), got \
                 {reported:?}"
            );

            // ROUND TRIP: the record's own value, reported by every reader — including one
            // addressed somewhere else, because the value is not a function of the reading
            // request.
            let read = emulator.get_app(&app_id).await;
            assert_eq!(
                string_member(&read.member("app"), "defaultDomain"),
                reported,
                "case {case:?}: expected GetApp to report {reported:?}, got {read:?}"
            );
            let at_the_creates_endpoint = emulator
                .call_at(&endpoint, "GET", &format!("/apps/{app_id}"), None)
                .await;
            assert_eq!(
                string_member(&at_the_creates_endpoint.member("app"), "defaultDomain"),
                reported,
                "case {case:?}: expected a read addressed as the create was to report \
                 {reported:?}, got {at_the_creates_endpoint:?}"
            );
            let listed = emulator.list_apps("").await;
            let found = list_member(&listed.body, "apps")
                .iter()
                .find(|entry| entry.get("appId").and_then(Value::as_str) == Some(app_id.as_str()))
                .cloned()
                .unwrap_or_else(|| panic!("case {case:?}: ListApps must report the created app"));
            assert_eq!(
                string_member(&found, "defaultDomain"),
                reported,
                "case {case:?}: expected ListApps to report {reported:?}, got {found:?}"
            );
        }
    }
}
