// SPDX-License-Identifier: CC0-1.0

//! What a Signer signing-profile answer reports, end to end over HTTP: the
//! profile's full member set, its identity, and its revocation.
//!
//! Every case goes through the router, so it exercises routing, deserialization,
//! the handler, the persisted record and serialization — the path a client takes.
//! The rules under test:
//!
//! * `GetSigningProfile` reports EVERY member AWS answers with for the stored
//!   profile — including the ones the Smithy model does not declare
//!   (`profileToken`, `platform`) — with `tags` present even when the profile has
//!   none, and `signatureValidityPeriod` reporting the documented default when
//!   the create named none;
//! * `PutSigningProfile`'s answer carries the created profile's resource identity
//!   (`tags.resourceArn`, `tags.internalId`);
//! * `RevokeSigningProfile` is the transition it says it is: the profile moves to
//!   `Revoked`, reports the request's reason and carries a revocation record,
//!   which every later read reports unchanged;
//! * a successful `CancelSigningProfile` answers `204 No Content` with no body.
//!
//! The cases are tables: a row per input class the rules generalise over (which
//! optional members the create carried, tagged or untagged, the validity-period
//! unit, which version is revoked, the revocation reason's length).

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_signer_wallabyservice::ops::types::SIGNING_PROFILE_STATUS_VALUES;
use service_com_amazonaws_signer_wallabyservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service. It is what routes a request to
/// signer, and its region is what a profile ARN is built for.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDREVOKER/20260101/eu-west-1/signer/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The region [`SIGNED_FOR_EU_WEST_1`] signs for.
const REGION: &str = "eu-west-1";

/// The IAM principal the emulator resolves every signed request as, whatever
/// access key id the request carried: the one IAM user whose credentials it
/// publishes, which is the identity `sts:GetCallerIdentity` answers with.
fn caller_principal() -> String {
    format!("arn:aws:iam::{ACCOUNT_ID}:user/emulator")
}

/// The account id every generated emulator presents (`EMULATOR_ACCOUNT_ID`),
/// spelled out here rather than imported so a wrong account in the handlers fails.
const ACCOUNT_ID: &str = "000000000000";

/// The validity period a profile created without one reports. Source: the model's
/// `PutSigningProfileRequest$signatureValidityPeriod` doc — "If unspecified, the
/// default is 135 months." Spelled out rather than imported so a wrong default in
/// the handler fails this test.
fn documented_default_validity_period() -> Value {
    json!({ "value": 135, "type": "MONTHS" })
}

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status, the raw body and its JSON.
struct Answer {
    status: u16,
    raw_body: Vec<u8>,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }

    fn str_member(&self, member: &str) -> String {
        self.body[member].as_str().unwrap_or_default().to_string()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "signer.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_EU_WEST_1);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body().to_vec();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer {
        status,
        raw_body: bytes,
        body,
    }
}

async fn put_profile(router: &MultiServiceRouter, name: &str, request: Value) -> Answer {
    call(
        router,
        "PUT",
        &format!("/signing-profiles/{name}"),
        Some(request),
    )
    .await
}

async fn get_profile(router: &MultiServiceRouter, name: &str) -> Answer {
    call(router, "GET", &format!("/signing-profiles/{name}"), None).await
}

async fn revoke_profile(router: &MultiServiceRouter, name: &str, request: Value) -> Answer {
    call(
        router,
        "PUT",
        &format!("/signing-profiles/{name}/revoke"),
        Some(request),
    )
    .await
}

async fn cancel_profile(router: &MultiServiceRouter, name: &str) -> Answer {
    call(router, "DELETE", &format!("/signing-profiles/{name}"), None).await
}

/// True when `value` has the shape AWS mints opaque ids in: a UUID,
/// `8-4-4-4-12` lowercase hex digits. The VALUE is server-generated and no
/// requirement; the shape is.
fn is_uuid_shaped(value: &str) -> bool {
    let groups: Vec<&str> = value.split('-').collect();
    groups.len() == 5
        && [8, 4, 4, 4, 12]
            .iter()
            .zip(&groups)
            .all(|(width, group)| {
                group.len() == *width
                    && group
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
}

/// A profile shape to create and read back. The rows differ along what the rules
/// generalise over: which optional members the create carries, whether it carries
/// tags, and the validity-period unit (including none at all).
struct ProfileCase {
    name: &'static str,
    request: Value,
}

fn profile_cases() -> Vec<ProfileCase> {
    vec![
        // The smallest request the model admits: no tags, no validity period.
        ProfileCase {
            name: "Minimal_Profile",
            request: json!({ "platformId": "AWSLambda-SHA384-ECDSA" }),
        },
        // Tagged, with a MONTHS period — the shape the recorded Lambda flow uses.
        ProfileCase {
            name: "Tagged_Lambda_Profile",
            request: json!({
                "platformId": "AWSLambda-SHA384-ECDSA",
                "signatureValidityPeriod": { "value": 135, "type": "MONTHS" },
                "tags": { "owner": "platform" },
            }),
        },
        // A DAYS period, signing material, parameters and two tags.
        ProfileCase {
            name: "Iot_Profile_2",
            request: json!({
                "platformId": "AWSIoTDeviceManagement-SHA256-ECDSA",
                "signingMaterial": {
                    "certificateArn": "arn:aws:acm:eu-west-1:000000000000:certificate/abc",
                },
                "signatureValidityPeriod": { "value": 7, "type": "DAYS" },
                "signingParameters": { "env": "prod" },
                "tags": { "owner": "iot", "tier": "gold" },
            }),
        },
        // The container-image platform, with a YEARS period. AWS Signer issues
        // the certificate for that platform itself, so its profiles need no
        // `signingMaterial` — but naming one is still accepted, which is what
        // this row carries.
        ProfileCase {
            name: "Container_Profile",
            request: json!({
                "platformId": "Notation-OCI-SHA384-ECDSA",
                "signingMaterial": {
                    "certificateArn": "arn:aws:acm:eu-west-1:000000000000:certificate/abc",
                },
                "signatureValidityPeriod": { "value": 2, "type": "YEARS" },
            }),
        },
    ]
}

/// The create answer reports the new profile's resource identity, and the read
/// answer reports every member AWS answers with — including the two the model does
/// not declare, and `tags` even when the profile has none.
#[tokio::test]
async fn create_and_read_report_the_whole_profile() {
    let router = emulator();

    for case in profile_cases() {
        let put = put_profile(&router, case.name, case.request.clone()).await;
        assert_eq!(
            put.status, 200,
            "case {}: expected PutSigningProfile 200, got {} {:?}",
            case.name, put.status, put.body
        );

        let expected_arn = format!(
            "arn:aws:signer:{REGION}:{ACCOUNT_ID}:/signing-profiles/{}",
            case.name
        );
        // The create answer's identity object: the profile ARN, and an opaque
        // server-generated id.
        assert_eq!(
            put.body["tags"]["resourceArn"],
            json!(expected_arn),
            "case {}: expected tags.resourceArn {expected_arn}, got {:?}",
            case.name,
            put.body["tags"]
        );
        let internal_id = put.body["tags"]["internalId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            is_uuid_shaped(&internal_id),
            "case {}: expected a UUID-shaped tags.internalId, got {internal_id:?}",
            case.name
        );

        let got = get_profile(&router, case.name).await;
        assert_eq!(
            got.status, 200,
            "case {}: expected GetSigningProfile 200, got {} {:?}",
            case.name, got.status, got.body
        );

        // `platform` is the legacy spelling of `platformId`: both report the
        // platform the profile was created on.
        assert_eq!(
            got.body["platform"], case.request["platformId"],
            "case {}: expected platform {:?}, got {:?}",
            case.name, case.request["platformId"], got.body["platform"]
        );
        assert_eq!(
            got.body["platformId"], case.request["platformId"],
            "case {}: expected platformId {:?}, got {:?}",
            case.name, case.request["platformId"], got.body["platformId"]
        );

        // `profileToken` is the profile's opaque id: present, UUID-shaped, and
        // the same id the create reported as its internal id.
        let token = got.str_member("profileToken");
        assert!(
            is_uuid_shaped(&token),
            "case {}: expected a UUID-shaped profileToken, got {token:?}",
            case.name
        );
        assert_eq!(
            token, internal_id,
            "case {}: expected profileToken to be the id the create reported ({internal_id}), got {token}",
            case.name
        );

        // `tags` is always reported — the stored tags, or an empty map.
        let expected_tags = if case.request["tags"].is_null() {
            json!({})
        } else {
            case.request["tags"].clone()
        };
        assert_eq!(
            got.body["tags"], expected_tags,
            "case {}: expected tags {expected_tags:?}, got {:?}",
            case.name, got.body["tags"]
        );

        // A validity period the create named round-trips; one it did not name
        // reports the documented default.
        let expected_period = if case.request["signatureValidityPeriod"].is_null() {
            documented_default_validity_period()
        } else {
            case.request["signatureValidityPeriod"].clone()
        };
        assert_eq!(
            got.body["signatureValidityPeriod"], expected_period,
            "case {}: expected signatureValidityPeriod {expected_period:?}, got {:?}",
            case.name, got.body["signatureValidityPeriod"]
        );

        // A profile nobody revoked carries no revocation record and no reason.
        assert!(
            got.body["revocationRecord"].is_null(),
            "case {}: expected no revocationRecord on a profile nobody revoked, got {:?}",
            case.name,
            got.body["revocationRecord"]
        );
        assert!(
            got.body["statusReason"].is_null(),
            "case {}: expected no statusReason on an Active profile, got {:?}",
            case.name,
            got.body["statusReason"]
        );
    }
}

/// A profile keeps ONE opaque id for its whole life: the create reports it, every
/// read reports the same one, and two profiles never share one — and a refused
/// second create under the name mints no new id.
#[tokio::test]
async fn the_profile_token_is_the_profile_identity() {
    let router = emulator();
    let mut tokens = Vec::new();

    for ordinal in 0..5 {
        let name = format!("Token_Profile_{ordinal}");
        let mut seen: Option<String> = None;
        // One create, then two more under the same name: the name is taken, so
        // the later ones are refused and report no id at all.
        for put_ordinal in 0..3 {
            let put = put_profile(
                &router,
                &name,
                json!({
                    "platformId": "AWSLambda-SHA384-ECDSA",
                    "signingParameters": { "generation": put_ordinal.to_string() },
                }),
            )
            .await;
            let expected_status = if put_ordinal == 0 { 200 } else { 400 };
            assert_eq!(
                put.status, expected_status,
                "case {name} put {put_ordinal}: expected {expected_status}, got {} {:?}",
                put.status, put.body
            );
            let reported = put.body["tags"]["internalId"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            if put_ordinal == 0 {
                assert!(
                    !reported.is_empty(),
                    "case {name}: expected the create to report an id, got {:?}",
                    put.body
                );
                seen = Some(reported);
            } else {
                assert!(
                    reported.is_empty(),
                    "case {name} put {put_ordinal}: expected the refusal to report no id, got \
                     {reported:?}"
                );
            }
        }

        let token = get_profile(&router, &name).await.str_member("profileToken");
        assert_eq!(
            Some(&token),
            seen.as_ref(),
            "case {name}: expected GetSigningProfile to report the id the create did"
        );
        assert!(
            !tokens.contains(&token),
            "case {name}: expected an id no other profile holds, got {token:?} among {tokens:?}"
        );
        tokens.push(token);
    }
}

/// One revocation to perform and what it must report. The rows differ along the
/// reason's length (both published bounds of `RevocationReasonString`'s
/// `@length(min: 1, max: 500)`) and the effective time's relation to now.
struct RevocationCase {
    name: &'static str,
    reason: String,
    /// The `effectiveTime` to send, as epoch seconds.
    effective_time: i64,
}

fn revocation_cases() -> Vec<RevocationCase> {
    vec![
        RevocationCase {
            name: "Revoked_Rotating_Key",
            reason: "rotate-signing-key".to_string(),
            effective_time: 1_767_225_600,
        },
        // `RevocationReasonString`'s @length minimum of 1.
        RevocationCase {
            name: "Revoked_Shortest_Reason",
            reason: "x".to_string(),
            effective_time: 0,
        },
        // Its @length maximum of 500.
        RevocationCase {
            name: "Revoked_Longest_Reason",
            reason: "r".repeat(500),
            effective_time: 2_000_000_000,
        },
        // A fourth reason and a fourth effective instant.
        RevocationCase {
            name: "Revoked_Compromised_Material",
            reason: "compromised certificate material".to_string(),
            effective_time: 1_700_000_000,
        },
    ]
}

/// Revoking a profile is a recorded transition: the profile reports `Revoked`, the
/// reason the request gave, and a revocation record — and every later read reports
/// the same thing.
#[tokio::test]
async fn revoke_records_the_transition_and_every_read_reports_it() {
    let router = emulator();

    for case in revocation_cases() {
        let created = put_profile(
            &router,
            case.name,
            json!({ "platformId": "AWSLambda-SHA384-ECDSA", "tags": { "owner": "platform" } }),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {}: seeding the profile: {:?}",
            case.name, created.body
        );
        let version = created.str_member("profileVersion");

        // Before the revoke the profile is Active with nothing revoked.
        let before = get_profile(&router, case.name).await;
        assert_eq!(
            before.str_member("status"),
            "Active",
            "case {}: expected a fresh profile to be Active, got {:?}",
            case.name,
            before.body["status"]
        );

        let revoked = revoke_profile(
            &router,
            case.name,
            json!({
                "profileVersion": version,
                "reason": case.reason,
                "effectiveTime": case.effective_time,
            }),
        )
        .await;
        assert_eq!(
            revoked.status, 204,
            "case {}: expected RevokeSigningProfile 204, got {} {:?}",
            case.name, revoked.status, revoked.body
        );
        assert!(
            revoked.raw_body.is_empty(),
            "case {}: expected an empty body on 204, got {:?}",
            case.name,
            String::from_utf8_lossy(&revoked.raw_body)
        );

        let after = get_profile(&router, case.name).await;
        assert_eq!(
            after.str_member("status"),
            "Revoked",
            "case {}: expected status Revoked, got {:?}",
            case.name,
            after.body["status"]
        );
        assert!(
            SIGNING_PROFILE_STATUS_VALUES.contains(&after.str_member("status").as_str()),
            "case {}: status {:?} is not one of the modelled {SIGNING_PROFILE_STATUS_VALUES:?}",
            case.name,
            after.body["status"]
        );
        assert_eq!(
            after.str_member("statusReason"),
            case.reason,
            "case {}: expected statusReason to be the request's reason, got {:?}",
            case.name,
            after.body["statusReason"]
        );
        let record = &after.body["revocationRecord"];
        assert_eq!(
            record["revocationEffectiveFrom"],
            json!(case.effective_time),
            "case {}: expected revocationEffectiveFrom to be the request's effectiveTime, got {:?}",
            case.name,
            record["revocationEffectiveFrom"]
        );
        assert!(
            record["revokedAt"].is_number(),
            "case {}: expected a revokedAt timestamp, got {:?}",
            case.name,
            record["revokedAt"]
        );
        assert_eq!(
            record["revokedBy"],
            json!(caller_principal()),
            "case {}: expected revokedBy to name the resolved caller principal, got {:?}",
            case.name,
            record["revokedBy"]
        );

        // The profile keeps everything else it had: a revoke is not a rewrite.
        assert_eq!(
            after.str_member("profileVersion"),
            version,
            "case {}: expected the profile to keep its version, got {:?}",
            case.name,
            after.body["profileVersion"]
        );
        assert_eq!(
            after.body["tags"],
            json!({ "owner": "platform" }),
            "case {}: expected the tags to survive the revoke, got {:?}",
            case.name,
            after.body["tags"]
        );

        // Reading does not move anything: a second read reports the same record.
        let again = get_profile(&router, case.name).await;
        assert_eq!(
            again.body["revocationRecord"], after.body["revocationRecord"],
            "case {}: expected the revocation record to be stable across reads, got {:?} then {:?}",
            case.name, after.body["revocationRecord"], again.body["revocationRecord"]
        );
        assert_eq!(
            again.str_member("status"),
            "Revoked",
            "case {}: expected the status to be stable across reads, got {:?}",
            case.name,
            again.body["status"]
        );

        // A revoked profile signs nothing more.
        let refused = call(
            &router,
            "POST",
            "/signing-jobs",
            Some(json!({
                "source": { "s3": { "bucketName": "src", "key": "code.bin", "version": "1" } },
                "destination": { "s3": { "bucketName": "dst" } },
                "profileName": case.name,
                "clientRequestToken": format!("tok-{}", case.name),
            })),
        )
        .await;
        assert_eq!(
            refused.status, 404,
            "case {}: expected a revoked profile to refuse a new job with 404, got {} {:?}",
            case.name, refused.status, refused.body
        );
    }
}

/// What revoking refuses, and with which status and code: a profile or a version
/// this account holds none of is a modelled 404, and nothing is written.
#[tokio::test]
async fn revoking_an_unknown_profile_or_version_is_refused() {
    let router = emulator();
    let put = put_profile(
        &router,
        "Revocable_Profile",
        json!({ "platformId": "AWSLambda-SHA384-ECDSA" }),
    )
    .await;
    assert_eq!(put.status, 200, "seeding the profile: {:?}", put.body);
    let version = put.str_member("profileVersion");

    // (case, profile name, profileVersion, expected status, expected code)
    let cases: Vec<(&str, &str, String, u16, &str)> = vec![
        (
            "an unknown profile name",
            "No_Such_Profile",
            version.clone(),
            404,
            "ResourceNotFoundException",
        ),
        (
            "a version the profile never had",
            "Revocable_Profile",
            "ZZZZZZZZZZ".to_string(),
            404,
            "ResourceNotFoundException",
        ),
        (
            "a profileVersion outside the modelled pattern",
            "Revocable_Profile",
            "not a version".to_string(),
            400,
            "ValidationException",
        ),
    ];

    for (case, name, profile_version, status, code) in cases {
        let answer = revoke_profile(
            &router,
            name,
            json!({
                "profileVersion": profile_version,
                "reason": "because",
                "effectiveTime": 1_700_000_000,
            }),
        )
        .await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected HTTP {status}, got {} {:?}",
            answer.status, answer.body
        );
        assert!(
            answer.error_code().contains(code),
            "case {case:?}: expected error code {code}, got {:?}",
            answer.body
        );
    }

    // And the profile the refusals named is untouched.
    let got = get_profile(&router, "Revocable_Profile").await;
    assert_eq!(
        got.str_member("status"),
        "Active",
        "expected the refused revokes to have written nothing, got {:?}",
        got.body
    );
    assert!(
        got.body["revocationRecord"].is_null(),
        "expected the refused revokes to have written no revocation record, got {:?}",
        got.body["revocationRecord"]
    );
}

/// A successful cancel answers `204 No Content` with an empty body, whatever the
/// profile looked like — and the cancel is still recorded.
#[tokio::test]
async fn cancel_answers_204_with_no_body() {
    let router = emulator();

    for case in profile_cases() {
        let put = put_profile(&router, case.name, case.request.clone()).await;
        assert_eq!(
            put.status, 200,
            "case {}: seeding the profile: {:?}",
            case.name, put.body
        );

        let canceled = cancel_profile(&router, case.name).await;
        assert_eq!(
            canceled.status, 204,
            "case {}: expected CancelSigningProfile 204, got {} {:?}",
            case.name, canceled.status, canceled.body
        );
        assert!(
            canceled.raw_body.is_empty(),
            "case {}: expected an empty body on 204, got {:?}",
            case.name,
            String::from_utf8_lossy(&canceled.raw_body)
        );

        let got = get_profile(&router, case.name).await;
        assert_eq!(
            got.str_member("status"),
            "Canceled",
            "case {}: expected the cancel to be recorded, got {:?}",
            case.name,
            got.body["status"]
        );
    }

    // Cancelling what does not exist is still the modelled 404, not a 204.
    let missing = cancel_profile(&router, "No_Such_Profile").await;
    assert_eq!(
        missing.status, 404,
        "expected cancelling an unknown profile to answer 404, got {} {:?}",
        missing.status, missing.body
    );
}

/// Who may make an AWS Signer call, driven end to end over the services that decide it: IAM
/// holds the role and the inline document in force on it, STS mints the session the call is
/// signed with, and Signer resolves that credential and decides the call before it reads or
/// writes anything.
///
/// RULE under test: a request to AWS Signer is decided against the identity-based policy
/// documents in force on the principal its credential speaks for, on the action
/// `signer:<OperationName>` and the resource the request ADDRESSES — the signing-profile ARN
/// for a call that names a profile (including the profile a `profileVersionArn` belongs to,
/// since a profile version is not a resource IAM addresses on its own), the signing-job ARN
/// for one that names a job, and no resource for one that addresses none. A call an explicit
/// `Deny` covers, and one no readable document allows, are both answered HTTP 403
/// `AccessDeniedException` naming the principal, the action, the resource and which of IAM's
/// rules refused; nothing of the request is performed. The same documents decide the same
/// operation at Signer's DATA-plane endpoint, which publishes the same action namespace.
///
/// The session has to be minted by a real `sts:AssumeRole` of a role a real `iam:CreateRole`
/// holds, under a document a real `iam:PutRolePolicy` stored, and then read back through the
/// answer Signer gives a request signed with it — so the services that decide it are mounted
/// on ONE engine here, exactly as `core/router/src/lib.rs` mounts them. All four are this
/// crate's own: IAM and STS because the authorization gate under test reads their stores
/// (`src/state/authorization.rs`), and Signer's data plane as a test-only dependency, because
/// it publishes this service's own action namespace behind its own endpoint.
mod identity_authorization {
    use std::sync::Arc;

    use serde_json::{json, Value};
    use smithy_server_runtime::MultiServiceRouter;

    /// The region every request here is signed for and every ARN below carries.
    const REGION: &str = "us-west-2";

    /// The long-term key every emulator publishes, which is the account's own credential: the
    /// fixture is built with it and the role is assumed with it. No IAM document bounds it.
    const AMBIENT_KEY: &str = "AKIAIOSFODNN7EXAMPLE";

    /// AWS Signer's SigV4 signing name, its endpoint prefix and its IAM action namespace, which
    /// are one string (`smithy_query(query="service_info",
    /// model_path="services/service-com-amazonaws-signer-wallabyservice/smithy-model/com-amazonaws-signer-wallabyservice.json")`
    /// reads `sigv4Name`, `endpointPrefix` and `arnNamespace` all as `signer`).
    const SIGNER: &str = "signer";

    /// The endpoint prefix of Signer's DATA plane, whose model publishes AWS Signer's own
    /// `signer` action namespace behind its own endpoint
    /// (`smithy_query(query="service_info",
    /// model_path="services/service-com-amazonaws-signerdata-signerdataplane/smithy-model/com-amazonaws-signerdata-signerdataplane.json")`).
    const DATA_SIGNER: &str = "data-signer";

    /// `iam`'s and `sts`' own awsQuery API versions, the `Version` each call carries.
    const IAM_API_VERSION: &str = "2010-05-08";
    const STS_API_VERSION: &str = "2011-06-15";

    /// The role the session is a session of, the name of its inline document, and the name the
    /// session is minted under — the three values a refusal's principal ARN is built from.
    const ROLE: &str = "signer-caller";
    const ROLE_POLICY_NAME: &str = "inline";
    const SESSION_NAME: &str = "release-1";

    /// The signing profile every case addresses, inside `ProfileName`'s own pattern
    /// (`^[a-zA-Z0-9_]{2,}$`).
    const PROFILE: &str = "release_profile";

    /// A second profile of the same account, for the row whose grant is scoped to another
    /// resource.
    const OTHER_PROFILE: &str = "other_profile";

    /// A platform the service publishes, and the ACM certificate ARN a profile on it signs with.
    const PLATFORM: &str = "Notation-OCI-SHA384-ECDSA";
    const CERTIFICATE_ARN: &str = "arn:aws:acm:us-west-2:000000000000:certificate/abc";

    /// The signing job every job-scoped case addresses. No job is started under it: the decision
    /// is taken on the ARN the REQUEST carries, before anything it names is resolved, which is
    /// what keeps a refused call from telling an unauthorized caller whether the job exists.
    const JOB_ID: &str = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";

    /// The reason clause for a request an explicit `Deny` in one of the principal's own
    /// identity-based documents refuses. Written out HERE rather than read from a crate: the
    /// wording is the requirement, so a drift in what the services answer fails this suite
    /// instead of travelling with it.
    const EXPLICIT_DENY: &str = "with an explicit deny in an identity-based policy";

    /// The modelled error shape and `code` an unauthorized call is refused with
    /// (`AccessDeniedException`, `httpError` 403).
    const ACCESS_DENIED: &str = "AccessDeniedException";

    // The awsQuery wire readings this crate's test target keeps ONE copy of — the form-body
    // encoder (the `percent-encoding` crate) and the element reader — in the suite that owns
    // them, rather than a second copy here.
    use crate::platform_id_character_class::query_wire::{element, form_encode};

    /// The four services this suite exercises, mounted on ONE engine exactly as
    /// `core/router/src/lib.rs` mounts them.
    fn build_router() -> MultiServiceRouter {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise operation behaviour, not request signing.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_signer_wallabyservice::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(
            service_com_amazonaws_signerdata_signerdataplane::EmulatedService::new(engine),
        );
        router
    }

    /// A SigV4 `Authorization` header whose credential scope names `signing_name` and whose
    /// credential is `access_key_id` — the key a service reads the caller's identity from. The
    /// signature is never checked: request authentication is off on this router.
    fn authorization(access_key_id: &str, signing_name: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{signing_name}/\
             aws4_request, SignedHeaders=host;x-amz-date, Signature=0000"
        )
    }

    /// One awsQuery form call to `signing_name`, signed with the account's own credential,
    /// reported as `(status, the XML text the wire carried)`.
    async fn query(router: &MultiServiceRouter, signing_name: &str, body: String) -> (u16, String) {
        let host = format!("{signing_name}.{REGION}.amazonaws.com");
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}/"))
            .header("host", &host)
            .header("content-type", "application/x-www-form-urlencoded")
            .header("authorization", authorization(AMBIENT_KEY, signing_name))
            .body(bytes::Bytes::from(body))
            .expect("a well-formed awsQuery request");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, String::from_utf8_lossy(response.body()).to_string())
    }

    /// One restJson1 call to the endpoint `signing_name` names, signed with `access_key_id`,
    /// reported as `(status, body)`.
    async fn rest(
        router: &MultiServiceRouter,
        access_key_id: &str,
        signing_name: &str,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> (u16, Value) {
        let host = format!("{signing_name}.{REGION}.amazonaws.com");
        let payload = match body {
            Some(value) => {
                bytes::Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
            }
            None => bytes::Bytes::new(),
        };
        let mut builder = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", &host)
            .header("authorization", authorization(access_key_id, signing_name));
        if body.is_some() {
            builder = builder.header("content-type", "application/json");
        }
        let request = builder
            .body(payload)
            .expect("a well-formed restJson1 request");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let answered = response.into_body();
        let parsed = if answered.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&answered).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One call to AWS Signer's control plane.
    async fn signer(
        router: &MultiServiceRouter,
        access_key_id: &str,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> (u16, Value) {
        rest(router, access_key_id, SIGNER, method, path, body).await
    }

    /// The wire error code of an error response, as the short shape name a client reads.
    fn error_code(body: &Value) -> String {
        let raw = body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        raw.split('#').next_back().unwrap_or(raw).to_string()
    }

    /// The error body's `message`, under either casing the envelope may carry it in.
    fn error_message(body: &Value) -> String {
        body.get("message")
            .or_else(|| body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// IAM's refusal sentence: who was refused, which action, on which resource, and which of
    /// IAM's rules refused it. Written out HERE rather than read from a crate, for the reason
    /// [`EXPLICIT_DENY`] gives.
    fn not_authorized(principal: &str, action: &str, resource: &str, reason: &str) -> String {
        let on_resource = if resource.is_empty() {
            String::new()
        } else {
            format!(" on resource: {resource}")
        };
        format!("User: {principal} is not authorized to perform: {action}{on_resource} {reason}")
    }

    /// The reason clause for a request no readable identity-based document allows — IAM's default
    /// deny, which names the action nothing granted.
    fn no_policy_allows(action: &str) -> String {
        format!("because no identity-based policy allows the {action} action")
    }

    /// The ARN the account holds the role under.
    fn role_arn() -> String {
        format!("arn:aws:iam::{}:role/{ROLE}", ::engine::emulator_account_id())
    }

    /// The ARN of a signing profile of this account in this region, as Signer mints it: the
    /// resource portion carries a leading `/`.
    fn profile_arn(name: &str) -> String {
        format!(
            "arn:aws:signer:{REGION}:{}:/signing-profiles/{name}",
            ::engine::emulator_account_id()
        )
    }

    /// The ARN of a signing job of this account in this region, in the same resource form.
    fn job_arn(job_id: &str) -> String {
        format!(
            "arn:aws:signer:{REGION}:{}:/signing-jobs/{job_id}",
            ::engine::emulator_account_id()
        )
    }

    /// A policy allowing `actions` on `resource`.
    fn allow(actions: Value, resource: Value) -> Value {
        json!({
            "Version": "2012-10-17",
            "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": resource }],
        })
    }

    /// A policy allowing every action of this service everywhere, with `action` denied on
    /// `resource` — the shape of the control a client fences one call off with.
    fn allow_all_but(action: &str, resource: Value) -> Value {
        json!({
            "Version": "2012-10-17",
            "Statement": [
                { "Effect": "Allow", "Action": format!("{SIGNER}:*"), "Resource": "*" },
                { "Effect": "Deny", "Action": action, "Resource": resource },
            ],
        })
    }

    /// A role trust policy admitting this account's own principals to `sts:AssumeRole`.
    fn trust_policy() -> Value {
        json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": { "AWS": format!("arn:aws:iam::{}:root", ::engine::emulator_account_id()) },
                "Action": "sts:AssumeRole",
            }],
        })
    }

    /// The credential one session was minted under: the access key id a later request signs with,
    /// and the ARN `sts:AssumeRole` reports for it — the principal a refusal blames.
    struct Session {
        access_key_id: String,
        arn: String,
    }

    /// Hold the role, through IAM's own `CreateRole`, and mint a session of it through a real
    /// `sts:AssumeRole`.
    async fn given_session(router: &MultiServiceRouter) -> Session {
        let (status, created) = query(
            router,
            "iam",
            format!(
                "Action=CreateRole&Version={IAM_API_VERSION}&RoleName={ROLE}\
                 &AssumeRolePolicyDocument={}",
                form_encode(&trust_policy().to_string())
            ),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup CreateRole({ROLE:?}): expected 200, got {status} {created}"
        );
        assert_eq!(
            element(&created, "Arn"),
            role_arn(),
            "setup CreateRole({ROLE:?}): the role must be held under its own ARN, got {created}"
        );

        let (status, assumed) = query(
            router,
            "sts",
            format!(
                "Action=AssumeRole&Version={STS_API_VERSION}&RoleArn={}\
                 &RoleSessionName={SESSION_NAME}",
                form_encode(&role_arn())
            ),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup AssumeRole({ROLE:?}): expected 200, got {status} {assumed}"
        );
        Session {
            access_key_id: element(&assumed, "AccessKeyId"),
            arn: element(&assumed, "Arn"),
        }
    }

    /// Put `document` in force on the role as its inline policy, replacing whatever it carried,
    /// through IAM's own `PutRolePolicy`.
    async fn given_role_policy(router: &MultiServiceRouter, document: &Value) {
        let (status, body) = query(
            router,
            "iam",
            format!(
                "Action=PutRolePolicy&Version={IAM_API_VERSION}&RoleName={ROLE}\
                 &PolicyName={ROLE_POLICY_NAME}&PolicyDocument={}",
                form_encode(&document.to_string())
            ),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup PutRolePolicy({ROLE:?}): expected 200, got {status} {body}"
        );
    }

    /// A signing profile of this account, created through `PutSigningProfile` with the account's
    /// own credential; the `profileVersionArn` it reports is what a revocation check names.
    async fn given_profile(router: &MultiServiceRouter, name: &str) -> String {
        let (status, body) = signer(
            router,
            AMBIENT_KEY,
            "PUT",
            &format!("/signing-profiles/{name}"),
            Some(&json!({
                "platformId": PLATFORM,
                "signingMaterial": { "certificateArn": CERTIFICATE_ARN },
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup PutSigningProfile({name:?}): expected 200, got {status} {body}"
        );
        body["profileVersionArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("setup PutSigningProfile({name:?}) carried no profileVersionArn: {body}")
            })
            .to_string()
    }

    /// The query string `GetRevocationStatus` binds its five `@required` members to. A query
    /// carries `:` and `/` unescaped, which is how an SDK sends an ARN and an ISO 8601 instant.
    /// The instant is in the past, since a signature is made before its revocation is checked.
    fn revocation_query(profile_version_arn: &str) -> String {
        format!(
            "/revocations?signatureTimestamp=2023-11-14T22:13:20Z&platformId={PLATFORM}\
             &profileVersionArn={profile_version_arn}&jobArn={}&certificateHashes={}",
            job_arn(JOB_ID),
            "ab".repeat(96)
        )
    }

    /// One `GetRevocationStatus` call at the endpoint `signing_name` names, signed with
    /// `access_key_id`.
    async fn get_revocation_status(
        router: &MultiServiceRouter,
        access_key_id: &str,
        signing_name: &str,
        profile_version_arn: &str,
    ) -> (u16, Value) {
        rest(
            router,
            access_key_id,
            signing_name,
            "GET",
            &revocation_query(profile_version_arn),
            None,
        )
        .await
    }

    #[tokio::test]
    async fn a_revocation_check_is_decided_against_the_documents_in_force_on_the_session() {
        let router = build_router();
        let profile_version_arn = given_profile(&router, PROFILE).await;
        let other_version_arn = given_profile(&router, OTHER_PROFILE).await;
        let session = given_session(&router).await;
        let action = format!("{SIGNER}:GetRevocationStatus");
        // The resource the call is judged against: a profile VERSION is not a resource IAM
        // addresses, so it is the profile the version belongs to — the version ARN with its
        // trailing segment dropped.
        let resource = profile_arn(PROFILE);
        assert_eq!(
            profile_version_arn
                .rsplit_once('/')
                .map(|(profile, _version)| profile.to_string()),
            Some(resource.clone()),
            "setup: the version ARN must be the profile's ARN with a version appended, got \
             {profile_version_arn:?}"
        );

        // The positive control: the account's own credential is bounded by no IAM document, so the
        // call is served and reports the list it computes.
        let (status, body) =
            get_revocation_status(&router, AMBIENT_KEY, SIGNER, &profile_version_arn).await;
        assert_eq!(
            status, 200,
            "case \"the account's own credential\": expected 200, got {status} {body}"
        );
        assert!(
            body.get("revokedEntities")
                .and_then(Value::as_array)
                .is_some(),
            "case \"the account's own credential\": expected a revokedEntities list, got {body}"
        );

        // The rows differ in what the document in force says about this action on this resource: a
        // grant covering every action, a grant naming exactly this action and this profile, a
        // grant of another action, a grant scoped to another profile, a broad grant an explicit
        // `Deny` on every resource overrides, and one an explicit `Deny` on exactly this profile
        // overrides. `None` is the row that must still be served — the regression guard that the
        // gate keys off the caller's policy and does not refuse the operation outright.
        let rows: Vec<(&str, Value, Option<String>)> = vec![
            (
                "every action of this service on every resource",
                allow(json!(format!("{SIGNER}:*")), json!("*")),
                None,
            ),
            (
                "this action on exactly this profile",
                allow(json!(action.clone()), json!(resource.clone())),
                None,
            ),
            (
                "another action of this service only",
                allow(json!(format!("{SIGNER}:GetSigningProfile")), json!("*")),
                Some(no_policy_allows(&action)),
            ),
            (
                "every action of this service on another profile",
                allow(
                    json!(format!("{SIGNER}:*")),
                    json!(profile_arn(OTHER_PROFILE)),
                ),
                Some(no_policy_allows(&action)),
            ),
            (
                "a broad grant an explicit deny on every resource overrides",
                allow_all_but(&action, json!("*")),
                Some(EXPLICIT_DENY.to_string()),
            ),
            (
                "a broad grant an explicit deny on this profile overrides",
                allow_all_but(&action, json!(resource.clone())),
                Some(EXPLICIT_DENY.to_string()),
            ),
            (
                "a grant of every action, once more",
                allow(json!(format!("{SIGNER}:*")), json!("*")),
                None,
            ),
        ];

        for (case, document, refusal) in rows {
            given_role_policy(&router, &document).await;
            let (status, body) =
                get_revocation_status(&router, &session.access_key_id, SIGNER, &profile_version_arn)
                    .await;
            match refusal {
                None => {
                    assert_eq!(
                        status, 200,
                        "case {case:?}: a call a matching Allow covers expected 200, got {status} \
                         {body}"
                    );
                    assert!(
                        body.get("revokedEntities")
                            .and_then(Value::as_array)
                            .is_some(),
                        "case {case:?}: a served call must report a revokedEntities list, got {body}"
                    );
                }
                Some(reason) => {
                    assert_eq!(
                        (status, error_code(&body).as_str()),
                        (403, ACCESS_DENIED),
                        "case {case:?}: a call no document allows must be refused with the modelled \
                         403, got {status} {body}"
                    );
                    assert_eq!(
                        error_message(&body),
                        not_authorized(&session.arn, &action, &resource, &reason),
                        "case {case:?}: the refusal must name the principal STS minted, the action \
                         asked for, the profile addressed and the rule that refused, got {body}"
                    );
                }
            }
        }

        // A grant scoped to the OTHER profile still serves the other profile's own check, so the
        // decision is about the resource the request addressed and not about the operation.
        given_role_policy(
            &router,
            &allow(
                json!(format!("{SIGNER}:*")),
                json!(profile_arn(OTHER_PROFILE)),
            ),
        )
        .await;
        let (status, body) =
            get_revocation_status(&router, &session.access_key_id, SIGNER, &other_version_arn).await;
        assert_eq!(
            status, 200,
            "case \"the profile the grant is scoped to\": expected 200, got {status} {body}"
        );

        // The resource judged is the one the REQUEST addressed, with every field of the ARN it
        // carried — the account included. A version ARN of another account names that account's
        // profile, so a `Deny` scoped to it refuses the call naming it, while the same broad grant
        // still serves a check of this account's own profile.
        let foreign_profile = "arn:aws:signer:us-west-2:111122223333:/signing-profiles/n";
        let foreign_version = format!("{foreign_profile}/aaaaaaaaaa");
        given_role_policy(&router, &allow_all_but(&action, json!(foreign_profile))).await;
        let (status, body) =
            get_revocation_status(&router, &session.access_key_id, SIGNER, &foreign_version).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (403, ACCESS_DENIED),
            "case \"another account's profile version\": expected the modelled 403, got {status} \
             {body}"
        );
        assert_eq!(
            error_message(&body),
            not_authorized(&session.arn, &action, foreign_profile, EXPLICIT_DENY),
            "case \"another account's profile version\": the refusal must name the profile ARN the \
             request addressed, account and all, got {body}"
        );
        let (status, body) =
            get_revocation_status(&router, &session.access_key_id, SIGNER, &profile_version_arn)
                .await;
        assert_eq!(
            status, 200,
            "case \"this account's profile under a deny scoped elsewhere\": expected 200, got \
             {status} {body}"
        );
    }

    /// One operation's call: how it is addressed, and the resource it is judged against.
    struct Call {
        operation: &'static str,
        method: &'static str,
        path: String,
        body: Option<Value>,
        /// The ARN the refusal must name, or the empty string for an action that addresses no
        /// resource of this service.
        resource: String,
    }

    /// Every operation of AWS Signer whose model declares `AccessDeniedException`
    /// (`smithy_query(query="digest",
    /// model_path="services/service-com-amazonaws-signer-wallabyservice/smithy-model/com-amazonaws-signer-wallabyservice.json")`),
    /// with the resource each one addresses. The three tagging operations model no such error and
    /// are not here.
    fn every_decided_call(profile_version_arn: &str) -> Vec<Call> {
        let profile = profile_arn(PROFILE);
        let job = job_arn(JOB_ID);
        vec![
            Call {
                operation: "AddProfilePermission",
                method: "POST",
                path: format!("/signing-profiles/{PROFILE}/permissions"),
                body: Some(json!({
                    "action": "signer:StartSigningJob",
                    "principal": format!("arn:aws:iam::{}:root", ::engine::emulator_account_id()),
                    "statementId": "grant-1",
                })),
                resource: profile.clone(),
            },
            Call {
                operation: "CancelSigningProfile",
                method: "DELETE",
                path: format!("/signing-profiles/{PROFILE}"),
                body: None,
                resource: profile.clone(),
            },
            Call {
                operation: "DescribeSigningJob",
                method: "GET",
                path: format!("/signing-jobs/{JOB_ID}"),
                body: None,
                resource: job.clone(),
            },
            Call {
                operation: "GetRevocationStatus",
                method: "GET",
                path: revocation_query(profile_version_arn),
                body: None,
                resource: profile.clone(),
            },
            Call {
                operation: "GetSigningPlatform",
                method: "GET",
                path: format!("/signing-platforms/{PLATFORM}"),
                body: None,
                resource: String::new(),
            },
            Call {
                operation: "GetSigningProfile",
                method: "GET",
                path: format!("/signing-profiles/{PROFILE}"),
                body: None,
                resource: profile.clone(),
            },
            Call {
                operation: "ListProfilePermissions",
                method: "GET",
                path: format!("/signing-profiles/{PROFILE}/permissions"),
                body: None,
                resource: profile.clone(),
            },
            Call {
                operation: "ListSigningJobs",
                method: "GET",
                path: "/signing-jobs".to_string(),
                body: None,
                resource: String::new(),
            },
            Call {
                operation: "ListSigningPlatforms",
                method: "GET",
                path: "/signing-platforms".to_string(),
                body: None,
                resource: String::new(),
            },
            Call {
                operation: "ListSigningProfiles",
                method: "GET",
                path: "/signing-profiles".to_string(),
                body: None,
                resource: String::new(),
            },
            Call {
                operation: "PutSigningProfile",
                method: "PUT",
                path: format!("/signing-profiles/{PROFILE}"),
                body: Some(json!({
                    "platformId": PLATFORM,
                    "signingMaterial": { "certificateArn": CERTIFICATE_ARN },
                })),
                resource: profile.clone(),
            },
            Call {
                operation: "RemoveProfilePermission",
                method: "DELETE",
                path: format!("/signing-profiles/{PROFILE}/permissions/grant-1?revisionId=0"),
                body: None,
                resource: profile.clone(),
            },
            Call {
                operation: "RevokeSignature",
                method: "PUT",
                path: format!("/signing-jobs/{JOB_ID}/revoke"),
                body: Some(json!({ "reason": "the signing key was compromised" })),
                resource: job,
            },
            Call {
                operation: "RevokeSigningProfile",
                method: "PUT",
                path: format!("/signing-profiles/{PROFILE}/revoke"),
                body: Some(json!({
                    "profileVersion": "aaaaaaaaaa",
                    "reason": "the profile's material is no longer trusted",
                    "effectiveTime": 1_700_000_000,
                })),
                resource: profile.clone(),
            },
            Call {
                operation: "SignPayload",
                method: "POST",
                path: "/signing-jobs/with-payload".to_string(),
                body: Some(json!({
                    "profileName": PROFILE,
                    // The base64 a restJson1 blob member carries on the wire.
                    "payload": "aGVsbG8=",
                    "payloadFormat": "application/vnd.cncf.notary.payload.v1+json",
                })),
                resource: profile.clone(),
            },
            Call {
                operation: "StartSigningJob",
                method: "POST",
                path: "/signing-jobs".to_string(),
                body: Some(json!({
                    "source": { "s3": { "bucketName": "src", "key": "code.bin", "version": "1" } },
                    "destination": { "s3": { "bucketName": "dst" } },
                    "profileName": PROFILE,
                    "clientRequestToken": "token-1",
                })),
                resource: profile,
            },
        ]
    }

    #[tokio::test]
    async fn every_signer_action_is_decided_on_the_resource_the_request_addresses() {
        let router = build_router();
        let profile_version_arn = given_profile(&router, PROFILE).await;
        let session = given_session(&router).await;

        for call in every_decided_call(&profile_version_arn) {
            let case = call.operation;
            let action = format!("{SIGNER}:{case}");

            // Every action of this service is granted, and exactly this one denied: the refusal
            // has to name THIS action and the resource THIS request addresses.
            given_role_policy(&router, &allow_all_but(&action, json!("*"))).await;
            let (status, body) = signer(
                &router,
                &session.access_key_id,
                call.method,
                &call.path,
                call.body.as_ref(),
            )
            .await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (403, ACCESS_DENIED),
                "case {case:?}: an explicitly denied call must be refused with the modelled 403, \
                 got {status} {body}"
            );
            assert_eq!(
                error_message(&body),
                not_authorized(&session.arn, &action, &call.resource, EXPLICIT_DENY),
                "case {case:?}: the refusal must name the principal, the action and the resource \
                 the request addressed, got {body}"
            );

            // The same call under a grant of every action: whatever the operation then answers
            // about its own input or about the resources it names, it is no longer a 403 — so the
            // gate keys off the caller's policy rather than refusing the operation outright.
            given_role_policy(&router, &allow(json!(format!("{SIGNER}:*")), json!("*"))).await;
            let (status, body) = signer(
                &router,
                &session.access_key_id,
                call.method,
                &call.path,
                call.body.as_ref(),
            )
            .await;
            assert_ne!(
                status, 403,
                "case {case:?}: a call every action is granted for must not be refused 403, got \
                 {status} {body}"
            );

            // And with nothing granted at all, IAM's default deny refuses it naming the same
            // action and resource.
            given_role_policy(&router, &allow(json!("s3:GetObject"), json!("*"))).await;
            let (status, body) = signer(
                &router,
                &session.access_key_id,
                call.method,
                &call.path,
                call.body.as_ref(),
            )
            .await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (403, ACCESS_DENIED),
                "case {case:?}: a call no document allows must be refused with the modelled 403, \
                 got {status} {body}"
            );
            assert_eq!(
                error_message(&body),
                not_authorized(
                    &session.arn,
                    &action,
                    &call.resource,
                    &no_policy_allows(&action)
                ),
                "case {case:?}: the default-deny refusal must name the action nothing granted, got \
                 {body}"
            );
        }
    }

    #[tokio::test]
    async fn the_data_plane_endpoint_decides_the_same_call_with_the_same_documents() {
        let router = build_router();
        let profile_version_arn = given_profile(&router, PROFILE).await;
        let session = given_session(&router).await;
        let action = format!("{SIGNER}:GetRevocationStatus");
        let resource = profile_arn(PROFILE);

        // Signer's data plane publishes its own endpoint behind the same `signer` action
        // namespace, and the router resolves a request's service from its credential scope — so a
        // request whose scope names that endpoint is served by it, carrying the same session.
        let (status, body) =
            get_revocation_status(&router, AMBIENT_KEY, DATA_SIGNER, &profile_version_arn).await;
        assert_eq!(
            status, 200,
            "case \"the account's own credential\": expected 200 from the data plane, got {status} \
             {body}"
        );

        given_role_policy(&router, &allow_all_but(&action, json!("*"))).await;
        let (status, body) = get_revocation_status(
            &router,
            &session.access_key_id,
            DATA_SIGNER,
            &profile_version_arn,
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (403, ACCESS_DENIED),
            "case \"an explicit deny\": the data plane must refuse with the modelled 403, got \
             {status} {body}"
        );
        assert_eq!(
            error_message(&body),
            not_authorized(&session.arn, &action, &resource, EXPLICIT_DENY),
            "case \"an explicit deny\": the data plane must word the refusal as the control plane \
             does, got {body}"
        );

        given_role_policy(&router, &allow(json!(format!("{SIGNER}:*")), json!("*"))).await;
        let (status, body) = get_revocation_status(
            &router,
            &session.access_key_id,
            DATA_SIGNER,
            &profile_version_arn,
        )
        .await;
        assert_eq!(
            status, 200,
            "case \"a grant of every action\": expected 200 from the data plane, got {status} {body}"
        );
    }
}
