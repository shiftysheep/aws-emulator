// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for two members every read of a DNS Firewall domain list
//! reports: `FirewallDomainList$CreatorRequestId` and
//! `FirewallDomainList$StatusMessage`.
//!
//! Every case goes over the wire the service actually speaks (awsJson1_1,
//! `POST /` with `X-Amz-Target: Route53Resolver.<OperationName>`), through the
//! shared [`super::harness`] and the import harness of
//! [`super::firewall_domain_imports`], so what is asserted is the HTTP
//! behaviour and not a handler called directly.
//!
//! Two rules are pinned here.
//!
//! * `CreatorRequestId` is "a unique string defined by you to identify the
//!   request" (`smithy_query(query="shape",shape="FirewallDomainList")`), so
//!   every read of a resource echoes the caller's token of the request that
//!   created it, verbatim — never an id the service minted. It holds for the
//!   managed domain list DNS Firewall creates while serving a rule create too:
//!   that list came out of the caller's `CreateFirewallRule` request, so the
//!   token it reports is that request's.
//! * `StatusMessage` is "additional information about the status of the list",
//!   and what DNS Firewall states there is the step the list last reached — so
//!   a list whose domains an import wrote reports the IMPORT's own sentence,
//!   which is not the sentence a write through `UpdateFirewallDomains` leaves.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::firewall_domain_imports::{
    emulator_with_object_storage, hold_object, read_list, seed_list, settle, update, BUCKET,
};
use super::harness::{emulator, ok, string_member, REGION};

/// The sentence a domain list states once an import into it has gone through.
/// Fixed text: no part of the request it came out of appears in it.
const IMPORTED_MESSAGE: &str = "Successfully imported the domain from provided file.";

/// The sentence a list states once a write of its domains through
/// `UpdateFirewallDomains` has landed — the one the import's sentence has to be
/// told apart from.
const CHANGED_MESSAGE: &str = "Finished domain list update";

/// `StatusMessage`'s modelled maximum length, from the member's `length` trait
/// (0..255) on `FirewallDomainList$StatusMessage`.
const STATUS_MESSAGE_MAX: usize = 255;

/// Create one rule group and answer the id the service minted for it.
async fn rule_group(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok(
        router,
        "CreateFirewallRuleGroup",
        json!({ "CreatorRequestId": format!("group-{name}"), "Name": name }),
    )
    .await;
    string_member(
        created
            .get("FirewallRuleGroup")
            .expect("the create answers with the FirewallRuleGroup"),
        "Id",
    )
}

/// The entry `ListFirewallDomainLists` reports for the list `id`.
async fn listed_list(router: &MultiServiceRouter, id: &str) -> Value {
    let listed = ok(
        router,
        "ListFirewallDomainLists",
        json!({ "MaxResults": 100 }),
    )
    .await;
    listed
        .get("FirewallDomainLists")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("the listing carries FirewallDomainLists, got {listed}"))
        .iter()
        .find(|entry| string_member(entry, "Id") == id)
        .unwrap_or_else(|| panic!("the listing reports the list {id:?}, got {listed}"))
        .clone()
}

/// One row of the token table: the kind of resource the token was spent on and
/// the token itself.
struct TokenCase {
    case: &'static str,
    /// The `CreatorRequestId` the create carries, which every read of the list
    /// it made must echo.
    token: &'static str,
    /// For a row whose list is created by an AutoAllowlist rule: whether the
    /// rule names a source list for DNS Firewall to copy into the managed list.
    copies_a_source: bool,
}

/// The rows: tokens of the forms a caller picks — a date/time stamp, as
/// `CreatorRequestId`'s own doc suggests, an opaque identifier, and a plain
/// word — each spent on a list of the account and on the managed list of an
/// AutoAllowlist rule.
fn token_cases() -> Vec<TokenCase> {
    vec![
        TokenCase {
            case: "a date/time stamp",
            token: "2026-12-17T12:29:11Z",
            copies_a_source: false,
        },
        TokenCase {
            case: "an opaque identifier",
            token: "8f0b6c2e-5a1d-4f7b-9c3e-2a6d8b4f1e07",
            copies_a_source: true,
        },
        TokenCase {
            case: "a plain word",
            token: "token",
            copies_a_source: false,
        },
    ]
}

/// Every read of a domain list echoes the `CreatorRequestId` of the request
/// that created it, whether the request was the account's own
/// `CreateFirewallDomainList` or the `CreateFirewallRule` whose AutoAllowlist
/// rule DNS Firewall created a managed list for.
///
/// The rows span the token forms a caller picks and both creating requests, and
/// each row is read through both readers of a list — `GetFirewallDomainList`
/// and `ListFirewallDomainLists` — which must report the same token.
#[tokio::test]
async fn every_domain_list_echoes_the_token_of_the_request_that_created_it() {
    let router = emulator();

    for (index, row) in token_cases().into_iter().enumerate() {
        let TokenCase {
            case,
            token,
            copies_a_source,
        } = row;

        // A list of the account: the token is the one its own create carried.
        let own = ok(
            &router,
            "CreateFirewallDomainList",
            json!({
                "CreatorRequestId": token,
                "Name": format!("token-list-{index}"),
            }),
        )
        .await;
        let own_id = string_member(
            own.get("FirewallDomainList")
                .unwrap_or_else(|| panic!("case {case:?}: the create answers a list, got {own}")),
            "Id",
        );
        for (reader, read) in [
            ("GetFirewallDomainList", read_list(&router, &own_id).await),
            ("ListFirewallDomainLists", listed_list(&router, &own_id).await),
        ] {
            assert_eq!(
                string_member(&read, "CreatorRequestId"),
                token,
                "case {case:?}: {reader} must echo the token the create of the account's own \
                 list carried, got {read}"
            );
        }

        // The managed list of an AutoAllowlist rule: the request that created
        // it is the rule's create, so the token is the one THAT request
        // carried — and never the id the service minted for the rule.
        let group = rule_group(&router, &format!("token-group-{index}")).await;
        let source = if copies_a_source {
            Some(own_id.clone())
        } else {
            None
        };
        let mut rule_body = json!({
            "CreatorRequestId": token,
            "FirewallRuleGroupId": group,
            "Name": format!("token-rule-{index}"),
            "Priority": 100,
            "Action": "ALLOW",
            "FirewallRuleType": { "AutoAllowlist": { "InitialDataTimeframeHours": 24 } },
        });
        if let Some(source) = &source {
            rule_body["FirewallRuleType"]["AutoAllowlist"]["ImportFromFirewallDomainListId"] =
                json!(source);
        }
        let created = ok(&router, "CreateFirewallRule", rule_body).await;
        let rule = created
            .get("FirewallRule")
            .unwrap_or_else(|| panic!("case {case:?}: the create answers a rule, got {created}"));
        let configuration = rule
            .get("FirewallRuleType")
            .and_then(|rule_type| rule_type.get("AutoAllowlist"))
            .unwrap_or_else(|| {
                panic!("case {case:?}: the rule carries FirewallRuleType.AutoAllowlist, got {rule}")
            });
        let managed_id = string_member(configuration, "AutoAllowlistFirewallDomainListId");
        let threat_protection_id = string_member(rule, "FirewallThreatProtectionId");

        for (reader, read) in [
            (
                "GetFirewallDomainList",
                read_list(&router, &managed_id).await,
            ),
            (
                "ListFirewallDomainLists",
                listed_list(&router, &managed_id).await,
            ),
        ] {
            let reported = string_member(&read, "CreatorRequestId");
            assert_eq!(
                reported, token,
                "case {case:?}: {reader} must echo the token the rule's create carried, got {read}"
            );
            assert_ne!(
                reported, threat_protection_id,
                "case {case:?}: {reader} must not substitute the id the service minted for the \
                 rule, got {read}"
            );
        }
    }
}

/// One row of the import table: what the domain file holds and the URL form the
/// request names it by.
struct ImportCase {
    case: &'static str,
    key: &'static str,
    body: &'static str,
    /// Whether the request addresses the object by the `s3://` URI rather than
    /// by the virtual-hosted HTTPS URL.
    s3_uri: bool,
}

/// A domain list whose domains an import wrote states the IMPORT's own
/// sentence, which is not the one an ordinary write of its domains leaves — and
/// a write that follows the import moves the list back to that other sentence,
/// so the sentence always states the step the list LAST reached.
///
/// The rows span what the rule generalises over: the number of domains the file
/// lists and the addressing form of the file, neither of which the sentence
/// depends on.
#[tokio::test]
async fn a_list_an_import_wrote_states_the_imports_own_sentence() {
    let (router, engine) = emulator_with_object_storage();

    let cases = vec![
        ImportCase {
            case: "a file listing one domain, by its s3 URI",
            key: "sentence/one.txt",
            body: "ads.example.com\n",
            s3_uri: true,
        },
        ImportCase {
            case: "a file listing three domains, by its virtual-hosted URL",
            key: "sentence/three.txt",
            body: "a.example.com\nb.example.org\nc.example.net\n",
            s3_uri: false,
        },
    ];

    for (index, row) in cases.into_iter().enumerate() {
        let ImportCase {
            case,
            key,
            body,
            s3_uri,
        } = row;
        hold_object(&engine, key, body.as_bytes().to_vec());
        let url = if s3_uri {
            format!("s3://{BUCKET}/{key}")
        } else {
            format!("https://{BUCKET}.s3.{REGION}.amazonaws.com/{key}")
        };

        let id = seed_list(&router, &format!("import-sentence-{index}")).await;
        // A write of the list's own domains first, so the sentence the import
        // leaves is told apart from the one an update leaves and from the one
        // the create left.
        update(&router, &id, "ADD", &["kept.example.com"]).await;
        let written = read_list(&router, &id).await;
        assert_eq!(
            string_member(&written, "StatusMessage"),
            CHANGED_MESSAGE,
            "case {case:?}: a list an update wrote states the update's sentence, got {written}"
        );

        ok(
            &router,
            "ImportFirewallDomains",
            json!({
                "FirewallDomainListId": id.clone(),
                "Operation": "REPLACE",
                "DomainFileUrl": url,
            }),
        )
        .await;
        settle(&router, &id, case).await;

        let imported = read_list(&router, &id).await;
        let message = string_member(&imported, "StatusMessage");
        assert_eq!(
            message, IMPORTED_MESSAGE,
            "case {case:?}: a list an import wrote must state the import's sentence, got {imported}"
        );
        assert!(
            message.len() <= STATUS_MESSAGE_MAX,
            "case {case:?}: StatusMessage must satisfy its modelled length \
             0..{STATUS_MESSAGE_MAX}, got {message:?}"
        );
        // The sentence belongs to the STEP, so it carries nothing the request
        // chose.
        for (member, value) in [("DomainFileUrl", url.as_str()), ("Id", id.as_str())] {
            assert!(
                !message.contains(value),
                "case {case:?}: StatusMessage must not quote {member} ({value:?}), got {message:?}"
            );
        }

        // A write that follows the import states its own step again: the
        // sentence is the step the list LAST reached and not a mark the import
        // left on it for good.
        update(&router, &id, "ADD", &["after.example.com"]).await;
        let rewritten = read_list(&router, &id).await;
        assert_eq!(
            string_member(&rewritten, "StatusMessage"),
            CHANGED_MESSAGE,
            "case {case:?}: a write after the import states the update's sentence, got {rewritten}"
        );
    }
}
