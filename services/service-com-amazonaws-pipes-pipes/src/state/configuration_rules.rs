// SPDX-License-Identifier: CC0-1.0

//! The rules a pipe's OWN configuration has to satisfy, whatever resources it names.
//!
//! Three classes of rule live here, and each is a rule a per-member constraint cannot
//! express: one member's legal values depend on ANOTHER member of the same object, or the
//! service accepts a narrower set than the member's shape declares. They are asked of the
//! configuration a write would LEAVE the pipe in, by both writes that can configure one
//! (`CreatePipe` and `UpdatePipe`), so neither can store a configuration the other would
//! have refused — the same place [`super::cross_resource_violation`] holds the rules that
//! span the pipe's source and target.

use crate::ops::types::{
    PipeLogConfigurationParameters, PipeSourceParameters, ValidationException,
    ValidationExceptionField,
};

// `MISSING_PARAMETER_MESSAGE` is the sentence this service reports for a member the
// request had to carry and did not, stated once in the parent module.
use super::{
    validation_error, validation_field, DEFAULT_S3_OUTPUT_FORMAT, MISSING_PARAMETER_MESSAGE,
};

/// The starting position a stream source reads from only WITH an instant beside it.
///
/// Source: `PipeSourceKinesisStreamParameters$StartingPositionTimestamp` — "With
/// `StartingPosition` set to `AT_TIMESTAMP`, the time from which to start reading, in Unix
/// time seconds" — so the instant is required exactly for this one position and meaningless
/// for the others, which no `@required` on the member could say.
const AT_TIMESTAMP_POSITION: &str = "AT_TIMESTAMP";

/// The members a missing starting-position instant is reported at, as a dotted path from the
/// request member that carried the configuration down to the member that was not there.
const SOURCE_PARAMETERS_MEMBER: &str = "SourceParameters";
const KINESIS_STREAM_PARAMETERS_MEMBER: &str = "KinesisStreamParameters";
const STARTING_POSITION_TIMESTAMP_MEMBER: &str = "StartingPositionTimestamp";

/// The member a `MaximumRecordAgeInSeconds` the service does not accept is reported at: the
/// one that carried it, as both stream parameter shapes name it.
const MAXIMUM_RECORD_AGE_FIELD: &str = "MaximumRecordAgeInSeconds";

/// The value of `MaximumRecordAgeInSeconds` that means "never discard a record for its age".
///
/// Source: the member's own documentation — "the default value is -1, which sets the maximum
/// age to infinite. When the value is set to infinite, EventBridge never discards old
/// records" — so -1 is admitted beside the band below rather than being a small age.
const INFINITE_RECORD_AGE: i32 = -1;

/// The band of real record ages the service accepts, inside the member's `@range(-1, 604800)`.
///
/// The model's range admits every value from -1 up, but the service takes only the infinite
/// marker above or an age of at least a minute: a value such as 59 passes the range and is
/// refused. Both bounds are the SERVICE's, stated in the sentence it refuses with.
const RECORD_AGE_BAND: std::ops::RangeInclusive<i32> = 60..=604_800;

/// The sentence a `MaximumRecordAgeInSeconds` outside what the service accepts is refused
/// with: FIXED text stating the rule itself — the infinite marker and both bounds of the
/// band, all three the service's own numbers — with nothing taken from the request, which
/// is why the value that broke it is not echoed.
fn record_age_reason() -> String {
    format!(
        "MaximumRecordAgeInSeconds must be either {INFINITE_RECORD_AGE} (forever) or between \
         {} and {} (inclusive)",
        RECORD_AGE_BAND.start(),
        RECORD_AGE_BAND.end(),
    )
}

/// The member a log destination this service cannot write is reported at: the destination
/// inside the log configuration, not the format leaf inside it, because what the caller has
/// to change is that destination's configuration.
const S3_LOG_DESTINATION_FIELD: &str = "LogConfiguration.S3LogDestination";

/// The sentence an Amazon S3 log destination asking for a format Pipes does not produce is
/// refused with.
///
/// FIXED text: `S3OutputFormat` enumerates json, plain and w3c, and
/// `S3LogDestinationParameters$OutputFormat` documents that "EventBridge currently only
/// supports `json` formatting" — so the two the service cannot produce are named in the rule
/// itself and nothing is taken from the request.
const UNSUPPORTED_S3_OUTPUT_FORMAT_MESSAGE: &str =
    "w3c and plain output formats are not supported by Pipes. Only json is supported as an \
     S3 output format";

/// The `ValidationException` a pipe configuration is refused with when a member's value is
/// one another member of the same object rules out, or one the service accepts a narrower
/// set than the model declares of — or `None` when every member of this configuration is
/// one the service takes.
///
/// `source_parameters` and `log_configuration` are the configuration the write would LEAVE
/// the pipe in: `UpdatePipe` passes what it wrote over the stored configuration, so an update
/// is judged by the same rules as the create that could have reached the same configuration.
pub fn configuration_violation(
    source_parameters: Option<&PipeSourceParameters>,
    log_configuration: Option<&PipeLogConfigurationParameters>,
) -> Option<ValidationException> {
    let field = source_parameters
        .and_then(source_parameters_field)
        .or_else(|| log_configuration.and_then(log_configuration_field))?;
    Some(validation_error(vec![field]))
}

/// The field a source configuration is refused at, or `None` when it breaks none of the
/// rules above.
///
/// The conditional requirement comes first: a stream whose starting position names no
/// instant to read from cannot be polled at all, whatever else its parameters say.
fn source_parameters_field(
    parameters: &PipeSourceParameters,
) -> Option<ValidationExceptionField> {
    if let Some(stream) = parameters.kinesis_stream_parameters.as_ref() {
        if stream.starting_position == AT_TIMESTAMP_POSITION
            && stream.starting_position_timestamp.is_none()
        {
            return Some(validation_field(
                format!(
                    "{SOURCE_PARAMETERS_MEMBER}.{KINESIS_STREAM_PARAMETERS_MEMBER}\
                     .{STARTING_POSITION_TIMESTAMP_MEMBER}"
                ),
                MISSING_PARAMETER_MESSAGE,
            ));
        }
    }

    // The record-age band, over EVERY source whose parameters carry the member: the two
    // stream shapes, which are the sources that discard a record for its age at all.
    let ages = [
        parameters
            .kinesis_stream_parameters
            .as_ref()
            .and_then(|stream| stream.maximum_record_age_in_seconds),
        parameters
            .dynamo_db_stream_parameters
            .as_ref()
            .and_then(|stream| stream.maximum_record_age_in_seconds),
    ];
    ages.into_iter()
        .flatten()
        .find(|age| *age != INFINITE_RECORD_AGE && !RECORD_AGE_BAND.contains(age))
        .map(|_| validation_field(MAXIMUM_RECORD_AGE_FIELD, record_age_reason()))
}

/// The field a log configuration is refused at, or `None` when every destination it names
/// is one this service can write.
fn log_configuration_field(
    log_configuration: &PipeLogConfigurationParameters,
) -> Option<ValidationExceptionField> {
    let destination = log_configuration.s3_log_destination.as_ref()?;
    let named = destination.output_format.as_deref()?;
    (named != DEFAULT_S3_OUTPUT_FORMAT).then(|| {
        validation_field(
            S3_LOG_DESTINATION_FIELD,
            UNSUPPORTED_S3_OUTPUT_FORMAT_MESSAGE,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        PipeSourceDynamoDBStreamParameters, PipeSourceKinesisStreamParameters,
        S3LogDestinationParameters,
    };

    /// A Kinesis source configuration reading from `position`, with `at` as the instant it
    /// was given and `age` as the record age it discards past.
    fn kinesis(
        position: &str,
        at: Option<i64>,
        age: Option<i32>,
    ) -> PipeSourceParameters {
        PipeSourceParameters {
            kinesis_stream_parameters: Some(PipeSourceKinesisStreamParameters {
                starting_position: position.to_string(),
                starting_position_timestamp: at.map(::aws_smithy_types::DateTime::from_secs),
                maximum_record_age_in_seconds: age,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    /// The field name a violation reports, or `None` for a configuration that breaks no rule.
    fn refused_field(
        source: Option<&PipeSourceParameters>,
        logs: Option<&PipeLogConfigurationParameters>,
    ) -> Option<String> {
        configuration_violation(source, logs).map(|violation| {
            violation
                .field_list
                .as_ref()
                .and_then(|fields| fields.first())
                .map(|field| field.name.clone())
                .unwrap_or_default()
        })
    }

    /// RULE: the instant a stream reads from is required exactly for the one starting
    /// position documented to read from an instant, and for no other.
    #[test]
    fn the_starting_instant_is_required_only_at_timestamp() {
        // (case, position, whether an instant was given, whether the configuration is refused)
        let rows: &[(&str, &str, Option<i64>, bool)] = &[
            ("at-timestamp-without-an-instant", "AT_TIMESTAMP", None, true),
            (
                "at-timestamp-with-an-instant",
                "AT_TIMESTAMP",
                Some(1_700_000_000),
                false,
            ),
            ("trim-horizon-without-an-instant", "TRIM_HORIZON", None, false),
            ("latest-without-an-instant", "LATEST", None, false),
        ];

        for (case, position, at, refused) in rows {
            let parameters = kinesis(position, *at, None);
            let field = refused_field(Some(&parameters), None);
            let expected = refused.then(|| {
                "SourceParameters.KinesisStreamParameters.StartingPositionTimestamp".to_string()
            });
            assert_eq!(
                field, expected,
                "case {case:?}: expected {expected:?}, got {field:?}"
            );
        }
    }

    /// RULE: a record age is the infinite marker or an age inside the band the service
    /// accepts, on every source whose parameters carry the member.
    #[test]
    fn a_record_age_is_the_infinite_marker_or_inside_the_band() {
        // (case, the age, whether the configuration is refused)
        let rows: &[(&str, i32, bool)] = &[
            ("the infinite marker", -1, false),
            ("the model's minimum above the marker", 0, true),
            ("one below the band", 59, true),
            ("the band's floor", 60, false),
            ("inside the band", 3_600, false),
            ("the band's ceiling", 604_800, false),
        ];

        for (case, age, refused) in rows {
            for source in ["kinesis", "dynamodb"] {
                let parameters = match source {
                    "kinesis" => kinesis("TRIM_HORIZON", None, Some(*age)),
                    _ => PipeSourceParameters {
                        dynamo_db_stream_parameters: Some(
                            PipeSourceDynamoDBStreamParameters {
                                starting_position: "TRIM_HORIZON".to_string(),
                                maximum_record_age_in_seconds: Some(*age),
                                ..Default::default()
                            },
                        ),
                        ..Default::default()
                    },
                };
                let field = refused_field(Some(&parameters), None);
                let expected = refused.then(|| "MaximumRecordAgeInSeconds".to_string());
                assert_eq!(
                    field, expected,
                    "case {case:?} over {source}: expected {expected:?}, got {field:?}"
                );
            }
        }
    }

    /// RULE: the only Amazon S3 log format this service writes is the one it writes by
    /// default; a destination naming another is refused, and one naming none is not.
    #[test]
    fn only_the_default_s3_log_format_is_accepted() {
        // (case, the format the destination names, whether it is refused). The values come
        // from `S3OutputFormat` (json | plain | w3c).
        let rows: &[(&str, Option<&str>, bool)] = &[
            ("no format at all", None, false),
            ("json", Some("json"), false),
            ("plain", Some("plain"), true),
            ("w3c", Some("w3c"), true),
        ];

        for (case, named, refused) in rows {
            let logs = PipeLogConfigurationParameters {
                level: "INFO".to_string(),
                s3_log_destination: Some(S3LogDestinationParameters {
                    bucket_name: "pipe-logs".to_string(),
                    bucket_owner: "000000000000".to_string(),
                    output_format: named.map(str::to_string),
                    prefix: None,
                }),
                ..Default::default()
            };
            let field = refused_field(None, Some(&logs));
            let expected = refused.then(|| "LogConfiguration.S3LogDestination".to_string());
            assert_eq!(
                field, expected,
                "case {case:?}: expected {expected:?}, got {field:?}"
            );
        }
    }
}
