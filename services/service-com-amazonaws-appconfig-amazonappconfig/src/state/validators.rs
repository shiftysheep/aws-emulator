// SPDX-License-Identifier: CC0-1.0

//! A configuration profile's validators: the check the configuration data has to pass
//! before a call that puts it in service may proceed.
//!
//! "A validator provides a syntactic or semantic check to ensure the configuration that
//! you want to deploy functions as intended. To validate your application configuration
//! data, you provide a schema or an Amazon Web Services Lambda function that runs against
//! the configuration. The configuration deployment or update can only proceed when the
//! configuration data is valid" (`smithy_query(query="doc",shape="Validator")`). So a
//! profile's `Validators` are not metadata that merely round-trips: an operation AppConfig
//! documents as validating a configuration runs EVERY validator the profile carries against
//! the candidate version's content before it does anything, and a validator that reports
//! the content non-compliant refuses that call with `BadRequestException` (HTTP 400),
//! leaving nothing behind.
//!
//! A validator's `Content` is "either the JSON Schema content or the Amazon Resource Name
//! (ARN) of an Lambda function"
//! (`smithy_query(query="doc",shape="Validator",member="Content")`), one per
//! `ValidatorType`:
//!
//! * `LAMBDA` — the `Content` names a function, invoked synchronously with the candidate
//!   configuration; a function that answers an error has found the content non-compliant,
//!   which is the verdict that refuses the call. The refusal RELAYS that invocation's own
//!   result — the `FunctionError` it signalled, the `LogResult` it carried and the response
//!   payload, which for a run that raised is the error document the function's runtime wrote
//!   (`super::extension_actions::Failure::invocation_result`) — because the verdict is the
//!   function's, not this service's: a caller reads the error its own validator reported.
//!   The invocation goes through the one Lambda
//!   seam this crate has ([`super::extension_actions::invoke_function`]), over the
//!   in-process callback, so the function invoked is the one the emulator's own Lambda
//!   service holds and no socket leaves the machine. It is bounded by
//!   [`LAMBDA_CHECK_BUDGET`], which is what a gated call waits on a function that never
//!   answers, since the client the invocation is made with disables its own timeouts.
//!
//!   AppConfig makes that invocation as its own service principal, so a function it MAY NOT
//!   invoke is checked for before it is attempted
//!   ([`super::validator_invocation_grant`]): a `Content` naming no function of this
//!   account, or one whose resource-based policy grants that principal no
//!   `lambda:InvokeFunction`, leaves the configuration unchecked and so refuses the call it
//!   gates.
//!
//!   Where the refusal is AppConfig's OWN rather than the function's relayed answer, it is
//!   worded as AppConfig words it ([`invocation_failure_message`]): the fixed text naming
//!   the function that was called, then the clause of the class the invocation failed in —
//!   the validator budget it overran ([`VALIDATOR_TIMEOUT_CLAUSE`]) or the permission it was
//!   not given ([`ACCESS_DENIED_CLAUSE`]).
//! * `JSON_SCHEMA` — the `Content` is a JSON Schema document, and the verdict is whether
//!   the candidate configuration satisfies it, decided in process by the `boon` evaluator
//!   ([`json_schema_rejection`]). The evaluation resolves no schema resource beyond the
//!   validator's own document ([`NoSchemaResources`]), and it is BOUNDED on every axis a
//!   caller controls, because both documents are caller-stored:
//!
//!   * size — the schema is `Validator$Content` (`length 0..32768`) and the candidate is a
//!     stored hosted version, capped where it is stored;
//!   * depth and breadth — a schema deeper than [`MAX_SCHEMA_DEPTH`] or holding more JSON
//!     nodes than [`MAX_SCHEMA_NODES`] is not evaluated, which is what rules out the
//!     nested-combinator schema whose cost grows with its own depth rather than its size;
//!   * references — a schema carrying more reference keywords than [`MAX_SCHEMA_REFS`] is
//!     not evaluated either: a reference makes the schema a graph rather than a tree, so one
//!     subschema can be walked once per path that reaches it. Every form counts
//!     ([`REFERENCE_KEYWORDS`]), because a schema that declares a dialect is read under it;
//!   * steps — a schema node is visited at most once per document node per such path, so
//!     [`MAX_EVALUATION_PAIRS`] caps the PRODUCT of the two node counts and the paths the
//!     schema's refs can unfold into, rather than each factor alone;
//!   * wall clock — the compile and the apply run on a blocking thread under
//!     [`SCHEMA_CHECK_BUDGET`], so they occupy no async worker and no request waits on them
//!     for longer than that. The budget bounds the WAIT; what bounds the WORK is the four
//!     bounds above, because a blocking task cannot be cancelled and so runs to completion
//!     after the request it was serving has been answered.
//!
//!   A check that cannot be completed inside those bounds has NOT shown the configuration
//!   valid, so it refuses the call it gates with this service's own validator-rejection
//!   message — the same way a `LAMBDA` invocation that does not answer inside its budget
//!   does — rather than letting an unchecked configuration through.
//!
//!   Nor is a `Content` that is no JSON Schema document at all — text that does not parse as
//!   JSON, such as a function ARN pasted into a `JSON_SCHEMA` entry, or a JSON document the
//!   evaluator cannot build a schema from — a check that admits the configuration: there is
//!   no schema to apply, so the call it gates is refused with the schema AppConfig could not
//!   build echoed back to the caller that stored it ([`unbuildable_schema_message`]).
//!
//! A `LAMBDA` entry's `Content` is read as an ARN BEFORE the profile that would carry it is
//! written, which is a rule about the request rather than a verdict about a configuration:
//! see [`first_content_rejection`]. A profile AppConfig refused to create carries no
//! validator at all, so nothing here ever runs for it.
//!
//! A `LAMBDA` validator whose invocation does not happen at all — as opposed to happening
//! and answering an error — yields NO verdict and does not refuse the call it gates, for the
//! reason [`super::extension_actions::Failure::refuses_the_call`] gives: nothing is known
//! about what the function would have reported, and a refusal reported for it would be a
//! verdict no validator gave. A `JSON_SCHEMA` validator is not in that position: whether its
//! `Content` is a schema is decided here, from the stored document alone.

use std::time::Duration;

use ::serde_json::{Map, Value};

use crate::ops::types::Validator;

use super::extension_actions::{encoded, invoke_function, Failure, LAMBDA_ARN_NAMESPACE};
use super::validator_invocation_grant::{invocation_grant, InvocationGrant};

/// The `ValidatorType` values the model lists (`VALIDATOR_TYPE_VALUES` in
/// `crate::ops::types`), each spelled once here because the evaluation keys off it.
pub const JSON_SCHEMA: &str = "JSON_SCHEMA";
/// See [`JSON_SCHEMA`].
pub const LAMBDA: &str = "LAMBDA";

/// Where an account id sits among the colon-separated fields an ARN is written with
/// (`service_common::arn::ARN_FIELDS`): the account is the second to last of them, the
/// resource being the last.
const ACCOUNT_FIELD_INDEX: usize = ::service_common::arn::ARN_FIELDS - 2;

/// The refusal a request's `Validators` earn before the configuration profile that would
/// carry them is written, or `None` when every entry names what its `Type` says it does.
///
/// A `LAMBDA` validator's `Content` is "the Amazon Resource Name (ARN) of an Lambda
/// function" (`smithy_query(query="doc",shape="Validator",member="Content")`), so AppConfig
/// reads it as an ARN when the profile is WRITTEN and not only when the validator runs: an
/// entry whose account field is no Amazon Web Services account id — twelve digits, as
/// `service_common::arn::is_account_id` states it — names no function, and the call that
/// carried it is refused with `BadRequestException` (HTTP 400) having stored nothing.
///
/// The account field is read by POSITION rather than through the whole-ARN parse
/// (`service_common::arn::parse`), because the account id is the one thing AppConfig states
/// about this member: a `Content` that is no ARN at all — JSON Schema text pasted into a
/// `LAMBDA` entry, whose first field is not `arn` — is refused for the account id it does
/// not carry and for nothing else, so the field is what the rule is about and a value is
/// never refused here for failing a test whose reason AppConfig does not give. The ARN's
/// other fields are deliberately NOT read either: which function the ARN names is resolved
/// where the validator RUNS ([`lambda_rejection`]), and a refusal naming a field AppConfig
/// reports nothing about would be wording this service invented.
///
/// A `JSON_SCHEMA` entry's `Content` is a schema document rather than an ARN, so this rule
/// does not touch it: whether it compiles is the verdict its own check gives
/// ([`json_schema_rejection`]).
pub fn first_content_rejection(validators: &[Validator]) -> Option<String> {
    validators
        .iter()
        .filter(|validator| validator.r#type == LAMBDA)
        .find(|validator| !names_an_account(&validator.content))
        .map(|validator| not_an_account_arn(&validator.content))
}

/// Whether `content` carries an account id in the ARN field an account id sits in.
fn names_an_account(content: &str) -> bool {
    content
        .split(':')
        .nth(ACCOUNT_FIELD_INDEX)
        .is_some_and(::service_common::arn::is_account_id)
}

/// How AppConfig refuses a `LAMBDA` validator whose `Content` carries no account id: the
/// value the request submitted, echoed back to the caller that submitted it, and the field
/// an ARN naming a function cannot be without.
fn not_an_account_arn(content: &str) -> String {
    format!("ARN {content} is invalid due to not containing a twelve digit account ID.")
}

/// How long one `LAMBDA` check may wait for the function's answer.
///
/// The client the invocation is made with disables its own timeouts — there is no network
/// behind it to time out — so this is what bounds the gated call's wait on a function that
/// never answers. The span is AppConfig's OWN published validator timeout, which the service
/// states in the refusal of a validator that overran it ([`VALIDATOR_TIMEOUT_CLAUSE`]:
/// "Execution did not complete before the validator timeout of 15000 milliseconds"), so the
/// budget and the figure a caller is told cannot drift apart.
const LAMBDA_CHECK_BUDGET: Duration = Duration::from_millis(15_000);

/// How long one `JSON_SCHEMA` check may spend compiling the schema and applying it to the
/// candidate configuration.
///
/// The evaluator has no step budget of its own, so this is the wall clock that bounds the
/// gated call's WAIT on it; the work itself is bounded by the shape bounds above, since a
/// blocking task cannot be cancelled. The work runs on a BLOCKING thread, so it occupies no
/// async worker. EMULATOR-chosen, the same span the `LAMBDA` check waits: no published
/// AppConfig limit covers it.
const SCHEMA_CHECK_BUDGET: Duration = Duration::from_secs(5);

/// The deepest a validator's schema may nest for this emulator to evaluate it.
///
/// A schema's cost against one document node grows with the schema's own NESTING — a
/// combinator (`anyOf`, `allOf`, `oneOf`) nested inside another is applied inside it — so a
/// small document can describe a very deep evaluation. This bounds that nesting, far deeper
/// than a configuration schema an operator writes. EMULATOR-chosen: no published AppConfig
/// limit covers it.
const MAX_SCHEMA_DEPTH: usize = 24;

/// The most JSON nodes a validator's schema may hold for this emulator to evaluate it.
///
/// `Validator$Content` is `length 0..32768`, which bounds the schema's nodes only loosely;
/// this bounds them directly, so the per-document-node cost of the evaluation is known
/// before it starts. EMULATOR-chosen: no published AppConfig limit covers it.
const MAX_SCHEMA_NODES: usize = 4096;

/// The most reference keywords a validator's schema may carry for this emulator to evaluate
/// it.
///
/// A reference is what makes a schema a graph rather than a tree: a referenced subschema is
/// evaluated once per PATH that reaches it, so a chain of subschemas each naming the next
/// twice unfolds into `2^refs` walks of the schema while the document itself stays small and
/// shallow. Bounding the references is what keeps that unfolding finite before anything
/// runs, and its factor is carried into [`MAX_EVALUATION_PAIRS`]. A configuration schema an
/// operator writes reuses a handful of definitions, far inside this. EMULATOR-chosen: no
/// published AppConfig limit covers it.
const MAX_SCHEMA_REFS: usize = 8;

/// The most `(schema node, document node)` pairs one check may have to consider.
///
/// A schema that is a tree visits each of its nodes at most once per document node it
/// applies to, so the PRODUCT of the two node counts bounds the keyword evaluations the
/// check performs — which is the step budget the evaluator itself does not offer. Bounding
/// each count alone would not: a small schema against a large document, or the reverse,
/// multiplies out. A schema carrying REFERENCES is not a tree, so its node count enters that
/// product multiplied by the `2^refs` paths those references can unfold into
/// ([`MAX_SCHEMA_REFS`]), which is what makes this a bound rather than an estimate.
/// EMULATOR-chosen: no published AppConfig limit covers it.
const MAX_EVALUATION_PAIRS: usize = 50_000_000;

/// The longest validator report a refusal carries, in characters.
///
/// What a validator reports grows with the configuration it was run against rather than
/// with what a client needs to read; the `Message` member carries the head of it.
const MAX_DETAIL_CHARS: usize = 1024;

/// The longest RELAYED invocation result a refusal carries, in characters.
///
/// A relayed result is the invocation's own answer, so it is carried as that answer reads
/// rather than summarised; this bounds only how much of it one `Message` carries, because
/// what a function's error document holds grows with the handler's own traceback. Wider
/// than [`MAX_DETAIL_CHARS`]: the whole of the document is the verdict a caller reads.
const MAX_RELAYED_RESULT_CHARS: usize = 4096;

/// The configuration version a profile's validators are run against: what each validator
/// is handed, and what the refusal of a non-compliant one names.
#[derive(Debug, Clone, Copy)]
pub struct Candidate<'a> {
    /// The application the configuration profile belongs to.
    pub application_id: &'a str,
    /// The configuration profile whose validators are being run.
    pub configuration_profile_id: &'a str,
    /// The version under validation, as the caller named it — a version number or a
    /// version label, the two spellings `ConfigurationVersion` documents: a validator is
    /// handed the version the call it gates asked for, whichever of them that is, while the
    /// CONTENT it is handed is the resolved version's own.
    pub configuration_version: &'a str,
    /// The profile's `LocationUri`: "information about the source location of the
    /// configuration", which the event a `LAMBDA` validator is handed carries.
    pub location_uri: &'a str,
    /// The configuration bytes a consumer of this profile would be served for that
    /// version, read through the same projection the data plane serves
    /// ([`super::ConfigurationProfile::served_content`]) — a validator checks what would
    /// go into service, not a different document.
    pub content: &'a [u8],
}

/// The first non-compliant verdict `validators` give for `candidate`, as the `Message` of
/// the `BadRequestException` the gated call is refused with; `None` when no validator
/// reported the content non-compliant.
///
/// The validators are run in the order the profile carries them and the first verdict is
/// answered, so a call is refused for the first check it failed rather than for the last.
pub async fn first_rejection(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    validators: &[Validator],
    candidate: &Candidate<'_>,
    request_region: &str,
) -> Option<String> {
    for validator in validators {
        let rejection = match validator.r#type.as_str() {
            LAMBDA => {
                lambda_rejection(callback, &validator.content, candidate, request_region).await
            }
            JSON_SCHEMA => json_schema_rejection(&validator.content, candidate).await,
            // A `Type` outside the model's `ValidatorType` enum is refused by the boundary
            // validator before any handler stores it, so there is no check to run for one.
            _ => None,
        };
        if rejection.is_some() {
            return rejection;
        }
    }
    None
}

/// The verdict a `LAMBDA` validator gives: whether the function the validator's `Content`
/// names, invoked with the candidate configuration, reports an error.
async fn lambda_rejection(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    function: &str,
    candidate: &Candidate<'_>,
    request_region: &str,
) -> Option<String> {
    // The function is reached in the Region its own ARN names, falling back to the Region
    // this request was signed for — the same resolution an extension action's target gets.
    let region = ::service_common::arn::region_of(function, LAMBDA_ARN_NAMESPACE)
        .unwrap_or(request_region);
    // AppConfig invokes a validator as its OWN service principal, so whether it may invoke
    // this function is the function's own resource-based policy's answer — read before the
    // invocation is attempted, because a function AppConfig cannot invoke leaves the
    // configuration unchecked and a "validated" verdict for it would be one no check
    // produced. The invocation is made for this configuration profile, which is the
    // resource of AppConfig's a grant scoped to one is scoped to.
    let source_arn = super::configuration_profile_arn(
        request_region,
        candidate.application_id,
        candidate.configuration_profile_id,
    );
    if invocation_grant(callback, region, function, &source_arn).await == InvocationGrant::Denied {
        return Some(invocation_failure_message(function, ACCESS_DENIED_CLAUSE));
    }
    let event = validator_event(candidate).to_string();
    match ::tokio::time::timeout(
        LAMBDA_CHECK_BUDGET,
        invoke_function(callback, function, region, event),
    )
    .await
    {
        // The function ran and reported no error: it found the content compliant. What it
        // RETURNED is not read — a validator reports a verdict, it does not rewrite the
        // configuration.
        Ok(Ok(_)) => None,
        Ok(Err(failure)) if failure.refuses_the_call() => Some(match &failure.invocation_result {
            // The function RAN and answered an error: that answer IS the verdict, so the
            // refusal relays the invocation's own result rather than restating it in a
            // sentence of this service's — a caller reads the error its own validator
            // reported, down to the error document the function's runtime wrote.
            Some(result) => relayed(result),
            // The invocation failed without a run of the function's own answering
            // anything, so there is no result to relay and the refusal is AppConfig's own,
            // in AppConfig's own words.
            None => invocation_failure_message(function, &failed_invocation_clause(&failure)),
        }),
        // The invocation did not happen at all; see this module's own documentation.
        Ok(Err(_)) => None,
        // The invocation happened and did not answer inside the validator budget, which is an
        // invocation that failed rather than one that was never made: the configuration was
        // not shown valid, so the call it gates is refused.
        Err(_) => Some(invocation_failure_message(
            function,
            &validator_timeout_clause(),
        )),
    }
}

/// The fixed text every refusal AppConfig words ITSELF for a `LAMBDA` validator opens with,
/// before the clause of the class the invocation failed in.
///
/// The one variable part is the function that was called, as the profile's validator
/// `Content` names it; nothing of the configuration under validation goes in, because what
/// failed is the call to the function rather than a verdict about a version.
const CALLING_LAMBDA_FUNCTION: &str = "Error when calling lambda function";

/// The clause AppConfig states when AppConfig may not invoke the function at all: the
/// permission that is missing, naming the service principal the grant has to be made to and
/// the kind of permission it has to be ([`super::validator_invocation_grant`]). Fixed text —
/// it names neither the account nor the policy it read.
const ACCESS_DENIED_CLAUSE: &str = "Access denied. Please supply appconfig.amazonaws.com with \
                                    resource permissions to lambda function";

/// The clause AppConfig states when the invocation was made and did not answer inside the
/// validator budget: the budget itself, in milliseconds, which is [`LAMBDA_CHECK_BUDGET`]
/// rendered rather than a second spelling of it.
fn validator_timeout_clause() -> String {
    format!(
        "Execution did not complete before the validator timeout of {} milliseconds.",
        LAMBDA_CHECK_BUDGET.as_millis()
    )
}

/// How AppConfig refuses a call whose `LAMBDA` validator it could not get a verdict from:
/// the fixed text naming the function that was called, then `clause`.
fn invocation_failure_message(function: &str, clause: &str) -> String {
    format!("{CALLING_LAMBDA_FUNCTION} {function}. {clause}")
}

/// The error codes AWS Lambda answers for an invocation AppConfig MAY NOT make — a function
/// this account does not hold, and one the caller is not permitted to invoke — each of which
/// is the invoke-permission class whatever the policy read before it established
/// ([`ACCESS_DENIED_CLAUSE`]).
const CANNOT_INVOKE_CODES: &[&str] = &["ResourceNotFoundException", "AccessDeniedException"];

/// The clause a refusal carries for an invocation that failed without the function's own run
/// answering anything: the permission class for a failure that says AppConfig may not invoke
/// it ([`CANNOT_INVOKE_CODES`]), and otherwise the error Lambda itself answered, with the
/// request id of the call when its answer carried one — the same two facts this service
/// reports for a failed extension action
/// (`super::extension_actions::ActionTarget::refusal_message`).
fn failed_invocation_clause(failure: &Failure) -> String {
    if CANNOT_INVOKE_CODES.contains(&failure.code.as_str()) {
        return ACCESS_DENIED_CLAUSE.to_string();
    }
    let mut clause = summarised(&failure.detail);
    if let Some(request_id) = &failure.request_id {
        clause.push_str(&super::extension_actions::lambda_request_id_clause(request_id));
    }
    clause
}

/// The event a `LAMBDA` validator's function is handed: the resources the configuration
/// belongs to, the version under validation, its content base64-encoded and the location
/// the configuration is held at, keyed as the AppConfig User Guide's validator page
/// documents them — the page the model's `Validator` shape links to.
fn validator_event(candidate: &Candidate<'_>) -> Value {
    Value::Object(Map::from_iter([
        (
            "applicationId".to_string(),
            Value::from(candidate.application_id),
        ),
        (
            "configurationProfileId".to_string(),
            Value::from(candidate.configuration_profile_id),
        ),
        (
            "configurationVersion".to_string(),
            Value::from(candidate.configuration_version),
        ),
        ("content".to_string(), Value::from(encoded(candidate.content))),
        ("uri".to_string(), Value::from(candidate.location_uri)),
    ]))
}

/// How AppConfig refuses a call whose candidate configuration a `JSON_SCHEMA` validator
/// could not be run against: derived from the request — the version and profile the
/// validator ran against, the type of validator that gave the verdict, and the detail it
/// gave.
///
/// A `LAMBDA` validator's own refusals are worded by [`invocation_failure_message`], the
/// fixed text AppConfig states around the function it called.
fn rejection_message(candidate: &Candidate<'_>, validator_type: &str, detail: &str) -> String {
    format!(
        "Configuration version '{}' of configuration profile '{}' did not pass the \
         {validator_type} validator: {detail}",
        candidate.configuration_version, candidate.configuration_profile_id
    )
}

/// The verdict a `JSON_SCHEMA` validator gives: whether the candidate configuration
/// satisfies the JSON Schema document the validator's `Content` holds.
///
/// A `Content` that is no JSON Schema document — text that does not parse as JSON, or a JSON
/// document the evaluator cannot build a schema from — leaves the candidate unchecked, so it
/// refuses the call it gates ([`unbuildable_schema_message`]) rather than reporting a
/// configuration no schema was ever applied to as valid. A candidate that is not a JSON
/// document is handed to the schema as the JSON string its text is, so the verdict on it —
/// and the diagnostic a refusal of it carries — is the schema's own.
///
/// Every bound this check runs under is applied here, in the order that puts the cheapest
/// first: the schema's own shape ([`MAX_SCHEMA_DEPTH`], [`MAX_SCHEMA_NODES`]), then the
/// steps the two documents together imply ([`MAX_EVALUATION_PAIRS`]), then the wall clock
/// ([`SCHEMA_CHECK_BUDGET`]) over the evaluation itself, which runs on a blocking thread so
/// no async worker is occupied by it. A check that cannot be completed inside them refuses
/// the call it gates: the configuration was not shown valid.
async fn json_schema_rejection(
    schema_document: &str,
    candidate: &Candidate<'_>,
) -> Option<String> {
    let schema: Value = match ::serde_json::from_str(schema_document) {
        Ok(schema) => schema,
        // The `Content` is not even a JSON document, so there is no schema to build and
        // nothing to apply: the refusal carries the parser's own account of what it read,
        // the way a keyword finding carries the evaluator's own.
        Err(unparseable) => {
            return Some(unbuildable_schema_message(
                schema_document,
                &summarised(&unparseable.to_string()),
            ))
        }
    };
    let shape = measured(&schema);
    if shape.depth > MAX_SCHEMA_DEPTH
        || shape.nodes > MAX_SCHEMA_NODES
        || shape.refs > MAX_SCHEMA_REFS
    {
        tracing::warn!(
            schema_depth = shape.depth,
            schema_nodes = shape.nodes,
            schema_refs = shape.refs,
            "a configuration profile's JSON_SCHEMA validator carries a schema beyond the \
             shape this emulator evaluates"
        );
        return Some(rejection_message(candidate, JSON_SCHEMA, UNEVALUABLE_SCHEMA));
    }

    let instance = match ::serde_json::from_slice::<Value>(candidate.content) {
        Ok(document) => document,
        // Content that is not a JSON document is still HANDED to the schema, as the text it
        // is: the diagnostic a refusal carries is the schema library's own, so what a
        // caller is told is which instance type was seen and which the schema allows,
        // rather than a sentence this emulator wrote about the document being unreadable.
        // A JSON string is the one value such content is, so that is the instance the
        // schema is applied to — and bytes that are not text at all have no such value, so
        // they keep the finding below.
        Err(_) => match ::std::str::from_utf8(candidate.content) {
            Ok(text) => Value::String(text.to_string()),
            Err(_) => {
                return Some(schema_violation_message(
                    schema_document,
                    NOT_A_JSON_DOCUMENT,
                    ROOT_NODE,
                ))
            }
        },
    };
    let instance_nodes = measured(&instance).nodes;
    // A reference lets one subschema be reached by several paths, so the schema's node count
    // enters the step bound multiplied by the paths its references can unfold into.
    let unfolded = shape.nodes.saturating_mul(1 << shape.refs);
    if unfolded.saturating_mul(instance_nodes) > MAX_EVALUATION_PAIRS {
        tracing::warn!(
            schema_nodes = shape.nodes,
            schema_refs = shape.refs,
            instance_nodes,
            "a JSON_SCHEMA check would consider more node pairs than this emulator evaluates"
        );
        return Some(rejection_message(candidate, JSON_SCHEMA, BEYOND_STEP_BUDGET));
    }

    let url = validator_schema_url(candidate);
    // The compile and the apply are synchronous and have no yield point, so they run on a
    // blocking thread: the request waits on them for at most the budget, and the async
    // worker that serves it is never occupied by them.
    let evaluated = ::tokio::time::timeout(
        SCHEMA_CHECK_BUDGET,
        ::tokio::task::spawn_blocking(move || evaluate(schema, instance, url)),
    )
    .await;
    match evaluated {
        Ok(Ok(SchemaVerdict::Violation { finding, node })) => {
            Some(schema_violation_message(schema_document, &finding, &node))
        }
        Ok(Ok(SchemaVerdict::Compliant)) => None,
        // The `Content` parses as JSON and still is no schema this evaluator can build one
        // from, so no schema was applied to the candidate and it was not shown valid: the
        // call it gates is refused, carrying the evaluator's own account of what it could
        // not build.
        Ok(Ok(SchemaVerdict::Unbuildable { original })) => Some(unbuildable_schema_message(
            schema_document,
            &summarised(&original),
        )),
        // The evaluation did not finish inside the budget, or the thread it ran on did not
        // come back with an answer. Either way the configuration was NOT shown valid, so
        // the call it gates is refused — the same reading the `LAMBDA` arm gives an
        // invocation that was made and did not answer in time.
        Ok(Err(_)) | Err(_) => {
            tracing::warn!(
                "a JSON_SCHEMA check did not answer inside the budget this emulator allows"
            );
            Some(rejection_message(candidate, JSON_SCHEMA, BEYOND_TIME_BUDGET))
        }
    }
}

/// What applying one schema to one document reported.
#[derive(Debug)]
enum SchemaVerdict {
    /// The document satisfies the schema.
    Compliant,
    /// It does not: the finding about the violating node, and the node.
    Violation { finding: String, node: String },
    /// The `Content` is no JSON Schema this evaluator can build a schema from, so the
    /// candidate was never checked against anything. Carries the evaluator's own account of
    /// why, which the refusal relays.
    Unbuildable { original: String },
}

/// Compile `schema` and apply it to `instance`. Synchronous and owned: the caller runs this
/// on a blocking thread under a wall-clock budget, so it borrows nothing from the request.
fn evaluate(schema: Value, instance: Value, url: String) -> SchemaVerdict {
    let mut compiler = ::boon::Compiler::new();
    // The only schema resource is the validator's own document; see [`NoSchemaResources`].
    compiler.use_loader(Box::new(NoSchemaResources));
    compiler.set_default_draft(VALIDATOR_SCHEMA_DRAFT);
    if let Err(unbuildable) = compiler.add_resource(&url, schema) {
        return SchemaVerdict::Unbuildable {
            original: unbuildable.to_string(),
        };
    }
    let mut schemas = ::boon::Schemas::new();
    let compiled = match compiler.compile(&url, &mut schemas) {
        Ok(compiled) => compiled,
        Err(unbuildable) => {
            return SchemaVerdict::Unbuildable {
                original: unbuildable.to_string(),
            }
        }
    };
    match schemas.validate(&instance, compiled) {
        Ok(()) => SchemaVerdict::Compliant,
        Err(failed) => {
            let (finding, node) = violation(&failed, &instance);
            SchemaVerdict::Violation { finding, node }
        }
    }
}

/// How deep `document` nests, how many JSON nodes it holds and how many `$ref` keywords it
/// carries — what the bounds on one check are decided from.
///
/// Iterative, and bounded by the document itself: every node is visited once, and the
/// document is one a `Create`/`Update` call had to store before this runs.
fn measured(document: &Value) -> DocumentShape {
    let mut pending: Vec<(&Value, usize)> = vec![(document, 1)];
    let mut shape = DocumentShape::default();
    while let Some((value, level)) = pending.pop() {
        shape.nodes += 1;
        shape.depth = shape.depth.max(level);
        match value {
            Value::Object(members) => {
                shape.refs += members
                    .keys()
                    .filter(|key| REFERENCE_KEYWORDS.contains(&key.as_str()))
                    .count();
                pending.extend(members.values().map(|member| (member, level + 1)));
            }
            Value::Array(items) => {
                pending.extend(items.iter().map(|item| (item, level + 1)));
            }
            _ => {}
        }
    }
    shape
}

/// What [`measured`] reports about one document.
#[derive(Debug, Default)]
struct DocumentShape {
    /// The deepest nesting level in it, the root counting as one.
    depth: usize,
    /// How many JSON nodes it holds.
    nodes: usize,
    /// How many reference keywords it carries — the ones that make a schema a graph.
    refs: usize,
}

/// Every keyword a schema names another subschema with, counted by [`measured`] because
/// each of them is what can make the evaluation walk one subschema more than once.
///
/// All of the forms, not just `$ref`: a schema that DECLARES a dialect is read under that
/// dialect, and `$dynamicRef` (2020-12) and `$recursiveRef` (2019-09) re-apply a subschema
/// to the same instance node exactly as `$ref` does — so a bound that counted only `$ref`
/// would be escaped by a schema that declares a newer dialect.
const REFERENCE_KEYWORDS: [&str; 3] = ["$ref", "$dynamicRef", "$recursiveRef"];

/// The detail a refusal carries when the validator's schema is outside the shape this
/// emulator evaluates. It describes the CONDITION only: the schema itself is a sensitive
/// member, and it is not reflected into this refusal or into the log.
const UNEVALUABLE_SCHEMA: &str = "the schema nests deeper, or holds more elements, than \
                                  this emulator evaluates, so the configuration was not \
                                  shown valid";

/// See [`UNEVALUABLE_SCHEMA`]: the detail for a check whose schema and configuration would
/// together take more evaluation steps than this emulator performs.
const BEYOND_STEP_BUDGET: &str = "applying the schema to this configuration would take \
                                  more steps than this emulator performs, so the \
                                  configuration was not shown valid";

/// See [`UNEVALUABLE_SCHEMA`]: the detail for a check that did not answer inside the budget.
const BEYOND_TIME_BUDGET: &str = "the schema could not be applied to this configuration \
                                  inside the time this emulator allows, so the \
                                  configuration was not shown valid";

/// The schema resources a compiled schema resolves a `$ref` against: NOTHING but the
/// document the compilation was handed.
///
/// A validator's `Content` is a document any caller stores and `$ref` is a dynamic
/// resolution mechanism, so a schema could name a resource by any URL — including a `file:`
/// one. Registering this as the compiler's loader REPLACES the one it comes with, so a
/// reference the compiled document does not satisfy resolves to an error instead of
/// reaching the host's filesystem or network. `pub(crate)` because the feature-flags
/// attribute-constraint check compiles a schema through the same evaluator and resolves
/// just as little ([`super::feature_flags`]).
#[derive(Debug)]
pub(crate) struct NoSchemaResources;

impl ::boon::UrlLoader for NoSchemaResources {
    fn load(&self, _url: &str) -> Result<Value, Box<dyn ::std::error::Error>> {
        // The reference itself is part of the validator's `Content`, which the model marks
        // sensitive, so it is not written to the log: that a reference was not resolved is
        // what a developer needs here, and the document that carried it travels only in the
        // refusal the gated call answers with.
        tracing::warn!(
            "a configuration profile's JSON_SCHEMA validator references a schema resource \
             outside its own document, which this emulator resolves nothing for"
        );
        Err("this emulator resolves no schema resource outside the validator's own \
             document"
            .into())
    }
}

/// The dialect a validator's schema that declares no `$schema` of its own is read under:
/// AppConfig's configuration-validator documentation names JSON Schema version 4.x as what
/// a `JSON_SCHEMA` validator carries. A document that DOES declare a dialect keeps it, so a
/// draft-07 schema is evaluated as draft 07.
const VALIDATOR_SCHEMA_DRAFT: ::boon::Draft = ::boon::Draft::V4;

/// The node a violation of the candidate document as a WHOLE is reported at, written as the
/// root JSON pointer.
const ROOT_NODE: &str = "/";

/// The finding a candidate that is no TEXT at all earns: there is no schema keyword to
/// report, because the bytes the schema would be applied to are not a JSON document and not
/// a JSON string either. Content that IS text is handed to the schema as that string, so
/// the finding reported for it is the schema library's own.
const NOT_A_JSON_DOCUMENT: &str = "the configuration is not a JSON document";

/// The URL the validator's schema document is compiled as a resource under: the profile
/// whose validator it is, which is the only resource the evaluation resolves.
fn validator_schema_url(candidate: &Candidate<'_>) -> String {
    format!(
        "https://appconfig.amazonaws.com/applications/{}/configurationprofiles/{}/validators",
        candidate.application_id, candidate.configuration_profile_id
    )
}

/// The one violation a refusal reports: the finding about the node, and the node itself.
///
/// A schema applied to a document can fail in several places at once and the refusal
/// carries one text, so the report is of the DEEPEST first finding — the keyword that was
/// applied to the most specific node — which is the one that names the member a caller has
/// to change. `instance` is the document the schema was applied to, which is where the
/// VALUE a finding reports comes from: the evaluator reports where it failed, and the
/// report names what was there.
fn violation(failed: &::boon::ValidationError, instance: &Value) -> (String, String) {
    let leaf = deepest(failed);
    let node = leaf.instance_location.to_string();
    let offending = instance_value(instance, &leaf.instance_location);
    let node = if node.is_empty() {
        ROOT_NODE.to_string()
    } else {
        node
    };
    (finding(&leaf.kind, offending), node)
}

/// The value `location` names in `document`, which is the instance value a finding about
/// that node reports; `None` when the location names nothing in it.
///
/// Walked over the location's own tokens rather than over its rendering, so a member whose
/// name carries a JSON-pointer metacharacter resolves to the member it names.
fn instance_value<'v>(
    document: &'v Value,
    location: &::boon::InstanceLocation<'_>,
) -> Option<&'v Value> {
    let mut value = document;
    for token in &location.tokens {
        value = match token {
            ::boon::InstanceToken::Prop(name) => value.get(name.as_ref())?,
            ::boon::InstanceToken::Item(index) => value.get(*index)?,
        };
    }
    Some(value)
}

/// The deepest cause of `failed`: a schema that fails through a reference or a subschema
/// reports the keyword that actually failed under the keyword that led to it.
///
/// Iterative rather than recursive: the depth of the report follows the nesting of the
/// stored schema, so walking it must not grow the stack with it.
fn deepest<'a>(failed: &'a ::boon::ValidationError) -> &'a ::boon::ValidationError<'a, 'a> {
    let mut leaf = failed;
    while let Some(cause) = leaf.causes.first() {
        leaf = cause;
    }
    leaf
}

/// The finding about the violating node, as the json-schema validator AppConfig embeds
/// reports it: the fixed text of the keyword that failed, then the instance value that
/// failed it and what the keyword required, each rendered as the JSON value it is
/// ([`reported_value`]).
///
/// Two keyword classes have recorded wording — a type mismatch, which names the instance's
/// own primitive type beside the ones the schema allows, and an `enum` violation, which
/// names the instance value that was rejected beside the possibilities the schema lists.
/// Every other keyword is reported with the evaluator's own finding, which names the
/// keyword that failed and what it wanted — a template invented per keyword here would be
/// wording no validator produced.
fn finding(kind: &::boon::ErrorKind, offending: Option<&Value>) -> String {
    match (kind, offending) {
        (::boon::ErrorKind::Type { got, want }, _) => format!(
            "instance type ({got}) does not match any allowed primitive type (allowed: [{}])",
            want.iter()
                .map(|allowed| reported_value(&Value::String(allowed.to_string())))
                .collect::<Vec<String>>()
                .join(",")
        ),
        // The value the schema's `enum` did not admit, then that `enum`'s own entries: both
        // come from the documents the evaluation ran over, the first from the candidate
        // configuration and the second from the validator's schema.
        (::boon::ErrorKind::Enum { want }, Some(got)) => format!(
            "instance value ({}) not found in enum (possible values: [{}])",
            reported_value(got),
            want.iter()
                .map(reported_value)
                .collect::<Vec<String>>()
                .join(",")
        ),
        (other, _) => other.to_string(),
    }
}

/// One JSON value as the embedded validator's report carries it: the value's own JSON text,
/// with its quotes and backslashes ESCAPED, because the report is a document that was quoted
/// once already by the time it reaches the `Message`.
///
/// So a string value appears in quotes and a number, array or object as the JSON it is —
/// what the report names is the value, not a sentence about it.
fn reported_value(value: &Value) -> String {
    value
        .to_string()
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
}

/// How AppConfig refuses a call whose candidate configuration a `JSON_SCHEMA` validator
/// reported non-compliant.
///
/// The schema document is echoed as the profile carries it, and the bracketed report is
/// derived from the candidate and that schema: the finding about the violating node and the
/// node itself. Nothing of any one run is written here — both variable parts come from the
/// stored documents the evaluation was run over.
fn schema_violation_message(schema_document: &str, finding: &str, node: &str) -> String {
    unbuildable_schema_message(
        schema_document,
        &format!(
            "[message: \"{}\" - parent node: {node}]",
            summarised(finding)
        ),
    )
}

/// How AppConfig refuses a call it could not build a JSON schema for: the preamble, the
/// `Content` the profile's `JSON_SCHEMA` validator carries, echoed back to the caller that
/// stored it, and the original diagnostic about it.
///
/// The same wording carries both readings of "invalid input" this error class covers — a
/// `Content` that is no schema at all, where the diagnostic is the parser's or the
/// evaluator's own account of it, and a candidate configuration the schema does not admit,
/// where it is the bracketed report of the violating node ([`schema_violation_message`]).
fn unbuildable_schema_message(schema_document: &str, original: &str) -> String {
    format!(
        "Could not build JSON schema from invalid input:\n {schema_document}.\n Original \
         error message:\n{original}"
    )
}

/// `detail` as a refusal carries it: on one line, because the `Message` member carries one
/// text, and no longer than [`MAX_DETAIL_CHARS`].
fn summarised(detail: &str) -> String {
    head(
        &detail.split_whitespace().collect::<Vec<&str>>().join(" "),
        MAX_DETAIL_CHARS,
    )
}

/// `result` as a refusal RELAYING it carries it: exactly as the invocation answered it, so
/// nothing of the document the function's runtime wrote is rewritten — bounded only in
/// length, by [`MAX_RELAYED_RESULT_CHARS`].
fn relayed(result: &str) -> String {
    head(result, MAX_RELAYED_RESULT_CHARS)
}

/// `text`'s first `limit` characters, ending in an ellipsis when there were more.
fn head(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((end, _)) => format!("{}\u{2026}", &text[..end]),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AppConfig's published validator timeout, in milliseconds: the figure the refusal of a
    /// validator that overran it states, and so the budget one check is given.
    const PUBLISHED_VALIDATOR_TIMEOUT_MS: u128 = 15_000;

    /// RULE: a refusal AppConfig words itself for a `LAMBDA` validator is the fixed text
    /// naming the function that was called, then the clause of the class the invocation
    /// failed in. The rows differ along the function the validator names — every form a
    /// `Content` naming a function takes — crossed with the two classes.
    #[test]
    fn a_refusal_appconfig_words_itself_names_the_function_then_its_class() {
        // Every form a `LAMBDA` validator's `Content` takes, including one of another Region
        // and one naming a published version, because the message echoes the value stored.
        let functions = [
            (
                "a function ARN",
                "arn:aws:lambda:us-east-1:000000000000:function:validator",
            ),
            (
                "an ARN of another Region",
                "arn:aws:lambda:eu-west-1:000000000000:function:validator",
            ),
            (
                "an ARN naming a published version",
                "arn:aws:lambda:us-east-1:000000000000:function:validator:7",
            ),
            (
                "an ARN naming an alias",
                "arn:aws:lambda:us-east-1:000000000000:function:validator:live",
            ),
        ];
        let classes = [
            (
                "the invocation AppConfig may not make",
                ACCESS_DENIED_CLAUSE.to_string(),
            ),
            (
                "the invocation that overran the validator budget",
                validator_timeout_clause(),
            ),
        ];
        for (function_case, function) in functions {
            for (class_case, clause) in &classes {
                let case = format!("{function_case}, {class_case}");
                let message = invocation_failure_message(function, clause);
                let expected = format!("Error when calling lambda function {function}. {clause}");
                assert_eq!(
                    message, expected,
                    "case {case:?}: expected {expected:?}, got {message:?}"
                );
            }
        }
    }

    /// RULE: the timeout clause states AppConfig's validator timeout in milliseconds, and
    /// that figure IS the budget one check is given — so what a caller is told and what the
    /// check waits cannot drift apart.
    #[test]
    fn the_timeout_clause_states_the_budget_the_check_waits() {
        let clause = validator_timeout_clause();
        assert_eq!(
            clause,
            format!(
                "Execution did not complete before the validator timeout of {} milliseconds.",
                LAMBDA_CHECK_BUDGET.as_millis()
            ),
            "case \"the clause states the budget\": got {clause:?}"
        );
        assert_eq!(
            LAMBDA_CHECK_BUDGET.as_millis(),
            PUBLISHED_VALIDATOR_TIMEOUT_MS,
            "case \"the budget is the published validator timeout\": got {:?}",
            LAMBDA_CHECK_BUDGET
        );
    }

    /// RULE: an invocation that failed with no run of the function's own behind it is
    /// reported as the permission class when Lambda's answer says AppConfig may not invoke
    /// the function, and otherwise as the error Lambda itself answered. The rows differ along
    /// the code the answer carried.
    #[test]
    fn a_failed_invocation_is_reported_as_the_class_lambdas_answer_names() {
        // (case, the code Lambda answered, the message it answered, whether the clause is
        // the permission class)
        let rows: [(&str, &str, &str, bool); 4] = [
            (
                "a function Lambda does not hold",
                "ResourceNotFoundException",
                "Function not found",
                true,
            ),
            (
                "an invocation Lambda refused",
                "AccessDeniedException",
                "not authorized to perform: lambda:InvokeFunction",
                true,
            ),
            (
                "an invocation Lambda throttled",
                "TooManyRequestsException",
                "Rate exceeded",
                false,
            ),
            (
                "a payload Lambda would not accept",
                "RequestTooLargeException",
                "Request must be smaller than 6291456 bytes",
                false,
            ),
        ];
        for (case, code, message, is_permission_class) in rows {
            let failure = Failure::new(code, Some(message), None);
            let clause = failed_invocation_clause(&failure);
            if is_permission_class {
                assert_eq!(
                    clause, ACCESS_DENIED_CLAUSE,
                    "case {case:?}: expected the permission clause, got {clause:?}"
                );
            } else {
                assert_eq!(
                    clause,
                    format!("{code}: {message}"),
                    "case {case:?}: expected Lambda's own answer, got {clause:?}"
                );
            }
        }
    }

    /// The resource URL one check compiles its schema under; any one profile's will do here,
    /// because the evaluation resolves nothing outside the document it is handed.
    const A_VALIDATOR_URL: &str =
        "https://appconfig.amazonaws.com/applications/abcd123/configurationprofiles/efgh456/validators";

    /// RULE: a finding about a node reports the instance value that failed the keyword
    /// beside what the keyword required, as the json-schema validator embedded in the
    /// refusal reports it — so an `enum` violation names the rejected value and the
    /// possibilities the schema lists, each rendered as the JSON value it is with its quotes
    /// escaped, at the json pointer of the failing member.
    ///
    /// The rows differ along what the rule generalises over: the JSON type of the rejected
    /// value, how many possibilities the schema lists and of which types, where in the
    /// document the failing node sits (a member, a nested member, an array item, the
    /// document root) and a value whose own text carries a quote.
    #[test]
    fn an_enum_violation_reports_the_rejected_value_and_the_possibilities() {
        // (case, the validator's schema, the candidate document, the node, the finding)
        let rows: [(&str, Value, Value, &str, &str); 8] = [
            (
                "a string outside a two-entry enum at a member",
                ::serde_json::json!({
                    "type": "object",
                    "properties": {"tier": {"type": "string", "enum": ["standard", "premium"]}},
                    "required": ["tier"],
                }),
                ::serde_json::json!({"tier": "platinum"}),
                "/tier",
                r#"instance value (\"platinum\") not found in enum (possible values: [\"standard\",\"premium\"])"#,
            ),
            (
                "a number outside a numeric enum",
                ::serde_json::json!({
                    "type": "object",
                    "properties": {"replicas": {"enum": [1, 3, 5]}},
                }),
                ::serde_json::json!({"replicas": 4}),
                "/replicas",
                r#"instance value (4) not found in enum (possible values: [1,3,5])"#,
            ),
            (
                "a value the enum on the document root does not admit",
                ::serde_json::json!({"enum": ["on", "off"]}),
                Value::String("paused".to_string()),
                ROOT_NODE,
                r#"instance value (\"paused\") not found in enum (possible values: [\"on\",\"off\"])"#,
            ),
            (
                "an array item outside its enum",
                ::serde_json::json!({
                    "type": "object",
                    "properties": {"zones": {"type": "array", "items": {"enum": ["a", "b"]}}},
                }),
                ::serde_json::json!({"zones": ["a", "c"]}),
                "/zones/1",
                r#"instance value (\"c\") not found in enum (possible values: [\"a\",\"b\"])"#,
            ),
            (
                "a nested member outside its enum",
                ::serde_json::json!({
                    "type": "object",
                    "properties": {
                        "db": {
                            "type": "object",
                            "properties": {"engine": {"enum": ["postgres", "mysql"]}},
                        },
                    },
                }),
                ::serde_json::json!({"db": {"engine": "sqlite"}}),
                "/db/engine",
                r#"instance value (\"sqlite\") not found in enum (possible values: [\"postgres\",\"mysql\"])"#,
            ),
            (
                "an enum listing a single possibility",
                ::serde_json::json!({
                    "type": "object",
                    "properties": {"mode": {"enum": ["strict"]}},
                }),
                ::serde_json::json!({"mode": "lax"}),
                "/mode",
                r#"instance value (\"lax\") not found in enum (possible values: [\"strict\"])"#,
            ),
            (
                "possibilities of several JSON types",
                ::serde_json::json!({
                    "type": "object",
                    "properties": {"flag": {"enum": ["on", 1, true]}},
                }),
                ::serde_json::json!({"flag": false}),
                "/flag",
                r#"instance value (false) not found in enum (possible values: [\"on\",1,true])"#,
            ),
            (
                "a rejected value whose own text carries a quote",
                ::serde_json::json!({
                    "type": "object",
                    "properties": {"label": {"enum": ["plain"]}},
                }),
                ::serde_json::json!({"label": "he \"said\""}),
                "/label",
                r#"instance value (\"he \\\"said\\\"\") not found in enum (possible values: [\"plain\"])"#,
            ),
        ];

        for (case, schema, instance, expected_node, expected_finding) in rows {
            match evaluate(schema, instance, A_VALIDATOR_URL.to_string()) {
                SchemaVerdict::Violation { finding, node } => {
                    assert_eq!(
                        finding, expected_finding,
                        "case {case:?}: expected {expected_finding:?}, got {finding:?}"
                    );
                    assert_eq!(
                        node, expected_node,
                        "case {case:?}: expected the finding at {expected_node:?}, got {node:?}"
                    );
                }
                other => panic!("case {case:?}: expected an enum violation, got {other:?}"),
            }
        }
    }

    /// RULE, the other side of it: a value the schema's `enum` lists is admitted, so there
    /// is no finding to report at all. One row per JSON type a possibility takes.
    #[test]
    fn a_value_the_enum_lists_is_admitted() {
        let rows: [(&str, Value, Value); 3] = [
            (
                "a listed string",
                ::serde_json::json!({"properties": {"tier": {"enum": ["standard", "premium"]}}}),
                ::serde_json::json!({"tier": "premium"}),
            ),
            (
                "a listed number",
                ::serde_json::json!({"properties": {"replicas": {"enum": [1, 3, 5]}}}),
                ::serde_json::json!({"replicas": 3}),
            ),
            (
                "a listed boolean among possibilities of several types",
                ::serde_json::json!({"properties": {"flag": {"enum": ["on", 1, true]}}}),
                ::serde_json::json!({"flag": true}),
            ),
        ];
        for (case, schema, instance) in rows {
            match evaluate(schema, instance, A_VALIDATOR_URL.to_string()) {
                SchemaVerdict::Compliant => {}
                other => panic!("case {case:?}: expected the value to be admitted, got {other:?}"),
            }
        }
    }
}
