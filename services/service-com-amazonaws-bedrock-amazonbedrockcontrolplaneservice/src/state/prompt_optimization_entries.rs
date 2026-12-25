// SPDX-License-Identifier: CC0-1.0

//! Whether the prompt-template entries an advanced prompt optimization job submits describe
//! an optimization Amazon Bedrock could actually run.
//!
//! WHERE THE ENTRIES ARE. A submission does not carry its prompt templates in the request:
//! `inputConfig.s3Uri` is "the S3 URI of the JSONL input file containing prompt templates and
//! evaluation samples"
//! (`smithy_query(query="shape",shape="AdvancedPromptOptimizationInputConfig")`), and the
//! request declares no other member that could hold them
//! (`smithy_query(query="operation",operation="CreateAdvancedPromptOptimizationJob")`:
//! `jobName`, `jobDescription`, `clientToken`, `inputConfig`, `outputConfig`,
//! `encryptionKeyArn`, `tags`, `modelConfigurations`). So an ENTRY is one record of that
//! file, numbered from zero in the order the file lists them, which is how the service's
//! refusals name one.
//!
//! WHAT IS DECIDED HERE. An entry may bring an evaluation metric of the caller's own — a
//! model-as-a-judge configuration, or a Lambda function that scores each candidate prompt —
//! and two things must hold before a job is started against it:
//!
//! * a caller's own metric has to be ATTRIBUTABLE: the entry must also carry the label its
//!   scores are reported under, so results can be read back against the metric that produced
//!   them;
//! * the function such an entry names has to be REACHABLE: the optimization invokes it once
//!   per candidate, so a job pointed at a function that is not there describes work that can
//!   never be carried out.
//!
//! Both are refused as input — the modelled `ValidationException` (`@httpError(400)`) — with
//! no job minted, which is the rule the rest of this operation's pre-conditions follow
//! ([`super::job_s3_locations`]).
//!
//! WHAT A REFUSAL RESTS ON. The input file is read out of this emulator's own Amazon S3 and
//! the function is resolved against this emulator's own Lambda, both over the in-process
//! callback every cross-service call of an emulated service uses (no socket, no outbound
//! request, no host resolution). Only what those services THEMSELVES answered refuses
//! anything: a file no store served, and an answer that establishes nothing about the
//! function, leave the submission admitted, because a refusal has to be grounded — the same
//! rule [`super::model_source`], [`super::logging_destination`] and
//! [`super::job_s3_locations`] follow.
//!
//! WHAT ONE SUBMISSION CAN MAKE THIS CALL DO. Both halves are bounded before the work starts:
//! the file is read up to the ceiling the other read of a job input stands at
//! ([`max_input_bytes`]), the entries it yields are capped ([`parse_entries`]), and the
//! functions resolved against Lambda are deduplicated and capped
//! ([`MAX_METRIC_FUNCTIONS_RESOLVED`]) — so the calls one create makes are a fixed maximum
//! rather than a number the submitted file chooses.

use ::serde_json::Value;
use ::service_common::s3_object_read::{read_object, ObjectRead};
use ::smithy_server_runtime::OperationContext;

use super::model_invocation_run::object_address;

/// The entry member naming the Lambda function that scores a candidate prompt, as the
/// service's own refusals spell it.
const EVALUATION_METRIC_LAMBDA_ARN: &str = "evaluationMetricLambdaArn";

/// The entry member carrying a model-as-a-judge configuration — the other evaluation metric
/// of the caller's own, which the same label rule covers.
const CUSTOM_LLM_JUDGE_CONFIG: &str = "customLLMJConfig";

/// The entry member carrying the label a caller's own metric reports its scores under.
const CUSTOM_EVALUATION_METRIC_LABEL: &str = "customEvaluationMetricLabel";

/// The resource type a Lambda FUNCTION is named under in an ARN
/// (`arn:aws:lambda:<region>:<account>:function:<name>[:<qualifier>]`).
const LAMBDA_FUNCTION_RESOURCE_TYPE: &str = "function";

/// The version an invocation that names none reaches: Lambda's unpublished version, which is
/// the version a resolution of an unqualified function reference lands on and so the version
/// a "not found" states.
const UNPUBLISHED_VERSION: &str = "$LATEST";

/// The ARN vendor (service namespace) whose endpoint a metric function is resolved against:
/// `aws.api#service$arnNamespace` of the Lambda model, and the first label of its endpoint
/// host.
const LAMBDA_VENDOR: &str = "lambda";

/// The most bytes of a submitted input file this check reads.
///
/// The ceiling the other read of a job's input in this service stands at
/// ([`super::model_invocation_run::MAX_INPUT_BYTES`]) rather than a second one beside it: it
/// is the same question — the whole file is read into this process, so the size one
/// submission can make a read allocate is bounded before its bytes are collected.
fn max_input_bytes() -> usize {
    usize::try_from(super::model_invocation_run::MAX_INPUT_BYTES).unwrap_or(usize::MAX)
}

/// What Amazon Bedrock answers for an entry that brings an evaluation metric of the caller's
/// own and no label to report its scores under: the fixed sentence naming both ways of
/// bringing one, around the INDEX of the entry in the submitted file.
#[must_use]
pub fn missing_metric_label_message(index: usize) -> String {
    format!(
        "Entry {index} {CUSTOM_EVALUATION_METRIC_LABEL} cannot be null or empty when \
         {CUSTOM_LLM_JUDGE_CONFIG} or {EVALUATION_METRIC_LAMBDA_ARN} is provided"
    )
}

/// What it answers for an entry whose metric function it could not reach: the entry's index
/// and the function the entry named, quoted, then why that function could not be reached —
/// it is not there, at the version the reference resolves to.
///
/// The fixed text is this service's own sentence for the diagnosis, and the only variable
/// parts are of THIS submission: the entry's INDEX in the file it read, and the ARN the entry
/// carries, spelled once as the entry wrote it and once at the version a resolution of it
/// reaches ([`at_resolved_version`]). Nothing of the call this service made about the
/// function is rendered into it — neither the identifier of that one call nor the SDK layer's
/// envelope around it — because none of that is part of what a client reading this refusal is
/// told.
#[must_use]
pub fn inaccessible_metric_lambda_message(index: usize, function_arn: &str) -> String {
    format!(
        "Entry {index} {EVALUATION_METRIC_LAMBDA_ARN} is not accessible: Cannot access Lambda \
         function '{function_arn}': Function not found: {}",
        at_resolved_version(function_arn)
    )
}

/// `function_arn` at the version a reference to it resolves to: the qualifier the ARN already
/// carries, or the unpublished version when it names none, which is the version an
/// invocation stating no qualifier reaches.
fn at_resolved_version(function_arn: &str) -> String {
    match names_a_version(function_arn) {
        true => function_arn.to_string(),
        false => format!("{function_arn}:{UNPUBLISHED_VERSION}"),
    }
}

/// Whether `function_arn` already names the version (or alias) to reach: a function ARN's
/// resource id is `<name>[:<qualifier>]`, read through `service_common`'s one ARN parse so
/// this service cannot disagree with another about what an ARN is. A value that is no
/// function ARN at all names no version either.
fn names_a_version(function_arn: &str) -> bool {
    ::service_common::arn::resource_id_of_type(function_arn, LAMBDA_FUNCTION_RESOURCE_TYPE)
        .is_some_and(|resource_id| resource_id.contains(':'))
}

/// The most metric FUNCTIONS one submission resolves against AWS Lambda.
///
/// The emulator's own ceiling, for the reason [`super::model_invocation_run::MAX_RUNS_PER_REQUEST`]
/// is one: each resolution is a call, so without a cap the work one create makes this process
/// do would be the number of entries the file carries. A job's prompt templates are a handful
/// and each brings at most one metric function, so the number is small for that reason and
/// larger than one, so a submission bringing several metrics is resolved in full. Each
/// distinct function is asked about ONCE however many entries name it.
const MAX_METRIC_FUNCTIONS_RESOLVED: usize = 16;

/// Why the entries of the input file `uri` names are not ones this service could start a job
/// over, or `None` when they are — which is the ordinary case, and the answer whenever
/// nothing could be established.
///
/// The rules are applied in the order a submission fails them: every entry's metric LABEL
/// first, which is decided from the submitted file alone, and then every entry's metric
/// FUNCTION, which is a question for the service that owns functions. So a file whose first
/// entry is unlabelled is refused for the label whichever functions it names, and a file
/// whose entries are all labelled is refused for the first function that cannot be reached.
///
/// Call it with NO store of this service held: it awaits.
pub async fn refusing_input_entries(
    ctx: &OperationContext<'_>,
    region: &str,
    uri: &str,
) -> Option<String> {
    let entries = submitted_entries(ctx, region, uri).await;
    for (index, entry) in entries.iter().enumerate() {
        if brings_a_custom_metric(entry) && metric_label(entry).is_none() {
            return Some(missing_metric_label_message(index));
        }
    }
    let mut asked: Vec<&str> = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let Some(function_arn) = metric_lambda_arn(entry) else {
            continue;
        };
        if asked.contains(&function_arn) {
            // One function is one question: an entry naming a function another entry already
            // named is covered by that answer, which admitted it.
            continue;
        }
        if asked.len() >= MAX_METRIC_FUNCTIONS_RESOLVED {
            break;
        }
        asked.push(function_arn);
        if let Some(refusal) = inaccessible_metric_lambda(ctx, region, index, function_arn).await
        {
            return Some(refusal);
        }
    }
    None
}

/// The entries the input file `uri` names holds, in the order it lists them — empty whenever
/// no object store served that file, which establishes nothing about a submission.
async fn submitted_entries(ctx: &OperationContext<'_>, region: &str, uri: &str) -> Vec<Value> {
    let Some((bucket, key)) = object_address(uri) else {
        // A URI of the S3 scheme addressing no object of it names no input file to read
        // entries out of; whether the LOCATION is reachable at all is the question
        // [`super::job_s3_locations`] puts.
        return Vec::new();
    };
    let served = read_object(
        ctx.callback(),
        region,
        &bucket,
        &key,
        None,
        max_input_bytes(),
    )
    .await;
    let ObjectRead::Served(bytes) = served else {
        return Vec::new();
    };
    match ::std::str::from_utf8(&bytes) {
        Ok(text) => parse_entries(text),
        // A file that is not UTF-8 text holds no entries this check can read; whether the
        // file is a well-formed one is not what is decided here.
        Err(_) => Vec::new(),
    }
}

/// The entries a `.jsonl` input file's text holds.
///
/// One entry per non-blank line, in the order the file lists them, because that is the
/// documented input format — a JSONL file's records are its lines. A line that is itself a
/// JSON ARRAY contributes its ELEMENTS, so a file written as one array of prompt templates
/// yields the same entries in the same order; a line no JSON reader can read contributes an
/// entry that carries no members, so it is numbered where it sits without being judged for
/// members it does not have.
///
/// Bounded at [`super::model_invocation_run::MAX_INPUT_RECORDS`] entries — the ceiling the
/// other read of a job input in this service stands at, for the same reason: the entries are
/// held in this process, so the number one submission can make a read build is capped rather
/// than left to the file.
fn parse_entries(text: &str) -> Vec<Value> {
    let mut entries = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        if entries.len() >= super::model_invocation_run::MAX_INPUT_RECORDS {
            break;
        }
        match ::serde_json::from_str::<Value>(line) {
            Ok(Value::Array(elements)) => entries.extend(elements),
            Ok(value) => entries.push(value),
            Err(_) => entries.push(Value::Null),
        }
    }
    entries.truncate(super::model_invocation_run::MAX_INPUT_RECORDS);
    entries
}

/// Whether `entry` brings an evaluation metric of the caller's own: a model-as-a-judge
/// configuration, or a Lambda function to score with.
///
/// A member present as JSON `null`, and an ARN that is blank, brings nothing — the same
/// reading "cannot be null or empty" states for the label.
fn brings_a_custom_metric(entry: &Value) -> bool {
    metric_lambda_arn(entry).is_some() || !is_blank(entry.get(CUSTOM_LLM_JUDGE_CONFIG))
}

/// The label `entry` reports a caller's own metric's scores under, or `None` where it carries
/// none, carries it as JSON `null`, or carries a blank one.
fn metric_label(entry: &Value) -> Option<&str> {
    non_blank(entry.get(CUSTOM_EVALUATION_METRIC_LABEL))
}

/// The Lambda function `entry` scores with, or `None` where it names none.
fn metric_lambda_arn(entry: &Value) -> Option<&str> {
    non_blank(entry.get(EVALUATION_METRIC_LAMBDA_ARN))
}

/// The value of a member that carries a non-blank string, or `None` for an absent member, a
/// `null` one, one of another JSON type, or a blank string.
fn non_blank(member: Option<&Value>) -> Option<&str> {
    member
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// Whether a member brings nothing: absent, JSON `null`, or a string with no characters in
/// it.
fn is_blank(member: Option<&Value>) -> bool {
    match member {
        None | Some(Value::Null) => true,
        Some(Value::String(value)) => value.trim().is_empty(),
        Some(_) => false,
    }
}

/// Why the function `function_arn` names is not one this service could reach, or `None` when
/// it is — which includes every answer that establishes nothing about the function (an
/// emulator with no Lambda to ask, an answer that could not be read).
async fn inaccessible_metric_lambda(
    ctx: &OperationContext<'_>,
    region: &str,
    index: usize,
    function_arn: &str,
) -> Option<String> {
    // `FunctionName` takes the full ARN, which is what the entry carries.
    let error = lambda_client(ctx, region, function_arn)
        .get_function()
        .function_name(function_arn)
        .send()
        .await
        .err()?;
    if !function_is_absent(&error) {
        // Not Lambda reporting an absent function, so it establishes nothing about this
        // entry — and it is worth a warning, because an emulator with no Lambda to ask is one
        // where this pre-condition cannot be decided. The caller's own value is rendered in
        // its escaped `Debug` form, so an ARN carrying a newline cannot forge a log line.
        ::tracing::warn!(
            function_arn = ?function_arn,
            detail = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the job's evaluation metric function could not be resolved in this emulator's \
             AWS Lambda"
        );
        return None;
    }
    Some(inaccessible_metric_lambda_message(index, function_arn))
}

/// Whether a Lambda `GetFunction` failure is Lambda reporting that the function does not
/// exist (`ResourceNotFoundException`), as opposed to the call not reaching Lambda at all.
fn function_is_absent(
    error: &::aws_sdk_lambda::error::SdkError<
        ::aws_sdk_lambda::operation::get_function::GetFunctionError,
        ::aws_smithy_runtime_api::http::Response,
    >,
) -> bool {
    error.as_service_error().is_some_and(
        ::aws_sdk_lambda::operation::get_function::GetFunctionError::is_resource_not_found_exception,
    )
}

/// The AWS Lambda client this service reaches a metric function through: the in-process
/// callback into this same emulator, at the endpoint of the function's OWN Region.
///
/// The Region comes off the ARN — not off the request — because that is the endpoint the
/// function lives behind, and it is read through `service_common`'s one ARN parse, which
/// reports it only for an ARN OF LAMBDA whose Region field is a Region label: the value lands
/// in the authority of the endpoint URL, so a caller-supplied value outside that grammar must
/// not reach it. Anything else falls back to the Region the REQUEST addresses, which is where
/// the caller's own Lambda requests go.
///
/// The credentials are the emulator's own: they only sign this service's in-process calls and
/// are never put in a response or a log.
fn lambda_client(
    ctx: &OperationContext<'_>,
    region: &str,
    function_arn: &str,
) -> ::aws_sdk_lambda::Client {
    let region = ::service_common::arn::region_of(function_arn, LAMBDA_VENDOR).unwrap_or(region);
    let config = ::aws_sdk_lambda::Config::builder()
        .behavior_version(::aws_sdk_lambda::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_lambda::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://lambda.{region}.amazonaws.com"))
        // The transport is in-process: there is nothing to retry, time out or watch for a
        // stalled stream, and each of those would need a sleep implementation this client is
        // not given. The same goes for caching the identity: the credentials are handed over
        // directly.
        .retry_config(::aws_sdk_lambda::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_lambda::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_lambda::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_lambda::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_lambda::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::{
        brings_a_custom_metric, inaccessible_metric_lambda_message, metric_label,
        metric_lambda_arn, missing_metric_label_message, parse_entries,
    };

    /// RULE: an entry is one record of the JSONL input file, numbered from zero in the order
    /// the file lists them.
    ///
    /// The rows span what the format generalises over: several records, blank lines between
    /// them, a trailing newline, a file written as one JSON array, a record no reader can
    /// read, and an empty file.
    #[test]
    fn the_entries_are_the_records_of_the_input_file_in_order() {
        // (case, the file's text, the `customEvaluationMetricLabel` of each entry read)
        let rows: &[(&str, &str, &[Option<&str>])] = &[
            (
                "one record per line",
                "{\"customEvaluationMetricLabel\":\"first\"}\n\
                 {\"customEvaluationMetricLabel\":\"second\"}",
                &[Some("first"), Some("second")],
            ),
            (
                "blank lines between records and a trailing newline",
                "\n{\"customEvaluationMetricLabel\":\"first\"}\n\n\
                 {\"customEvaluationMetricLabel\":\"second\"}\n",
                &[Some("first"), Some("second")],
            ),
            (
                "the file written as one array of templates",
                "[{\"customEvaluationMetricLabel\":\"first\"},\
                 {\"customEvaluationMetricLabel\":\"second\"}]",
                &[Some("first"), Some("second")],
            ),
            (
                "a record carrying no label",
                "{\"templateText\":\"Summarise {{text}}\"}",
                &[None],
            ),
            (
                "a record carrying a blank label",
                "{\"customEvaluationMetricLabel\":\"   \"}",
                &[None],
            ),
            ("a record no JSON reader can read", "not json", &[None]),
            ("an empty file", "", &[]),
        ];
        for (case, text, expected) in rows {
            let entries = parse_entries(text);
            let labels: Vec<Option<&str>> = entries.iter().map(metric_label).collect();
            assert_eq!(
                labels, *expected,
                "case {case:?}: expected {expected:?}, got {labels:?}"
            );
        }
    }

    /// RULE: an entry brings an evaluation metric of the caller's own when it carries a
    /// model-as-a-judge configuration or a Lambda function to score with, and a member that
    /// is absent, `null` or blank brings none.
    #[test]
    fn a_custom_metric_is_what_the_entry_actually_carries() {
        // (case, the record, whether it brings a metric, the function it names)
        let rows: &[(&str, &str, bool, Option<&str>)] = &[
            (
                "a Lambda metric",
                "{\"evaluationMetricLambdaArn\":\
                 \"arn:aws:lambda:us-west-2:000000000000:function:score\"}",
                true,
                Some("arn:aws:lambda:us-west-2:000000000000:function:score"),
            ),
            (
                "a model-as-a-judge metric",
                "{\"customLLMJConfig\":{\"modelId\":\"amazon.nova-lite-v1:0\"}}",
                true,
                None,
            ),
            (
                "both members present as null",
                "{\"evaluationMetricLambdaArn\":null,\"customLLMJConfig\":null}",
                false,
                None,
            ),
            (
                "a blank function ARN",
                "{\"evaluationMetricLambdaArn\":\"\"}",
                false,
                None,
            ),
            (
                "no metric at all",
                "{\"templateText\":\"Summarise {{text}}\"}",
                false,
                None,
            ),
        ];
        for (case, record, brings, function) in rows {
            let entries = parse_entries(record);
            let entry = entries.first().expect("one record is one entry");
            let actual = brings_a_custom_metric(entry);
            assert_eq!(
                actual, *brings,
                "case {case:?}: expected {brings:?}, got {actual:?}"
            );
            let named = metric_lambda_arn(entry);
            assert_eq!(
                named, *function,
                "case {case:?}: expected {function:?}, got {named:?}"
            );
        }
    }

    /// RULE: the entries one read builds are bounded, so the number a submission can make this
    /// process hold is capped rather than left to the file.
    #[test]
    fn the_entries_one_read_builds_are_bounded() {
        let cap = super::super::model_invocation_run::MAX_INPUT_RECORDS;
        // (case, how many records the file carries)
        for (case, records) in [("one past the cap", cap + 1), ("far past the cap", cap * 2)] {
            let text = (0..records)
                .map(|index| format!("{{\"templateText\":\"t{index}\"}}"))
                .collect::<Vec<_>>()
                .join("\n");
            let read = parse_entries(&text).len();
            assert_eq!(
                read, cap,
                "case {case:?}: expected {cap} entries, got {read}"
            );
        }
    }

    /// RULE: the refusal for a metric function that is not there names the entry's index and
    /// the function the entry named — quoted where it states what could not be accessed, and
    /// at the version a reference to it resolves to where it states what was not found.
    ///
    /// The rows differ along what the rule generalises over: WHICH entry offends, and whether
    /// the named function carries no qualifier, the unpublished version, a published version,
    /// an alias, or is not an ARN at all.
    #[test]
    fn the_unreachable_function_refusal_names_the_entry_and_the_function_it_named() {
        // (case, the entry's index, the function the entry named, that function at the
        //  version a reference to it resolves to)
        let rows: &[(&str, usize, &str, &str)] = &[
            (
                "the first entry, an unqualified function ARN",
                0,
                "arn:aws:lambda:us-east-1:000000000000:function:score",
                "arn:aws:lambda:us-east-1:000000000000:function:score:$LATEST",
            ),
            (
                "a later entry",
                3,
                "arn:aws:lambda:eu-west-1:123456789012:function:judge",
                "arn:aws:lambda:eu-west-1:123456789012:function:judge:$LATEST",
            ),
            (
                "the entry already named the unpublished version",
                1,
                "arn:aws:lambda:us-east-1:000000000000:function:score:$LATEST",
                "arn:aws:lambda:us-east-1:000000000000:function:score:$LATEST",
            ),
            (
                "the entry named a published version",
                2,
                "arn:aws:lambda:us-east-1:000000000000:function:score:7",
                "arn:aws:lambda:us-east-1:000000000000:function:score:7",
            ),
            (
                "the entry named an alias",
                0,
                "arn:aws:lambda:us-east-1:000000000000:function:score:live",
                "arn:aws:lambda:us-east-1:000000000000:function:score:live",
            ),
            (
                "the entry named a bare function name, which resolves no version of its own",
                0,
                "score",
                "score:$LATEST",
            ),
        ];
        for (case, index, named, resolved) in rows {
            let message = inaccessible_metric_lambda_message(*index, named);
            let expected = format!(
                "Entry {index} evaluationMetricLambdaArn is not accessible: Cannot access \
                 Lambda function '{named}': Function not found: {resolved}"
            );
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// RULE: the label refusal names the entry's own index, and nothing else varies.
    #[test]
    fn the_label_refusal_names_the_entry_index() {
        for index in [0usize, 1, 9] {
            let message = missing_metric_label_message(index);
            let expected = format!(
                "Entry {index} customEvaluationMetricLabel cannot be null or empty when \
                 customLLMJConfig or evaluationMetricLambdaArn is provided"
            );
            assert_eq!(
                message, expected,
                "case {index}: expected {expected:?}, got {message:?}"
            );
        }
    }
}
