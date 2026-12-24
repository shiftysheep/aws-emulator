// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS the refusal of a call made by an account that has no
//! Macie session in the region the request addressed, end to end over the wire.
//!
//! Each case drives the production `MultiServiceRouter` through the harness
//! `macie_session_and_custom_data_identifiers` builds, so what is pinned is the
//! HTTP answer a client parses rather than a handler called directly.
//!
//! The rule under test: a session-gated operation refused because the addressed
//! region holds no Macie session for the caller answers 403
//! `AccessDeniedException` whose `message` is the service's fixed refusal text,
//! identical for every such operation and carrying no added punctuation — the
//! shape models one `message` member and no wording, so the text is the only
//! payload besides the status and the code by which a client tells this refusal
//! apart, and it has no request- or state-derived variable part to fill in.
//!
//! It is asserted over a SET of calls rather than one: reads and writes across
//! every resource family the gate covers (the session itself, members, allow
//! lists, custom data identifiers, findings, findings filters, classification
//! jobs, resource profiles and the service's configurations), every HTTP method
//! the gated surface uses, and the three places a request carries values (a
//! path label, a query parameter, a JSON body). The companion
//! assertions pin that the text tracks STATE rather than being served
//! unconditionally: the same calls are not refused once Macie is enabled in the
//! region they address, they are still refused in a region it was not enabled
//! in, and they are refused again once the session is disabled.

use smithy_server_runtime::MultiServiceRouter;

use super::macie_session_and_custom_data_identifiers::{
    call_in, emulator, enable_in, error_code, error_message,
};

/// The region most cases sign for.
const REGION: &str = "us-west-2";

/// A second region, for the case that pins the per-region scope of the gate.
const OTHER_REGION: &str = "eu-west-1";

/// The modelled error a session-gated call made without a session earns
/// (`@httpError(403)` on `AccessDeniedException`).
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";

/// How the service states that the addressed region holds no Macie session for
/// this account. Fixed text, spelled out here rather than read from the crate so
/// this expectation can fail, and written exactly as the service answers it:
/// a statement with no trailing punctuation.
const GATE_MESSAGE: &str = "Macie is not enabled";

/// An allow list id of the documented form (`^[a-z0-9]{22}$`, from
/// `GetAllowListResponse$id`), so a call naming one is refused by the gate
/// rather than by request-line validation.
const ALLOW_LIST_ID: &str = "abcdefghij0123456789zz";

/// A twelve-digit account id, the form `GetMember$id` takes, for the same
/// reason.
const ACCOUNT_ID: &str = "000000000000";

/// A custom data identifier's id, the form `GetCustomDataIdentifierResponse$id`
/// takes (the text of a UUID), for the same reason as the id above.
const CUSTOM_DATA_IDENTIFIER_ID: &str = "11111111-2222-3333-4444-555555555555";

/// A classification job's id, spelled the way this service mints the ids of the
/// resources `DescribeClassificationJobResponse$jobId` reports.
const JOB_ID: &str = "jobabcdefghij012345678";

/// A findings filter's id, as `GetFindingsFilterResponse$id` reports one.
const FINDINGS_FILTER_ID: &str = "zyxwvutsrq9876543210aa";

/// The ARN of an Amazon S3 bucket, the value `GetResourceProfile$resourceArn`
/// takes, so the call is refused by the gate rather than for an unreadable ARN.
const PROFILED_BUCKET_ARN: &str = "arn:aws:s3:::example-bucket";

/// An account id other than the caller's, the form `AccountDetail$accountId`
/// takes.
const OTHER_ACCOUNT_ID: &str = "111122223333";

/// The body `UpdateAllowList` requires, so the request is refused for the
/// session rather than for its body.
const ALLOW_LIST_EDIT: &str = r#"{"name":"edited","criteria":{"regex":"[0-9]+"}}"#;

/// The body `CreateMember` requires: `AccountDetail` declares `accountId` and
/// `email` required.
const MEMBER_TO_ASSOCIATE: &str =
    r#"{"account":{"accountId":"111122223333","email":"member@example.com"}}"#;

/// The body `GetFindings` requires (`findingIds` is a required list).
const FINDINGS_TO_DESCRIBE: &str = r#"{"findingIds":["0123456789abcdef0123456789abcdef"]}"#;

/// The body `GetFindingStatistics` requires: `groupBy` is required and takes one
/// of the `GroupBy` enum's values.
const FINDING_STATISTICS_QUERY: &str = r#"{"groupBy":"severity.description"}"#;

/// The body `BatchUpdateAutomatedDiscoveryAccounts` carries, spelled with a
/// value of the `AutomatedDiscoveryAccountStatus` enum.
const AUTOMATED_DISCOVERY_ACCOUNT_UPDATE: &str =
    r#"{"accounts":[{"accountId":"111122223333","status":"ENABLED"}]}"#;

/// The body `PutFindingsPublicationConfiguration` carries.
const PUBLICATION_CONFIGURATION: &str =
    r#"{"securityHubConfiguration":{"publishClassificationFindings":true,"publishPolicyFindings":true}}"#;

/// One call, as a case makes it: the operation it is, its method, its URI and
/// its body.
struct Call {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: &'static str,
}

/// Session-gated calls spanning the surface the rule covers: reads and writes,
/// `GET`/`POST`/`PUT`/`PATCH`/`DELETE`, and values bound to a path label, to a
/// query parameter and to a JSON body. Every URI and method here is the
/// operation's own `@http` binding.
fn gated_calls() -> Vec<Call> {
    vec![
        Call {
            case: "GetMacieSession (GET, nothing bound)",
            method: "GET",
            uri: "/macie".to_string(),
            body: "",
        },
        Call {
            case: "UpdateMacieSession (PATCH, body)",
            method: "PATCH",
            uri: "/macie".to_string(),
            body: r#"{"findingPublishingFrequency":"ONE_HOUR"}"#,
        },
        Call {
            case: "DisableMacie (DELETE, nothing bound)",
            method: "DELETE",
            uri: "/macie".to_string(),
            body: "",
        },
        Call {
            case: "GetMember (GET, path label)",
            method: "GET",
            uri: format!("/members/{ACCOUNT_ID}"),
            body: "",
        },
        Call {
            case: "ListMembers (GET, query parameter)",
            method: "GET",
            uri: "/members?maxResults=5".to_string(),
            body: "",
        },
        Call {
            case: "ListAllowLists (GET, query parameter)",
            method: "GET",
            uri: "/allow-lists?maxResults=5".to_string(),
            body: "",
        },
        Call {
            case: "GetAllowList (GET, path label)",
            method: "GET",
            uri: format!("/allow-lists/{ALLOW_LIST_ID}"),
            body: "",
        },
        Call {
            case: "UpdateAllowList (PUT, path label and body)",
            method: "PUT",
            uri: format!("/allow-lists/{ALLOW_LIST_ID}"),
            body: ALLOW_LIST_EDIT,
        },
        Call {
            case: "DeleteAllowList (DELETE, path label and query parameter)",
            method: "DELETE",
            uri: format!("/allow-lists/{ALLOW_LIST_ID}?ignoreJobChecks=true"),
            body: "",
        },
        Call {
            case: "ListCustomDataIdentifiers (POST, body)",
            method: "POST",
            uri: "/custom-data-identifiers/list".to_string(),
            body: "{}",
        },
        Call {
            case: "GetFindingsPublicationConfiguration (GET, nothing bound)",
            method: "GET",
            uri: "/findings-publication-configuration".to_string(),
            body: "",
        },
        Call {
            case: "PutFindingsPublicationConfiguration (PUT, body)",
            method: "PUT",
            uri: "/findings-publication-configuration".to_string(),
            body: PUBLICATION_CONFIGURATION,
        },
        Call {
            case: "GetAutomatedDiscoveryConfiguration (GET, nothing bound)",
            method: "GET",
            uri: "/automated-discovery/configuration".to_string(),
            body: "",
        },
        Call {
            case: "ListAutomatedDiscoveryAccounts (GET, query parameter)",
            method: "GET",
            uri: "/automated-discovery/accounts?maxResults=5".to_string(),
            body: "",
        },
        Call {
            case: "BatchUpdateAutomatedDiscoveryAccounts (PATCH, body)",
            method: "PATCH",
            uri: "/automated-discovery/accounts".to_string(),
            body: AUTOMATED_DISCOVERY_ACCOUNT_UPDATE,
        },
        Call {
            case: "CreateMember (POST, body)",
            method: "POST",
            uri: "/members".to_string(),
            body: MEMBER_TO_ASSOCIATE,
        },
        Call {
            case: "DeleteMember (DELETE, path label)",
            method: "DELETE",
            uri: format!("/members/{OTHER_ACCOUNT_ID}"),
            body: "",
        },
        Call {
            case: "ListFindings (POST, body)",
            method: "POST",
            uri: "/findings".to_string(),
            body: r#"{"maxResults":5}"#,
        },
        Call {
            case: "GetFindings (POST, body)",
            method: "POST",
            uri: "/findings/describe".to_string(),
            body: FINDINGS_TO_DESCRIBE,
        },
        Call {
            case: "GetFindingStatistics (POST, body)",
            method: "POST",
            uri: "/findings/statistics".to_string(),
            body: FINDING_STATISTICS_QUERY,
        },
        Call {
            case: "DescribeClassificationJob (GET, path label)",
            method: "GET",
            uri: format!("/jobs/{JOB_ID}"),
            body: "",
        },
        Call {
            case: "GetCustomDataIdentifier (GET, path label)",
            method: "GET",
            uri: format!("/custom-data-identifiers/{CUSTOM_DATA_IDENTIFIER_ID}"),
            body: "",
        },
        Call {
            case: "GetFindingsFilter (GET, path label)",
            method: "GET",
            uri: format!("/findingsfilters/{FINDINGS_FILTER_ID}"),
            body: "",
        },
        Call {
            case: "GetClassificationExportConfiguration (GET, nothing bound)",
            method: "GET",
            uri: "/classification-export-configuration".to_string(),
            body: "",
        },
        Call {
            case: "GetResourceProfile (GET, query parameter)",
            method: "GET",
            uri: format!("/resource-profiles?resourceArn={PROFILED_BUCKET_ARN}"),
            body: "",
        },
    ]
}

/// Require that `call`, made in `region`, is refused by the session gate with
/// the whole triple a client reads: the status, the code and the fixed text.
async fn expect_gate_refusal(router: &MultiServiceRouter, region: &str, call: &Call) {
    let Call {
        case, method, uri, body,
    } = call;
    let (status, reply) = call_in(router, region, method, uri, body).await;
    assert_eq!(
        status, 403,
        "case {case:?}: a call made where Macie is not enabled must answer 403, \
         got {status} with {reply:?}"
    );
    assert_eq!(
        error_code(&reply),
        ACCESS_DENIED_EXCEPTION,
        "case {case:?}: expected {ACCESS_DENIED_EXCEPTION}, got {reply:?}"
    );
    let message = error_message(&reply);
    assert_eq!(
        message, GATE_MESSAGE,
        "case {case:?}: expected the refusal message {GATE_MESSAGE:?}, got {message:?}"
    );
    assert!(
        !message.ends_with(['.', '!', ':', ';', ' ']),
        "case {case:?}: the refusal states {GATE_MESSAGE:?} with no trailing punctuation, \
         got {message:?}"
    );
}

/// Every session-gated operation states the refusal in the same fixed words,
/// whatever its method and wherever its request carries values.
#[tokio::test]
async fn every_session_gated_operation_states_the_refusal_in_the_same_fixed_words() {
    for call in &gated_calls() {
        // One emulator per case: a case whose call would mutate state must not
        // change what the next case sees.
        let router = emulator();
        expect_gate_refusal(&router, REGION, call).await;
    }
}

/// The wording tracks state: with a session in the region a call addresses, the
/// same calls are not refused by the gate at all.
#[tokio::test]
async fn an_enabled_region_serves_none_of_those_refusals() {
    for call in &gated_calls() {
        let router = emulator();
        enable_in(&router, REGION, "{}").await;
        let (status, reply) = call_in(&router, REGION, call.method, &call.uri, call.body).await;
        assert_ne!(
            status, 403,
            "case {:?}: must not be refused once Macie is enabled in the region it addresses, \
             got {status} with {reply:?}",
            call.case
        );
        assert_ne!(
            error_message(&reply),
            GATE_MESSAGE,
            "case {:?}: an enabled region must not state the gate refusal, got {reply:?}",
            call.case
        );
    }
}

/// The session belongs to one region, so the same calls signed for another
/// region are refused with exactly the same text.
#[tokio::test]
async fn a_session_in_another_region_does_not_clear_the_gate() {
    let router = emulator();
    enable_in(&router, REGION, "{}").await;

    for call in &gated_calls() {
        expect_gate_refusal(&router, OTHER_REGION, call).await;
    }
}

/// Disabling the session puts the account back behind the gate, with the same
/// wording it was refused with before it was ever enabled.
#[tokio::test]
async fn the_refusal_returns_in_the_same_words_after_a_disable() {
    let router = emulator();
    enable_in(&router, REGION, "{}").await;

    let (status, reply) = call_in(&router, REGION, "DELETE", "/macie", "").await;
    assert_eq!(
        status, 200,
        "case \"disable\": DisableMacie must answer 200, got {status} with {reply:?}"
    );

    for call in &gated_calls() {
        expect_gate_refusal(&router, REGION, call).await;
    }
}
