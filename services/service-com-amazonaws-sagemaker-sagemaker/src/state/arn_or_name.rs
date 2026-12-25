// SPDX-License-Identifier: CC0-1.0

//! The ARN GRAMMAR a value written in ARN form has to satisfy when the member carrying it
//! accepts either a bare resource name or that resource's ARN, and the refusal a value that
//! satisfies no such grammar is answered with.
//!
//! # The rule
//!
//! Two of this model's name-or-ARN shapes leave the resource-TYPE segment of the ARN
//! alternative OPEN — `ArnOrName`
//! (`smithy_query(query="shape",shape="ArnOrName")`:
//! `^(arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:[a-z\-]*\/)?…`) and
//! `VersionedArnOrName` (the same alternative with a trailing version) — so the constraint
//! walk admits an ARN of ANY SageMaker resource type at a member that addresses exactly one
//! KIND of resource. SageMaker resolves the ARN form against that kind's OWN ARN shape before
//! it looks anything up, so a value that clears the member's length and pattern bounds and is
//! still no ARN of the kind the member addresses is refused as the malformed input it is,
//! rather than reported as a resource the account does not hold: the two refusal classes are
//! what tells a caller to fix the value apart from telling it to create the resource.
//!
//! The service's other name-or-ARN shapes need nothing here, because their own patterns PIN
//! the kind segment and the constraint walk therefore refuses a foreign ARN before any handler
//! runs: `HubNameOrArn` (`…:hub\/`), `PipelineNameOrArn` (`…:pipeline/`),
//! `ModelCardNameOrArn` (`…:model-card/`) and `FeatureGroupNameOrArn` (`…:feature-group\/`).
//!
//! # The refusal
//!
//! One clause, inside the framework's own `1 validation error detected: ` envelope — the
//! tree's shared rendering ([`::service_common::validation_message::envelope_over`]) over the
//! framework's own clause for a pattern violation
//! ([`::aws_smithy_schema_server::Violation::message`]) — so a requirement this module states
//! reads exactly like one the constraint walk reports. The clause quotes the value AS THE
//! REQUEST SENT IT, names the ARN member the value was read as, and states the expression the
//! MODEL declares for that member's shape.
//!
//! # The other refusal a malformed ARN earns
//!
//! An operation that resolves such a value by PARSING the ARN rather than by matching it has to
//! map the resource-TYPE segment onto a resource type before anything else can be read off it,
//! and a segment naming no resource kind of this service stops that parse: the refusal then
//! names the SEGMENT rather than an expression ([`arn_resource_type_refusal`], over the kinds
//! this service's ARNs name). The two are different facts about the request — "no ARN of the
//! KIND this member addresses" against "no resource type at all" — and which one an operation
//! states is that operation's own reading of the value; both run before any store lookup.

use ::std::sync::OnceLock;

/// The member an `AlgorithmName` written in ARN form is read as, and the expression that
/// member's shape declares.
///
/// Source, character for character:
/// `smithy_query(query="shape",shape="AlgorithmArn")`.
pub const ALGORITHM_ARN_MEMBER: &str = "algorithmArn";
/// See [`ALGORITHM_ARN_MEMBER`].
pub const ALGORITHM_ARN_PATTERN: &str =
    r"^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]{9,16}:[0-9]{12}:algorithm/[\S]{1,2048}$";

/// The member a `ModelPackageGroupName` written in ARN form is read as, and the expression
/// that member's shape declares.
///
/// Source, character for character:
/// `smithy_query(query="shape",shape="ModelPackageGroupArn")`.
pub const MODEL_PACKAGE_GROUP_ARN_MEMBER: &str = "modelPackageGroupArn";
/// See [`MODEL_PACKAGE_GROUP_ARN_MEMBER`].
pub const MODEL_PACKAGE_GROUP_ARN_PATTERN: &str =
    r"^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]{9,16}:[0-9]{12}:model-package-group/[\S]{1,2048}$";

/// The member a `ModelPackageName` written in ARN form is read as, and the expression that
/// member's shape declares.
///
/// Source, character for character:
/// `smithy_query(query="shape",shape="ModelPackageArn")`.
pub const MODEL_PACKAGE_ARN_MEMBER: &str = "modelPackageArn";
/// See [`MODEL_PACKAGE_ARN_MEMBER`].
pub const MODEL_PACKAGE_ARN_PATTERN: &str =
    r"^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]{9,16}:[0-9]{12}:model-package/[\S]{1,2048}$";

/// Why `value`, carried by a member that addresses an ALGORITHM by name or by ARN, is no
/// algorithm ARN — or `None` for a bare name and for every well-formed algorithm ARN.
#[must_use]
pub fn algorithm_arn_form_refusal(value: &str) -> Option<String> {
    static FORM: OnceLock<::regex::Regex> = OnceLock::new();
    arn_form_refusal(
        value,
        ALGORITHM_ARN_MEMBER,
        ALGORITHM_ARN_PATTERN,
        compiled(&FORM, ALGORITHM_ARN_PATTERN),
    )
}

/// The fixed text a value in ARN FORM whose resource-TYPE segment names no resource kind of
/// this service is refused with, by an operation that resolves such a value by PARSING the ARN
/// ([`arn_resource_type_refusal`]); the segment the request sent follows it.
pub const INVALID_RESOURCE_TYPE: &str = "Invalid resource type: ";

/// The resource KINDS this service's ARNs name — the types the resource field of a SageMaker
/// ARN is written with.
///
/// Each one is stated where that kind's own records live, so this is a list of the kinds and
/// not a second spelling of any of them: a kind added to the service joins this set by being
/// declared there. It is what an ARN PARSE resolves a resource type against: a segment outside
/// it names no resource of this service at all, which is a different fact about the request
/// from an ARN of the wrong KIND ([`arn_resource_type_refusal`]).
const RESOURCE_KINDS: &[&str] = &[
    super::ACTION_KIND,
    super::ai_benchmark_job::AI_BENCHMARK_JOB_KIND,
    super::ai_recommendation_job::AI_RECOMMENDATION_JOB_KIND,
    super::AI_WORKLOAD_CONFIG_KIND,
    super::ALGORITHM_ARN_KIND,
    super::APP_IMAGE_CONFIG_ARN_KIND,
    super::ARTIFACT_KIND,
    super::CLUSTER_SCHEDULER_CONFIG_KIND,
    super::CODE_REPOSITORY_ARN_KIND,
    super::COMPILATION_JOB_ARN_KIND,
    super::COMPUTE_QUOTA_KIND,
    super::CONTEXT_KIND,
    super::DOMAIN_ARN_KIND,
    super::EXPERIMENT_KIND,
    super::FEATURE_GROUP_ARN_KIND,
    super::HUB_CONTENT_KIND,
    super::HUB_KIND,
    super::IMAGE_ARN_KIND,
    super::INFERENCE_EXPERIMENT_KIND,
    super::INFERENCE_ROUTER_KIND,
    super::job::JOB_ARN_KIND,
    super::LINEAGE_GROUP_KIND,
    super::MLFLOW_APP_ARN_KIND,
    super::MODEL_CARD_KIND,
    super::MODEL_MONITOR_CONFIG_KIND,
    super::MODEL_PACKAGE_GROUP_ARN_KIND,
    super::MODEL_PACKAGE_KIND,
    super::NOTEBOOK_INSTANCE_ARN_KIND,
    super::NOTEBOOK_LIFECYCLE_CONFIG_ARN_KIND,
    super::PARTNER_APP_ARN_KIND,
    super::PIPELINE_ARN_KIND,
    super::PROJECT_ARN_KIND,
    super::SPACE_ARN_KIND,
    super::STUDIO_LIFECYCLE_CONFIG_ARN_KIND,
    super::TRACKING_SERVER_KIND,
    super::TRAINING_SESSION_ARN_KIND,
    super::TRIAL_COMPONENT_KIND,
    super::TRIAL_KIND,
    super::USER_PROFILE_ARN_KIND,
    // The kinds whose ARN this service mints at the operation that creates the resource,
    // written there as the kind the modelled ARN shape pins
    // (`smithy_query(query="shape",shape="EndpointArn,ModelArn,ClusterArn,TrainingJobArn")`
    // and the sibling job shapes).
    "automl-job",
    "cluster",
    "endpoint",
    "endpoint-config",
    "inference-recommendations-job",
    "model",
    "processing-job",
    "training-job",
    "transform-job",
];

/// Why `value`, carried by a member whose ARN form an operation resolves by PARSING it, names
/// no resource kind of this service — or `None` for a bare name, for a value no ARN can be read
/// out of at all, and for every ARN whose resource type IS one of this service's kinds.
///
/// The two refusals a malformed ARN earns are not the same fact, and SageMaker words them
/// differently. One is "this is no ARN of the KIND this member addresses", which is the ARN
/// GRAMMAR of that kind ([`model_package_group_arn_form_refusal`] and its siblings). The other
/// is the one here: an operation that resolves the value by PARSING the ARN has to map its
/// resource-TYPE segment onto a resource type before anything else can be read off it, and a
/// segment that is no type at all stops the parse — so the refusal names that segment rather
/// than an expression. Both precede every store lookup.
#[must_use]
pub fn arn_resource_type_refusal(value: &str) -> Option<String> {
    if !value.starts_with(super::ARN_PREFIX) {
        return None;
    }
    let stated = ::service_common::arn::parse(value)?.resource_type();
    (!RESOURCE_KINDS.contains(&stated)).then(|| format!("{INVALID_RESOURCE_TYPE}{stated}"))
}

/// Why `value`, carried by a member that addresses a MODEL PACKAGE GROUP by name or by ARN, is
/// no model-package-group ARN — or `None` for a bare name and for every well-formed one.
#[must_use]
pub fn model_package_group_arn_form_refusal(value: &str) -> Option<String> {
    static FORM: OnceLock<::regex::Regex> = OnceLock::new();
    arn_form_refusal(
        value,
        MODEL_PACKAGE_GROUP_ARN_MEMBER,
        MODEL_PACKAGE_GROUP_ARN_PATTERN,
        compiled(&FORM, MODEL_PACKAGE_GROUP_ARN_PATTERN),
    )
}

/// Why `value`, carried by a member that addresses a MODEL PACKAGE by name, by versioned name
/// or by ARN, is no model-package ARN — or `None` for either name form and for every
/// well-formed model-package ARN.
#[must_use]
pub fn model_package_arn_form_refusal(value: &str) -> Option<String> {
    static FORM: OnceLock<::regex::Regex> = OnceLock::new();
    arn_form_refusal(
        value,
        MODEL_PACKAGE_ARN_MEMBER,
        MODEL_PACKAGE_ARN_PATTERN,
        compiled(&FORM, MODEL_PACKAGE_ARN_PATTERN),
    )
}

/// The one reading every refusal above takes: a value NOT in ARN form is a bare name and
/// states nothing to check, and one in ARN form is held to `form` — the expression `pattern`
/// writes, compiled once per kind for the process.
fn arn_form_refusal(
    value: &str,
    member: &str,
    pattern: &str,
    form: &::regex::Regex,
) -> Option<String> {
    if !value.starts_with(super::ARN_PREFIX) || form.is_match(value) {
        return None;
    }
    let clause = ::aws_smithy_schema_server::Violation {
        path: member.to_string(),
        kind: ::aws_smithy_schema_server::ViolationKind::Pattern(pattern.to_string()),
        value: Some(value.to_string()),
        sensitive: false,
    }
    .message();
    ::service_common::validation_message::envelope_over(&[clause])
}

/// `pattern` compiled, once for the process: each expression is a constant, so compiling it
/// per request would be work repeated for every read that resolves a name-or-ARN member.
fn compiled<'form>(form: &'form OnceLock<::regex::Regex>, pattern: &str) -> &'form ::regex::Regex {
    form.get_or_init(|| ::regex::Regex::new(pattern).expect("the modelled ARN pattern compiles"))
}

#[cfg(test)]
mod tests {
    use super::{
        algorithm_arn_form_refusal, model_package_arn_form_refusal,
        model_package_group_arn_form_refusal, ALGORITHM_ARN_PATTERN,
    };

    /// RULE: a value a name-or-ARN member carries in ARN FORM is held to the ARN grammar of the
    /// KIND that member addresses, and anything else the member admits states nothing.
    ///
    /// The rows differ along what the rule generalises over: the form of the value (a bare
    /// name, a versioned name, an ARN of the right kind, an ARN of another kind, an ARN of no
    /// kind at all), its length, and which kind's reading is taken.
    #[test]
    fn an_arn_form_is_held_to_its_kinds_grammar() {
        let account = "000000000000";
        let right = format!("arn:aws:sagemaker:us-west-2:{account}:algorithm/scorer");
        // A value of exactly the 170 characters `ArnOrName` admits whose resource-type segment
        // is not `algorithm`: it clears the member's bounds and is still no algorithm ARN.
        let padded = format!(
            "arn:aws:sagemaker:us-west-2:{account}:{}/scorer",
            "a".repeat(170 - format!("arn:aws:sagemaker:us-west-2:{account}:/scorer").len())
        );
        // (case, value, whether the ARN rule refuses it)
        let rows: [(&str, String, bool); 6] = [
            ("a bare name", "scorer".to_string(), false),
            ("an algorithm ARN", right.clone(), false),
            (
                "an ARN of another resource kind",
                format!("arn:aws:sagemaker:us-west-2:{account}:model-package/scorer"),
                true,
            ),
            ("a 170-character non-algorithm ARN", padded.clone(), true),
            (
                "an ARN of no resource at all",
                format!("arn:aws:sagemaker:us-west-2:{account}:algorithm/"),
                true,
            ),
            (
                "an ARN whose Region segment is empty",
                format!("arn:aws:sagemaker::{account}:algorithm/scorer"),
                true,
            ),
        ];
        for (case, value, refused) in rows {
            let refusal = algorithm_arn_form_refusal(&value);
            assert_eq!(
                refusal.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {refusal:?}"
            );
            if let Some(refusal) = refusal {
                assert_eq!(
                    refusal,
                    format!(
                        "1 validation error detected: Value '{value}' at 'algorithmArn' failed \
                         to satisfy constraint: Member must satisfy regular expression pattern: \
                         {ALGORITHM_ARN_PATTERN}"
                    ),
                    "case {case:?}: the clause states the value as sent, the ARN member and the \
                     modelled expression"
                );
            }
        }
        assert_eq!(padded.chars().count(), 170, "the padded case is at the bound");
    }

    /// RULE: each kind's reading is held to its OWN grammar, so an ARN of one kind is refused
    /// at a member addressing another.
    #[test]
    fn each_kind_reads_its_own_grammar() {
        /// The reading one row takes: a kind's own `…_arn_form_refusal`.
        type Reading = fn(&str) -> Option<String>;
        let group = "arn:aws:sagemaker:us-west-2:000000000000:model-package-group/catalog";
        let package = "arn:aws:sagemaker:us-west-2:000000000000:model-package/catalog/3";
        // (case, the reading, the value, whether it is refused)
        let rows: [(&str, Reading, &str, bool); 6] = [
            (
                "a group ARN at the group member",
                model_package_group_arn_form_refusal,
                group,
                false,
            ),
            (
                "a package ARN at the group member",
                model_package_group_arn_form_refusal,
                package,
                true,
            ),
            (
                "a package ARN at the package member",
                model_package_arn_form_refusal,
                package,
                false,
            ),
            (
                "a group ARN at the package member",
                model_package_arn_form_refusal,
                group,
                true,
            ),
            (
                "a versioned bare name at the package member",
                model_package_arn_form_refusal,
                "catalog/3",
                false,
            ),
            (
                "an algorithm ARN at the package member",
                model_package_arn_form_refusal,
                "arn:aws:sagemaker:us-west-2:000000000000:algorithm/catalog",
                true,
            ),
        ];
        for (case, reading, value, refused) in rows {
            let refusal = reading(value);
            assert_eq!(
                refusal.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {refusal:?}"
            );
        }
    }
}
