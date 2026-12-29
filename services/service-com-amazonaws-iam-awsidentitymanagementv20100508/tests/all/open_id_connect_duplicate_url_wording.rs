// SPDX-License-Identifier: CC0-1.0

//! The sentence `CreateOpenIDConnectProvider` refuses a URL the account already holds a
//! provider for with, end to end over the awsQuery wire.
//!
//! The rule under test: "you cannot register the same provider multiple times in a single
//! Amazon Web Services account. If you try to submit a URL that has already been used for an
//! OpenID Connect provider in the Amazon Web Services account, you will get an error"
//! (`CreateOpenIDConnectProvider$Url`,
//! `smithy_query(query="operation", operation="CreateOpenIDConnectProvider")`), and that
//! error is `409` `EntityAlreadyExists` (errorKind client, awsQueryError
//! `EntityAlreadyExists`/409) whose message is the family's fixed text `Provider with url `
//! and ` already exists.` carrying the `Url` the request supplied — scheme included, exactly
//! as the request spelled it, never the scheme-stripped form the provider is STORED under and
//! with nothing appended. The sentence belongs to the refusal CLASS, so it is the same for
//! every issuer form and whatever else the repeated request carries; its sibling is the
//! `Provider with name <Name> already exists.` a duplicate SAML provider is refused with,
//! which `tests/all/saml_providers.rs` pins.
//!
//! The templates are spelled out as literals here, deliberately: this suite is what pins the
//! wording, so it may not ask the implementation (or the helpers the per-operation suites
//! share in `tests/all/open_id_connect_providers.rs`) what the sentence is.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the HTTP
//! behaviour (status, awsQuery error code, `Message`) of a refusal reached through the wire,
//! never a handler called directly. The awsQuery harness is the one
//! `tests/all/user_lifecycle.rs` owns and the other suites in this crate share.
//!
//! The rows differ along what the rule generalises over: the issuer's shape (a bare host, one
//! path segment, a nested path, an authority carrying a port, a mixed-case host, a host
//! spelling the punctuation a hostname admits), whether the issuer is one AWS itself hosts (a
//! Cognito user pool, an EKS cluster) or a third party's, and what the REPEATED request
//! carries beside the URL (nothing, other thumbprints, other client IDs, tags).

use crate::role_lifecycle::{borrowed, param};
use crate::user_lifecycle::{call, element, error_code, router};

/// A 40-character hex thumbprint — the length `thumbprintType` declares (len 40..40,
/// `smithy_query(query="shape", shape="thumbprintType")`).
fn thumbprint(seed: u32) -> String {
    format!("{seed:040x}")
}

/// What the REPEATED create carries beside the `Url`: the refusal is about the URL, so none
/// of it may reach the sentence.
#[derive(Clone, Copy, Debug)]
enum Repeat {
    /// The `Url` alone.
    UrlOnly,
    /// A different thumbprint list from the one the first create registered.
    OtherThumbprints,
    /// Client IDs the held provider does not carry.
    OtherClientIds,
    /// Tags, which a refused create may not attach either.
    Tags,
}

impl Repeat {
    /// The members this repeat adds to the request.
    fn extra(self) -> Vec<(String, String)> {
        match self {
            Repeat::UrlOnly => Vec::new(),
            Repeat::OtherThumbprints => vec![
                param("ThumbprintList.member.1", &thumbprint(0xAB)),
                param("ThumbprintList.member.2", &thumbprint(0xCD)),
            ],
            Repeat::OtherClientIds => vec![
                param("ClientIDList.member.1", "sts.amazonaws.com"),
                param("ClientIDList.member.2", "audience-other"),
            ],
            Repeat::Tags => vec![
                param("Tags.member.1.Key", "env"),
                param("Tags.member.1.Value", "prod"),
            ],
        }
    }
}

/// `(what the row is, the Url the request carries, what the repeat carries beside it)`.
const DUPLICATE_ROWS: &[(&str, &str, Repeat)] = &[
    ("a bare host", "https://server.example.org", Repeat::UrlOnly),
    (
        "a host and one path segment",
        "https://example.com/oidc",
        Repeat::OtherThumbprints,
    ),
    (
        "a user pool's issuer, whose path is the pool id",
        "https://cognito-idp.us-west-2.amazonaws.com/us-west-2_A1b2C3d4E",
        Repeat::UrlOnly,
    ),
    (
        "a cluster's issuer, whose path carries two segments",
        "https://oidc.eks.us-east-1.amazonaws.com/id/EXAMPLED539D4633E53DE1B716D3041E",
        Repeat::OtherClientIds,
    ),
    (
        "an authority carrying a port",
        "https://idp.example.net:8443/auth/realms/dev",
        Repeat::Tags,
    ),
    (
        "a mixed-case host and path",
        "https://Accounts.Example.COM/Realms/Main",
        Repeat::UrlOnly,
    ),
    (
        "a host spelling the punctuation a hostname admits",
        "https://idp-7.example-corp.net/auth/realms/dev-2",
        Repeat::OtherThumbprints,
    ),
    (
        "a third-party issuer nothing here hosts",
        "https://token.actions.githubusercontent.com",
        Repeat::Tags,
    ),
];

/// IAM's `EntityAlreadyExistsException` message for a URL the account already holds a
/// provider for: its fixed text around the `Url` the request supplied.
fn expected_duplicate_message(url: &str) -> String {
    format!("Provider with url {url} already exists.")
}

/// RULE: a second `CreateOpenIDConnectProvider` for a URL the account already holds is
/// refused `409` `EntityAlreadyExists` whose message is `Provider with url <Url> already
/// exists.` — the `Url` exactly as the request spelled it, for every issuer form and whatever
/// else the repeated request carries.
#[tokio::test]
async fn a_duplicate_url_is_refused_with_aws_wording() {
    let router = router();

    for &(case, url, repeat) in DUPLICATE_ROWS {
        let (status, created) = call(
            &router,
            "CreateOpenIDConnectProvider",
            &[("Url", url), ("ThumbprintList.member.1", &thumbprint(1))],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first create must succeed, got {status}: {created}"
        );

        let mut params = vec![param("Url", url)];
        params.extend(repeat.extra());
        let (status, refused) =
            call(&router, "CreateOpenIDConnectProvider", &borrowed(&params)).await;
        assert_eq!(
            status, 409,
            "case {case:?} repeated with {repeat:?}: expected HTTP 409, got {status}: {refused}"
        );
        let code = error_code(&refused);
        assert_eq!(
            code, "EntityAlreadyExists",
            "case {case:?} repeated with {repeat:?}: expected EntityAlreadyExists, got \
             {code:?}: {refused}"
        );
        let message = element(&refused, "Message");
        let expected = expected_duplicate_message(url);
        // Exact equality, so the row also pins the punctuation and that nothing of the
        // emulator's own is appended to IAM's sentence.
        assert_eq!(
            message, expected,
            "case {case:?} repeated with {repeat:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// RULE, on the one variable part: the sentence names the `Url` the request carried, scheme
/// included — not the scheme-stripped host-and-path the provider is stored and reported
/// under, and not the ARN it is keyed by.
#[tokio::test]
async fn the_refusal_names_the_url_the_request_carried() {
    let router = router();

    for &(case, url, _) in DUPLICATE_ROWS {
        let (status, created) = call(&router, "CreateOpenIDConnectProvider", &[("Url", url)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first create must succeed, got {status}: {created}"
        );
        let arn = element(&created, "OpenIDConnectProviderArn");

        let (status, refused) = call(&router, "CreateOpenIDConnectProvider", &[("Url", url)]).await;
        assert_eq!(
            status, 409,
            "case {case:?}: a second create for the same URL must be refused, got {status}: \
             {refused}"
        );
        let message = element(&refused, "Message");
        assert_eq!(
            message,
            expected_duplicate_message(url),
            "case {case:?}: expected the requested URL in the sentence, got {message:?}"
        );

        // The stored form (the issuer, scheme removed) and the ARN are what the READS of the
        // provider report; neither is what the refusal names.
        let issuer = url
            .strip_prefix("https://")
            .expect("every row carries the scheme the model requires");
        assert_ne!(
            message,
            expected_duplicate_message(issuer),
            "case {case:?}: the refusal must name the requested URL, not the stored issuer \
             {issuer:?}"
        );
        assert_ne!(
            message,
            expected_duplicate_message(&arn),
            "case {case:?}: the refusal must name the requested URL, not the provider's ARN \
             {arn:?}"
        );

        // The refused create changed nothing: the held provider still reads back under the
        // ARN the first create minted.
        let (status, read) = call(
            &router,
            "GetOpenIDConnectProvider",
            &[("OpenIDConnectProviderArn", &arn)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the held provider must still read back, got {status}: {read}"
        );
        let reported = element(&read, "Url");
        assert_eq!(
            reported, issuer,
            "case {case:?}: a refused create must leave the registered issuer alone, got \
             {reported:?}"
        );
    }
}
