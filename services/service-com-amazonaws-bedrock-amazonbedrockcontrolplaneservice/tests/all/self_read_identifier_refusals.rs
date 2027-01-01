// SPDX-License-Identifier: CC0-1.0

//! The identifier members this service reads ITSELF, driven end to end over HTTP through
//! the same `MultiServiceRouter` the emulator boots (`crate::support`).
//!
//! # The rule
//!
//! **Amazon Bedrock reads the identifier submitted to such a member ahead of the
//! constraints the model declares for it, and answers 400 `ValidationException` whose
//! `$.message` is that resource family's own fixed sentence for a value it could not read —
//! never the `N validation error(s) detected: …` envelope a constraint violation is worded
//! in.** WHICH values "could not read" covers follows from the member's own modelled form:
//!
//! * a member that admits NOTHING BUT that resource's ARN
//!   (`AutomatedReasoningPolicyArn`) has no second spelling, so on the operation the corpus
//!   records answering its own sentence every value outside its form — outside its expression
//!   or outside its length — is one this service could not read, and draws one of that
//!   family's two sentences: the ARN of a region this endpoint does not serve is one it READ
//!   and will not serve, and every other value is an identifier it could not read;
//!   every OTHER operation reaching that shape draws its sentence for the values it reads no
//!   resource in (a value that is no ARN, one naming another resource or another service, one
//!   naming the type with no id behind it) and for a value outside the member's own length, and
//!   keeps the MODELLED constraint envelope for an ARN that names a policy;
//! * a member that admits a bare identifier BESIDE the ARN (`ModelInvocationJobIdentifier`,
//!   `TrustedAccessProgramIdentifier`, `CustomModelDeploymentIdentifier`, `ProjectIdentifier`,
//!   `ModelIdentifier`, `BaseModelIdentifier`) is handed one of two
//!   spellings: a value spelled as
//!   that resource's own ARN is one this service DOES read, so what the member's form
//!   refused is the shape of the resource id inside it, and only the MODELLED constraint
//!   states that; a value that is no such ARN draws the sentence. Except for the REGION: a
//!   value of ARN form whose addressing fields place a resource in a region this endpoint does
//!   not serve draws that family's region sentence, on the families recorded answering one,
//!   whatever the member's form then makes of the resource id behind those fields;
//! * a member the model constrains by a `@length` and NO expression at all
//!   (`GetResourcePolicy$resourceArn`) declares that bound and the ARN it documents as its
//!   whole form, so a value it refuses that this service could not read as an ARN draws the
//!   sentence, while an ARN it READ keeps the modelled bound's own clause.
//!
//! A family whose refusals word an ARN apart from an identifier of another spelling states two
//! sentences for the values it covers, and which one follows from whether the value is SPELLED
//! as an ARN: the model-identifier family reports the ARN it cannot use for one that is and the
//! model identifier it could not read for one that is not.
//!
//! Both sides are recorded behaviour (`simparity-wire-aws-v1`), not modelled rules: the
//! model declares these shapes exactly as it declares the identifier shapes whose refusals
//! keep the constraint envelope, so nothing in it marks the difference.
//! `crate::state::SELF_READ_IDENTIFIER_SHAPES` is that catalog, keyed by the `@pattern` the
//! model declares for the shape reached at the member — so an entry reaches every operation,
//! member path and binding that reaches that shape, the ones a recorded cause names and the
//! ones it does not.
//!
//! The sentence an ARN of one of `crate::state::SELF_VALIDATED_RESOURCE_TYPES` naming
//! another Region draws, and the format sentence an in-region ARN of the wrong form draws,
//! are `tests/all/arn_inputs.rs`'s rule; what a readable identifier that names no resource
//! draws is `tests/all/job_identifier_refusals.rs`' and
//! `tests/all/refusal_message_fidelity.rs`'.
//!
//! # What the table below generalises over
//!
//! One row per independent input along the axes the rule spans: the member FORM (seven
//! shapes — five that admit a bare identifier beside the ARN, one that admits nothing but the
//! ARN and one the model constrains by a `@length` alone),
//! the OPERATION and METHOD reaching it (sixteen operations over GET, POST, PUT, PATCH and
//! DELETE), the BINDING carrying it (a URI path label, a label with a sub-resource segment
//! behind it, a query parameter and a request BODY member), the CONSTRAINT CLASS the value
//! breaks (the member's `@pattern`, its `@length` maximum and its `@length` minimum), the
//! REGION and PARTITION the value names (this endpoint's own and others), and the FORM of the
//! value (a filler
//! string, a bare identifier of the wrong case or length, an ARN of another service, an ARN
//! of the family whose resource id is not one, an ARN carrying a version suffix that is not
//! one, and the ARN of a resource of another family).

use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::support::{emulator, label, Emulator, Reply, ACCOUNT, REGION};
use crate::validation_message_wording::pattern_requirement;

/// What this service answers for a value of ARN form placed in a region or partition this
/// endpoint does not serve (`crate::state::ARN_INVALID_FOR_SERVICE_REGION`). Written out here
/// rather than read
/// off the crate, so the recorded sentence is pinned by this suite independently of the
/// constant that produces it — and the missing full stop its absence is part of the text.
const ARN_NOT_SERVED_FOR_REGION: &str = "The provided ARN is invalid for the service region";

/// What this service answers for a value submitted to a policy's `policyArn` that it does not
/// read as the ARN of a policy at all (`crate::state::PROVIDED_ARN_INVALID`), pinned here for
/// the same reason — the trailing full stop included.
const PROVIDED_ARN_INVALID: &str = "The provided ARN is invalid.";

/// What this service answers for a batch inference job identifier it could not read
/// (`crate::state::JOB_ARN_INVALID`), pinned here for the same reason.
const JOB_ARN_INVALID: &str = "The provided ARN is invalid.";

/// What this service answers for a trusted access program identifier it could not read
/// (`crate::state::TRUSTED_ACCESS_PROGRAM_IDENTIFIER_INVALID`), pinned here for the same
/// reason.
const PROGRAM_IDENTIFIER_INVALID: &str = "Invalid trusted access program identifier.";

/// What this service answers for a `customModelDeploymentIdentifier` it could not read as a
/// deployment's (`crate::state::CUSTOM_MODEL_DEPLOYMENT_IDENTIFIER_INVALID`), pinned here for
/// the same reason — the trailing full stop included.
const DEPLOYMENT_IDENTIFIER_INVALID: &str =
    "The provided custom model deployment identifier is invalid.";

/// `AutomatedReasoningPolicyArn`'s `@pattern` as a requirement QUOTES it: the model anchors
/// both ends, so the expression the whole value must match is the model's own without them
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyArn")`).
const POLICY_ARN_EXPRESSION: &str = r"arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?";

/// `ModelInvocationJobIdentifier`'s `@pattern`, the same way
/// (`smithy_query(query="shape",shape="ModelInvocationJobIdentifier")`).
const JOB_IDENTIFIER_EXPRESSION: &str =
    r"((arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:model-invocation-job/)?[a-z0-9]{12})";

/// `TrustedAccessProgramIdentifier`'s `@pattern`, the same way
/// (`smithy_query(query="shape",shape="TrustedAccessProgramIdentifier")`).
const PROGRAM_IDENTIFIER_EXPRESSION: &str =
    r"([a-z0-9]+-[a-z0-9-]+|arn:aws(-[^:]+)?:bedrock::aws:trusted-access-program/[a-z0-9]+-[a-z0-9-]+)";

/// `CustomModelDeploymentIdentifier`'s `@pattern`, as the model declares it
/// (`smithy_query(query="shape",shape="CustomModelDeploymentIdentifier")`). Unlike its
/// siblings this one anchors each ALTERNATIVE rather than the whole expression, so it is
/// spelled here as the model spells it.
const DEPLOYMENT_IDENTIFIER_PATTERN: &str = "^(arn:aws(|-us-gov|-cn|-iso|-iso-b):bedrock:[a-z0-9-]{1,20}:[0-9]{12}:custom-model-deployment/[a-z0-9]{12})|^([0-9a-zA-Z][_-]?){1,63}$";

/// The same expression as a requirement clause QUOTES it: the message states the expression
/// the whole value must match, which is the model's own without the anchors at its two ends —
/// the one this alternation spells in its middle stays, being part of the expression rather
/// than an anchor of the whole.
const DEPLOYMENT_IDENTIFIER_EXPRESSION: &str = "(arn:aws(|-us-gov|-cn|-iso|-iso-b):bedrock:[a-z0-9-]{1,20}:[0-9]{12}:custom-model-deployment/[a-z0-9]{12})|^([0-9a-zA-Z][_-]?){1,63}";

/// The `@length` maximum `CustomModelDeploymentIdentifier` declares
/// (`smithy_query(query="operation",operation="GetCustomModelDeployment")`).
const DEPLOYMENT_IDENTIFIER_MAX_LENGTH: usize = 93;

/// What this service answers for a value submitted to a member that IDENTIFIES A MODEL that it
/// could not read as one (`crate::state::INVALID_MODEL_IDENTIFIER_MESSAGE`), pinned here for the
/// same reason as the sentences above — the trailing full stop included.
const INVALID_MODEL_IDENTIFIER: &str = "The provided model identifier is invalid.";

/// `ProjectIdentifier`'s `@pattern`, as the model declares it
/// (`smithy_query(query="shape",shape="ProjectIdentifier")`), and the same expression as a
/// requirement clause quotes it — the anchors at its two ends removed.
const PROJECT_IDENTIFIER_EXPRESSION: &str =
    r"([a-zA-Z0-9_-]+|arn:aws(-[^:]+)?:bedrock:[0-9a-z-]{1,20}:[0-9]{12}:project/[a-zA-Z0-9_-]+)";

/// `ModelIdentifier`'s `@pattern`, as the model declares it
/// (`smithy_query(query="shape",shape="ModelIdentifier")`). Like the deployment identifier's,
/// this one anchors its ALTERNATION rather than a single group, so it is spelled here as the
/// model spells it.
const MODEL_IDENTIFIER_PATTERN: &str = "^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:(([0-9]{12}:custom-model/((imported)|([a-z0-9-]{1,63}[.]{1}[a-z0-9-]{1,63}))(([:][a-z0-9-]{1,63}){0,2})?/[a-z0-9]{12})|(:foundation-model/([a-z0-9-]{1,63}[.]{1}[a-z0-9-]{1,63}([.]?[a-z0-9-]{1,63})([:][a-z0-9-]{1,63}){0,2})))|(([a-z0-9-]{1,63}[.]{1}[a-z0-9-]{1,63}([.]?[a-z0-9-]{1,63})([:][a-z0-9-]{1,63}){0,2}))|(([0-9a-zA-Z][_-]?)+)$";

/// `BaseModelIdentifier`'s `@pattern`, as the model declares it
/// (`smithy_query(query="shape",shape="BaseModelIdentifier")`): the same family at the member a
/// customization job names the model it trains from by.
const BASE_MODEL_IDENTIFIER_PATTERN: &str = "^(arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:(([0-9]{12}:custom-model/([a-z0-9-]{1,63}[.]{1}[a-z0-9-]{1,63}([.]?[a-z0-9-]{1,63})([:][a-z0-9-]{1,63}){0,2})/[a-z0-9]{12})|(:foundation-model/[a-z0-9-]{1,63}[.]{1}[a-z0-9-]{1,63}([:][a-z0-9-]{1,63}){0,2})))|([a-z0-9-]{1,63}[.]{1}[a-z0-9-]{1,63}([.]?[a-z0-9-]{1,63})([:][a-z0-9-]{1,63}){0,2})|(([0-9a-zA-Z][_-]?)+)$";

/// The `@length` maxima the four members these rows add declare
/// (`smithy_query(query="operation",operation="ArchiveProject,DeleteCustomModel,CreateModelCustomizationJob,GetResourcePolicy")`).
const PROJECT_IDENTIFIER_MAX_LENGTH: usize = 2048;
const MODEL_IDENTIFIER_MAX_LENGTH: usize = 2048;
const BASE_MODEL_IDENTIFIER_MAX_LENGTH: usize = 2048;
const RESOURCE_POLICY_ARN_MAX_LENGTH: usize = 255;

/// A `project` ARN of the Region the suite addresses, naming `id`.
fn project_arn(id: &str) -> String {
    format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:project/{id}")
}

/// A well-formed ARN of one of this service's own resources, of exactly `length` characters:
/// the padding goes into the resource id, which the member carrying it declares no expression
/// over, so the value stays an ARN this service READS whatever its length.
fn padded_resource_arn(length: usize) -> String {
    let base = format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:guardrail/");
    let arn = format!("{base}{}", "a".repeat(length - base.len()));
    assert_eq!(
        arn.len(),
        length,
        "the padded ARN must be exactly {length} characters, got {}",
        arn.len()
    );
    arn
}

/// The body a customization job's create carries beside the base model it names, so the
/// request is refused for that member rather than for a member it omitted
/// (`smithy_query(query="operation",operation="CreateModelCustomizationJob")`: `jobName`,
/// `customModelName`, `roleArn`, `baseModelIdentifier`, `trainingDataConfig` and
/// `outputDataConfig` are the required members).
fn customization_job_body(base_model_identifier: &str) -> Value {
    json!({
        "jobName": "self-read-identifier-probe",
        "customModelName": "SelfReadIdentifierProbe",
        "baseModelIdentifier": base_model_identifier,
        "roleArn": format!("arn:aws:iam::{ACCOUNT}:role/bedrock-customization"),
        "trainingDataConfig": { "s3Uri": "s3://customization-data/train.jsonl" },
        "outputDataConfig": { "s3Uri": "s3://customization-output/" },
    })
}

/// The `@length` maxima the three members declare
/// (`smithy_query(query="operation",operation="ExportAutomatedReasoningPolicyVersion,StopModelInvocationJob,PutTrustedAccessProgramAccountEnrollment")`).
const POLICY_ARN_MAX_LENGTH: usize = 2048;
const JOB_IDENTIFIER_MAX_LENGTH: usize = 1011;
const PROGRAM_IDENTIFIER_MAX_LENGTH: usize = 115;

/// The longest value this control plane READS as an ARN
/// (`crate::state::ARN_READ_MAX_LENGTH`), written out here so the recorded bound is pinned by
/// this suite independently of the constant that produces it. It is SHORTER than the member's
/// own `@length` maximum, so a value between the two is inside the member's whole form and is
/// still not read as an ARN.
const ARN_READ_MAX_LENGTH: usize = 1600;

/// The `@length` MINIMUM `TrustedAccessProgramIdentifier` declares — the one member of the
/// three whose minimum a value can fall below while still carrying something.
const PROGRAM_IDENTIFIER_MIN_LENGTH: usize = 3;

/// A well-formed `AutomatedReasoningPolicyArn` of the Region the suite addresses, naming the
/// policy id `id` (`[a-z0-9]{12}`).
fn policy_arn(id: &str) -> String {
    format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:automated-reasoning-policy/{id}")
}

/// A `model-invocation-job` ARN of the Region the suite addresses, naming `id` — which the
/// rows vary, so an ARN whose resource id is NOT one `ModelInvocationJobIdentifier` admits
/// is spelled the same way as one that is.
fn invocation_job_arn(id: &str) -> String {
    format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:model-invocation-job/{id}")
}

/// A `trusted-access-program` ARN naming `id`: AWS owns the programs, so the ARN carries no
/// Region and the account field `aws`
/// (`smithy_query(query="shape",shape="TrustedAccessProgramIdentifier")`).
fn program_arn(id: &str) -> String {
    format!("arn:aws:bedrock::aws:trusted-access-program/{id}")
}

/// `n` filler characters: the value a bound probe carries, which is no identifier of any
/// family.
fn filler(n: usize) -> String {
    "r".repeat(n)
}

/// What one request must be answered with.
#[derive(Debug)]
enum Expect {
    /// 400 `ValidationException` whose `$.message` is EXACTLY this sentence: the family's
    /// own, for an identifier this service could not read.
    Sentence(&'static str),
    /// 400 `ValidationException` whose `$.message` is EXACTLY the one-violation constraint
    /// envelope over the member's POSITION and this expression: the value is one this
    /// service READ, so only the member's own modelled form refused it, and that clause
    /// states the member by its position alone (`src/service/validation.rs`, rule 2 —
    /// `tests/all/refused_subject_follows_the_member_shape.rs` is that rule's own suite).
    PositionOnlyEnvelope {
        member: &'static str,
        expression: &'static str,
    },
    /// 400 `ValidationException` worded as the one-violation constraint envelope stating
    /// this member and this expression, whether or not the clause quotes the value: the
    /// value is one this service READ, so only the member's own modelled form refused it.
    PatternEnvelope {
        member: &'static str,
        expression: &'static str,
    },
    /// 400 `ValidationException` whose `$.message` is EXACTLY the one-violation constraint
    /// envelope over the member's POSITION and the `@length` MAXIMUM the model declares for it:
    /// the value is one this service READ — an ARN it could use, merely longer than the member
    /// admits — so only that modelled bound refused it.
    LengthEnvelope { member: &'static str, max: usize },
    /// The identifier is one this service reads, so the request reaches the operation, which
    /// answers for the resource it names (a 404 for one nothing created, a 501 while the
    /// operation is scaffolded) instead of refusing the input.
    Read,
}

/// One request and the answer the rule demands.
struct Case {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    expect: Expect,
}

/// The `$.message` of `reply`'s error envelope, or the empty string when it carries none.
fn message(reply: &Reply) -> String {
    reply
        .body
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The whole message a one-violation constraint envelope states over a member reported by
/// its POSITION alone.
fn position_only(member: &str, expression: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: {}",
        pattern_requirement(expression)
    )
}

/// The clause a one-violation constraint envelope states about `member` and `expression`,
/// without the subject the clause opens with.
fn pattern_clause(member: &str, expression: &str) -> String {
    format!(
        "at '{member}' failed to satisfy constraint: {}",
        pattern_requirement(expression)
    )
}

/// Every request this suite drives, one row per form the rule distinguishes.
fn cases() -> Vec<Case> {
    let mut cases = vec![
        // ---- `AutomatedReasoningPolicyArn`: nothing but the ARN -------------------
        Case {
            // RECORDED: the export of a policy version, the operation the probe addressed. The
            // value names no policy ARN at all and names this endpoint's own region, so what
            // this service reports is the identifier it could not read.
            case: "a policy ARN past its member's length, exported (recorded)",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/export",
                label(&filler(POLICY_ARN_MAX_LENGTH + 1))
            ),
            body: None,
            expect: Expect::Sentence(PROVIDED_ARN_INVALID),
        },
        Case {
            case: "a policy ARN inside that length and outside the expression, exported",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/export",
                label(&filler(POLICY_ARN_MAX_LENGTH - 1))
            ),
            body: None,
            expect: Expect::Sentence(PROVIDED_ARN_INVALID),
        },
        Case {
            // Inside the member's EXPRESSION and one character past its length: the only
            // value form that reaches the length class alone, so the sentence is answered
            // for the member's whole form and not for its expression only. The padding goes
            // into the partition's suffix — the one field the expression leaves unbounded —
            // and the partition is read of the values the member's form ADMITS, so this value
            // is reported as the ARN this service could not read.
            case: "a well-formed policy ARN one character past its member's length, exported",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/export",
                label(&padded_policy_arn(POLICY_ARN_MAX_LENGTH + 1))
            ),
            body: None,
            expect: Expect::Sentence(PROVIDED_ARN_INVALID),
        },
        Case {
            // The same class of value as the first row, spelled as a policy ARN of ANOTHER
            // REGION: a value this long is not one this service reads as an ARN, so its region
            // field places nothing and the identifier sentence answers it too.
            case: "a policy ARN of another region past its member's length, exported",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/export",
                label(&elsewhere_policy_arn(POLICY_ARN_MAX_LENGTH + 1))
            ),
            body: None,
            expect: Expect::Sentence(PROVIDED_ARN_INVALID),
        },
        Case {
            // The same ARN INSIDE the member's length but longer than any value this service
            // reads as an ARN: its region field places nothing, so this is the identifier
            // sentence too.
            case: "a policy ARN of another region whose resource field is past its extent",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/export",
                label(&elsewhere_policy_arn(POLICY_ARN_MAX_LENGTH))
            ),
            body: None,
            expect: Expect::Sentence(PROVIDED_ARN_INVALID),
        },
        Case {
            // RECORDED: a policy ARN of another region whose policy id is one character wider
            // than a policy's — inside what the ARN's resource field holds, so this service
            // read the region it names and reports an ARN this endpoint will not serve.
            case: "a policy ARN of another region whose policy id is one too wide (recorded)",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/export",
                label(&format!(
                    "arn:aws:bedrock:eu-west-1:{ACCOUNT}:automated-reasoning-policy/abcdef1234567"
                ))
            ),
            body: None,
            expect: Expect::Sentence(ARN_NOT_SERVED_FOR_REGION),
        },
        Case {
            // The same region, with a policy id the member's expression refuses rather than a
            // length past its bound: which sentence is answered follows from the ARN's fields
            // and not from the clause the form broke.
            case: "a policy ARN of another region whose policy id is not one, exported",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/export",
                label(&format!(
                    "arn:aws:bedrock:eu-west-1:{ACCOUNT}:automated-reasoning-policy/NOT-AN-ID"
                ))
            ),
            body: None,
            expect: Expect::Sentence(ARN_NOT_SERVED_FOR_REGION),
        },
        Case {
            // An ARN of THIS endpoint's region whose policy id is not one: read as no policy
            // of this endpoint, so the identifier sentence rather than the region one.
            case: "a policy ARN of this region whose policy id is not one, exported",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/export",
                label(&policy_arn("NOT-A-POLICY-ID"))
            ),
            body: None,
            expect: Expect::Sentence(PROVIDED_ARN_INVALID),
        },
        Case {
            // The version suffix the member's expression admits is `[1-9][0-9]{0,11}`, so a
            // zero version is outside the form: an ARN of this endpoint's region again, and
            // the identifier sentence again.
            case: "a policy ARN whose version suffix is not one, exported",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/export",
                label(&format!("{}:0", policy_arn("abcdef123456")))
            ),
            body: None,
            expect: Expect::Sentence(PROVIDED_ARN_INVALID),
        },
        Case {
            // The same form on ANOTHER operation: the OPERATION decides which entry for the
            // shape words its refusals, and the read of a policy is not the one the region
            // sentence is recorded for — this value IS an ARN naming a policy, so only the
            // member's own form refused it (RECORDED: the read answers the constraint
            // envelope, stating the member by its position alone).
            case: "a policy ARN whose version suffix is not one, read (recorded)",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}",
                label(&format!("{}:0", policy_arn("abcdef123456")))
            ),
            body: None,
            expect: Expect::PositionOnlyEnvelope {
                member: "policyArn",
                expression: POLICY_ARN_EXPRESSION,
            },
        },
        Case {
            // The same class of value on an operation outside the catalogue of position-only
            // wordings: still the member's own modelled clause, with the subject that
            // operation's binding decides.
            case: "a policy ARN whose policy id is not one, deleted",
            method: "DELETE",
            path: format!(
                "/automated-reasoning-policies/{}",
                label(&policy_arn("NOT-A-POLICY-ID"))
            ),
            body: None,
            expect: Expect::PatternEnvelope {
                member: "policyArn",
                expression: POLICY_ARN_EXPRESSION,
            },
        },
        Case {
            // No ARN at all: this service read no policy, so its own sentence answers.
            case: "a policy named by a bare id rather than by an ARN, updated",
            method: "PATCH",
            path: format!("/automated-reasoning-policies/{}", label("abcdef123456")),
            body: Some(json!({ "policyDefinition": { "version": "1" } })),
            expect: Expect::Sentence(PROVIDED_ARN_INVALID),
        },
        Case {
            // A QUERY parameter rather than a path label.
            case: "a policy ARN that is another service's, filtered on in a listing",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies?policyArn={}",
                label(&format!("arn:aws:iam::{ACCOUNT}:role/not-a-policy"))
            ),
            body: None,
            expect: Expect::Sentence(PROVIDED_ARN_INVALID),
        },
        Case {
            // The ARN of ANOTHER resource of this service: still no policy ARN, so still a
            // value this service could not read as the member's resource.
            case: "a job ARN submitted to a policy ARN, test cases listed",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/test-cases",
                label(&invocation_job_arn("abcdef123456"))
            ),
            body: None,
            expect: Expect::Sentence(PROVIDED_ARN_INVALID),
        },
        // ---- `ModelInvocationJobIdentifier`: the ARN or a bare id ------------------
        Case {
            // RECORDED: the stop of a batch inference job, the operation the probe
            // addressed, with the filler value its bound probe carried.
            case: "a job identifier past its member's length, stopped (recorded)",
            method: "POST",
            path: format!(
                "/model-invocation-job/{}/stop",
                label(&filler(JOB_IDENTIFIER_MAX_LENGTH + 1))
            ),
            body: None,
            expect: Expect::Sentence(JOB_ARN_INVALID),
        },
        Case {
            case: "a bare job id of the wrong case, read",
            method: "GET",
            path: format!("/model-invocation-job/{}", label("ABCDEF123456")),
            body: None,
            expect: Expect::Sentence(JOB_ARN_INVALID),
        },
        Case {
            case: "a bare job id one character short, stopped",
            method: "POST",
            path: format!("/model-invocation-job/{}/stop", label("abcdef12345")),
            body: None,
            expect: Expect::Sentence(JOB_ARN_INVALID),
        },
        Case {
            case: "another service's ARN submitted to a job identifier, read",
            method: "GET",
            path: format!(
                "/model-invocation-job/{}",
                label(&format!("arn:aws:iam::{ACCOUNT}:role/model-invocation-job"))
            ),
            body: None,
            expect: Expect::Sentence(JOB_ARN_INVALID),
        },
        Case {
            // RECORDED the other way round: the value IS the job's own ARN, so this service
            // read it and the MEMBER's modelled form is what refused the resource id inside
            // it.
            case: "a job ARN whose resource id is not one, read (recorded)",
            method: "GET",
            path: format!(
                "/model-invocation-job/{}",
                label(&invocation_job_arn("NOT-A-JOB-ID"))
            ),
            body: None,
            expect: Expect::PositionOnlyEnvelope {
                member: "jobIdentifier",
                expression: JOB_IDENTIFIER_EXPRESSION,
            },
        },
        Case {
            case: "a job ARN whose resource id is one character short, stopped",
            method: "POST",
            path: format!(
                "/model-invocation-job/{}/stop",
                label(&invocation_job_arn("abcdef12345"))
            ),
            body: None,
            expect: Expect::PositionOnlyEnvelope {
                member: "jobIdentifier",
                expression: JOB_IDENTIFIER_EXPRESSION,
            },
        },
        // ---- `TrustedAccessProgramIdentifier`: the id or the ARN -------------------
        Case {
            // RECORDED: the account application, the operation the probe addressed.
            case: "a program identifier carrying no hyphen, applied for (recorded)",
            method: "POST",
            path: format!(
                "/trusted-access-programs/{}/account-application",
                label("unknownprogram")
            ),
            body: None,
            expect: Expect::Sentence(PROGRAM_IDENTIFIER_INVALID),
        },
        Case {
            // RECORDED: the account enrollment, the second operation the probe addressed —
            // a PUT carrying a body, so the refusal is not a property of the method.
            case: "a program identifier of the wrong case, enrolled (recorded)",
            method: "PUT",
            path: format!(
                "/trusted-access-programs/{}/account-enrollment",
                label("Unknown-Program")
            ),
            body: Some(json!({ "optIn": "enabled" })),
            expect: Expect::Sentence(PROGRAM_IDENTIFIER_INVALID),
        },
        Case {
            case: "a program identifier below its member's length, read",
            method: "GET",
            path: format!(
                "/trusted-access-programs/{}",
                label(&"a".repeat(PROGRAM_IDENTIFIER_MIN_LENGTH - 1))
            ),
            body: None,
            expect: Expect::Sentence(PROGRAM_IDENTIFIER_INVALID),
        },
        Case {
            case: "a program identifier past its member's length, applied for",
            method: "POST",
            path: format!(
                "/trusted-access-programs/{}/account-application",
                label(&filler(PROGRAM_IDENTIFIER_MAX_LENGTH + 1))
            ),
            body: None,
            expect: Expect::Sentence(PROGRAM_IDENTIFIER_INVALID),
        },
        Case {
            // The value IS a program ARN, so this service read it: the member's own form is
            // what refused the program id inside it.
            case: "a program ARN whose program id carries no hyphen, enrolled",
            method: "PUT",
            path: format!(
                "/trusted-access-programs/{}/account-enrollment",
                label(&program_arn("unknownprogram"))
            ),
            body: Some(json!({ "optIn": "enabled" })),
            expect: Expect::PatternEnvelope {
                member: "programIdentifier",
                expression: PROGRAM_IDENTIFIER_EXPRESSION,
            },
        },
        // ---- `CustomModelDeploymentIdentifier`: the ARN or a bare deployment name ---
        Case {
            // RECORDED: the read of a custom model deployment, with the value its bound probe
            // carried — past the member's own length, so no deployment name or ARN it could
            // be, which is why this service reports the identifier it could not use rather
            // than the member's modelled bound.
            case: "a deployment identifier past its member's length, read (recorded)",
            method: "GET",
            path: format!(
                "/model-customization/custom-model-deployments/{}",
                label(&filler(DEPLOYMENT_IDENTIFIER_MAX_LENGTH + 1))
            ),
            body: None,
            expect: Expect::Sentence(DEPLOYMENT_IDENTIFIER_INVALID),
        },
        Case {
            // RECORDED: the DELETE of one, the second operation the probe addressed — so the
            // sentence is not a property of the method.
            case: "a deployment identifier past its member's length, deleted (recorded)",
            method: "DELETE",
            path: format!(
                "/model-customization/custom-model-deployments/{}",
                label(&filler(DEPLOYMENT_IDENTIFIER_MAX_LENGTH + 1))
            ),
            body: None,
            expect: Expect::Sentence(DEPLOYMENT_IDENTIFIER_INVALID),
        },
        Case {
            // Inside the member's length and outside its expression: a name carrying
            // characters no `ModelDeploymentName` admits is no deployment identifier either.
            case: "a deployment name the member's expression refuses, read",
            method: "GET",
            path: format!(
                "/model-customization/custom-model-deployments/{}",
                label("not.a.deployment.name")
            ),
            body: None,
            expect: Expect::Sentence(DEPLOYMENT_IDENTIFIER_INVALID),
        },
        Case {
            // Another service's ARN submitted to the member: no deployment ARN, so again the
            // identifier this service could not read.
            case: "another service's ARN submitted to a deployment identifier, read",
            method: "GET",
            path: format!(
                "/model-customization/custom-model-deployments/{}",
                label(&format!("arn:aws:iam::{ACCOUNT}:role/custom-model-deployment"))
            ),
            body: None,
            expect: Expect::Sentence(DEPLOYMENT_IDENTIFIER_INVALID),
        },
        Case {
            // The value IS the deployment's own ARN, so this service read it and the MEMBER's
            // modelled form is what refused the deployment id inside it.
            case: "a deployment ARN whose deployment id is not one, read",
            method: "GET",
            path: format!(
                "/model-customization/custom-model-deployments/{}",
                label(&format!(
                    "arn:aws:bedrock:{REGION}:{ACCOUNT}:custom-model-deployment/NOT-AN-ID"
                ))
            ),
            body: None,
            expect: Expect::PatternEnvelope {
                member: "customModelDeploymentIdentifier",
                expression: DEPLOYMENT_IDENTIFIER_EXPRESSION,
            },
        },
        Case {
            // RECORDED: a deployment ARN of ANOTHER REGION whose id runs past the member's
            // length — placed at an endpoint this service does not serve, which is one answer
            // however wide the id behind the addressing fields is.
            case: "a deployment ARN of another region past its member's length, read (recorded)",
            method: "GET",
            path: format!(
                "/model-customization/custom-model-deployments/{}",
                label(&format!(
                    "arn:aws:bedrock:eu-west-1:{ACCOUNT}:custom-model-deployment/{}",
                    "z".repeat(DEPLOYMENT_IDENTIFIER_MAX_LENGTH)
                ))
            ),
            body: None,
            expect: Expect::Sentence(ARN_NOT_SERVED_FOR_REGION),
        },
        Case {
            // The same region on the DELETE, with an id the member's expression refuses rather
            // than a length past its bound: which sentence is answered follows from the ARN's
            // addressing fields and not from the clause the form broke.
            case: "a deployment ARN of another region whose id is not one, deleted",
            method: "DELETE",
            path: format!(
                "/model-customization/custom-model-deployments/{}",
                label(&format!(
                    "arn:aws:bedrock:ap-southeast-2:{ACCOUNT}:custom-model-deployment/NOT-AN-ID"
                ))
            ),
            body: None,
            expect: Expect::Sentence(ARN_NOT_SERVED_FOR_REGION),
        },
        // ---- `ProjectIdentifier`: the project's ARN or a bare id --------------------
        Case {
            // RECORDED: the ARCHIVE of a project, the operation the probe addressed, with a
            // `projectIdentifier` one character past the member's own `@length`.
            case: "a project identifier past its member's length, archived (recorded)",
            method: "POST",
            path: format!(
                "/projects/{}/archive",
                label(&filler(PROJECT_IDENTIFIER_MAX_LENGTH + 1))
            ),
            body: None,
            expect: Expect::Sentence(PROVIDED_ARN_INVALID),
        },
        Case {
            // Inside that length and outside the expression, and no ARN of a project: still a
            // value this service could not read as the identifier of one.
            case: "a project identifier carrying a character its form refuses, archived",
            method: "POST",
            path: format!("/projects/{}/archive", label("not.a.project.id")),
            body: None,
            expect: Expect::Sentence(PROVIDED_ARN_INVALID),
        },
        Case {
            // The value IS a project ARN, so this service read it and the MEMBER's modelled
            // form is what refused the project id inside it.
            case: "a project ARN whose project id is not one, archived",
            method: "POST",
            path: format!("/projects/{}/archive", label(&project_arn("not.an.id"))),
            body: None,
            expect: Expect::PatternEnvelope {
                member: "projectIdentifier",
                expression: PROJECT_IDENTIFIER_EXPRESSION,
            },
        },
        Case {
            // The same class of value on ANOTHER operation reaching the same shape: the
            // OPERATION decides which entry words its refusals, and the read of a project is
            // not the one this family's sentence is recorded for, so the member's own modelled
            // clause stands.
            case: "a project identifier its form refuses, read",
            method: "GET",
            path: format!("/projects/{}", label("not.a.project.id")),
            body: None,
            expect: Expect::PatternEnvelope {
                member: "projectIdentifier",
                expression: PROJECT_IDENTIFIER_EXPRESSION,
            },
        },
        // ---- `ModelIdentifier` and `BaseModelIdentifier`: a model's ARN or a bare name ----
        Case {
            // RECORDED: the DELETE of a custom model, the operation the probe addressed, with a
            // `modelIdentifier` past the member's own `@length`. The value is no ARN, so what
            // is reported is the model identifier this service could not read.
            case: "a model identifier past its member's length, deleted (recorded)",
            method: "DELETE",
            path: format!(
                "/custom-models/{}",
                label(&filler(MODEL_IDENTIFIER_MAX_LENGTH + 1))
            ),
            body: None,
            expect: Expect::Sentence(INVALID_MODEL_IDENTIFIER),
        },
        Case {
            // Inside that length, outside the expression and no ARN: the same sentence, so the
            // constraint class the value breaks does not change the words.
            case: "a model identifier carrying characters its form refuses, deleted",
            method: "DELETE",
            path: format!("/custom-models/{}", label("NOT.A.MODEL")),
            body: None,
            expect: Expect::Sentence(INVALID_MODEL_IDENTIFIER),
        },
        Case {
            // SPELLED as an ARN and no ARN of a model: the family words those two apart, so
            // what is reported is the ARN this service cannot use.
            case: "another service's ARN submitted to a model identifier, deleted",
            method: "DELETE",
            path: format!(
                "/custom-models/{}",
                label(&format!("arn:aws:iam::{ACCOUNT}:role/not-a-model"))
            ),
            body: None,
            expect: Expect::Sentence(PROVIDED_ARN_INVALID),
        },
        Case {
            // RECORDED: the customization job's create, with a `baseModelIdentifier` past the
            // member's own `@length` — the same family read at a BODY member rather than at a
            // URI label.
            case: "a base model identifier past its member's length, submitted (recorded)",
            method: "POST",
            path: "/model-customization-jobs".to_string(),
            body: Some(customization_job_body(&filler(
                BASE_MODEL_IDENTIFIER_MAX_LENGTH + 1,
            ))),
            expect: Expect::Sentence(INVALID_MODEL_IDENTIFIER),
        },
        Case {
            // The same body member, inside that length and outside the expression.
            case: "a base model identifier its form refuses, submitted",
            method: "POST",
            path: "/model-customization-jobs".to_string(),
            body: Some(customization_job_body("NOT.A.BASE.MODEL")),
            expect: Expect::Sentence(INVALID_MODEL_IDENTIFIER),
        },
        // ---- `resourceArn`: a member the model constrains by a `@length` alone -------
        Case {
            // RECORDED: the read of a resource policy, whose `resourceArn` declares a
            // `@length` and NO expression at all — so every value its form refuses is one past
            // that bound, and a value this service could not read as an ARN is reported as the
            // ARN it is not.
            case: "a resource policy ARN past its member's length that is no ARN, read \
                   (recorded)",
            method: "GET",
            path: format!(
                "/resource-policy/{}",
                label(&filler(RESOURCE_POLICY_ARN_MAX_LENGTH + 1))
            ),
            body: None,
            expect: Expect::Sentence(PROVIDED_ARN_INVALID),
        },
        Case {
            // RECORDED the other way round: a well-formed ARN of one of this service's own
            // resources, one character past the same bound — an ARN this service READ, so what
            // the request broke is the member's own modelled bound and the clause states it.
            case: "a well-formed resource ARN past that length, read (recorded)",
            method: "GET",
            path: format!(
                "/resource-policy/{}",
                label(&padded_resource_arn(RESOURCE_POLICY_ARN_MAX_LENGTH + 1))
            ),
            body: None,
            expect: Expect::LengthEnvelope {
                member: "resourceArn",
                max: RESOURCE_POLICY_ARN_MAX_LENGTH,
            },
        },
        // ---- the identifiers this service DOES read --------------------------------
        Case {
            case: "a well-formed policy ARN nothing minted, exported",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/export",
                label(&policy_arn("abcdef123456"))
            ),
            body: None,
            expect: Expect::Read,
        },
        Case {
            // RECORDED: the ARN is well formed and no longer than the longest ARN this control
            // plane reads, and its PARTITION is not one this endpoint serves — the one field the
            // expression leaves unbounded is the partition's suffix, so padding it to that bound
            // is padding that field. An ARN of a partition this endpoint does not serve names no
            // policy it could address, so it is refused ahead of the lookup.
            case: "a well-formed policy ARN at the longest this service reads, exported (recorded)",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/export",
                label(&padded_policy_arn(ARN_READ_MAX_LENGTH))
            ),
            body: None,
            expect: Expect::Sentence(ARN_NOT_SERVED_FOR_REGION),
        },
        Case {
            // RECORDED: the same ARN one character longer is not read as an ARN at all, so
            // neither the partition nor the region it spells places anything and the identifier
            // sentence answers it — although the member's own `@length` admits it.
            case: "a well-formed policy ARN one past the longest this service reads, exported \
                   (recorded)",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/export",
                label(&padded_policy_arn(ARN_READ_MAX_LENGTH + 1))
            ),
            body: None,
            expect: Expect::Sentence(PROVIDED_ARN_INVALID),
        },
        Case {
            case: "a well-formed job ARN nothing minted, read",
            method: "GET",
            path: format!(
                "/model-invocation-job/{}",
                label(&invocation_job_arn("abcdef123456"))
            ),
            body: None,
            expect: Expect::Read,
        },
        Case {
            case: "a well-formed program identifier, applied for",
            method: "POST",
            path: format!(
                "/trusted-access-programs/{}/account-application",
                label("some-program")
            ),
            body: None,
            expect: Expect::Read,
        },
        Case {
            case: "a well-formed program ARN, enrolled",
            method: "PUT",
            path: format!(
                "/trusted-access-programs/{}/account-enrollment",
                label(&program_arn("some-program"))
            ),
            body: Some(json!({ "optIn": "enabled" })),
            expect: Expect::Read,
        },
    ];
    // The bare twelve-character id a `ModelInvocationJobIdentifier` admits beside the ARN,
    // resolved against the account and Region the request addresses: a value the member's
    // form ADMITS, so no constraint refuses it and the handler is what reports an identifier
    // it could not use — in the same sentence, so the layer that refuses a value this
    // service could not read does not change the words
    // (`tests/all/job_identifier_refusals.rs` is that layer's own rule).
    cases.push(Case {
        case: "a bare job id of the length its member admits that resolves to no job, read",
        method: "GET",
        path: format!("/model-invocation-job/{}", label("abcdef123456")),
        body: None,
        expect: Expect::Sentence(JOB_ARN_INVALID),
    });
    cases
}

/// A well-formed `AutomatedReasoningPolicyArn` of exactly `length` characters.
///
/// The partition's optional suffix (`arn:aws(-[^:]+)?`) is the one field the expression
/// leaves unbounded, so padding it is how a value reaches — or passes — the member's length
/// while staying inside its expression.
fn padded_policy_arn(length: usize) -> String {
    let base = policy_arn("abcdef123456");
    let padding = length - base.len() - 1;
    let arn = base.replacen("arn:aws:", &format!("arn:aws-{}:", "p".repeat(padding)), 1);
    assert_eq!(
        arn.len(),
        length,
        "the padded ARN must be exactly {length} characters, got {}",
        arn.len()
    );
    arn
}

/// An `AutomatedReasoningPolicyArn` of ANOTHER region, of exactly `length` characters.
///
/// The policy id carries the padding, so the value is outside the member's expression as well
/// as its length while its region, partition and account fields stay readable — the fields
/// this service decides an ARN it will not serve by.
fn elsewhere_policy_arn(length: usize) -> String {
    let base = format!("arn:aws:bedrock:eu-west-1:{ACCOUNT}:automated-reasoning-policy/");
    let arn = format!("{base}{}", "a".repeat(length - base.len()));
    assert_eq!(
        arn.len(),
        length,
        "the padded ARN must be exactly {length} characters, got {}",
        arn.len()
    );
    arn
}

/// Drive one row and assert the answer the rule demands.
async fn assert_row(emu: &Emulator, case: &Case) {
    let reply = emu
        .call(case.method, &case.path, case.body.clone())
        .await;
    match &case.expect {
        Expect::Sentence(sentence) => {
            assert_eq!(
                (reply.status, reply.error.as_deref()),
                (400, Some("ValidationException")),
                "case {:?}: expected 400 ValidationException, got {} {:?}",
                case.case,
                reply.status,
                reply.body
            );
            assert_eq!(
                &message(&reply),
                sentence,
                "case {:?}: expected the message {sentence:?}, got {:?}",
                case.case,
                message(&reply)
            );
        }
        Expect::PositionOnlyEnvelope { member, expression } => {
            assert_eq!(
                (reply.status, reply.error.as_deref()),
                (400, Some("ValidationException")),
                "case {:?}: expected 400 ValidationException, got {} {:?}",
                case.case,
                reply.status,
                reply.body
            );
            let expected = position_only(member, expression);
            assert_eq!(
                message(&reply),
                expected,
                "case {:?}: expected the message {expected:?}, got {:?}",
                case.case,
                message(&reply)
            );
        }
        Expect::PatternEnvelope { member, expression } => {
            assert_eq!(
                (reply.status, reply.error.as_deref()),
                (400, Some("ValidationException")),
                "case {:?}: expected 400 ValidationException, got {} {:?}",
                case.case,
                reply.status,
                reply.body
            );
            let answered = message(&reply);
            let clause = pattern_clause(member, expression);
            assert!(
                answered.starts_with("1 validation error detected: ") && answered.ends_with(&clause),
                "case {:?}: expected the one-violation envelope stating {clause:?}, got \
                 {answered:?}",
                case.case
            );
        }
        Expect::Read => {
            assert_ne!(
                reply.status, 400,
                "case {:?}: expected the identifier to be read and the request to reach the \
                 operation, got 400 with {:?}",
                case.case,
                message(&reply)
            );
        }
        Expect::LengthEnvelope { member, max } => {
            assert_eq!(
                (reply.status, reply.error.as_deref()),
                (400, Some("ValidationException")),
                "case {:?}: expected 400 ValidationException, got {} {:?}",
                case.case,
                reply.status,
                reply.body
            );
            let expected = format!(
                "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
                 Member must have length less than or equal to {max}"
            );
            assert_eq!(
                message(&reply),
                expected,
                "case {:?}: expected the message {expected:?}, got {:?}",
                case.case,
                message(&reply)
            );
        }
    }
}

/// RULE: an identifier this service reads itself is refused in its family's own fixed
/// sentence, while a value spelled as that family's own ARN keeps the member's modelled
/// constraint — over every member form, operation, binding, constraint class and value form
/// the rule spans.
#[tokio::test]
async fn an_identifier_this_service_reads_itself_is_refused_in_its_familys_own_sentence() {
    let emu = emulator();
    for case in cases() {
        assert_row(&emu, &case).await;
    }
}

/// RULE, the disclosure half: the family's sentence carries NOTHING of the request — not the
/// value submitted, not the member that carried it, not the expression that member declares
/// — which is what tells it apart from a constraint violation for a client branching on the
/// shape of the message.
#[tokio::test]
async fn the_familys_sentence_carries_no_part_of_the_request() {
    let emu = emulator();
    for case in cases() {
        if !matches!(case.expect, Expect::Sentence(_)) {
            continue;
        }
        let reply = emu.call(case.method, &case.path, case.body.clone()).await;
        let answered = message(&reply);
        for forbidden in [
            "validation error",
            "failed to satisfy constraint",
            "regular expression pattern",
            "arn:aws",
            "policyArn",
            "jobIdentifier",
            "programIdentifier",
            ACCOUNT,
            REGION,
        ] {
            assert!(
                !answered.contains(forbidden),
                "case {:?}: the sentence must not carry {forbidden:?}, got {answered:?}",
                case.case
            );
        }
    }
}

/// RULE, the catalog half: every entry is keyed by the expression the MODEL declares for the
/// shape reached at the member, so an entry that drifts from the model reaches nothing. Each
/// expression is compared against the one this suite reads off the model for the same shape,
/// over the OPERATION the entry words — one shape carries two entries, the operation recorded
/// answering its own sentence for every value its form refuses and every other operation
/// answering a sentence only for the values it reads no resource in.
#[test]
fn every_catalogued_form_is_the_expression_the_model_declares() {
    // (the shape, the expression the model declares for it, the operation a refusal was
    // reached for, the sentence it answers)
    let rows: &[(&str, String, Option<&str>, &str)] = &[
        (
            "AutomatedReasoningPolicyArn, exported",
            format!("^{POLICY_ARN_EXPRESSION}$"),
            Some("ExportAutomatedReasoningPolicyVersion"),
            PROVIDED_ARN_INVALID,
        ),
        (
            "AutomatedReasoningPolicyArn, read",
            format!("^{POLICY_ARN_EXPRESSION}$"),
            Some("GetAutomatedReasoningPolicy"),
            PROVIDED_ARN_INVALID,
        ),
        (
            "ModelInvocationJobIdentifier",
            format!("^{JOB_IDENTIFIER_EXPRESSION}$"),
            None,
            JOB_ARN_INVALID,
        ),
        (
            "TrustedAccessProgramIdentifier",
            format!("^{PROGRAM_IDENTIFIER_EXPRESSION}$"),
            None,
            PROGRAM_IDENTIFIER_INVALID,
        ),
        (
            "CustomModelDeploymentIdentifier",
            DEPLOYMENT_IDENTIFIER_PATTERN.to_string(),
            Some("GetCustomModelDeployment"),
            DEPLOYMENT_IDENTIFIER_INVALID,
        ),
        (
            "ProjectIdentifier",
            format!("^{PROJECT_IDENTIFIER_EXPRESSION}$"),
            Some("ArchiveProject"),
            PROVIDED_ARN_INVALID,
        ),
        (
            "ModelIdentifier",
            MODEL_IDENTIFIER_PATTERN.to_string(),
            Some("DeleteCustomModel"),
            INVALID_MODEL_IDENTIFIER,
        ),
        (
            "BaseModelIdentifier",
            BASE_MODEL_IDENTIFIER_PATTERN.to_string(),
            Some("CreateModelCustomizationJob"),
            INVALID_MODEL_IDENTIFIER,
        ),
    ];
    for (shape, expression, operation, sentence) in rows {
        let found = bedrock::state::self_read_identifier_for(expression, *operation);
        assert!(
            found.is_some_and(|entry| entry.sentence == *sentence),
            "case {shape}: the catalog must answer {sentence:?} for the expression the model \
             declares, got {found:?}"
        );
    }
    assert_eq!(
        bedrock::state::SELF_READ_IDENTIFIER_SHAPES.len(),
        rows.len(),
        "every catalogued form must be pinned by a row of this suite, and the catalog holds \
         {:?}",
        bedrock::state::SELF_READ_IDENTIFIER_SHAPES
    );
}
