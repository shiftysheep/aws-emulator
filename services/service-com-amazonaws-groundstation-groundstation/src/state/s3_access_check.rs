// SPDX-License-Identifier: CC0-1.0

//! The WRITE AWS Ground Station makes into an `s3RecordingConfig`'s destination before it
//! will store that config.
//!
//! One concern of [`super`], beside the bucket RESOLUTION that runs before it
//! ([`super::unresolvable_recording_bucket`]): a config that records downlinked data into a
//! bucket is only useful if Ground Station can actually write there, so the service
//! establishes that synchronously, by writing an empty object of its own under the config's
//! own key prefix, and refuses the config when that write is not permitted
//! ([`RECORDING_BUCKET_UNWRITABLE`]). The object the check leaves behind is an ordinary
//! object of the bucket, which is how an operator sees that the destination was reached.
//!
//! Two documents are in force on that write — the identity-based policies of the role the
//! config names, which Ground Station takes on to reach the bucket, and the destination
//! bucket's OWN policy — and within one account they are weighed together, so the workspace's
//! one reading of an Amazon S3 call made under a caller-supplied role settles it
//! (`service_common::s3_object_authorization`). The write itself, and what its answer
//! establishes, is the workspace's one check write (`service_common::s3_access_check`); this
//! module states only WHICH key the check object stands at, WHICH action it is decided for and
//! WHICH sentence a withheld write is refused with.
//!
//! Nothing established refuses nothing: a role this emulator's IAM holds nothing under, a
//! bucket with no policy, an emulator with no object store to ask — each leaves the question
//! open and the config is stored, because a refusal has to be grounded in what the owning
//! service answered.

use super::*;

/// The IAM action a recording destination is written with, and so the action the permissions
/// in force are read for: the config's own refusal names it
/// ([`RECORDING_BUCKET_UNWRITABLE`]).
const RECORDING_WRITE_ACTION: &str = "s3:PutObject";

/// What the recording destination's check answers when the write is NOT permitted: the
/// permission that write needs, which this text names, on the bucket and the prefix it was
/// refused for.
///
/// Entirely fixed text, like the two refusals of the bucket RESOLUTION beside it
/// ([`super::RECORDING_BUCKET_ABSENT`], [`super::RECORDING_BUCKET_UNRESOLVABLE`]): it
/// interpolates no bucket, prefix, ARN, account or region. The status (431) and the error code
/// (`InvalidParameterException`) are the contract, and this is the wording that goes with them.
pub const RECORDING_BUCKET_UNWRITABLE: &str =
    "Unable to create new S3 endpoint config - unable to write to the given bucket. Ensure \
     that Ground Station has s3:PutObject permissions for the given bucket and prefix.";

/// The member every refusal of a recording destination blames: the one that names the
/// destination. The prefix is part of what was checked and is named in the sentence itself.
const BLAMED_MEMBER: &str = "configData.s3RecordingConfig.bucketArn";

/// The partition an Amazon S3 object ARN is written in when the `bucketArn` carries none this
/// emulator can read.
const DEFAULT_PARTITION: &str = "aws";

/// The name of the object the access check writes, after the config's expanded key prefix.
///
/// FIXED text but for the epoch second it ends with: Ground Station names the probe the way it
/// names a downlinked data file of a contact — the contact, the pass instant, the data stream
/// and the file's own extension — followed by the marker that says this object is an access
/// check rather than recorded data. Nothing of the REQUEST reaches it: the only variable part
/// is `second`, the epoch second the check was made at, so two checks of one destination leave
/// two objects rather than overwriting one.
fn access_check_object_name(second: u64) -> String {
    format!("test-contact-id_YYYYMMDDThhmmssZ_test-data-Uuid.pcap.groundstation_access_check_{second}")
}

/// The placeholder a template key of an `S3KeyPrefix` other than a calendar field stands for
/// while the access check is made: the resource the key names is not a real one yet — no
/// contact has been flown and no config has been stored — so the check writes under a TEST
/// value of it, which is the key's own name as a hyphenated identifier.
///
/// `{satellite_id}` -> `test-satellite-id`, `{config-name}` -> `test-config-name`, and so for
/// every further resource key the member's pattern admits
/// (`smithy_query(query="shape", shape="S3RecordingConfig")` lists them on `prefix`), so a key
/// the model gains later is expanded by the same rule rather than left standing in a key.
fn test_placeholder(key: &str) -> String {
    format!("test-{}", key.replace('_', "-"))
}

/// `prefix` with its template keys expanded as the access check expands them, and the empty
/// string for a config that names no prefix (the member is optional, so such a config records
/// at the bucket root).
///
/// The calendar keys stand for the UTC date the check is made on, each zero-padded to the width
/// its field is written in; every other key stands for a test value of the resource it names
/// ([`test_placeholder`]). The six keys are the member's own
/// (`smithy_query(query="shape", shape="S3RecordingConfig")` carries them in `prefix`'s
/// pattern); text outside a key is carried through byte for byte.
pub fn expand_access_check_prefix(prefix: Option<&str>, at: SystemTime) -> String {
    let Some(prefix) = prefix else {
        return String::new();
    };
    let date = ::chrono::DateTime::from_timestamp(epoch_second_of(at) as i64, 0).unwrap_or_default();
    let mut expanded = String::with_capacity(prefix.len());
    let mut rest = prefix;
    while let Some(open) = rest.find('{') {
        expanded.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            // No closing brace: there is no key here, only text, so it is carried through.
            expanded.push_str(&rest[open..]);
            return expanded;
        };
        let key = &after[..close];
        expanded.push_str(&expanded_key(key, &date));
        rest = &after[close + 1..];
    }
    expanded.push_str(rest);
    expanded
}

/// What one template key stands for: the calendar fields of `date` for the three the clock
/// answers, and a test value of the resource for every other.
fn expanded_key(key: &str, date: &::chrono::DateTime<::chrono::Utc>) -> String {
    use ::chrono::Datelike;
    match key {
        "year" => format!("{:04}", date.year()),
        "month" => format!("{:02}", date.month()),
        "day" => format!("{:02}", date.day()),
        resource => test_placeholder(resource),
    }
}

/// The Amazon S3 key the access check of a config whose prefix is `prefix` writes at, when the
/// check is made at `at`: the expanded prefix, then the check object directly under it
/// (`service_common::s3_access_check::check_object_key` joins the two, so no two services of
/// this tree join a destination's path differently).
pub fn access_check_key(prefix: Option<&str>, at: SystemTime) -> String {
    ::service_common::s3_access_check::check_object_key(
        &expand_access_check_prefix(prefix, at),
        &access_check_object_name(epoch_second_of(at)),
    )
}

/// `at` as whole seconds since the epoch, and `0` for an instant before it.
fn epoch_second_of(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or_default()
}

/// Run the recording destination's access check, and answer the refusal it earned — `None`
/// when the config may be stored.
///
/// A `configData` that is not an `s3RecordingConfig` names no destination and is nothing for
/// this to check. For one that does, the write is decided and then MADE:
///
/// * the permissions in force on the write — the role's own documents, put to IAM, and the
///   bucket's own policy, read off the object store — are weighed together by the workspace's
///   one reading of such a call (`service_common::s3_object_authorization::withholds`): an
///   explicit `Deny` from either side, and a write neither side allows, withhold it, and the
///   config is refused with [`RECORDING_BUCKET_UNWRITABLE`] with nothing written at all, so a
///   denied prefix holds no object and the store holds no config. A question NOTHING was
///   established about — an emulator with no IAM to ask, a value naming no role of this
///   account, a bucket carrying no policy — withholds nothing;
/// * otherwise the empty check object is stored under the config's expanded prefix
///   ([`access_check_key`]). A store that ANSWERS that the write is not permitted earns the
///   same refusal, and one that answers that it holds no such bucket earns the refusal the
///   bucket resolution answers for an absent bucket ([`super::RECORDING_BUCKET_ABSENT`]);
/// * an answer that establishes nothing — no object store to ask, a transport failure — leaves
///   the config stored, because a refusal has to be grounded in what the owning service said.
///
/// Call it with NO state guard held — it awaits.
pub async fn recording_write_refusal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    config_data: &ConfigTypeData,
) -> Option<InvalidParameterException> {
    let ConfigTypeData::s3RecordingConfig(recording) = config_data else {
        return None;
    };
    // A `bucketArn` naming no bucket was already refused by the resolution that runs before
    // this check, so there is nothing here to write into.
    let bucket = bucket_name_of(&recording.bucket_arn)?;
    let at = SystemTime::now();
    let key = access_check_key(recording.prefix.as_deref(), at);
    let partition = ::service_common::arn::parse(&recording.bucket_arn)
        .map_or(DEFAULT_PARTITION, |parsed| parsed.partition);
    let object_arn = format!("arn:{partition}:s3:::{bucket}/{key}");

    let document = ::service_common::s3_object_authorization::bucket_policy_document(
        ctx.callback(),
        region,
        bucket,
    )
    .await;
    let from_bucket = ::service_common::s3_object_authorization::bucket_policy_decision(
        document.as_deref(),
        &recording.role_arn,
        // The spelling a bucket policy written to open a bucket TO Ground Station names the
        // writer by, beside the role's own ARN: the write is made by the service, under the
        // role the config names.
        &[GROUNDSTATION_SERVICE_PRINCIPAL.to_string()],
        RECORDING_WRITE_ACTION,
        &object_arn,
    );
    let from_role = ::service_common::iam_role::role_action_decision_through(
        ctx.callback(),
        region,
        &recording.role_arn,
        RECORDING_WRITE_ACTION,
        &object_arn,
        // The write carries no condition context of its own: nothing is guessed for a key it
        // does not state.
        &[],
    )
    .await;
    if ::service_common::s3_object_authorization::withholds(from_role, from_bucket) {
        return Some(invalid_parameter(
            BLAMED_MEMBER,
            RECORDING_BUCKET_UNWRITABLE.to_string(),
        ));
    }

    let client = ::service_common::s3_client::s3_client(ctx.callback(), region);
    // No checksum is asked for: the check stores no content, so there is nothing to declare a
    // checksum of, and the object store records its own defaults for an object stored without
    // one.
    match ::service_common::s3_access_check::store_check_object(&client, bucket, &key, None).await {
        ::service_common::s3_access_check::CheckedLocation::Writable => None,
        ::service_common::s3_access_check::CheckedLocation::Denied => Some(invalid_parameter(
            BLAMED_MEMBER,
            RECORDING_BUCKET_UNWRITABLE.to_string(),
        )),
        // The bucket resolved a moment ago and the store now answers that it is not there: the
        // caller is told the same thing that resolution would have told it.
        ::service_common::s3_access_check::CheckedLocation::BucketAbsent => Some(
            invalid_parameter(BLAMED_MEMBER, RECORDING_BUCKET_ABSENT.to_string()),
        ),
        // Nothing was established about the destination, so nothing is refused.
        ::service_common::s3_access_check::CheckedLocation::Unestablished => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An instant with a known UTC calendar rendering, from its epoch second.
    fn at(second: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(second)
    }

    /// RULE: the access check expands the key prefix's template keys — the calendar keys to the
    /// UTC date the check is made on, zero-padded, and every other key to a test value of the
    /// resource it names — and carries the text around them through unchanged.
    ///
    /// The rows differ along what the rule generalises over: which keys the prefix carries, how
    /// many, where they stand (first, last, adjacent, repeated), the shape of the literal text
    /// around them, a prefix with no key at all, and no prefix at all. The dates span a
    /// single-digit month and day (so the padding shows), a two-digit month and day, and a leap
    /// day.
    #[test]
    fn the_access_check_expands_the_prefix_template() {
        // 2026-01-02T03:04:05Z, 2026-12-31T23:59:59Z and 2024-02-29T12:00:00Z.
        let january = at(1_767_323_045);
        let december = at(1_798_761_599);
        let leap_day = at(1_709_208_000);
        // (case, the prefix as written, the instant, the expanded prefix)
        let rows: &[(&str, Option<&str>, SystemTime, &str)] = &[
            ("no prefix at all", None, january, ""),
            ("a prefix with no key", Some("passes"), january, "passes"),
            (
                "a deep prefix with no key",
                Some("a/b/c"),
                january,
                "a/b/c",
            ),
            (
                "the recorded prefix, on a single-digit month and day",
                Some("passes/{config-name}/{year}/{month}/{day}/{satellite_id}"),
                january,
                "passes/test-config-name/2026/01/02/test-satellite-id",
            ),
            (
                "the recorded prefix, on a two-digit month and day",
                Some("passes/{config-name}/{year}/{month}/{day}/{satellite_id}"),
                december,
                "passes/test-config-name/2026/12/31/test-satellite-id",
            ),
            (
                "the recorded prefix, on a leap day",
                Some("passes/{config-name}/{year}/{month}/{day}/{satellite_id}"),
                leap_day,
                "passes/test-config-name/2024/02/29/test-satellite-id",
            ),
            (
                "a key first and a key last",
                Some("{satellite_id}/data/{year}"),
                january,
                "test-satellite-id/data/2026",
            ),
            (
                "adjacent keys with no text between them",
                Some("{year}{month}{day}"),
                january,
                "20260102",
            ),
            (
                "one key repeated",
                Some("{year}/{year}"),
                january,
                "2026/2026",
            ),
            (
                // The sixth key the member's pattern admits, which the recorded prefix does not
                // carry: expanded by the same rule as the other resource keys.
                "the s3 config id key",
                Some("{s3-config-id}/raw"),
                january,
                "test-s3-config-id/raw",
            ),
            (
                "every key the member admits at once",
                Some("{satellite_id}/{config-name}/{s3-config-id}/{year}/{month}/{day}"),
                december,
                "test-satellite-id/test-config-name/test-s3-config-id/2026/12/31",
            ),
            (
                "a prefix written with a trailing separator",
                Some("open/"),
                january,
                "open/",
            ),
        ];
        for (case, prefix, instant, expected) in rows {
            let expanded = expand_access_check_prefix(*prefix, *instant);
            assert_eq!(
                &expanded, expected,
                "case {case:?}: expected the expanded prefix {expected:?}, got {expanded:?}"
            );
        }
    }

    /// RULE: the check object stands directly under the expanded prefix, under a name whose
    /// only variable part is the epoch second the check was made at — so the key varies with the
    /// request's prefix and with the clock, and with nothing else.
    ///
    /// The rows differ along the prefix's shape (none, a plain one, one written with a trailing
    /// separator, a templated one) and along the instant.
    #[test]
    fn the_check_object_stands_under_the_expanded_prefix() {
        let second = 1_767_323_045;
        let instant = at(second);
        let marker = format!(
            "test-contact-id_YYYYMMDDThhmmssZ_test-data-Uuid.pcap.groundstation_access_check_\
             {second}"
        );
        let rows: &[(&str, Option<&str>, String)] = &[
            ("no prefix at all", None, marker.clone()),
            ("a plain prefix", Some("quarantine"), format!("quarantine/{marker}")),
            (
                "a prefix written with a trailing separator",
                Some("open/"),
                format!("open/{marker}"),
            ),
            (
                "the recorded templated prefix",
                Some("passes/{config-name}/{year}/{month}/{day}/{satellite_id}"),
                format!("passes/test-config-name/2026/01/02/test-satellite-id/{marker}"),
            ),
        ];
        for (case, prefix, expected) in rows {
            let key = access_check_key(*prefix, instant);
            assert_eq!(
                &key, expected,
                "case {case:?}: expected the check key {expected:?}, got {key:?}"
            );
        }

        // The epoch second is the one variable part: the same prefix a second later is a
        // different key, and the rest of the name does not move.
        let later = access_check_key(Some("quarantine"), at(second + 1));
        let expected_later = format!("quarantine/{}", access_check_object_name(second + 1));
        assert_eq!(
            later, expected_later,
            "case the-clock-moves: expected {expected_later:?}, got {later:?}"
        );
    }
}
