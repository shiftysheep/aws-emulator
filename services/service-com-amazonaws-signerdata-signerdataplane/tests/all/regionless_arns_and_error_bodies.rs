// SPDX-License-Identifier: CC0-1.0

//! Two rules of `GET /revocations` this endpoint answers every request by, driven end to
//! end over HTTP.
//!
//! 1. An ARN field the ARN format leaves OMISSIBLE does not make the value malformed: the
//!    region field of an ARN may carry nothing between its separators, so a
//!    `profileVersionArn` or `jobArn` written that way is a well-formed ARN of the kind of
//!    resource its member names — judged on its SHAPE like any other, and then resolved
//!    against this account's records, where it names a resource of no region and so names
//!    nothing any region's endpoint holds. The read is therefore ANSWERED (the entity is
//!    simply not revoked) and the rules behind the ARN gate — what a `certificateHashes`
//!    entry has to be — are the ones that decide a request carrying such an ARN.
//! 2. A modelled error this read answers with carries `message` and nothing else. The
//!    error's TYPE travels where the protocol puts it (the `x-amzn-errortype` header and
//!    the envelope's `__type`), so the `code` member the model declares beside `message` on
//!    each of this operation's error shapes is left unset rather than filled with the
//!    shape's own name.
//!
//! The cases are TABLES. Rule 1's rows differ along WHICH member carries the regionless
//! ARN and whether the resource it names is revoked at all; rule 2's rows differ along the
//! CLASS of refusal — each of the handler's own rules, and the boundary walk's constraint
//! refusals — so what is pinned is the body every refusal of this read carries rather than
//! one sentence.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::Value;

use crate::revocation_status::{
    at_offset_millis, base_instant, certificate_hash, job_arn, params, profile_version_arn,
    revoked_entities, Emulator, JOB_PLATFORM, PLATFORM, REGION,
};

/// The same ARN with its REGION field emptied: the separators stay, the label between them
/// goes. The ARN format leaves that field omissible, so this is still an ARN — of a
/// resource belonging to no region.
fn without_the_region(arn: &str) -> String {
    let regional = format!(":{REGION}:");
    assert!(
        arn.contains(&regional),
        "the ARN {arn:?} must carry the region field this emulator mints"
    );
    arn.replace(&regional, "::")
}

/// RULE 1: an ARN whose region field is empty is judged on its shape like any other, so the
/// read is answered rather than refused — and it resolves to a resource of no region, which
/// this endpoint holds nothing for.
///
/// The rows span what the rule generalises over: which member carries the regionless ARN
/// (each of the two, and both at once), against a profile version and a signing job this
/// account really has revoked — so a row that reported the revocation anyway, and a row
/// that refused the request, both fail.
#[tokio::test]
async fn an_arn_whose_region_field_is_empty_is_answered_rather_than_refused() {
    let emulator = Emulator::new();
    let profile = emulator.put_profile("regionless", JOB_PLATFORM).await;
    let job_id = emulator.start_job(&profile).await;
    let job = job_arn(&job_id);
    emulator
        .revoke_profile(&profile, at_offset_millis(-3_600_000))
        .await;
    emulator.revoke_signature(&job_id).await;
    let hash = certificate_hash("regionless");

    let minted_profile = profile.version_arn.clone();
    let regionless_profile = without_the_region(&minted_profile);
    let regionless_job = without_the_region(&job);

    // (case, the profileVersionArn, the jobArn, the entities the answer reports)
    let rows: Vec<(&str, &str, &str, Vec<String>)> = vec![
        (
            "both ARNs as the control plane minted them",
            &minted_profile,
            &job,
            vec![minted_profile.clone(), job.clone()],
        ),
        (
            "the profile version's region field empty",
            &regionless_profile,
            &job,
            vec![job.clone()],
        ),
        (
            "the signing job's region field empty",
            &minted_profile,
            &regionless_job,
            vec![minted_profile.clone()],
        ),
        (
            "both region fields empty",
            &regionless_profile,
            &regionless_job,
            Vec::new(),
        ),
    ];

    for (case, profile_version_arn, job_arn_value, expected) in rows {
        let request = params(
            base_instant(),
            PLATFORM,
            profile_version_arn,
            job_arn_value,
            std::slice::from_ref(&hash),
        );
        let (status, body) = emulator.get(&request).await;
        let reported = revoked_entities(status, &body, case);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?} reported revoked, got {reported:?}"
        );
    }

    // And the rules BEHIND the ARN gate are the ones that decide such a request: an entry
    // that identifies no certificate is refused for that entry, naming it — not for the
    // ARN, which is well formed.
    let outside_the_band = "ab".repeat(48);
    let request = params(
        base_instant(),
        PLATFORM,
        &regionless_profile,
        &regionless_job,
        std::slice::from_ref(&outside_the_band),
    );
    let (status, body) = emulator.get(&request).await;
    assert_eq!(
        status, 400,
        "an entry that identifies no certificate is refused, got {status} with {body}"
    );
    assert_eq!(
        message(&body),
        format!(
            "Certificate hash {outside_the_band} must be hexadecimal and between 128 and 256 \
             bits long"
        ),
        "the refusal must name the certificateHashes entry rather than the ARN, got {body}"
    );
}

/// The `message` of an answer, which every refusal of this read carries.
fn message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the refusal must carry a message, got {body}"))
        .to_string()
}

/// One row of the refusal table: the case it names, the whole query the request carries, and
/// the whole `message` the refusal states.
type RefusalRow = (&'static str, Vec<(&'static str, String)>, String);

/// RULE 2: every modelled error this read answers with carries `message` alone — never the
/// `code` member the model declares beside it — while the error's type still travels in the
/// protocol's own `__type`.
///
/// The rows span the CLASSES of refusal this read has: each rule the handler takes
/// (`signatureTimestamp`, the platform catalog, each ARN member, what an entry identifies,
/// how many entries one request may carry) and the boundary walk's own constraint refusals
/// (a value outside a declared `@length`, and one broken by a list's ELEMENT) — so the rule
/// is pinned over the refusal BODY rather than over one sentence.
#[tokio::test]
async fn every_refusal_of_this_read_carries_message_without_a_code_member() {
    let emulator = Emulator::new();
    let profile = profile_version_arn("body-members");
    let job = job_arn("body-members");
    let hash = certificate_hash("body-members");

    // An instant the service's present time has not reached, and the sentence that names
    // it: the clause states an instant to the whole second, in UTC.
    let future = SystemTime::now() + Duration::from_secs(3_600);
    let future_seconds = i64::try_from(
        future
            .duration_since(UNIX_EPOCH)
            .expect("the present is after the epoch")
            .as_secs(),
    )
    .expect("an instant an hour from now fits in i64");
    let stated_instant = DateTime::from_secs(future_seconds)
        .fmt(Format::DateTime)
        .expect("an epoch-based instant renders as date-time");

    let unpublished_platform = "NoSuchPlatform-SHA256-ECDSA";
    let not_an_arn = "a".repeat(68);
    let outside_the_band = "ab".repeat(48);
    let under_the_arn_floor = "arn:short";
    let over_the_entry_length = "a".repeat(2049);
    // The cap this route holds one batch of certificate identifiers to, which the refusal
    // states (`crate::revocation_status` seeds one well-formed entry per row).
    let batch: Vec<String> = (0..6)
        .map(|index| certificate_hash(&format!("batch-{index}")))
        .collect();

    // (case, the whole query, the whole `message` the refusal states)
    let rows: Vec<RefusalRow> = vec![
        (
            "a signatureTimestamp the present has not reached",
            params(future, PLATFORM, &profile, &job, std::slice::from_ref(&hash)),
            format!("Invalid signatureTimestamp: {stated_instant} must be earlier than present time"),
        ),
        (
            "a platformId the published catalog holds no platform for",
            params(
                base_instant(),
                unpublished_platform,
                &profile,
                &job,
                std::slice::from_ref(&hash),
            ),
            format!("Invalid platformId: {unpublished_platform}"),
        ),
        (
            "a profileVersionArn that is no ARN at all",
            params(
                base_instant(),
                PLATFORM,
                &not_an_arn,
                &job,
                std::slice::from_ref(&hash),
            ),
            format!("Invalid profileVersionArn: {not_an_arn}"),
        ),
        (
            "a jobArn that is no ARN at all",
            params(
                base_instant(),
                PLATFORM,
                &profile,
                &not_an_arn,
                std::slice::from_ref(&hash),
            ),
            format!("Invalid jobArn: {not_an_arn}"),
        ),
        (
            "a certificateHashes entry that identifies no certificate",
            params(
                base_instant(),
                PLATFORM,
                &profile,
                &job,
                std::slice::from_ref(&outside_the_band),
            ),
            format!(
                "Certificate hash {outside_the_band} must be hexadecimal and between 128 and \
                 256 bits long"
            ),
        ),
        (
            "more certificate hashes than one request may ask about",
            params(base_instant(), PLATFORM, &profile, &job, &batch),
            "certificateHashes must not contain more than 5 hashes".to_string(),
        ),
        (
            "a jobArn under the modelled length, which the boundary walk refuses",
            params(
                base_instant(),
                PLATFORM,
                &profile,
                under_the_arn_floor,
                std::slice::from_ref(&hash),
            ),
            format!(
                "1 validation error detected: Value '{under_the_arn_floor}' at 'jobArn' failed \
                 to satisfy constraint: Member must have length greater than or equal to 20"
            ),
        ),
        (
            "a certificateHashes entry over the length the model declares for an entry",
            params(
                base_instant(),
                PLATFORM,
                &profile,
                &job,
                std::slice::from_ref(&over_the_entry_length),
            ),
            format!(
                "1 validation error detected: Value '[{over_the_entry_length}]' at \
                 'certificateHashes' failed to satisfy constraint: Member must satisfy \
                 constraint: [Member must have length less than or equal to 2048, Member must \
                 have length greater than or equal to 1]"
            ),
        ),
    ];

    for (case, request, expected) in rows {
        let (status, error_type, body) = emulator.get_with_error_type(&request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {body}"
        );
        assert!(
            body.get("code").is_none(),
            "case {case:?}: the body must carry no code member, got {body}"
        );
        assert_eq!(
            body.get("__type").and_then(Value::as_str),
            Some("ValidationException"),
            "case {case:?}: the error's type travels in the envelope's __type, got {body}"
        );
        assert_eq!(
            error_type.as_deref(),
            Some("ValidationException"),
            "case {case:?}: the error's type travels in x-amzn-errortype too, got \
             {error_type:?}"
        );
    }
}
