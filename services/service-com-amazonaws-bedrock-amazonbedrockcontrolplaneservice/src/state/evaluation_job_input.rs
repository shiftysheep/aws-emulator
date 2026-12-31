// SPDX-License-Identifier: CC0-1.0

//! The input rules `CreateEvaluationJob` enforces BEYOND the constraints codegen captured off
//! the member shapes, and the clauses they are refused with.
//!
//! Amazon Bedrock's control plane answers one endpoint out of several request validators, and
//! this operation's validator is narrower than the shapes its members reach in two places:
//!
//! 1. **`customerEncryptionKeyId` must be an ARN.** The member targets `KmsKeyId`, whose
//!    `@pattern` admits four spellings of one key — a key ARN, a bare key id, an alias name and
//!    an alias ARN (`smithy_query(query="shape",shape="KmsKeyId")`) — while this operation
//!    documents the member as "your customer managed encryption key Amazon Resource Name (ARN)"
//!    (`smithy_query(query="doc",shape="CreateEvaluationJobRequest",member="customerEncryptionKeyId")`)
//!    and enforces exactly the ARN alternative of that expression
//!    ([`CUSTOMER_ENCRYPTION_KEY_ARN_PATTERN`]). A value outside it is a `@pattern` refusal like
//!    any other — the member's position and the expression the WHOLE value must satisfy — and
//!    no job is created.
//! 2. **`taskType` is validated for a MODEL evaluation only.** `EvaluationTaskType` carries the
//!    task types a model evaluation runs ([`MODEL_EVALUATION_TASK_TYPES`]), and the member
//!    itself says that is where it applies: "this applies only to model evaluation jobs and is
//!    ignored for knowledge base evaluation jobs"
//!    (`smithy_query(query="doc",shape="EvaluationDatasetMetricConfig",member="taskType")`). So
//!    a knowledge-base (RAG) job's task type is not held to that value set — a RAG job's
//!    `applicationType` says the member is ignored — while a model evaluation's is, which is the
//!    enum refusal the member's own set states.
//!
//! Both are stated over the same structured [`Violation`] the framework's own boundary walk
//! produces, so an input rule this operation enforces itself is worded exactly as one the model
//! carries rather than in a second wording kept here. WHICH renderer states the clause follows
//! what each refusal is recorded stating about the value the member held: the task type goes
//! through this service's own clause rule over every constrained member of every operation
//! ([`crate::service::validation::envelope`]), which QUOTES the value for an operation whose
//! refusals this service is recorded quoting, this one among them; the encryption key is
//! QUOTED by the framework's own clause for a `@pattern` violation ([`Violation::message`]) —
//! and the expression it states is the one THIS OPERATION enforces rather than a shape of the
//! model, so it is not a shape this service's clause catalogue can be keyed by. Both carry the
//! same envelope over the one clause they state ([`ONE_VALIDATION_ERROR`]).
//!
//!
//! Both are asked BEFORE anything is minted, because both are about the request rather than
//! about what the account holds.

use std::collections::HashMap;
use std::sync::LazyLock;

use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};

use crate::ops::types::{
    EvaluationConfig, EvaluationDatasetMetricConfig, EvaluationInferenceConfig,
};

/// The expression `CreateEvaluationJob` holds `customerEncryptionKeyId` to: the ARN
/// alternative of `KmsKeyId`'s own `@pattern`, anchored at both ends so the WHOLE value has to
/// satisfy it.
///
/// Spelled as the model spells that alternative — a key ARN or an alias ARN of any partition,
/// Region and 12-digit account — so the clause a refusal states carries the service's own
/// expression rather than a paraphrase of it.
pub const CUSTOMER_ENCRYPTION_KEY_ARN_PATTERN: &str = "^arn:aws(-[^:]+)?:kms:[a-zA-Z0-9-]*:\
     [0-9]{12}:((key/[a-zA-Z0-9-]{36})|(alias/[a-zA-Z0-9-_/]+))$";

/// The member path a `customerEncryptionKeyId` clause is reported at: a top-level member of
/// this operation's input, in the lowerCamel spelling every member path uses.
const CUSTOMER_ENCRYPTION_KEY_PATH: &str = "customerEncryptionKeyId";

/// The AWS envelope over a refusal stating ONE clause, which is what each of these rules
/// states: the same opening this service's own clause renderer writes
/// ([`crate::service::validation::envelope`]) for a refusal carrying one violation.
const ONE_VALIDATION_ERROR: &str = "1 validation error detected: ";

/// [`CUSTOMER_ENCRYPTION_KEY_ARN_PATTERN`] compiled once, with the maintained engine this
/// crate reads every other caller-supplied expression with.
static CUSTOMER_ENCRYPTION_KEY_ARN: LazyLock<::regex::Regex> = LazyLock::new(|| {
    ::regex::Regex::new(CUSTOMER_ENCRYPTION_KEY_ARN_PATTERN)
        .expect("the ARN expression this service enforces is a valid regular expression")
});

/// The task types a MODEL evaluation job's `datasetMetricConfigs` may name, as the model
/// declares the value set and in the order it declares it
/// (`smithy_query(query="shape",shape="EvaluationTaskType")`: `Summarization`,
/// `Classification`, `QuestionAndAnswer`, `Generation`, `Custom`).
///
/// Written out in the MODEL's order because that is the order the clause states the set in,
/// while the catalogue codegen builds for the same enum
/// ([`crate::ops::types::EVALUATION_TASK_TYPE_VALUES`]) is sorted.
pub const MODEL_EVALUATION_TASK_TYPES: &[&str] = &[
    "Summarization",
    "Classification",
    "QuestionAndAnswer",
    "Generation",
    "Custom",
];

/// The `ApplicationType` of a job that evaluates a KNOWLEDGE BASE rather than a model
/// (`smithy_query(query="shape",shape="ApplicationType")`: `ModelEvaluation`,
/// `RagEvaluation`) — the one whose `taskType` the service does not hold to the model
/// evaluation's task set (see the module docs).
pub const RAG_EVALUATION: &str = "RagEvaluation";

/// The `ApplicationType` of a job that evaluates a MODEL, the other value of that same enum.
pub const MODEL_EVALUATION: &str = "ModelEvaluation";

/// The `ApplicationType` a stored evaluation job carries: the one the request stated, and the
/// one the job's own configuration says it is where the request stated none.
///
/// The member "specifies whether the evaluation job is for evaluating a model or evaluating a
/// knowledge base (retrieval and response generation)"
/// (`smithy_query(query="doc",shape="EvaluationSummary",member="applicationType")`), and the
/// `inferenceConfig` a create carries is what the job evaluates — "the models or Knowledge Bases
/// to be evaluated", whose union names either models or RAG sources
/// (`smithy_query(query="shape",shape="EvaluationInferenceConfig")`). So a job whose inference
/// configuration names knowledge bases is a knowledge-base evaluation and one whose
/// configuration names models is a model evaluation, whether or not the request spelled it out:
/// the reads report WHAT the job evaluates rather than only what the request repeated.
///
/// The request's own value is kept where it states one, since that is the member it stated.
#[must_use]
pub fn application_type_of(
    stated: Option<String>,
    inference_config: &EvaluationInferenceConfig,
) -> Option<String> {
    if stated.is_some() {
        return stated;
    }
    Some(
        match inference_config {
            EvaluationInferenceConfig::ragConfigs(_) => RAG_EVALUATION,
            EvaluationInferenceConfig::Models(_) => MODEL_EVALUATION,
        }
        .to_string(),
    )
}

/// Why `customer_encryption_key_id` is not a value this operation admits, or `None` when it is
/// — which is also the answer for a request naming no key at all, the member being optional.
#[must_use]
pub fn customer_encryption_key_violation(
    customer_encryption_key_id: Option<&str>,
) -> Option<String> {
    let requested = customer_encryption_key_id?;
    if CUSTOMER_ENCRYPTION_KEY_ARN.is_match(requested) {
        return None;
    }
    // The framework's own clause for a `@pattern` violation: the member's position, the value
    // it held and the expression the WHOLE value must satisfy, which is the anchored expression
    // above with the anchors carried away (see the module docs).
    Some(format!(
        "{ONE_VALIDATION_ERROR}{}",
        Violation {
            path: CUSTOMER_ENCRYPTION_KEY_PATH.to_string(),
            kind: ViolationKind::Pattern(::service_common::validation::whole_value_expression(
                CUSTOMER_ENCRYPTION_KEY_ARN_PATTERN
            )),
            value: Some(requested.to_string()),
            sensitive: false,
        }
        .message()
    ))
}

/// Why a `taskType` the request carries is not one this operation admits, or `None` when every
/// one of them is.
///
/// `application_type` is what the request said it is evaluating: a knowledge-base (RAG) job's
/// task type is not held to the model evaluation's task set, because the member applies to a
/// model evaluation alone (see the module docs).
///
/// The FIRST offending entry is reported, which is the clause the one formatter would state for
/// a request whose entries break the same requirement at different positions.
#[must_use]
pub fn task_type_violation(
    evaluation_config: &EvaluationConfig,
    application_type: Option<&str>,
    operation: &str,
) -> Option<String> {
    if application_type == Some(RAG_EVALUATION) {
        return None;
    }
    let (variant, configured): (&str, &[EvaluationDatasetMetricConfig]) = match evaluation_config {
        EvaluationConfig::Automated(automated) => ("automated", &automated.dataset_metric_configs),
        EvaluationConfig::Human(human) => ("human", &human.dataset_metric_configs),
    };
    let (position, offending) = configured
        .iter()
        .enumerate()
        .find(|(_, entry)| !MODEL_EVALUATION_TASK_TYPES.contains(&entry.task_type.as_str()))?;
    refusal(
        Violation {
            // The path the framework's own walk spells for a member inside a list element: the
            // element's 1-based position, the collection step, then the member.
            path: format!(
                "evaluationConfig.{variant}.datasetMetricConfigs.{}.member.taskType",
                position + 1
            ),
            kind: ViolationKind::EnumValue(
                MODEL_EVALUATION_TASK_TYPES
                    .iter()
                    .map(|value| (*value).to_string())
                    .collect(),
            ),
            value: Some(offending.task_type.clone()),
            sensitive: false,
        },
        operation,
    )
}

/// One violation as this service's own refusal states it — the AWS envelope over the clause,
/// through the ONE formatter (see the module docs).
///
/// `None` only when that formatter has nothing to state, which it never has for a violation
/// handed to it; the caller then refuses nothing, which is the fail-safe direction.
fn refusal(violation: Violation, operation: &str) -> Option<String> {
    crate::service::validation::envelope(
        &[violation],
        &HashMap::new(),
        &HashMap::new(),
        Some(operation),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: `customerEncryptionKeyId` admits a KMS key ARN and an alias ARN and nothing else,
    /// and a value outside that expression is refused stating the member, the value and the
    /// expression the whole value must satisfy.
    ///
    /// The rows differ along the SPELLING the `KmsKeyId` shape admits (a key ARN, an alias ARN,
    /// a bare key id, a bare alias name), along the partition and Region the ARN names, and
    /// along the ways an ARN can be malformed.
    #[test]
    fn only_a_key_or_alias_arn_is_admitted() {
        let account = "000000000000";
        let key_id = "1234abcd-12ab-34cd-56ef-1234567890ab";
        // (case, the value the request carries, whether this operation admits it)
        let rows: Vec<(&str, String, bool)> = vec![
            (
                "a key ARN of the signing region",
                format!("arn:aws:kms:us-west-2:{account}:key/{key_id}"),
                true,
            ),
            (
                "a key ARN of another partition",
                format!("arn:aws-cn:kms:cn-north-1:{account}:key/{key_id}"),
                true,
            ),
            (
                "an alias ARN",
                format!("arn:aws:kms:us-west-2:{account}:alias/evaluation-jobs"),
                true,
            ),
            (
                "an alias ARN with a path",
                format!("arn:aws:kms:eu-west-1:{account}:alias/team/evaluation_jobs"),
                true,
            ),
            ("a bare key id", key_id.to_string(), false),
            ("a bare alias name", "alias/evaluation-jobs".to_string(), false),
            (
                "an ARN of another service",
                format!("arn:aws:s3:us-west-2:{account}:key/{key_id}"),
                false,
            ),
            (
                "an ARN whose account is not twelve digits",
                format!("arn:aws:kms:us-west-2:1234:key/{key_id}"),
                false,
            ),
            (
                "an ARN naming no resource",
                format!("arn:aws:kms:us-west-2:{account}:"),
                false,
            ),
            (
                "a key ARN with something after it",
                format!("arn:aws:kms:us-west-2:{account}:key/{key_id} "),
                false,
            ),
            ("the empty value", String::new(), false),
        ];
        for (case, value, admitted) in rows {
            let refused = customer_encryption_key_violation(Some(&value));
            assert_eq!(
                refused.is_none(),
                admitted,
                "case {case:?}: expected admitted={admitted}, got {refused:?}"
            );
            if let Some(stated) = refused {
                let expected = format!(
                    "1 validation error detected: Value '{value}' at 'customerEncryptionKeyId' \
                     failed to satisfy constraint: Member must satisfy regular expression \
                     pattern: arn:aws(-[^:]+)?:kms:[a-zA-Z0-9-]*:[0-9]{{12}}:\
                     ((key/[a-zA-Z0-9-]{{36}})|(alias/[a-zA-Z0-9-_/]+))"
                );
                assert_eq!(
                    stated, expected,
                    "case {case:?}: expected {expected:?}, got {stated:?}"
                );
            }
        }
        // ...and a request naming no key at all states nothing, the member being optional.
        let absent = customer_encryption_key_violation(None);
        assert!(
            absent.is_none(),
            "case \"no customerEncryptionKeyId\": expected nothing stated, got {absent:?}"
        );
    }

    /// RULE: a MODEL evaluation's `taskType` is held to the task set the model declares, and a
    /// knowledge-base (RAG) evaluation's is not — whichever `evaluationConfig` variant carries
    /// it and whichever position in the list it sits at.
    ///
    /// The rows differ along the application type, along the variant (`automated`, `human`),
    /// along the position of the offending entry and along the task type itself — including
    /// every value the model declares, which no application type refuses.
    #[test]
    fn a_task_type_is_validated_for_a_model_evaluation_only() {
        let entry = |task_type: &str| EvaluationDatasetMetricConfig {
            task_type: task_type.to_string(),
            dataset: crate::ops::types::EvaluationDataset {
                name: "custom-prompts".to_string(),
                dataset_location: None,
            },
            metric_names: vec!["Builtin.Accuracy".to_string()],
        };
        let automated = |task_types: &[&str]| {
            EvaluationConfig::Automated(crate::ops::types::AutomatedEvaluationConfig {
                dataset_metric_configs: task_types.iter().map(|task| entry(task)).collect(),
                evaluator_model_config: None,
                custom_metric_config: None,
            })
        };
        let human = |task_types: &[&str]| {
            EvaluationConfig::Human(crate::ops::types::HumanEvaluationConfig {
                human_workflow_config: None,
                custom_metrics: None,
                dataset_metric_configs: task_types.iter().map(|task| entry(task)).collect(),
            })
        };

        // Every value the model declares is admitted, whatever carries it.
        for task_type in MODEL_EVALUATION_TASK_TYPES {
            for (case, config) in [
                ("automated", automated(&[task_type])),
                ("human", human(&[task_type])),
            ] {
                let refused = task_type_violation(&config, None, "CreateEvaluationJob");
                assert!(
                    refused.is_none(),
                    "case {case:?} {task_type:?}: a modelled task type is admitted, got \
                     {refused:?}"
                );
            }
        }

        // (case, the task types the list carries, the application type, the path a clause
        // states — `None` where the request is admitted)
        type Row = (&'static str, Vec<&'static str>, Option<&'static str>, Option<&'static str>);
        let rows: Vec<Row> = vec![
            (
                "a knowledge-base job's task type outside the set",
                vec!["General"],
                Some(RAG_EVALUATION),
                None,
            ),
            (
                "a knowledge-base job behind a modelled task type",
                vec!["Summarization", "General"],
                Some(RAG_EVALUATION),
                None,
            ),
            (
                "a model evaluation naming that same task type",
                vec!["General"],
                Some("ModelEvaluation"),
                Some("evaluationConfig.automated.datasetMetricConfigs.1.member.taskType"),
            ),
            (
                "a job that states no application type",
                vec!["General"],
                None,
                Some("evaluationConfig.automated.datasetMetricConfigs.1.member.taskType"),
            ),
            (
                "the second entry of a model evaluation",
                vec!["Summarization", "Retrieval"],
                Some("ModelEvaluation"),
                Some("evaluationConfig.automated.datasetMetricConfigs.2.member.taskType"),
            ),
            (
                "a task type differing only in case",
                vec!["summarization"],
                Some("ModelEvaluation"),
                Some("evaluationConfig.automated.datasetMetricConfigs.1.member.taskType"),
            ),
        ];
        for (case, task_types, application_type, path) in rows {
            let refused = task_type_violation(
                &automated(&task_types),
                application_type,
                "CreateEvaluationJob",
            );
            match path {
                None => assert!(
                    refused.is_none(),
                    "case {case:?}: expected nothing stated, got {refused:?}"
                ),
                Some(path) => {
                    // The value the request carried is QUOTED: this operation's refusals are
                    // recorded stating it for every member of its input and every constraint
                    // class (`crate::service::validation`), and the offending task type is
                    // the first entry's.
                    let offending = task_types
                        .iter()
                        .find(|task_type| !MODEL_EVALUATION_TASK_TYPES.contains(task_type))
                        .expect("a row that states a path carries an offending task type");
                    let expected = format!(
                        "1 validation error detected: Value '{offending}' at '{path}' failed to \
                         satisfy constraint: Member must satisfy enum value set: [Summarization, \
                         Classification, QuestionAndAnswer, Generation, Custom]"
                    );
                    assert_eq!(
                        refused.as_deref(),
                        Some(expected.as_str()),
                        "case {case:?}: expected {expected:?}, got {refused:?}"
                    );
                }
            }
        }

        // The human variant states its own path at its own position.
        let stated = task_type_violation(
            &human(&["Summarization", "General"]),
            Some("ModelEvaluation"),
            "CreateEvaluationJob",
        );
        assert!(
            stated.is_some_and(|message| message
                .contains("evaluationConfig.human.datasetMetricConfigs.2.member.taskType")),
            "case \"the second entry of a human evaluation\": expected the human variant's own \
             path at position 2, got {:?}",
            task_type_violation(
                &human(&["Summarization", "General"]),
                Some("ModelEvaluation"),
                "CreateEvaluationJob",
            )
        );
    }
}
