// SPDX-License-Identifier: CC0-1.0

//! What `GetRevocationStatus` reports, end to end over HTTP.
//!
//! Every case goes through the router, so it exercises routing, query-string
//! deserialization, the handler, the records the control plane persisted and
//! serialization — the path a client takes. The rules under test:
//!
//! * the answer lists, of the entities the request names, exactly those this
//!   endpoint holds a revocation for that leaves a signature made at the
//!   request's `signatureTimestamp` untrusted — each reported by the identifier
//!   the REQUEST carried for it, in the order the input names them — and the
//!   list is present and empty when none of them is revoked;
//! * a signing profile's revocation takes effect at the `effectiveTime` the
//!   revoking call named: a signature made at or after that instant is revoked,
//!   one made before it is not, and the revocation covers every version the
//!   profile has had;
//! * a signing job's signature, once `RevokeSignature` has revoked it, is
//!   untrusted whenever it was made — its record names no effective instant;
//! * a certificate hash naming no certificate a revoked profile version signs
//!   with is not reported: the certificates these rows ask about identify no
//!   certificate the account holds material for (what IS reported when one does
//!   is the data plane crate's own case);
//! * an entity this endpoint holds no record for — another region's resource,
//!   another account's ARN, an id nothing was created under, a profile version
//!   the profile does not hold — is not revoked, while a value that is not a
//!   well-formed ARN of the resource its own member names, or a `platformId`
//!   outside the published catalog, is the modelled 400;
//! * asking changes nothing: a second call answers the same list, and the
//!   profile and job the question named read back unchanged;
//! * a request that leaves a required query parameter out is the modelled 400
//!   naming that member, not a 501.
//!
//! The cases are tables: a row per input class the rules generalise over (which
//! entity is revoked, how many of them, where the signature's timestamp falls
//! relative to the effective instant — including on it and one millisecond
//! either side, how many certificate hashes the request carries, which region
//! answers, and how a value misses).

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_signer_wallabyservice::state::{
    SigningWorkflow, SIGNING_PLATFORM_CATALOG,
};
use service_com_amazonaws_signer_wallabyservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these requests are signed for unless a case names another one.
const REGION: &str = "us-west-2";

/// Another region's endpoint, for the cases about which region holds a resource.
const OTHER_REGION: &str = "eu-west-1";

/// The status a revoking call answers with: its modelled output is
/// `smithy.api#Unit`, so the reply has nothing to report and is `204 No Content`.
const NO_CONTENT_STATUS: u16 = 204;

/// The access key id every request below is signed with.
const ACCESS_KEY_ID: &str = "AKIDEXAMPLE";

/// The account id every generated emulator presents (`EMULATOR_ACCOUNT_ID`),
/// spelled out here rather than imported so a wrong account in the handlers
/// fails.
const ACCOUNT_ID: &str = "000000000000";

/// An account id that is not [`ACCOUNT_ID`], for the ARN that names another
/// account's resource.
const OTHER_ACCOUNT_ID: &str = "210987654321";

/// An ACM certificate ARN for `signingMaterial`, so a profile can be created on
/// every published platform, including the ones that require it.
const CERTIFICATE_ARN: &str = "arn:aws:acm:us-west-2:000000000000:certificate/abc";

/// The epoch second every table hangs its offsets off.
const BASE_EPOCH_SECS: i64 = 1_700_000_000;

/// A SigV4 credential scope naming this service for `region`. It is what routes a
/// request to signer, and its region is the one whose resources are addressed.
fn signed_for(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={ACCESS_KEY_ID}/20260101/{region}/signer/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

/// One emulator: a router carrying only this service, over one shared engine.
///
/// `GET /revocations` is claimed by this service's own `can_handle` (it is signed
/// for the `signer` signing name, which this service serves whole), so every case
/// below reaches the handler the way a client does — through the same `dispatch`
/// the production front door uses.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the body as JSON.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error shape (`__type`), or the empty string on a success.
    fn shape(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }

    /// Whether the body carries a `code` member at all — the question a refusal of this read
    /// is held to, which a present-but-empty member must not satisfy.
    fn carries_a_code(&self) -> bool {
        self.body.get("code").is_some()
    }

    /// The modelled `message` member, or the empty string when there is none.
    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }

    fn str_member(&self, member: &str) -> String {
        self.body[member].as_str().unwrap_or_default().to_string()
    }
}

async fn call(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("signer.{region}.amazonaws.com"))
        .header("authorization", signed_for(region));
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
    Answer { status, body }
}

/// `BASE_EPOCH_SECS` shifted by `millis`, which may be negative.
fn at_offset_millis(millis: i64) -> DateTime {
    let total_millis = BASE_EPOCH_SECS * 1_000 + millis;
    let subsec_millis =
        u32::try_from(total_millis.rem_euclid(1_000)).expect("a millisecond of a second fits");
    DateTime::from_secs_and_nanos(total_millis.div_euclid(1_000), subsec_millis * 1_000_000)
}

/// A `signatureTimestamp` query value: the ISO 8601 (`date-time`) rendering a
/// `@httpQuery`-bound timestamp carries by default.
fn timestamp_param(at: DateTime) -> String {
    at.fmt(Format::DateTime)
        .expect("an epoch-based instant renders as date-time")
}

/// A certificate hash as `GetRevocationStatusRequest$certificateHashes`
/// documents it (`smithy_query(query="doc",shape="GetRevocationStatusRequest",
/// member="certificateHashes")`): the hex SHA-384 of a subject certificate's TBS
/// bytes followed by the hex SHA-384 of its parent CA's.
///
/// The digests are taken over the row's own labels rather than over certificate
/// bytes, so the value is a well-formed identifier of NO certificate the account
/// holds — which is what the rows here ask about.
fn certificate_hash(child: &str, parent: &str) -> String {
    use sha2::Digest;
    format!(
        "{}{}",
        hex::encode(sha2::Sha384::digest(child.as_bytes())),
        hex::encode(sha2::Sha384::digest(parent.as_bytes()))
    )
}

/// The signing-job ARN of `job_id` in `region`, held by `account`.
///
/// Signer names a signing job by `jobId` everywhere else, so the ARN form is
/// written out here — `arn:aws:signer:<region>:<account>:/signing-jobs/<jobId>`,
/// the resource form its profile ARNs carry — rather than read back off a
/// response.
fn job_arn_for(region: &str, account: &str, job_id: &str) -> String {
    format!("arn:aws:signer:{region}:{account}:/signing-jobs/{job_id}")
}

async fn put_profile(
    router: &MultiServiceRouter,
    region: &str,
    name: &str,
    platform_id: &str,
) -> Answer {
    call(
        router,
        region,
        "PUT",
        &format!("/signing-profiles/{name}"),
        Some(json!({
            "platformId": platform_id,
            "signingMaterial": { "certificateArn": CERTIFICATE_ARN },
        })),
    )
    .await
}

async fn start_job(router: &MultiServiceRouter, region: &str, profile_name: &str) -> Answer {
    call(
        router,
        region,
        "POST",
        "/signing-jobs",
        Some(json!({
            "source": { "s3": { "bucketName": "src", "key": "code.bin", "version": "1" } },
            "destination": { "s3": { "bucketName": "dst" } },
            "profileName": profile_name,
            "clientRequestToken": format!("tok-{region}-{profile_name}"),
        })),
    )
    .await
}

async fn describe_job(router: &MultiServiceRouter, region: &str, job_id: &str) -> Answer {
    call(router, region, "GET", &format!("/signing-jobs/{job_id}"), None).await
}

async fn get_profile(router: &MultiServiceRouter, region: &str, name: &str) -> Answer {
    call(
        router,
        region,
        "GET",
        &format!("/signing-profiles/{name}"),
        None,
    )
    .await
}

async fn revoke_signature(router: &MultiServiceRouter, region: &str, job_id: &str) -> Answer {
    call(
        router,
        region,
        "PUT",
        &format!("/signing-jobs/{job_id}/revoke"),
        Some(json!({ "reason": "the signing key was compromised" })),
    )
    .await
}

async fn revoke_profile(
    router: &MultiServiceRouter,
    region: &str,
    name: &str,
    version: &str,
    effective_epoch_secs: i64,
) -> Answer {
    call(
        router,
        region,
        "PUT",
        &format!("/signing-profiles/{name}/revoke"),
        Some(json!({
            "profileVersion": version,
            "reason": "the profile's material is no longer trusted",
            "effectiveTime": effective_epoch_secs,
        })),
    )
    .await
}

/// One `GetRevocationStatus` request, as the query string the model binds.
async fn get_revocation_status(
    router: &MultiServiceRouter,
    region: &str,
    signature_timestamp: DateTime,
    platform_id: &str,
    profile_version_arn: &str,
    job_arn: &str,
    certificate_hashes: &[String],
) -> Answer {
    // Values go onto the query string as written: a query carries `:` and `/`
    // unescaped, which is how an SDK sends an ARN and an ISO 8601 instant.
    let mut params = vec![
        (
            "signatureTimestamp",
            timestamp_param(signature_timestamp),
        ),
        ("platformId", platform_id.to_string()),
        ("profileVersionArn", profile_version_arn.to_string()),
        ("jobArn", job_arn.to_string()),
    ];
    for hash in certificate_hashes {
        params.push(("certificateHashes", hash.clone()));
    }
    get_revocations(router, region, &params).await
}

/// `GET /revocations` with exactly the query parameters given, so a case can leave
/// one out.
async fn get_revocations(
    router: &MultiServiceRouter,
    region: &str,
    params: &[(&str, String)],
) -> Answer {
    let query = params
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("&");
    let uri = if query.is_empty() {
        "/revocations".to_string()
    } else {
        format!("/revocations?{query}")
    };
    call(router, region, "GET", &uri, None).await
}

/// The `revokedEntities` of a 200 answer.
fn revoked_entities(answer: &Answer, case: &str) -> Vec<String> {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected HTTP 200, got {} {:?}",
        answer.status, answer.body
    );
    let list = answer.body["revokedEntities"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a revokedEntities list, got {:?}",
                answer.body
            )
        });
    list.iter()
        .map(|entry| {
            entry
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected every revoked entity to be a string, got {:?}",
                        answer.body
                    )
                })
                .to_string()
        })
        .collect()
}

/// The published platforms a SIGNING JOB can be started from whose signatures can
/// then be revoked: the catalog entries that sign through the code-signing-job
/// workflow (`StartSigningJob`, as opposed to the container-image workflow's
/// `SignPayload`) and publish `revocationSupported`.
///
/// Read off [`SIGNING_PLATFORM_CATALOG`] rather than written out, so a catalog
/// change carries the seeds with it instead of leaving a row seeding a job on a
/// platform that signs no job.
fn job_signing_platforms() -> Vec<&'static str> {
    SIGNING_PLATFORM_CATALOG
        .iter()
        .filter(|entry| {
            entry.workflow == SigningWorkflow::CodeSigningJob && entry.revocation_supported
        })
        .map(|entry| entry.platform_id)
        .collect()
}

/// The `index`th platform of [`job_signing_platforms`], cycling, so the tables
/// span as many of them as the catalog publishes.
fn job_signing_platform(index: usize) -> &'static str {
    let platforms = job_signing_platforms();
    assert!(
        !platforms.is_empty(),
        "the published catalog must carry a code-signing-job platform whose signatures can be \
         revoked"
    );
    platforms[index % platforms.len()]
}

/// One seeded signing profile and the job started from it.
struct Seeded {
    profile_name: String,
    platform_id: String,
    profile_version: String,
    profile_version_arn: String,
    job_id: String,
    job_arn: String,
}

/// Seed a profile on `platform_id` in `region` and a signing job started from
/// it, reading the version and the ARNs back off the service's own answers.
async fn seed(
    router: &MultiServiceRouter,
    region: &str,
    profile_name: &str,
    platform_id: &str,
) -> Seeded {
    let put = put_profile(router, region, profile_name, platform_id).await;
    assert_eq!(
        put.status, 200,
        "seeding profile {profile_name} on {platform_id}: got {} {:?}",
        put.status, put.body
    );
    let started = start_job(router, region, profile_name).await;
    assert_eq!(
        started.status, 200,
        "seeding a job from {profile_name}: got {} {:?}",
        started.status, started.body
    );
    let job_id = started.str_member("jobId");
    assert!(
        !job_id.is_empty(),
        "seeding a job from {profile_name}: expected a jobId, got {:?}",
        started.body
    );
    Seeded {
        profile_name: profile_name.to_string(),
        platform_id: platform_id.to_string(),
        profile_version: put.str_member("profileVersion"),
        profile_version_arn: put.str_member("profileVersionArn"),
        job_arn: job_arn_for(region, ACCOUNT_ID, &job_id),
        job_id,
    }
}

/// The certificate-hash lists the tables carry: one hash, several, and a batch of
/// entries that differ in length inside the band an entry falls in, so a rule
/// that reported hashes would show up whatever the request carries.
fn hash_lists() -> Vec<(&'static str, Vec<String>)> {
    vec![
        ("one hash", vec![certificate_hash("child", "root")]),
        (
            "three hashes",
            vec![
                certificate_hash("child", "root"),
                certificate_hash("intermediate", "root"),
                certificate_hash("other", "other-root"),
            ],
        ),
        (
            "hashes of differing length",
            vec![
                certificate_hash("child", "root"),
                "a1b2c3".repeat(22),
                "0".repeat(256),
            ],
        ),
    ]
}

/// Which of the entities a request names are reported revoked: exactly the ones
/// the control plane holds a revocation for, by the identifier the request
/// carried, in input order — and never a certificate hash.
#[tokio::test]
async fn only_the_entities_this_endpoint_revoked_are_reported() {
    let router = emulator();

    let clean = seed(&router, REGION, "Clean_Profile", job_signing_platform(0)).await;
    let job_revoked = seed(
        &router,
        REGION,
        "Job_Revoked_Profile",
        job_signing_platform(1),
    )
    .await;
    let profile_revoked = seed(
        &router,
        REGION,
        "Profile_Revoked_Profile",
        job_signing_platform(2),
    )
    .await;
    let both_revoked = seed(
        &router,
        REGION,
        "Both_Revoked_Profile",
        job_signing_platform(3),
    )
    .await;

    for seeded in [&job_revoked, &both_revoked] {
        let revoked = revoke_signature(&router, REGION, &seeded.job_id).await;
        assert_eq!(
            revoked.status, NO_CONTENT_STATUS,
            "revoking the signature of {}: got {} {:?}",
            seeded.profile_name, revoked.status, revoked.body
        );
    }
    for seeded in [&profile_revoked, &both_revoked] {
        let revoked = revoke_profile(
            &router,
            REGION,
            &seeded.profile_name,
            &seeded.profile_version,
            BASE_EPOCH_SECS,
        )
        .await;
        assert_eq!(
            revoked.status, 204,
            "revoking profile {}: got {} {:?}",
            seeded.profile_name, revoked.status, revoked.body
        );
    }

    // (case, the profile version the request names, the job it names, what is
    // expected back). The profile and the job are named INDEPENDENTLY, so a row
    // can ask about a revoked job under an unrevoked profile version and the
    // other way round.
    let rows: Vec<(&str, &Seeded, &Seeded, Vec<&String>)> = vec![
        ("nothing revoked", &clean, &clean, vec![]),
        (
            "the job's signature revoked",
            &clean,
            &job_revoked,
            vec![&job_revoked.job_arn],
        ),
        (
            "the profile version revoked",
            &profile_revoked,
            &clean,
            vec![&profile_revoked.profile_version_arn],
        ),
        (
            "both revoked, reported in input order",
            &both_revoked,
            &both_revoked,
            vec![&both_revoked.profile_version_arn, &both_revoked.job_arn],
        ),
        (
            "a revoked profile version with an unrevoked job",
            &profile_revoked,
            &clean,
            vec![&profile_revoked.profile_version_arn],
        ),
        (
            "a revoked job with an unrevoked profile version",
            &clean,
            &both_revoked,
            vec![&both_revoked.job_arn],
        ),
    ];

    for (case, profile, job, expected) in rows {
        for (hashes_case, hashes) in hash_lists() {
            let case = format!("{case}, {hashes_case}");
            let answer = get_revocation_status(
                &router,
                REGION,
                at_offset_millis(0),
                &job.platform_id,
                &profile.profile_version_arn,
                &job.job_arn,
                &hashes,
            )
            .await;
            let reported = revoked_entities(&answer, &case);
            let expected: Vec<String> = expected.iter().map(|arn| (*arn).clone()).collect();
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
            for hash in &hashes {
                assert!(
                    !reported.contains(hash),
                    "case {case:?}: these hashes identify no certificate the account holds \
                     material for, yet {hash:?} was reported in {reported:?}"
                );
            }
        }
    }
}

/// A profile's revocation takes effect at the `effectiveTime` the revoking call
/// named: a signature made at or after that instant is revoked, one made before
/// it is not — and a signature's own revocation names no such instant, so a
/// revoked job is revoked at every timestamp.
#[tokio::test]
async fn a_profile_revocation_applies_from_its_effective_instant() {
    let router = emulator();
    let seeded = seed(
        &router,
        REGION,
        "Effective_Time_Profile",
        job_signing_platform(0),
    )
    .await;

    let revoked = revoke_profile(
        &router,
        REGION,
        &seeded.profile_name,
        &seeded.profile_version,
        BASE_EPOCH_SECS,
    )
    .await;
    assert_eq!(
        revoked.status, 204,
        "revoking the profile: got {} {:?}",
        revoked.status, revoked.body
    );

    // (case, the signature's offset from the effective instant in milliseconds,
    // whether the profile version is revoked for it).
    let rows: Vec<(&str, i64, bool)> = vec![
        ("a day before the effective instant", -86_400_000, false),
        ("a second before it", -1_000, false),
        ("a millisecond before it", -1, false),
        ("exactly on it", 0, true),
        ("a millisecond after it", 1, true),
        ("a second after it", 1_000, true),
        ("a day after it", 86_400_000, true),
    ];

    let hashes = vec![certificate_hash("child", "root")];
    for (case, offset_millis, expected_revoked) in rows {
        let answer = get_revocation_status(
            &router,
            REGION,
            at_offset_millis(offset_millis),
            &seeded.platform_id,
            &seeded.profile_version_arn,
            &seeded.job_arn,
            &hashes,
        )
        .await;
        let reported = revoked_entities(&answer, case);
        let expected: Vec<String> = if expected_revoked {
            vec![seeded.profile_version_arn.clone()]
        } else {
            vec![]
        };
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?}, got {reported:?}"
        );
    }

    // The job's signature, once revoked, is revoked at every one of those
    // timestamps: its record names when trust ended, not from when.
    let revoked = revoke_signature(&router, REGION, &seeded.job_id).await;
    assert_eq!(
        revoked.status, NO_CONTENT_STATUS,
        "revoking the signature: got {} {:?}",
        revoked.status, revoked.body
    );
    for offset_millis in [-86_400_000, -1, 0, 1, 86_400_000] {
        let case = format!("a revoked signature at offset {offset_millis}ms");
        let answer = get_revocation_status(
            &router,
            REGION,
            at_offset_millis(offset_millis),
            &seeded.platform_id,
            &seeded.profile_version_arn,
            &seeded.job_arn,
            &hashes,
        )
        .await;
        let reported = revoked_entities(&answer, &case);
        assert!(
            reported.contains(&seeded.job_arn),
            "case {case:?}: expected the revoked signature's job ARN in {reported:?}"
        );
    }
}

/// A profile's revocation covers the version it holds, and no version it does
/// not — and the records the answer is read from are the ones the profile and the
/// job report.
#[tokio::test]
async fn every_version_of_a_revoked_profile_is_revoked() {
    let router = emulator();
    let platform_id = job_signing_platform(0);
    let seeded = seed(&router, REGION, "Versioned_Profile", platform_id).await;

    let revoked = revoke_profile(
        &router,
        REGION,
        &seeded.profile_name,
        &seeded.profile_version,
        BASE_EPOCH_SECS,
    )
    .await;
    assert_eq!(
        revoked.status, 204,
        "revoking the profile: got {} {:?}",
        revoked.status, revoked.body
    );

    // The profile reports the revocation that the answers below are read from.
    let profile = get_profile(&router, REGION, &seeded.profile_name).await;
    assert_eq!(
        profile.str_member("status"),
        "Revoked",
        "expected the revoked profile to report Revoked, got {:?}",
        profile.body["status"]
    );
    assert!(
        !profile.body["revocationRecord"].is_null(),
        "expected a revocationRecord on the revoked profile, got {:?}",
        profile.body
    );

    // (case, the profile version ARN the request names, whether it is revoked)
    let unheld_version_arn = format!(
        "arn:aws:signer:{REGION}:{ACCOUNT_ID}:/signing-profiles/{}/ZZZZZZZZZZ",
        seeded.profile_name
    );
    let rows: Vec<(&str, &str, bool)> = vec![
        (
            "the version the revoke named",
            &seeded.profile_version_arn,
            true,
        ),
        (
            "a version the profile does not hold",
            &unheld_version_arn,
            false,
        ),
    ];

    let hashes = vec![certificate_hash("child", "root")];
    for (case, profile_version_arn, expected_revoked) in rows {
        let answer = get_revocation_status(
            &router,
            REGION,
            at_offset_millis(0),
            platform_id,
            profile_version_arn,
            &seeded.job_arn,
            &hashes,
        )
        .await;
        let reported = revoked_entities(&answer, case);
        let expected: Vec<String> = if expected_revoked {
            vec![profile_version_arn.to_string()]
        } else {
            vec![]
        };
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?}, got {reported:?}"
        );
    }
}

/// An entity this endpoint holds no record for is not revoked — and asking is
/// answered, not refused.
#[tokio::test]
async fn entities_this_endpoint_holds_no_record_for_are_not_revoked() {
    let router = emulator();
    let here = seed(&router, REGION, "Local_Profile", job_signing_platform(0)).await;
    let revoked = revoke_signature(&router, REGION, &here.job_id).await;
    assert_eq!(
        revoked.status, NO_CONTENT_STATUS,
        "revoking the signature: {:?}",
        revoked.body
    );
    let revoked = revoke_profile(
        &router,
        REGION,
        &here.profile_name,
        &here.profile_version,
        BASE_EPOCH_SECS,
    )
    .await;
    assert_eq!(revoked.status, 204, "revoking the profile: {:?}", revoked.body);

    // Another region's endpoint holds a profile of the same name, revoked by
    // nobody, and a job of its own.
    let elsewhere = seed(
        &router,
        OTHER_REGION,
        "Local_Profile",
        job_signing_platform(0),
    )
    .await;

    // (case, the region whose endpoint answers, the profile version ARN, the job ARN)
    let other_account_profile_arn = format!(
        "arn:aws:signer:{REGION}:{OTHER_ACCOUNT_ID}:/signing-profiles/{}/{}",
        here.profile_name, here.profile_version
    );
    let unknown_profile_arn = format!(
        "arn:aws:signer:{REGION}:{ACCOUNT_ID}:/signing-profiles/No_Such_Profile/{}",
        here.profile_version
    );
    let unknown_job_arn = job_arn_for(REGION, ACCOUNT_ID, "00000000-0000-0000-0000-000000000000");
    let other_account_job_arn = job_arn_for(REGION, OTHER_ACCOUNT_ID, &here.job_id);
    // The ARN format leaves the REGION field omissible, so an ARN that carries the
    // separator and nothing between it is well formed — and names a resource of no
    // region, which is a resource no region's endpoint holds.
    let regionless_profile_arn = format!(
        "arn:aws:signer::{ACCOUNT_ID}:/signing-profiles/{}/{}",
        here.profile_name, here.profile_version
    );
    let regionless_job_arn = format!("arn:aws:signer::{ACCOUNT_ID}:/signing-jobs/{}", here.job_id);
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "ARNs whose region field is empty",
            REGION,
            &regionless_profile_arn,
            &regionless_job_arn,
        ),
        (
            "a profile name nothing was created under",
            REGION,
            &unknown_profile_arn,
            &unknown_job_arn,
        ),
        (
            "ARNs naming another account's resources",
            REGION,
            &other_account_profile_arn,
            &other_account_job_arn,
        ),
        (
            "ARNs naming another region's resources",
            REGION,
            &elsewhere.profile_version_arn,
            &elsewhere.job_arn,
        ),
        (
            "another region's endpoint answering about this region's resources",
            OTHER_REGION,
            &here.profile_version_arn,
            &here.job_arn,
        ),
    ];

    let hashes = vec![certificate_hash("child", "root")];
    for (case, region, profile_version_arn, job_arn) in rows {
        let answer = get_revocation_status(
            &router,
            region,
            at_offset_millis(0),
            &here.platform_id,
            profile_version_arn,
            job_arn,
            &hashes,
        )
        .await;
        let reported = revoked_entities(&answer, case);
        assert!(
            reported.is_empty(),
            "case {case:?}: expected nothing revoked, got {reported:?}"
        );
    }
}

/// A value that is not a well-formed ARN of the resource ITS MEMBER names, and a
/// `platformId` outside the published catalog, are the modelled 400 — naming the
/// value that was refused.
#[tokio::test]
async fn values_naming_no_signer_resource_are_refused() {
    let router = emulator();
    let seeded = seed(&router, REGION, "Refusal_Profile", job_signing_platform(0)).await;
    let hashes = vec![certificate_hash("child", "root")];

    // (case, platformId, profileVersionArn, jobArn, the value the refusal names).
    // Every value here satisfies `Arn`'s modelled @length(20, 2048), so each one
    // reaches the handler.
    let other_service_arn = format!("arn:aws:lambda:{REGION}:{ACCOUNT_ID}:function:not-signer");
    let accountless_profile_arn = format!(
        "arn:aws:signer:{REGION}::/signing-profiles/{}/{}",
        seeded.profile_name, seeded.profile_version
    );
    let partitionless_job_arn = format!(
        "arn::signer:{REGION}:{ACCOUNT_ID}:/signing-jobs/{}",
        seeded.job_id
    );
    let not_an_arn = "x".repeat(32);
    // A Signer ARN whose resource portion names no resource of this service at
    // all, and ARNs of the WRONG KIND for the member that carries them: a
    // `profileVersionArn` is the ARN of a signing profile VERSION and a `jobArn`
    // the ARN of a signing job, so neither admits the other's form.
    let shapeless_signer_arn =
        format!("arn:aws:signer:{REGION}:{ACCOUNT_ID}:not-a-real-arn-shape");
    let profile_arn_without_version = format!(
        "arn:aws:signer:{REGION}:{ACCOUNT_ID}:/signing-profiles/{}",
        seeded.profile_name
    );
    let empty_version_arn = format!(
        "arn:aws:signer:{REGION}:{ACCOUNT_ID}:/signing-profiles/{}/",
        seeded.profile_name
    );
    let rows: Vec<(&str, &str, &str, &str, &str)> = vec![
        (
            "a profileVersionArn of another service",
            &seeded.platform_id,
            &other_service_arn,
            &seeded.job_arn,
            &other_service_arn,
        ),
        (
            "a profileVersionArn carrying no account",
            &seeded.platform_id,
            &accountless_profile_arn,
            &seeded.job_arn,
            &accountless_profile_arn,
        ),
        (
            "a jobArn that is not an ARN at all",
            &seeded.platform_id,
            &seeded.profile_version_arn,
            &not_an_arn,
            &not_an_arn,
        ),
        (
            "a jobArn carrying no partition",
            &seeded.platform_id,
            &seeded.profile_version_arn,
            &partitionless_job_arn,
            &partitionless_job_arn,
        ),
        (
            "a platformId outside the published catalog",
            "NoSuchPlatform-SHA256-ECDSA",
            &seeded.profile_version_arn,
            &seeded.job_arn,
            "NoSuchPlatform-SHA256-ECDSA",
        ),
        (
            "a profileVersionArn whose resource names nothing of this service",
            &seeded.platform_id,
            &shapeless_signer_arn,
            &seeded.job_arn,
            &shapeless_signer_arn,
        ),
        (
            "a jobArn whose resource names nothing of this service",
            &seeded.platform_id,
            &seeded.profile_version_arn,
            &shapeless_signer_arn,
            &shapeless_signer_arn,
        ),
        (
            "a profileVersionArn carrying no version",
            &seeded.platform_id,
            &profile_arn_without_version,
            &seeded.job_arn,
            &profile_arn_without_version,
        ),
        (
            "a profileVersionArn whose version segment is empty",
            &seeded.platform_id,
            &empty_version_arn,
            &seeded.job_arn,
            &empty_version_arn,
        ),
        (
            "a jobArn carrying a signing profile's ARN",
            &seeded.platform_id,
            &seeded.profile_version_arn,
            &seeded.profile_version_arn,
            &seeded.profile_version_arn,
        ),
        (
            "a profileVersionArn carrying a signing job's ARN",
            &seeded.platform_id,
            &seeded.job_arn,
            &seeded.job_arn,
            &seeded.job_arn,
        ),
    ];

    for (case, platform_id, profile_version_arn, job_arn, named) in rows {
        let answer = get_revocation_status(
            &router,
            REGION,
            at_offset_millis(0),
            platform_id,
            profile_version_arn,
            job_arn,
            &hashes,
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} {:?}",
            answer.status, answer.body
        );
        assert!(
            answer.shape().contains("ValidationException"),
            "case {case:?}: expected a ValidationException, got {:?}",
            answer.body
        );
        assert!(
            !answer.carries_a_code(),
            "case {case:?}: this read's refusals carry message alone, so the body states no \
             code member at all, got {:?}",
            answer.body
        );
        assert!(
            answer.message().contains(named),
            "case {case:?}: expected the refusal to name {named:?}, got {:?}",
            answer.body["message"]
        );
    }

    // Every PUBLISHED platform is accepted, whatever it publishes about
    // revocation support: the question is about records, not about capability.
    for entry in SIGNING_PLATFORM_CATALOG {
        let answer = get_revocation_status(
            &router,
            REGION,
            at_offset_millis(0),
            entry.platform_id,
            &seeded.profile_version_arn,
            &seeded.job_arn,
            &hashes,
        )
        .await;
        let reported = revoked_entities(&answer, entry.platform_id);
        assert!(
            reported.is_empty(),
            "case {:?}: nothing is revoked, got {reported:?}",
            entry.platform_id
        );
    }
}

/// A `GET /revocations` that leaves a required query parameter out is the modelled
/// 400 naming the member it left out — never a 501, which would say nobody
/// implemented the operation the request addressed.
///
/// One row per `@httpQuery`-bound member omitted on its own, plus the request with
/// none of them and the complete one.
#[tokio::test]
async fn a_request_missing_a_required_query_parameter_is_refused() {
    let router = emulator();
    let seeded = seed(&router, REGION, "Query_Binding_Profile", job_signing_platform(0)).await;

    let complete: Vec<(&str, String)> = vec![
        ("signatureTimestamp", timestamp_param(at_offset_millis(0))),
        ("platformId", seeded.platform_id.clone()),
        ("profileVersionArn", seeded.profile_version_arn.clone()),
        ("jobArn", seeded.job_arn.clone()),
        ("certificateHashes", certificate_hash("child", "root")),
    ];

    // The complete request is served, so each row below differs from a served
    // request only by the member it omits.
    let served = get_revocations(&router, REGION, &complete).await;
    let reported = revoked_entities(&served, "the complete request");
    assert!(
        reported.is_empty(),
        "case \"the complete request\": nothing is revoked, got {reported:?}"
    );

    for (index, (omitted, _)) in complete.iter().enumerate() {
        let params: Vec<(&str, String)> = complete
            .iter()
            .enumerate()
            .filter(|(position, _)| *position != index)
            .map(|(_, (name, value))| (*name, value.clone()))
            .collect();
        let answer = get_revocations(&router, REGION, &params).await;
        assert_eq!(
            answer.status, 400,
            "case {omitted:?} omitted: expected HTTP 400, got {} {:?}",
            answer.status, answer.body
        );
        assert!(
            answer.shape().contains("ValidationException"),
            "case {omitted:?} omitted: expected a ValidationException, got {:?}",
            answer.body
        );
        assert!(
            answer.message().contains(omitted),
            "case {omitted:?} omitted: expected the refusal to name the absent member, got {:?}",
            answer.body["message"]
        );
    }

    let none = get_revocations(&router, REGION, &[]).await;
    assert_eq!(
        none.status, 400,
        "case \"no parameters at all\": expected HTTP 400, got {} {:?}",
        none.status, none.body
    );
    assert!(
        none.shape().contains("ValidationException"),
        "case \"no parameters at all\": expected a ValidationException, got {:?}",
        none.body
    );
}

/// Asking is a report: a second call answers the same list, and the profile and
/// the job the question named read back unchanged.
#[tokio::test]
async fn asking_for_the_revocation_status_changes_nothing() {
    let router = emulator();
    let seeded = seed(&router, REGION, "Stable_Profile", job_signing_platform(0)).await;
    let revoked = revoke_signature(&router, REGION, &seeded.job_id).await;
    assert_eq!(
        revoked.status, NO_CONTENT_STATUS,
        "revoking the signature: {:?}",
        revoked.body
    );

    let hashes = vec![certificate_hash("child", "root")];
    let job_before = describe_job(&router, REGION, &seeded.job_id).await;
    let profile_before = get_profile(&router, REGION, &seeded.profile_name).await;

    let first = get_revocation_status(
        &router,
        REGION,
        at_offset_millis(0),
        &seeded.platform_id,
        &seeded.profile_version_arn,
        &seeded.job_arn,
        &hashes,
    )
    .await;
    let second = get_revocation_status(
        &router,
        REGION,
        at_offset_millis(0),
        &seeded.platform_id,
        &seeded.profile_version_arn,
        &seeded.job_arn,
        &hashes,
    )
    .await;
    assert_eq!(
        revoked_entities(&first, "first read"),
        vec![seeded.job_arn.clone()],
        "expected the revoked signature to be reported, got {:?}",
        first.body
    );
    assert_eq!(
        first.body, second.body,
        "expected two reads to answer alike, got {:?} then {:?}",
        first.body, second.body
    );

    let job_after = describe_job(&router, REGION, &seeded.job_id).await;
    let profile_after = get_profile(&router, REGION, &seeded.profile_name).await;
    assert_eq!(
        job_after.body["revocationRecord"], job_before.body["revocationRecord"],
        "expected the job's revocation record to be untouched by the read, got {:?} then {:?}",
        job_before.body["revocationRecord"], job_after.body["revocationRecord"]
    );
    assert_eq!(
        profile_after.str_member("status"),
        profile_before.str_member("status"),
        "expected the profile's status to be untouched by the read, got {:?} then {:?}",
        profile_before.body["status"],
        profile_after.body["status"]
    );
}

/// The band a `certificateHashes` entry's size falls inside, written out here
/// rather than imported so the bytes a client reads are pinned independently of
/// the service's own constants: an entry IDENTIFIES a certificate by a
/// hexadecimal digest of the subject certificate's TBS bytes, optionally followed
/// by its parent CA's, and the service states the band as the two numbers its
/// refusal carries — "between 128 and 256 bits long".
const HASH_MIN_LENGTH: usize = 128;

/// The other end of that band (see [`HASH_MIN_LENGTH`]).
const HASH_MAX_LENGTH: usize = 256;

/// How many bits one hexadecimal character states — four, a hexadecimal digit
/// naming one of sixteen values — which is what reads the band above as a count of
/// characters: an entry of 32 to 64 characters states 128 to 256 BITS, and one of
/// 128 to 256 characters states the same two numbers read as CHARACTERS. The
/// service admits an entry inside either reading and refuses one outside both.
const BITS_PER_HEX_CHARACTER: usize = 4;

/// The most entries one `certificateHashes` carries.
const HASH_COUNT_CAP: usize = 5;

/// The modelled maximum of an `Arn` member (`smithy_query(query="shape",
/// shape="Arn")`: `@length(min: 20, max: 2048)`).
const ARN_MAX_LENGTH: usize = 2048;

/// `length` hexadecimal characters: an entry of exactly that size the character
/// class admits whole.
fn hex_of_length(length: usize) -> String {
    "a".repeat(length)
}

/// The refusal one entry that identifies no certificate takes.
fn hash_refusal(entry: &str) -> String {
    format!(
        "Certificate hash {entry} must be hexadecimal and between {HASH_MIN_LENGTH} and \
         {HASH_MAX_LENGTH} bits long"
    )
}

/// The refusal a batch carrying more entries than one request may ask about
/// takes: entirely fixed text, carrying none of the request.
fn hash_count_refusal() -> String {
    format!("certificateHashes must not contain more than {HASH_COUNT_CAP} hashes")
}

/// A signing-job ARN of exactly `total` characters, padded in its id segment, so
/// a case can walk the modelled length bound with an ARN-shaped value.
fn job_arn_of_length(total: usize) -> String {
    let fixed = job_arn_for(REGION, ACCOUNT_ID, "").len();
    let arn = job_arn_for(REGION, ACCOUNT_ID, &"j".repeat(total - fixed));
    assert_eq!(arn.len(), total, "the built job ARN must be {total} bytes");
    arn
}

/// A signing-profile VERSION ARN of exactly `total` characters, padded in its
/// name segment, so a case can walk the same bound with a value whose SHAPE the
/// other `Arn` member admits.
fn profile_version_arn_of_length(total: usize) -> String {
    let version = "aaaaaaaaaa";
    let fixed =
        format!("arn:aws:signer:{REGION}:{ACCOUNT_ID}:/signing-profiles//{version}").len();
    let arn = format!(
        "arn:aws:signer:{REGION}:{ACCOUNT_ID}:/signing-profiles/{}/{version}",
        "n".repeat(total - fixed)
    );
    assert_eq!(
        arn.len(),
        total,
        "the built profile version ARN must be {total} bytes"
    );
    arn
}

/// RULE: a `certificateHashes` entry IDENTIFIES a certificate — a hexadecimal
/// digest of the subject certificate's TBS bytes, optionally followed by its
/// parent CA's — so an entry that is not hexadecimal, or whose size falls outside
/// the band the refusal states (128 to 256, inclusive, in EITHER unit those two
/// numbers can name: bits, four to a hexadecimal character, so 32 to 64
/// characters, or characters, so 128 to 256), identifies none and the read is
/// refused for THAT entry; and one request asks about at most five entries.
///
/// The rows differ along what the rule generalises over: the LENGTH of the entry
/// (each bound of each reading of the band, one character inside it and one past
/// it, and a length between the two readings), WHICH character class puts the
/// value outside the band, WHERE in a batch the offending entry sits, and HOW
/// MANY entries the batch carries — the cap, one past it, and far past it.
#[tokio::test]
async fn a_certificate_hash_that_identifies_no_certificate_is_refused() {
    let router = emulator();
    let seeded = seed(&router, REGION, "Hash_Band_Profile", job_signing_platform(0)).await;
    let well_formed = certificate_hash("child", "root");
    // The band read as bits: four of them to a hexadecimal character.
    let bit_floor = HASH_MIN_LENGTH / BITS_PER_HEX_CHARACTER;
    let bit_ceiling = HASH_MAX_LENGTH / BITS_PER_HEX_CHARACTER;

    // (case, the entries the request carries, the refusal — or None when the read
    // is answered)
    let mut rows: Vec<(String, Vec<String>, Option<String>)> = Vec::new();
    for (case, entry, refused) in [
        (
            "one character short of the floor read as bits",
            hex_of_length(bit_floor - 1),
            true,
        ),
        (
            "exactly on the floor read as bits",
            hex_of_length(bit_floor),
            false,
        ),
        (
            "inside the band read as bits",
            hex_of_length(bit_floor + 8),
            false,
        ),
        (
            "exactly on the ceiling read as bits",
            hex_of_length(bit_ceiling),
            false,
        ),
        (
            "one character past the ceiling read as bits",
            hex_of_length(bit_ceiling + 1),
            true,
        ),
        (
            "between the two readings of the band",
            hex_of_length(96),
            true,
        ),
        (
            "one character short of the floor read as characters",
            hex_of_length(HASH_MIN_LENGTH - 1),
            true,
        ),
        (
            "exactly on the floor read as characters",
            hex_of_length(HASH_MIN_LENGTH),
            false,
        ),
        ("inside the band read as characters", hex_of_length(192), false),
        (
            "exactly on the ceiling read as characters",
            hex_of_length(HASH_MAX_LENGTH),
            false,
        ),
        (
            "one character past the ceiling read as characters",
            hex_of_length(HASH_MAX_LENGTH + 1),
            true,
        ),
        (
            "far past the ceiling",
            hex_of_length(HASH_MAX_LENGTH * 4),
            true,
        ),
        // An entry carrying no characters is NOT a row of this band: the length the
        // route's published contract declares for an entry (1..2048) is refused
        // before this band is reached at all, so such an entry earns that
        // constraint's clause instead
        // ([`a_certificate_hash_outside_the_published_entry_length_is_refused_for_that_constraint`]).
        // In-band lengths whose characters are not all hexadecimal — and the two
        // rows that ARE hexadecimal in the other case, which is admitted.
        ("a letter outside the hex alphabet", "g".repeat(192), true),
        (
            "a letter outside the hex alphabet, the size of one digest",
            "g".repeat(bit_ceiling),
            true,
        ),
        (
            "a hyphen between two digests",
            format!("{}-{}", "a".repeat(95), "b".repeat(96)),
            true,
        ),
        (
            "a dot inside the value",
            format!("{}.{}", "a".repeat(95), "b".repeat(96)),
            true,
        ),
        ("uppercase hex digits", "AB".repeat(96), false),
        (
            "uppercase hex digits, the size of one digest",
            "AB".repeat(bit_ceiling / 2),
            false,
        ),
        ("mixed-case hex digits", "aF0".repeat(64), false),
    ] {
        let refusal = refused.then(|| hash_refusal(&entry));
        rows.push((format!("one entry, {case}"), vec![entry], refusal));
    }

    // The same rule over a BATCH: the offending entry is found wherever in the
    // list it sits, not only first.
    let malformed = hex_of_length(HASH_MIN_LENGTH - 1);
    for position in 0..HASH_COUNT_CAP {
        let mut entries = vec![well_formed.clone(); HASH_COUNT_CAP];
        entries[position] = malformed.clone();
        rows.push((
            format!("a batch of {HASH_COUNT_CAP} whose entry {position} identifies nothing"),
            entries,
            Some(hash_refusal(&malformed)),
        ));
    }
    // And the cardinality cap: every count up to it is answered, past it refused.
    for count in 1..=HASH_COUNT_CAP {
        rows.push((
            format!("a batch of {count} well-formed entries"),
            vec![well_formed.clone(); count],
            None,
        ));
    }
    for count in [HASH_COUNT_CAP + 1, HASH_COUNT_CAP * 4] {
        rows.push((
            format!("a batch of {count} well-formed entries"),
            vec![well_formed.clone(); count],
            Some(hash_count_refusal()),
        ));
    }

    for (case, entries, refusal) in &rows {
        let answer = get_revocation_status(
            &router,
            REGION,
            at_offset_millis(0),
            &seeded.platform_id,
            &seeded.profile_version_arn,
            &seeded.job_arn,
            entries,
        )
        .await;
        let Some(expected) = refusal else {
            let reported = revoked_entities(&answer, case);
            assert!(
                reported.is_empty(),
                "case {case:?}: nothing named is revoked, got {reported:?}"
            );
            continue;
        };
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.shape(),
            "ValidationException",
            "case {case:?}: the refusal states its type in __type, got {:?}",
            answer.body
        );
        assert!(
            !answer.carries_a_code(),
            "case {case:?}: this read's refusals carry message alone, so the body states no \
             code member at all, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message()
        );
    }
}

/// The length the route's published contract declares for ONE `certificateHashes`
/// ENTRY, written out here rather than imported so the bytes a client reads are
/// pinned independently of the service's own constants: the member of
/// `CertificateHashes` targets `CertificateHash`, `@length(min: 1, max: 2048)`, in
/// the model that publishes this route's contract
/// (`smithy_query(query="closure",operation="GetRevocationStatus",
/// model_path="services/service-com-amazonaws-signerdata-signerdataplane/\
/// smithy-model/com-amazonaws-signerdata-signerdataplane.json")`).
const PUBLISHED_ENTRY_MIN_LENGTH: usize = 1;

/// The other end of that published length (see [`PUBLISHED_ENTRY_MIN_LENGTH`]).
const PUBLISHED_ENTRY_MAX_LENGTH: usize = 2048;

/// The requirement an entry shorter than the published floor failed, as the
/// boundary validator states one.
fn shorter_than_the_published_floor() -> String {
    format!("Member must have length greater than or equal to {PUBLISHED_ENTRY_MIN_LENGTH}")
}

/// The requirement an entry longer than the published ceiling failed.
fn longer_than_the_published_ceiling() -> String {
    format!("Member must have length less than or equal to {PUBLISHED_ENTRY_MAX_LENGTH}")
}

/// The whole published length an ENTRY has to satisfy, as a clause stated at the
/// collection member nests it: every requirement an element has to meet — the
/// ceiling, then the floor — inside `Member must satisfy constraint: [ … ]`.
fn published_entry_set() -> String {
    format!(
        "Member must satisfy constraint: [{}, {}]",
        longer_than_the_published_ceiling(),
        shorter_than_the_published_floor()
    )
}

/// The ONE clause the published constraint on an ENTRY earns, stated at the
/// `certificateHashes` member: the collection the request carried, rendered as a
/// clause quotes a list, and the whole set an entry has to satisfy. One list is one
/// validation error however many of its entries broke the length.
fn entry_clause(entries: &[&str]) -> String {
    format!(
        "Value '[{}]' at 'certificateHashes' failed to satisfy constraint: {}",
        entries.join(", "),
        published_entry_set()
    )
}

/// That same clause where the refusal states NO value for the collection — the
/// form it takes at the BOUNDARY, which is handed the violations alone and so
/// cannot reach the value that member held.
fn valueless_entry_clause() -> String {
    format!(
        "Value at 'certificateHashes' failed to satisfy constraint: {}",
        published_entry_set()
    )
}

/// The clause a `platformId` outside the published character class earns.
fn platform_id_clause(value: &str) -> String {
    format!(
        "Value '{value}' at 'platformId' failed to satisfy constraint: Member must satisfy \
         regular expression pattern: ^[a-zA-Z0-9_-]+$"
    )
}

/// The envelope a refusal states its constraint clauses in.
fn constraint_envelope(clauses: &[String]) -> String {
    match clauses {
        [only] => format!("1 validation error detected: {only}"),
        several => format!(
            "{} validation errors detected: {}",
            several.len(),
            several.join("; ")
        ),
    }
}

/// RULE: a constraint the ROUTE's published contract declares on a member is
/// refused before any handler of that route runs — so it preempts every rule the
/// handler takes — and the endpoint whose own copy of the model omits such a
/// constraint takes it at that same point, in the clause and the envelope the
/// boundary validator states. A constraint declared on an ELEMENT of a list is
/// stated at the COLLECTION member: the clause names that member, quotes the
/// collection the request carried and nests the whole set an element has to
/// satisfy, so one list is ONE validation error however many of its entries broke
/// the constraint. The length the contract declares for a `certificateHashes` ENTRY
/// is one of those constraints, and this service's copy of the list targets a bare
/// `String`.
///
/// The rows span what the rule generalises over: the LENGTH of the entry (each
/// published bound, one character inside it and one past it, and far past it),
/// whether the characters are single- or multi-byte (the length counts
/// CHARACTERS), WHERE in a batch the offending entry sits, HOW MANY entries offend
/// at once, and which OTHER rule of the handler the constraint preempts — the
/// timestamp (the first the handler takes), the identifier band and the batch cap
/// (the last), the ARN shapes in between — beside the other published constraint
/// this service's model omits, which is stated in the same envelope.
#[tokio::test]
async fn an_entry_outside_the_published_length_is_refused_for_that_constraint() {
    let router = emulator();
    let seeded = seed(&router, REGION, "Entry_Length_Profile", job_signing_platform(0)).await;
    let well_formed = certificate_hash("child", "root");

    let empty = String::new();
    let shortest = hex_of_length(PUBLISHED_ENTRY_MIN_LENGTH);
    let on_the_ceiling = hex_of_length(PUBLISHED_ENTRY_MAX_LENGTH);
    let one_past_the_ceiling = hex_of_length(PUBLISHED_ENTRY_MAX_LENGTH + 1);
    let far_past_the_ceiling = hex_of_length(3_000);
    // The same two lengths in characters that take two bytes each, so a row that
    // is inside the published length in CHARACTERS and past it in bytes is
    // admitted, and one past it in characters is not. Non-ASCII goes onto the query
    // string percent-encoded, as a client sends it, while a clause quotes the
    // characters the request carried.
    let wide_on_the_ceiling = "é".repeat(PUBLISHED_ENTRY_MAX_LENGTH);
    let wide_on_the_ceiling_sent = "%C3%A9".repeat(PUBLISHED_ENTRY_MAX_LENGTH);
    let wide_past_the_ceiling = "é".repeat(PUBLISHED_ENTRY_MAX_LENGTH + 1);
    let wide_past_the_ceiling_sent = "%C3%A9".repeat(PUBLISHED_ENTRY_MAX_LENGTH + 1);

    let present = i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the present is after the epoch")
            .as_secs(),
    )
    .expect("the present in seconds fits in i64");
    let unpublished_class = "Not.A.Platform".to_string();
    let not_an_arn = "a".repeat(68);
    // A `jobArn` shorter than `Arn`'s modelled floor of 20, which is a constraint THIS
    // copy of the model carries, so the walk refuses it before any handler runs.
    let under_the_arn_floor = "arn:short".to_string();

    /// One row: the case, the timestamp, the `platformId`, the `jobArn`, the
    /// entries the request carries, and the whole `message` the answer states —
    /// `None` for a request the read answers.
    type Row<'r> = (
        String,
        i64,
        &'r String,
        &'r String,
        Vec<String>,
        Option<String>,
    );
    let mut rows: Vec<Row<'_>> = vec![
        (
            "an entry with no characters at all".to_string(),
            present - 60,
            &seeded.platform_id,
            &seeded.job_arn,
            vec![empty.clone()],
            Some(constraint_envelope(&[entry_clause(&[&empty])])),
        ),
        (
            "an entry exactly on the published floor".to_string(),
            present - 60,
            &seeded.platform_id,
            &seeded.job_arn,
            vec![shortest.clone()],
            // Inside the published length, so the handler's own rule about what an
            // entry identifies is the one that decides it.
            Some(hash_refusal(&shortest)),
        ),
        (
            "an entry exactly on the published ceiling".to_string(),
            present - 60,
            &seeded.platform_id,
            &seeded.job_arn,
            vec![on_the_ceiling.clone()],
            Some(hash_refusal(&on_the_ceiling)),
        ),
        (
            "an entry one character past the published ceiling".to_string(),
            present - 60,
            &seeded.platform_id,
            &seeded.job_arn,
            vec![one_past_the_ceiling.clone()],
            Some(constraint_envelope(&[entry_clause(&[
                &one_past_the_ceiling,
            ])])),
        ),
        (
            "an entry far past the published ceiling".to_string(),
            present - 60,
            &seeded.platform_id,
            &seeded.job_arn,
            vec![far_past_the_ceiling.clone()],
            Some(constraint_envelope(&[entry_clause(&[
                &far_past_the_ceiling,
            ])])),
        ),
        (
            "an entry of two-byte characters on the published ceiling".to_string(),
            present - 60,
            &seeded.platform_id,
            &seeded.job_arn,
            vec![wide_on_the_ceiling_sent.clone()],
            Some(hash_refusal(&wide_on_the_ceiling)),
        ),
        (
            "an entry of two-byte characters past the published ceiling".to_string(),
            present - 60,
            &seeded.platform_id,
            &seeded.job_arn,
            vec![wide_past_the_ceiling_sent.clone()],
            Some(constraint_envelope(&[entry_clause(&[
                &wide_past_the_ceiling,
            ])])),
        ),
        (
            "a well-formed entry".to_string(),
            present - 60,
            &seeded.platform_id,
            &seeded.job_arn,
            vec![well_formed.clone()],
            None,
        ),
    ];

    // The offending entry is found wherever in a batch it sits, and the clause
    // states the whole batch the request carried.
    for position in 0..3 {
        let mut entries = vec![well_formed.clone(); 3];
        entries[position] = far_past_the_ceiling.clone();
        let quoted: Vec<&str> = entries.iter().map(String::as_str).collect();
        let expected = constraint_envelope(&[entry_clause(&quoted)]);
        rows.push((
            format!("a batch of 3 whose entry {position} is past the published ceiling"),
            present - 60,
            &seeded.platform_id,
            &seeded.job_arn,
            entries,
            Some(expected),
        ));
    }
    let over_the_cap: Vec<String> = {
        let mut entries = vec![well_formed.clone(); HASH_COUNT_CAP + 1];
        entries[0] = far_past_the_ceiling.clone();
        entries
    };
    let over_the_cap_quoted: Vec<&str> = over_the_cap.iter().map(String::as_str).collect();
    rows.extend([
        (
            "two entries outside the published length".to_string(),
            present - 60,
            &seeded.platform_id,
            &seeded.job_arn,
            vec![empty.clone(), far_past_the_ceiling.clone()],
            // Two offending entries of ONE list are one validation error about one
            // member, which is what the clause names.
            Some(constraint_envelope(&[entry_clause(&[
                &empty,
                &far_past_the_ceiling,
            ])])),
        ),
        (
            // The handler's first rule, which the published constraint preempts.
            "an over-long entry beside a signatureTimestamp the present has not reached"
                .to_string(),
            present + 3_600,
            &seeded.platform_id,
            &seeded.job_arn,
            vec![far_past_the_ceiling.clone()],
            Some(constraint_envelope(&[entry_clause(&[
                &far_past_the_ceiling,
            ])])),
        ),
        (
            // And the rule taken between them.
            "an over-long entry beside a jobArn that is no Signer ARN".to_string(),
            present - 60,
            &seeded.platform_id,
            &not_an_arn,
            vec![far_past_the_ceiling.clone()],
            Some(constraint_envelope(&[entry_clause(&[
                &far_past_the_ceiling,
            ])])),
        ),
        (
            // The handler's last rule about the list itself: the batch cap.
            "an over-long entry in a batch past the cap on entries".to_string(),
            present - 60,
            &seeded.platform_id,
            &seeded.job_arn,
            over_the_cap.clone(),
            Some(constraint_envelope(&[entry_clause(&over_the_cap_quoted)])),
        ),
        (
            // The other published constraint this service's own copy of the model
            // omits: both are stated in the one envelope the boundary walk would
            // have stated them in, in the order the model declares the members.
            "an over-long entry beside a platformId outside the published class".to_string(),
            present - 60,
            &unpublished_class,
            &seeded.job_arn,
            vec![far_past_the_ceiling.clone()],
            Some(constraint_envelope(&[
                platform_id_clause(&unpublished_class),
                entry_clause(&[&far_past_the_ceiling]),
            ])),
        ),
        (
            // A published constraint this copy of the model DOES carry, broken beside
            // the one it omits: that request never reaches the handler — the walk
            // refuses it first — so both clauses are stated at the BOUNDARY, in the
            // model's member order, with the entry's clause at its collection member
            // and no value for the collection the boundary cannot reach.
            "an over-long entry beside a jobArn under the modelled Arn floor".to_string(),
            present - 60,
            &seeded.platform_id,
            &under_the_arn_floor,
            vec![far_past_the_ceiling.clone()],
            Some(constraint_envelope(&[
                format!(
                    "Value '{under_the_arn_floor}' at 'jobArn' failed to satisfy constraint: \
                     Member must have length greater than or equal to 20"
                ),
                valueless_entry_clause(),
            ])),
        ),
    ]);

    for (case, epoch_secs, platform_id, job_arn, entries, expected) in &rows {
        let answer = get_revocation_status(
            &router,
            REGION,
            DateTime::from_secs(*epoch_secs),
            platform_id.as_str(),
            &seeded.profile_version_arn,
            job_arn.as_str(),
            entries,
        )
        .await;
        let Some(expected) = expected else {
            let reported = revoked_entities(&answer, case);
            assert!(
                reported.is_empty(),
                "case {case:?}: nothing named is revoked, got {reported:?}"
            );
            continue;
        };
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.shape(),
            "ValidationException",
            "case {case:?}: the refusal states its type in __type, got {:?}",
            answer.body
        );
        assert!(
            !answer.carries_a_code(),
            "case {case:?}: this read's refusals carry message alone, so the body states no \
             code member at all, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message()
        );
    }
}

/// RULE: `signatureTimestamp` names when the artifact WAS signed, so an instant
/// the service's present time has not reached names no signature that can exist
/// and the read is refused for that value; the rule is one-sided, so no instant
/// is too early.
///
/// The rows differ along how far from the present the instant falls, on both
/// sides of it: decades back, a day back, a minute back, then a minute, an hour,
/// a day and decades ahead.
#[tokio::test]
async fn a_signature_timestamp_the_present_has_not_reached_is_refused() {
    let router = emulator();
    let seeded = seed(&router, REGION, "Present_Time_Profile", job_signing_platform(0)).await;
    let hashes = vec![certificate_hash("child", "root")];

    let now = i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the present is after the epoch")
            .as_secs(),
    )
    .expect("the present in seconds fits in i64");

    // (case, the instant's epoch second, whether the read is refused for it)
    let rows: [(&str, i64, bool); 7] = [
        // 1980-01-01T00:00:00Z and 2066-01-02T03:04:05Z: a signature does not
        // expire from this read's point of view, and one that cannot have been
        // made yet is refused.
        ("decades before the present", 315_532_800, false),
        ("a day before the present", now - 86_400, false),
        ("a minute before the present", now - 60, false),
        ("a minute after the present", now + 60, true),
        ("an hour after the present", now + 3_600, true),
        ("a day after the present", now + 86_400, true),
        ("decades after the present", 3_031_908_245, true),
    ];

    for (case, epoch_secs, refused) in rows {
        let at = DateTime::from_secs(epoch_secs);
        let answer = get_revocation_status(
            &router,
            REGION,
            at,
            &seeded.platform_id,
            &seeded.profile_version_arn,
            &seeded.job_arn,
            &hashes,
        )
        .await;
        if !refused {
            let reported = revoked_entities(&answer, case);
            assert!(
                reported.is_empty(),
                "case {case:?}: an instant at or before the present is answered, got \
                 {reported:?}"
            );
            continue;
        }
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.shape(),
            "ValidationException",
            "case {case:?}: the refusal states its type in __type, got {:?}",
            answer.body
        );
        assert!(
            !answer.carries_a_code(),
            "case {case:?}: this read's refusals carry message alone, so the body states no \
             code member at all, got {:?}",
            answer.body
        );
        let expected = format!(
            "Invalid signatureTimestamp: {} must be earlier than present time",
            timestamp_param(at)
        );
        assert_eq!(
            answer.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message()
        );
    }
}

/// RULE: a value this read cannot act on because it addresses nothing — a
/// `platformId` the published catalog holds no platform for, a
/// `profileVersionArn` or `jobArn` that is not an ARN of the kind of resource its
/// own member names — is the modelled 400 worded `Invalid <member>: <value>`,
/// naming the member the caller has to correct and stating the value it sent. It
/// is never worded as a resource that does not exist: this read reports
/// revocations, not resources.
///
/// The rows differ along which member carries the value and how the value misses
/// (an unknown-but-well-formed platform id, a non-ARN string of a valid ARN's
/// length, an ARN of another service, one of another resource of this service,
/// one missing a segment), beside the positive control each member has: a value
/// that DOES address something is answered.
#[tokio::test]
async fn a_value_that_addresses_nothing_is_refused_by_the_member_that_carried_it() {
    let router = emulator();
    let seeded = seed(&router, REGION, "Addressing_Profile", job_signing_platform(0)).await;
    let hashes = vec![certificate_hash("child", "root")];

    let not_an_arn = "a".repeat(68);
    let other_service = format!("arn:aws:lambda:{REGION}:{ACCOUNT_ID}:function:not-signer");
    let other_resource = format!("arn:aws:signer:{REGION}:{ACCOUNT_ID}:/signing-profiles/Name");
    let no_version = format!("arn:aws:signer:{REGION}:{ACCOUNT_ID}:/signing-profiles/Name/");
    let job_without_id = format!("arn:aws:signer:{REGION}:{ACCOUNT_ID}:/signing-jobs/");

    // (case, the member, the value it carries)
    let rows: Vec<(&str, &str, &str)> = vec![
        ("an unpublished platform id", "platformId", "NoSuchPlatform-1"),
        ("a platform id in the wrong case", "platformId", "awslambda-sha384-ecdsa"),
        ("the shortest in-class platform id", "platformId", "x"),
        (
            "a profileVersionArn that is no ARN at all",
            "profileVersionArn",
            &not_an_arn,
        ),
        (
            "a profileVersionArn of another service",
            "profileVersionArn",
            &other_service,
        ),
        (
            "a profileVersionArn carrying no version",
            "profileVersionArn",
            &other_resource,
        ),
        (
            "a profileVersionArn whose version segment is empty",
            "profileVersionArn",
            &no_version,
        ),
        ("a jobArn that is no ARN at all", "jobArn", &not_an_arn),
        ("a jobArn of another service", "jobArn", &other_service),
        (
            "a jobArn whose id segment is empty",
            "jobArn",
            &job_without_id,
        ),
        (
            "a jobArn naming another resource of this service",
            "jobArn",
            &other_resource,
        ),
    ];

    for (case, member, value) in &rows {
        let platform = if *member == "platformId" {
            (*value).to_string()
        } else {
            seeded.platform_id.clone()
        };
        let profile_version = if *member == "profileVersionArn" {
            (*value).to_string()
        } else {
            seeded.profile_version_arn.clone()
        };
        let job = if *member == "jobArn" {
            (*value).to_string()
        } else {
            seeded.job_arn.clone()
        };
        let answer = get_revocation_status(
            &router,
            REGION,
            at_offset_millis(0),
            &platform,
            &profile_version,
            &job,
            &hashes,
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} {:?}",
            answer.status, answer.body
        );
        assert!(
            answer.shape().contains("ValidationException"),
            "case {case:?}: expected a ValidationException, got {:?}",
            answer.body
        );
        let expected = format!("Invalid {member}: {value}");
        assert_eq!(
            answer.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message()
        );
    }

    // The positive control: with every value addressing something, the same read
    // is answered.
    let served = get_revocation_status(
        &router,
        REGION,
        at_offset_millis(0),
        &seeded.platform_id,
        &seeded.profile_version_arn,
        &seeded.job_arn,
        &hashes,
    )
    .await;
    let reported = revoked_entities(&served, "the addressing control");
    assert!(
        reported.is_empty(),
        "case \"the addressing control\": nothing named is revoked, got {reported:?}"
    );
}

/// RULE: a value past the modelled maximum length of the member that carried it
/// is refused by the boundary validator in AWS's constraint sentence — the
/// `1 validation error detected: ` opener, the whole value as the request carried
/// it, the wire member name and the modelled maximum — while a value exactly on
/// that maximum is admitted and answered.
///
/// The rows differ along the member bounded (both `Arn`-typed members of this
/// read) and where the value falls relative to the bound: exactly on it, one
/// character past it, and far past it.
#[tokio::test]
async fn a_value_past_its_modelled_maximum_states_the_constraint_sentence() {
    let router = emulator();
    let seeded = seed(&router, REGION, "Bound_Profile", job_signing_platform(0)).await;
    let hashes = vec![certificate_hash("child", "root")];

    for member in ["jobArn", "profileVersionArn"] {
        for (case, length, refused) in [
            ("exactly on the modelled maximum", ARN_MAX_LENGTH, false),
            (
                "one character past the modelled maximum",
                ARN_MAX_LENGTH + 1,
                true,
            ),
            ("far past the modelled maximum", ARN_MAX_LENGTH * 2, true),
        ] {
            let case = format!("{member} {case}");
            // An ARN of exactly `length` characters whose SHAPE this member
            // admits, so the ONLY rule a refused row breaks is the length
            // ceiling and the row on the bound is answered rather than refused
            // for its shape.
            let value = if member == "jobArn" {
                job_arn_of_length(length)
            } else {
                profile_version_arn_of_length(length)
            };
            let answer = get_revocation_status(
                &router,
                REGION,
                at_offset_millis(0),
                &seeded.platform_id,
                if member == "profileVersionArn" {
                    &value
                } else {
                    &seeded.profile_version_arn
                },
                if member == "jobArn" {
                    &value
                } else {
                    &seeded.job_arn
                },
                &hashes,
            )
            .await;
            if !refused {
                // On the bound the value is admitted; it names a resource this
                // endpoint holds nothing for, so nothing is revoked.
                let reported = revoked_entities(&answer, &case);
                assert!(
                    reported.is_empty(),
                    "case {case:?}: nothing named is revoked, got {reported:?}"
                );
                continue;
            }
            assert_eq!(
                answer.status, 400,
                "case {case:?}: expected HTTP 400, got {} {:?}",
                answer.status, answer.body
            );
            // The boundary validator's own envelope, which is what AWS answers a
            // length violation with, so the clause is the whole requirement.
            let expected = format!(
                "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
                 constraint: Member must have length less than or equal to {ARN_MAX_LENGTH}"
            );
            assert_eq!(
                answer.message(),
                expected,
                "case {case:?}: expected a message of {} characters, got one of {}",
                expected.len(),
                answer.message().len()
            );
        }
    }
}
