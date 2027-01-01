// SPDX-License-Identifier: CC0-1.0

//! WHAT `ListInventoryUsages` reports, end to end over the wire: ACM over `awsJson1_1`
//! (`POST /`, `X-Amz-Target: CertificateManager.<Op>`) beside AWS Organizations and API
//! Gateway V2, all served by ONE router over ONE engine, so every answer asserted on is the
//! one a client holding those SDKs sees.
//!
//! The rule under test: a read of the organization's collected Certificate inventory is
//! served only to a caller this emulator can place in the inventory's management scope —
//! "the caller must be the organization's management account or its delegated administrator.
//! If the caller's account is not in an organization, or the caller is neither of these
//! accounts, the operation returns AccessDeniedException. The message names the unmet
//! condition" — and a caller inside that scope is answered from the inventory itself:
//! `ResourceNotFoundException` while the organization has no configuration at all or holds
//! no certificate with the identifier, and otherwise one page of the places the certificate
//! was observed in use, "sorted by target, in ascending order", beside the total number of
//! usages (`ListInventoryUsages` doc).
//!
//! A usage is a reference another service's resource holds, recorded by the service that
//! OWNS that resource: every usage asserted on here is created by API Gateway V2 over the
//! same router, and every identifier is the SHA-256 of the certificate's own DER computed in
//! this test from the material it generated — never a value read back out of the emulator.
//!
//! The rows span what the rule generalises over: the three standings an account can hold,
//! each before and after the organization has a configuration; a certificate with no usage,
//! with one and with several; the page size named and defaulted; and a token resumed,
//! exhausted, and presented for another certificate.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use x509_cert::der::{DecodePem, Encode};

use service_com_amazonaws_apigatewayv2_apigatewayv2::state::domain_name_arn;

use crate::certificate_import::{generate, import, import_body, Blueprint, Generated};
use crate::certificate_in_use_by_another_service::api_gateway;
use crate::certificate_lifecycle::{call, error_code, error_message, REGION};
use crate::inventory_management_scope::{
    capital_message, enable_everything, place_in_standing, Standing,
};

/// What a caller the service cannot place in the inventory's management scope is told by a
/// read of the COLLECTED inventory: the sentence naming which principals may perform the
/// operation. Fixed text — it carries nothing of the request.
const OUTSIDE_THE_SCOPE_MESSAGE: &str = "Only the organization's management account or its \
                                         delegated administrator for Certificate Inventory \
                                         can perform this operation.";

/// What a caller INSIDE the scope is told while the organization has no inventory at all:
/// "the operation returns ResourceNotFoundException before the first
/// PutInventoryConfiguration call".
const NO_CONFIGURATION_MESSAGE: &str =
    "Could not find a Certificate inventory configuration for this organization.";

/// The input member `ListInventoryUsages` carries a continuation token in, as the model
/// names it (`smithy_query(query="operation", operation="ListInventoryUsages")`).
const NEXT_TOKEN_MEMBER: &str = "NextToken";

/// The byte this service joins a parent-scoped cursor's two keys with, before the pair is
/// hex-encoded into the opaque token a page issues.
const CURSOR_SEPARATOR: char = '\u{1f}';

/// What a read of the inventory refuses a continuation token it cannot resume from with: the
/// JSON-pointer path of the input member the token arrived in, then the one fixed sentence
/// for the class.
///
/// Spelled out here rather than imported, so the test pins the message a client reads instead
/// of mirroring whatever the implementation builds.
fn malformed_continuation_token(member: &str) -> String {
    format!("/{member}: A continuation token is malformed")
}

/// A router serving ACM beside AWS Organizations — where the account's standing is recorded
/// — and API Gateway V2, whose custom domain names are the resources that come to present
/// the certificates under test.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_acm_certificatemanager::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_organizations_awsorganizationsv20161128::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_apigatewayv2_apigatewayv2::EmulatedService::new(Arc::clone(&engine)),
    );
    router
}

/// The identifier the inventory addresses a certificate by, computed HERE from the material
/// the test generated: the lowercase hex SHA-256 of the certificate's DER bytes, read out of
/// the PEM with the maintained X.509 library rather than with the code under test.
fn inventory_identifier(generated: &Generated) -> String {
    use sha2::Digest;

    let certificate = x509_cert::Certificate::from_pem(generated.certificate.as_bytes())
        .expect("the generated certificate parses");
    let der = certificate.to_der().expect("the certificate re-encodes");
    hex::encode(sha2::Sha256::digest(&der))
}

/// Generate one certificate for `host` and import it, answering the material beside the ARN
/// ACM stored it under.
async fn imported(router: &MultiServiceRouter, case: &str, host: &str) -> (Generated, String) {
    let generated = generate(&Blueprint {
        common_name: Some(host),
        dns_names: &[host],
        ..Blueprint::default()
    });
    let arn = import(router, case, &import_body(&generated)).await;
    (generated, arn)
}

/// Create an API Gateway V2 custom domain name that presents `certificate_arn`, which is how
/// a usage of that certificate comes to exist: the service that OWNS the referencing
/// resource records the reference.
async fn present_at(router: &MultiServiceRouter, case: &str, host: &str, certificate_arn: &str) {
    let (status, body) = api_gateway(
        router,
        "POST",
        "/v2/domainnames",
        Some(json!({
            "domainName": host,
            "domainNameConfigurations": [{ "certificateArn": certificate_arn }],
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateDomainName must answer 201 for {host}, got {status} {body}"
    );
}

/// Save the organization's inventory configuration, requiring the save to succeed.
async fn configure_the_inventory(router: &MultiServiceRouter, case: &str) {
    let (status, body) = call(router, "PutInventoryConfiguration", &enable_everything()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutInventoryConfiguration must succeed, got {status} {body}"
    );
}

/// `ListInventoryUsages` of `identifier`, with the page members the row names.
async fn list_usages(
    router: &MultiServiceRouter,
    identifier: &str,
    max_results: Option<i64>,
    next_token: Option<&str>,
) -> (u16, Value) {
    let mut body = json!({ "CertificateIdentifier": identifier });
    if let Some(max_results) = max_results {
        body["MaxResults"] = json!(max_results);
    }
    if let Some(next_token) = next_token {
        body["NextToken"] = json!(next_token);
    }
    call(router, "ListInventoryUsages", &body).await
}

/// The `Target.Arn` of each usage a page carries, in the order the page carries them.
fn page_targets(case: &str, page: &Value) -> Vec<String> {
    page["Usages"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no Usages in {page}"))
        .iter()
        .map(|usage| {
            usage["Target"]["Arn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a usage named no target: {usage}"))
                .to_string()
        })
        .collect()
}

/// RULE: a read of the collected inventory is refused `AccessDeniedException` (400), with the
/// sentence naming the condition the caller does not meet, for every caller this emulator
/// cannot place in the inventory's management scope; a caller INSIDE that scope is answered
/// from the inventory itself.
#[tokio::test]
async fn a_usage_read_from_outside_the_management_scope_is_refused_as_access_denied() {
    // (case, the standing, whether the organization has a configuration, the wire code owed,
    // the message owed)
    let rows: &[(&str, Standing, bool, &str, &str)] = &[
        (
            "an account that belongs to no organization",
            Standing::Standalone,
            false,
            "AccessDeniedException",
            OUTSIDE_THE_SCOPE_MESSAGE,
        ),
        (
            "a member account of an organization another account manages",
            Standing::MemberAccount,
            false,
            "AccessDeniedException",
            OUTSIDE_THE_SCOPE_MESSAGE,
        ),
        (
            "an account in no organization with a configuration stored",
            Standing::Standalone,
            true,
            "AccessDeniedException",
            OUTSIDE_THE_SCOPE_MESSAGE,
        ),
        (
            "the management account before the first save",
            Standing::ManagementAccount,
            false,
            "ResourceNotFoundException",
            NO_CONFIGURATION_MESSAGE,
        ),
    ];

    for (case, standing, configured, code, message) in rows {
        let router = emulator();
        place_in_standing(&router, *standing).await;
        // The certificate is imported FIRST, so a refusal is about the caller's standing
        // rather than about an inventory that holds nothing.
        let (generated, _arn) = imported(&router, case, "usage-scope.example.com").await;
        if *configured {
            configure_the_inventory(&router, case).await;
        }

        let (status, response) =
            list_usages(&router, &inventory_identifier(&generated), Some(10), None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the read must be refused with 400, got {status} {response:?}"
        );
        assert_eq!(
            error_code(&response),
            *code,
            "case {case:?}: expected {code}, got {response:?}"
        );
        let stated = if *code == "AccessDeniedException" {
            capital_message(&response)
        } else {
            error_message(&response)
        };
        assert_eq!(
            stated, *message,
            "case {case:?}: expected the message {message:?}, got {stated:?}"
        );
    }
}

/// RULE: once the organization has an inventory, a caller inside the scope reads the places
/// the certificate was observed in use — one entry per resource of another service that is
/// presenting it, sorted by target in ascending order, with the exact total — and
/// `ResourceNotFoundException` for an identifier the inventory holds no certificate with.
#[tokio::test]
async fn usages_report_the_resources_presenting_the_certificate() {
    // The hosts whose domain names come to present the certificate, deliberately NOT in
    // ascending ARN order, so the order the page reports is the one the rule states rather
    // than the order the references were recorded in.
    let hosts = ["c.usage.example.net", "a.usage.example.net", "b.usage.example.org"];

    for standing in [Standing::ManagementAccount, Standing::MemberAccount] {
        let case = format!("a read by {standing:?}");
        let router = emulator();
        place_in_standing(&router, standing).await;
        let (generated, certificate_arn) = imported(&router, &case, "usage.example.net").await;
        let identifier = inventory_identifier(&generated);
        configure_the_inventory(&router, &case).await;

        // A certificate nothing references has no usage at all, and the count says so.
        let (status, page) = list_usages(&router, &identifier, None, None).await;
        assert_eq!(
            (status, error_code(&page).as_str()),
            (200, ""),
            "case {case:?}: the read must be served, got {status} {page}"
        );
        assert_eq!(
            (
                page_targets(&case, &page),
                page["TotalCount"].as_i64(),
                page["TotalCountRelation"].as_str(),
                page["NextToken"].as_str(),
            ),
            (Vec::new(), Some(0), Some("EXACT"), None),
            "case {case:?}: a certificate nothing references must report no usage, got {page}"
        );

        // The inventory holds no certificate with an identifier nothing was imported under.
        let stranger = inventory_identifier(
            &generate(&Blueprint {
                common_name: Some("stranger.usage.example.net"),
                dns_names: &["stranger.usage.example.net"],
                ..Blueprint::default()
            }),
        );
        let (status, refused) = list_usages(&router, &stranger, None, None).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?}: an identifier the inventory holds nothing for must be refused, got \
             {status} {refused}"
        );
        assert_eq!(
            error_message(&refused),
            format!("Could not find certificate {stranger} in the inventory."),
            "case {case:?}: expected the identifier named, got {:?}",
            error_message(&refused)
        );

        // Each reference is recorded by the service that owns the referencing resource.
        let before = SystemTime::now();
        for host in hosts {
            present_at(&router, &case, host, &certificate_arn).await;
        }
        let expected: Vec<String> = {
            let mut arns: Vec<String> = hosts
                .iter()
                .map(|host| domain_name_arn(host, REGION))
                .collect();
            arns.sort();
            arns
        };

        let (status, page) = list_usages(&router, &identifier, None, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the read must be served, got {status} {page}"
        );
        assert_eq!(
            (
                page_targets(&case, &page),
                page["TotalCount"].as_i64(),
                page["TotalCountRelation"].as_str(),
                page["NextToken"].as_str(),
            ),
            (
                expected.clone(),
                Some(i64::try_from(hosts.len()).expect("a small count")),
                Some("EXACT"),
                None
            ),
            "case {case:?}: expected every usage in ascending target order, got {page}"
        );

        // Every usage carries the row it belongs to and where the target lives, and was
        // observed between the reference being recorded and the read.
        let observed_by = SystemTime::now();
        for usage in page["Usages"].as_array().expect("the usages") {
            assert_eq!(
                (
                    usage["CertificateIdentifier"].as_str(),
                    usage["AccountId"].as_str(),
                    usage["Region"].as_str(),
                ),
                (
                    Some(identifier.as_str()),
                    Some(engine::EMULATOR_ACCOUNT_ID),
                    Some(REGION),
                ),
                "case {case:?}: expected the usage to name its row and its target's place, got \
                 {usage}"
            );
            let last_observed_at = usage["LastObservedAt"]
                .as_f64()
                .unwrap_or_else(|| panic!("case {case:?}: a usage carried no instant: {usage}"));
            let window = (seconds_since_epoch(before) - 1.0, seconds_since_epoch(observed_by) + 1.0);
            assert!(
                last_observed_at >= window.0 && last_observed_at <= window.1,
                "case {case:?}: expected the observation inside {window:?}, got \
                 {last_observed_at}"
            );
        }
    }
}

/// RULE: a page carries at most as many usages as the request asked for, and the `NextToken`
/// it issues resumes the SAME walk after the last target it emitted — so paging a
/// certificate's usages one at a time reads each of them exactly once, in the one ascending
/// order, and a token issued for another certificate resumes nothing.
#[tokio::test]
async fn a_usage_page_is_cut_at_max_results_and_resumed_by_its_token() {
    let case = "paging one usage at a time";
    let router = emulator();
    place_in_standing(&router, Standing::ManagementAccount).await;
    let (generated, certificate_arn) = imported(&router, case, "paged.usage.example.com").await;
    let identifier = inventory_identifier(&generated);
    // A second certificate with a usage of its own: the token issued for one walk must not
    // resume the other's.
    let (other_generated, other_arn) = imported(&router, case, "other.usage.example.com").await;
    let other_identifier = inventory_identifier(&other_generated);
    configure_the_inventory(&router, case).await;

    let hosts = [
        "d.paged.example.net",
        "b.paged.example.net",
        "a.paged.example.org",
        "c.paged.example.org",
    ];
    for host in hosts {
        present_at(&router, case, host, &certificate_arn).await;
    }
    present_at(&router, case, "only.other.example.net", &other_arn).await;
    let mut expected: Vec<String> = hosts
        .iter()
        .map(|host| domain_name_arn(host, REGION))
        .collect();
    expected.sort();

    // (case, the page size asked for)
    for (page_case, max_results) in [("one at a time", 1_i64), ("two at a time", 2)] {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // A bound on the walk, so a token that never ran out cannot loop here forever.
        for _ in 0..=hosts.len() {
            let (status, page) =
                list_usages(&router, &identifier, Some(max_results), token.as_deref()).await;
            assert_eq!(
                status, 200,
                "case {page_case:?}: the page must be served, got {status} {page}"
            );
            let targets = page_targets(page_case, &page);
            assert!(
                targets.len() <= usize::try_from(max_results).expect("a small page size"),
                "case {page_case:?}: expected at most {max_results} usages, got {targets:?}"
            );
            assert_eq!(
                page["TotalCount"].as_i64(),
                Some(i64::try_from(hosts.len()).expect("a small count")),
                "case {page_case:?}: every page must report the whole total, got {page}"
            );
            walked.extend(targets);
            token = page["NextToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            (walked.as_slice(), token.as_deref()),
            (expected.as_slice(), None),
            "case {page_case:?}: expected the walk to read every usage once in ascending order"
        );
    }

    // A token issued for one certificate's walk names no position in another's.
    let (_status, first) = list_usages(&router, &identifier, Some(1), None).await;
    let token = first["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a token for a cut page, got {first}"))
        .to_string();
    let (status, refused) = list_usages(&router, &other_identifier, Some(1), Some(&token)).await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ValidationException"),
        "case {case:?}: a token from another certificate's walk must be refused, got {status} \
         {refused}"
    );
    assert_eq!(
        error_message(&refused),
        malformed_continuation_token(NEXT_TOKEN_MEMBER),
        "case {case:?}: expected {:?}, got {:?}",
        malformed_continuation_token(NEXT_TOKEN_MEMBER),
        error_message(&refused)
    );

    // And a token this service never issued resumes nothing either.
    let (status, refused) = list_usages(&router, &identifier, Some(1), Some("not-a-token")).await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ValidationException"),
        "case {case:?}: a forged token must be refused, got {status} {refused}"
    );
}

/// RULE: a read of the organization's Certificate inventory refuses a continuation token it
/// cannot resume from with `ValidationException` (HTTP 400) whose message is the JSON-pointer
/// path of the input member the token arrived in followed by the one fixed sentence for the
/// class — whatever was wrong with the token, and with nothing of the token, of the
/// certificate or of any limit in it.
#[tokio::test]
async fn a_token_the_inventory_cannot_resume_is_refused_by_its_member_path() {
    let case = "a token the inventory cannot resume";
    let router = emulator();
    place_in_standing(&router, Standing::ManagementAccount).await;
    let (generated, certificate_arn) = imported(&router, case, "token.usage.example.com").await;
    let identifier = inventory_identifier(&generated);
    // A second certificate with a walk of its own, so a token can be presented for a
    // certificate other than the one it was cut for.
    let (other_generated, other_arn) = imported(&router, case, "other.token.example.com").await;
    let other_identifier = inventory_identifier(&other_generated);
    configure_the_inventory(&router, case).await;
    for host in ["a.token.example.net", "b.token.example.net"] {
        present_at(&router, case, host, &certificate_arn).await;
    }
    present_at(&router, case, "only.other.token.example.net", &other_arn).await;

    // The token the service itself issued for the first page, which the rows below mutate.
    let (status, first) = list_usages(&router, &identifier, Some(1), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a MaxResults=1 page must be served, got {status} {first}"
    );
    let issued = first["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a page that stopped short issues a token: {first}"))
        .to_string();

    // (case, the certificate the read names, the token it carries). The rows differ along the
    // ways a token can fail to name a position in the walk being read: bytes that are no
    // token at all, a token carrying no position, one cut for another certificate, one of
    // this service's OTHER cursor form (the per-certificate reads key theirs by ARN), and the
    // issued token damaged. Every token satisfies the member's modelled length (1..2048), so
    // each one reaches the decoder.
    let rows: &[(&str, &str, String)] = &[
        ("bytes that are no token at all", &identifier, "not-a-token".to_string()),
        ("a token of whitespace only", &identifier, "\t".to_string()),
        (
            "a token carrying no separator",
            &identifier,
            hex::encode("a.token.example.net"),
        ),
        (
            "a token carrying no position after the separator",
            &identifier,
            hex::encode(format!("{identifier}{CURSOR_SEPARATOR}")),
        ),
        (
            "a token cut for another certificate",
            &identifier,
            hex::encode(format!(
                "{other_identifier}{CURSOR_SEPARATOR}{}",
                domain_name_arn("only.other.token.example.net", REGION)
            )),
        ),
        (
            "a token keyed by certificate ARN rather than by inventory identifier",
            &identifier,
            hex::encode(format!(
                "{certificate_arn}{CURSOR_SEPARATOR}{}",
                domain_name_arn("a.token.example.net", REGION)
            )),
        ),
        (
            "the issued token with its last character dropped",
            &identifier,
            issued[..issued.len() - 1].to_string(),
        ),
        (
            "this certificate's own token presented for another certificate",
            &other_identifier,
            issued.clone(),
        ),
    ];

    for (row, read_identifier, token) in rows {
        let (status, refused) = list_usages(&router, read_identifier, Some(1), Some(token)).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {row:?}: expected 400 ValidationException for {token:?}, got {status} {refused}"
        );
        let message = error_message(&refused);
        assert_eq!(
            message,
            malformed_continuation_token(NEXT_TOKEN_MEMBER),
            "case {row:?}: expected {:?}, got {message:?}",
            malformed_continuation_token(NEXT_TOKEN_MEMBER)
        );
        assert!(
            !message.contains(token.as_str()) && !message.contains(read_identifier),
            "case {row:?}: the refusal must carry nothing of the request, got {message:?}"
        );
    }

    // The refusals changed nothing: the token the service issued still resumes the walk.
    let (status, resumed) = list_usages(&router, &identifier, Some(1), Some(&issued)).await;
    assert_eq!(
        (status, page_targets(case, &resumed).len()),
        (200, 1),
        "case {case:?}: the issued token must still resume the walk, got {status} {resumed}"
    );
}

/// An instant as the wire carries it: epoch seconds, which is what a timestamp of this
/// protocol is serialized as.
fn seconds_since_epoch(at: SystemTime) -> f64 {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs_f64()
}
