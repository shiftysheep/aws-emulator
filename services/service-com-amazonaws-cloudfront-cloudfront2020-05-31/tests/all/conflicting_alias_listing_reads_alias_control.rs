// SPDX-License-Identifier: CC0-1.0

//! WHICH aliases `ListConflictingAliases` will report the conflicts of, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! RULE under test: the conflicts of an alias name the resources that already hold it, so
//! CloudFront reports them only for an alias the CALLER has shown is its own to ask about —
//! "specify the alias to search and the ID of a standard distribution in your account that has an
//! attached TLS certificate that includes the provided alias"
//! (`smithy_query(query="operation",operation="ListConflictingAliases")`: `Alias` and
//! `DistributionId` are both `@required` `@httpQuery` members, over `GET
//! /2020-05-31/conflicting-alias` with success code 200 and the errors `InvalidArgument` (400) and
//! `NoSuchDistribution` (404)). What shows it in this emulator's state is that the named
//! distribution's own alternate domain names cover the alias — a distribution may carry an
//! alternate domain name only under a certificate that covers it, so those are the names its
//! attached certificate is known to include — or that some resource of this account already holds
//! a domain that overlaps it. An alias neither shows is the alternate domain name parameter this
//! operation will not act on: `InvalidArgument`, HTTP 400, under the one sentence CloudFront
//! states that refusal in, rather than an empty page a client reads as "this name is free".
//!
//! The rows span what the rule generalises over: HOW the alias is covered (the named
//! distribution's own name, a wildcard alternate domain name of it, a name held by ANOTHER
//! distribution of the account, and a wildcard asked about that covers a name the account holds),
//! the CASE the name is written in (DNS names compare case-insensitively), and how an uncovered
//! alias relates to the names the account does hold (a name in a zone nothing of the account
//! touches, a sibling label a wildcard does not reach because a wildcard replaces exactly one
//! label, and a deeper name under a covered one). The ordering control pins which refusal a
//! request earns when both apply: a distribution this account does not hold is the distribution
//! reported absent, whatever the alias.
//!
//! The wire harness, the create helper and the listing request are the crate's own, reused rather
//! than copied ([`crate::refusals_name_the_cause_they_are_about`]).

use crate::distribution_lifecycle::{emulator, Answer};
use crate::refusals_name_the_cause_they_are_about::{
    distribution_holding, list_conflicting_aliases,
};

/// The modelled error this listing declares for an argument it cannot act on.
const INVALID_ARGUMENT: &str = "InvalidArgument";

/// The one sentence CloudFront refuses an alternate domain name parameter it will not act on
/// with, written out here rather than read off the crate under test: the WORDING is what these
/// rows are held to. The whole sentence is fixed text — it interpolates nothing from the request.
const INVALID_CNAME: &str = "The parameter CNAME contains one or more parameters that are not valid.";

/// `alias` as a query value: the one character of a wildcard alternate domain name that may not
/// travel raw in a URI.
fn query_value(alias: &str) -> String {
    alias.replace('*', "%2A")
}

/// The `ConflictingAliasesList` an answer carries, or a panic naming the case: every served page
/// answers with one.
fn conflicting_aliases_quantity(answer: &Answer, case: &str) -> String {
    answer
        .root()
        .descendant("ConflictingAliasesList")
        .and_then(|list| list.text_at("Quantity"))
        .unwrap_or_else(|| {
            panic!("case {case}: a served listing answers with a ConflictingAliasesList: {}", answer.raw)
        })
        .to_string()
}

/// RULE: the listing is SERVED for an alias this account's own records cover — by the named
/// distribution's own alternate domain names, or by a domain any resource of the account holds
/// that overlaps it — whichever case either is written in.
#[tokio::test]
async fn an_alias_this_account_covers_is_served() {
    let router = emulator();
    let exact = distribution_holding(&router, "alias-control-exact", &["www.example.com"]).await;
    let wildcard =
        distribution_holding(&router, "alias-control-wildcard", &["*.example.net"]).await;
    let bare = distribution_holding(&router, "alias-control-bare", &[]).await;

    // (case, the distribution the listing is addressed with, the alias asked about)
    let served: Vec<(&str, &str, &str)> = vec![
        (
            "the named distribution's own alternate domain name",
            exact.as_str(),
            "www.example.com",
        ),
        (
            "that same name in upper case, which is the same DNS name",
            exact.as_str(),
            "WWW.EXAMPLE.COM",
        ),
        (
            "a name the named distribution's wildcard alternate domain name covers",
            wildcard.as_str(),
            "assets.example.net",
        ),
        (
            "a name another distribution of this account holds",
            bare.as_str(),
            "www.example.com",
        ),
        (
            "a wildcard that covers a name this account holds",
            bare.as_str(),
            "*.example.com",
        ),
        (
            "the wildcard the named distribution itself holds",
            wildcard.as_str(),
            "*.example.net",
        ),
    ];

    for (case, distribution_id, alias) in served {
        let answer =
            list_conflicting_aliases(&router, &query_value(alias), distribution_id, None, None)
                .await;
        assert_eq!(
            answer.status, 200,
            "case {case} ({alias:?}): expected the listing to be served, got {} with {}",
            answer.status, answer.raw
        );
        let quantity = conflicting_aliases_quantity(&answer, case);
        assert_ne!(
            quantity, "0",
            "case {case} ({alias:?}): expected the overlapping associations to be reported, got {}",
            answer.raw
        );
    }
}

/// RULE: an alias NEITHER the named distribution's own alternate domain names nor any domain this
/// account holds covers is refused — `InvalidArgument`, HTTP 400, under this API's one sentence
/// for an alternate domain name parameter it will not act on — rather than served as an empty page.
#[tokio::test]
async fn an_alias_this_account_does_not_cover_is_refused() {
    let router = emulator();
    let exact = distribution_holding(&router, "alias-refusal-exact", &["www.example.com"]).await;
    let wildcard =
        distribution_holding(&router, "alias-refusal-wildcard", &["*.example.net"]).await;
    let bare = distribution_holding(&router, "alias-refusal-bare", &[]).await;

    // (case, the distribution the listing is addressed with, the alias asked about)
    let refused: Vec<(&str, &str, &str)> = vec![
        (
            "a name in a zone nothing of this account touches, through a distribution holding none",
            bare.as_str(),
            "unclaimed.example.org",
        ),
        (
            "that same name through a distribution holding an unrelated name",
            exact.as_str(),
            "unclaimed.example.org",
        ),
        (
            "a sibling label of a name this account holds",
            exact.as_str(),
            "cdn.example.com",
        ),
        (
            "a name one label deeper than the wildcard reaches",
            wildcard.as_str(),
            "deep.assets.example.net",
        ),
        (
            "a wildcard over a zone nothing of this account holds a name in",
            wildcard.as_str(),
            "*.example.org",
        ),
        (
            "the apex of a zone this account holds a name under",
            exact.as_str(),
            "example.com",
        ),
    ];

    for (case, distribution_id, alias) in refused {
        let answer =
            list_conflicting_aliases(&router, &query_value(alias), distribution_id, None, None)
                .await;
        assert_eq!(
            answer.status, 400,
            "case {case} ({alias:?}): expected HTTP 400, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            INVALID_ARGUMENT,
            "case {case} ({alias:?}): expected {INVALID_ARGUMENT}, got {:?} with {}",
            answer.error_code(),
            answer.raw
        );
        let message = answer.root().find_text("Message").unwrap_or_default();
        assert_eq!(
            message, INVALID_CNAME,
            "case {case} ({alias:?}): expected {INVALID_CNAME:?}, got {message:?}"
        );
        assert!(
            !message.contains(alias),
            "case {case}: the sentence is fixed text, so the refusal must not echo {alias:?}, got \
             {message:?}"
        );
    }
}

/// RULE's ordering: the distribution is resolved BEFORE the alias is read against what the account
/// covers, so an id this account holds no distribution under is the distribution reported ABSENT
/// (404 `NoSuchDistribution`) whether or not the alias is one the account covers.
#[tokio::test]
async fn an_unknown_distribution_is_refused_before_the_alias_is_read() {
    let router = emulator();
    let held = distribution_holding(&router, "alias-control-order", &["www.example.com"]).await;

    for (case, alias) in [
        ("an alias this account covers", "www.example.com"),
        ("an alias this account does not cover", "unclaimed.example.org"),
    ] {
        let answer = list_conflicting_aliases(
            &router,
            &query_value(alias),
            "E3ABSENTABSENT",
            None,
            None,
        )
        .await;
        assert_eq!(
            answer.status, 404,
            "case {case} ({alias:?}): expected HTTP 404, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            "NoSuchDistribution",
            "case {case} ({alias:?}): expected NoSuchDistribution, got {:?} with {}",
            answer.error_code(),
            answer.raw
        );
    }

    // The control: the same alias through the distribution this account really holds is served, so
    // nothing above was refused for the alias.
    let served =
        list_conflicting_aliases(&router, "www.example.com", &held, None, None).await;
    assert_eq!(
        served.status, 200,
        "case the held distribution: expected the listing to be served, got {} with {}",
        served.status, served.raw
    );
}
