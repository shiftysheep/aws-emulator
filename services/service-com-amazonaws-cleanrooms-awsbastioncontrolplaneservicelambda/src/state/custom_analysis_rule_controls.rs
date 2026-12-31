// SPDX-License-Identifier: CC0-1.0

//! The controls of a CUSTOM analysis rule that only a QUERY can honour, and the two
//! decisions this service takes about them.
//!
//! A custom analysis rule carries three members that constrain what a QUERY may do with the
//! table's columns: `disallowedOutputColumns` ("a list of columns that aren't allowed to be
//! shown in the query output"), `aggregationThresholds` ("the aggregation thresholds that
//! each query output group must satisfy") and `comparisonControls` ("the controls that
//! restrict how a query can compare the columns in the configured table"). The model states
//! the consequence for the last two itself — "You can't use aggregation thresholds ... when
//! `allowedAnalyses` allows only jobs" and "You can't use comparison controls ... when
//! `allowedAnalyses` allows only jobs" — and the same caveat is repeated word for word on
//! the intermediate-table custom rule, so both rule classes are judged by the one catalog
//! here ([`QUERY_ONLY_CONTROLS`]).
//!
//! That gives this service two decisions, both of them about a control nothing on the JOB
//! plane can enforce:
//!
//! * a rule whose `allowedAnalyses` allows only jobs may not carry one of the controls the
//!   model bars from such a policy ([`control_barred_from_a_job_only_policy`]), so the
//!   create or the update that would store it is refused and commits nothing;
//! * a protected job may not run over a referenced table whose stored custom rule carries
//!   one of these controls at all ([`control_a_protected_job_cannot_honour`]), because the
//!   PySpark analysis the job runs cannot apply a control stated about a query's output —
//!   so the start is refused and no job is recorded.
//!
//! Which member is reported when a policy carries more than one is the FIRST in the order
//! the model declares them, so one policy earns one refusal whichever reader took it.

use super::*;

use crate::ops::types::{
    AnalysisRuleCustom, IntermediateTableAnalysisRuleCustom, IntermediateTableAnalysisRulePolicy,
    IntermediateTableAnalysisRulePolicyV1,
};

/// The job wildcard of `AllowedAnalysesList`, whose member admits
/// `ANY_QUERY | ANY_JOB | <an analysis template ARN>`: the value that allows a job and no
/// query, so a policy naming it and nothing else is one that "allows only jobs".
pub const ALLOWED_ANALYSES_ANY_JOB: &str = "ANY_JOB";

/// `AnalysisRuleCustom$disallowedOutputColumns` — the member a refusal names this control by.
pub const CUSTOM_CONTROL_DISALLOWED_OUTPUT_COLUMNS: &str = "disallowedOutputColumns";

/// `AnalysisRuleCustom$aggregationThresholds` — the member a refusal names this control by.
pub const CUSTOM_CONTROL_AGGREGATION_THRESHOLDS: &str = "aggregationThresholds";

/// `AnalysisRuleCustom$comparisonControls` — the member a refusal names this control by.
pub const CUSTOM_CONTROL_COMPARISON_CONTROLS: &str = "comparisonControls";

/// Which of the two sentences a protected job over a table carrying one of these controls
/// is refused with: AWS words the controls that state something about the ANALYSIS the
/// template runs differently from the one that states what the TABLE does not allow in a
/// query's output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JobRefusal {
    /// The control is something the PySpark analysis templates do not support.
    TemplatesDoNotSupport,
    /// The control is something the referenced tables do not allow.
    TablesDoNotAllow,
}

/// One control of a custom analysis rule that only a query can honour.
#[derive(Debug, Clone, Copy)]
struct QueryOnlyControl {
    /// The model member name — the one variable part of every refusal about this control.
    member: &'static str,
    /// How a sentence whose SUBJECT is this control names it in prose.
    subject: &'static str,
    /// The sentence a protected job over a table carrying it is refused with.
    job_refusal: JobRefusal,
    /// Whether the model bars it from a policy whose `allowedAnalyses` allows only jobs.
    barred_from_a_job_only_policy: bool,
}

/// Every control of a custom analysis rule that only a query can honour, in the order the
/// model declares the members on `AnalysisRuleCustom` (and on
/// `IntermediateTableAnalysisRuleCustom`, which declares the same three).
///
/// `barred_from_a_job_only_policy` is the model's OWN caveat, carried only by the two
/// members whose documentation states it; `disallowedOutputColumns` carries no such
/// sentence, so a job-only policy may hold it — a protected job still cannot honour it.
const QUERY_ONLY_CONTROLS: [QueryOnlyControl; 3] = [
    QueryOnlyControl {
        member: CUSTOM_CONTROL_DISALLOWED_OUTPUT_COLUMNS,
        subject: "Disallowed output columns",
        job_refusal: JobRefusal::TablesDoNotAllow,
        barred_from_a_job_only_policy: false,
    },
    QueryOnlyControl {
        member: CUSTOM_CONTROL_AGGREGATION_THRESHOLDS,
        subject: "Aggregation thresholds",
        job_refusal: JobRefusal::TemplatesDoNotSupport,
        barred_from_a_job_only_policy: true,
    },
    QueryOnlyControl {
        member: CUSTOM_CONTROL_COMPARISON_CONTROLS,
        subject: "Comparison controls",
        job_refusal: JobRefusal::TemplatesDoNotSupport,
        barred_from_a_job_only_policy: true,
    },
];

/// What a custom analysis rule's policy carries, read as the controls a decision here is
/// about: the analyses it allows, and which of the query-only controls it states.
///
/// A control is CARRIED when it states something: a `comparisonControls` structure is
/// present or absent, while `disallowedOutputColumns` and `aggregationThresholds` are
/// lists, and an empty list states nothing — it disallows no column and sets no threshold.
#[derive(Debug, Clone, Copy, Default)]
pub struct CustomAnalysisRuleControls<'policy> {
    /// `allowedAnalyses` as the policy carries it.
    pub allowed_analyses: &'policy [String],
    /// Whether `disallowedOutputColumns` names a column.
    pub disallowed_output_columns: bool,
    /// Whether `aggregationThresholds` states a threshold.
    pub aggregation_thresholds: bool,
    /// Whether `comparisonControls` is configured.
    pub comparison_controls: bool,
}

impl<'policy> CustomAnalysisRuleControls<'policy> {
    /// The controls `custom` carries, for the custom rule of a CONFIGURED table.
    fn of_custom(custom: &'policy AnalysisRuleCustom) -> Self {
        Self {
            allowed_analyses: &custom.allowed_analyses,
            disallowed_output_columns: custom
                .disallowed_output_columns
                .as_ref()
                .is_some_and(|columns| !columns.is_empty()),
            aggregation_thresholds: custom
                .aggregation_thresholds
                .as_ref()
                .is_some_and(|thresholds| !thresholds.is_empty()),
            comparison_controls: custom.comparison_controls.is_some(),
        }
    }

    /// The controls `custom` carries, for the custom rule of an INTERMEDIATE table, whose
    /// shape declares the same three members and leaves `allowedAnalyses` optional.
    fn of_intermediate_custom(custom: &'policy IntermediateTableAnalysisRuleCustom) -> Self {
        Self {
            allowed_analyses: custom
                .allowed_analyses
                .as_deref()
                .unwrap_or_default(),
            disallowed_output_columns: custom
                .disallowed_output_columns
                .as_ref()
                .is_some_and(|columns| !columns.is_empty()),
            aggregation_thresholds: custom
                .aggregation_thresholds
                .as_ref()
                .is_some_and(|thresholds| !thresholds.is_empty()),
            comparison_controls: custom.comparison_controls.is_some(),
        }
    }

    /// Whether this policy carries `control`.
    fn carries(&self, control: &QueryOnlyControl) -> bool {
        match control.member {
            CUSTOM_CONTROL_DISALLOWED_OUTPUT_COLUMNS => self.disallowed_output_columns,
            CUSTOM_CONTROL_AGGREGATION_THRESHOLDS => self.aggregation_thresholds,
            CUSTOM_CONTROL_COMPARISON_CONTROLS => self.comparison_controls,
            _ => false,
        }
    }
}

/// The controls the CUSTOM member of a configured table's analysis-rule policy carries, and
/// `None` for a policy of another rule type — an aggregation or a list rule declares none of
/// these members, so there is nothing here to decide about it.
pub fn custom_controls_of_configured_table_policy(
    policy: &ConfiguredTableAnalysisRulePolicy,
) -> Option<CustomAnalysisRuleControls<'_>> {
    let ConfiguredTableAnalysisRulePolicy::V1(v1) = policy;
    match v1 {
        ConfiguredTableAnalysisRulePolicyV1::Custom(custom) => {
            Some(CustomAnalysisRuleControls::of_custom(custom))
        }
        ConfiguredTableAnalysisRulePolicyV1::Aggregation(_)
        | ConfiguredTableAnalysisRulePolicyV1::List(_) => None,
    }
}

/// The controls an intermediate table's analysis-rule policy carries — its union has the
/// one custom member.
pub fn custom_controls_of_intermediate_table_policy(
    policy: &IntermediateTableAnalysisRulePolicy,
) -> Option<CustomAnalysisRuleControls<'_>> {
    let IntermediateTableAnalysisRulePolicy::V1(v1) = policy;
    match v1 {
        IntermediateTableAnalysisRulePolicyV1::Custom(custom) => {
            Some(CustomAnalysisRuleControls::of_intermediate_custom(custom))
        }
    }
}

/// Whether `allowed_analyses` allows ONLY jobs: it names something, and everything it names
/// is the job wildcard.
///
/// A list that also names `ANY_QUERY`, or an analysis template ARN, allows a query too; an
/// EMPTY list allows nothing at all, and says nothing about jobs.
pub fn allows_only_jobs(allowed_analyses: &[String]) -> bool {
    !allowed_analyses.is_empty()
        && allowed_analyses
            .iter()
            .all(|allowed| allowed == ALLOWED_ANALYSES_ANY_JOB)
}

/// The query-only control `controls` carries that the model bars from a policy allowing only
/// jobs, and `None` when the policy allows a query or carries no such control.
///
/// The first in the order the model declares the members, so a policy carrying both earns
/// one refusal rather than a different one per reader.
pub fn control_barred_from_a_job_only_policy(
    controls: &CustomAnalysisRuleControls<'_>,
) -> Option<&'static str> {
    if !allows_only_jobs(controls.allowed_analyses) {
        return None;
    }
    QUERY_ONLY_CONTROLS
        .iter()
        .find(|control| control.barred_from_a_job_only_policy && controls.carries(control))
        .map(|control| control.member)
}

/// What the service says when an analysis rule would carry `control` while its
/// `allowedAnalyses` allows only jobs.
///
/// The sentence states the control as its SUBJECT, the configuration that bars it, and
/// nothing of the request: `<Control> cannot be configured when only the job wildcard is
/// used in allowedAnalyses.` The one variable part is the control, named by the prose
/// subject of its catalog entry ([`QUERY_ONLY_CONTROLS`]); a control outside that catalog
/// is named by the member the caller passed.
pub fn control_barred_from_a_job_only_policy_message(control: &str) -> String {
    format!(
        "{} cannot be configured when only the job wildcard is used in allowedAnalyses.",
        control_subject(control)
    )
}

/// The query-only control `controls` carries that a protected JOB cannot honour, and `None`
/// for a policy carrying none.
///
/// Every one of them is such a control: each states something about a QUERY — the columns
/// its output may not show, the thresholds its output groups must satisfy, how it may
/// compare columns — and the PySpark program a protected job runs applies none of it. The
/// first in the order the model declares the members, for the same reason as
/// [`control_barred_from_a_job_only_policy`].
pub fn control_a_protected_job_cannot_honour(
    controls: &CustomAnalysisRuleControls<'_>,
) -> Option<&'static str> {
    QUERY_ONLY_CONTROLS
        .iter()
        .find(|control| controls.carries(control))
        .map(|control| control.member)
}

/// What the service says when a protected job's referenced table carries `control`.
///
/// Two sentences, by what the control is about ([`JobRefusal`]): a control the PySpark
/// analysis templates do not support is refused with `The job can't be processed because
/// the PySpark analysis templates don't support <control> settings. Remove <control> from
/// the referenced tables and try again.`, and a control the tables do not allow in a query's
/// output with `The job can't be processed because referenced tables don't allow <control>
/// settings. Remove <control> from the tables and try again.` Everything but the control is
/// fixed text, and the control is the MEMBER name of the offending analysis-rule member,
/// which appears twice: once in the diagnosis and once in the remedy.
pub fn protected_job_control_refusal_message(control: &str) -> String {
    let refusal = QUERY_ONLY_CONTROLS
        .iter()
        .find(|known| known.member == control)
        .map_or(JobRefusal::TablesDoNotAllow, |known| known.job_refusal);
    match refusal {
        JobRefusal::TemplatesDoNotSupport => format!(
            "The job can't be processed because the PySpark analysis templates don't support \
             {control} settings. Remove {control} from the referenced tables and try again."
        ),
        JobRefusal::TablesDoNotAllow => format!(
            "The job can't be processed because referenced tables don't allow {control} \
             settings. Remove {control} from the tables and try again."
        ),
    }
}

/// How a sentence whose subject is `control` names it, out of the catalog; a control the
/// catalog does not hold is named by its member, which is what the caller knows it as.
fn control_subject(control: &str) -> &str {
    QUERY_ONLY_CONTROLS
        .iter()
        .find(|known| known.member == control)
        .map_or(control, |known| known.subject)
}

impl ComAmazonawsCleanroomsAwsbastioncontrolplaneservicelambdaState {
    /// The refusal a protected job earns because a configured table its analysis references
    /// carries a control the job cannot honour, and `None` when none of them does.
    ///
    /// The tables an analysis references are resolved exactly as the RUN resolves the
    /// relations it may read ([`super::protected_job_run`]): the names
    /// `AnalysisTemplate$schema.referencedTables` declares, each matched against the
    /// configured table associations the submitting membership holds — an association's
    /// name is what "is used to query the underlying configured table", and the configured
    /// table's own name is the other spelling of the same table. A template that declares
    /// no name, or whose names this service resolves to no association of that membership,
    /// leaves the tables unknown, and the tables the analysis may read are then every one
    /// the membership has associated.
    pub fn protected_job_referenced_control_refusal(
        &self,
        membership_id: &str,
        template: &AnalysisTemplate,
    ) -> Option<String> {
        self.configured_tables_referenced_by(membership_id, template)
            .into_iter()
            .find_map(|configured_table_id| {
                let rule = self.analysis_rule_of_configured_table(&configured_table_id)?;
                let controls = custom_controls_of_configured_table_policy(&rule.policy)?;
                control_a_protected_job_cannot_honour(&controls)
                    .map(protected_job_control_refusal_message)
            })
    }

    /// The ids of the configured tables `template`'s analysis references, in the order the
    /// submitting membership associated them (see
    /// [`Self::protected_job_referenced_control_refusal`] for how a declared name resolves).
    fn configured_tables_referenced_by(
        &self,
        membership_id: &str,
        template: &AnalysisTemplate,
    ) -> Vec<String> {
        let associated: Vec<&ConfiguredTableAssociation> =
            self.configured_table_associations_of(membership_id).collect();
        let declared = template
            .schema
            .referenced_tables
            .as_deref()
            .filter(|named| !named.is_empty());
        let referenced: Vec<String> = match declared {
            Some(named) => associated
                .iter()
                .filter(|association| {
                    named
                        .iter()
                        .any(|name| self.association_is_named(association, name))
                })
                .map(|association| association.configured_table_id.clone())
                .collect(),
            None => Vec::new(),
        };
        if referenced.is_empty() {
            return associated
                .iter()
                .map(|association| association.configured_table_id.clone())
                .collect();
        }
        referenced
    }

    /// Whether `name` names `association`: its own alias, or the name of the configured
    /// table behind it.
    fn association_is_named(&self, association: &ConfiguredTableAssociation, name: &str) -> bool {
        association.name == name
            || self
                .configured_tables
                .get(&association.configured_table_id)
                .is_some_and(|table| table.name == name)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use crate::state as st;
    use crate::state::test_emulator::{at, error_code, error_message, Emulator};

    /// The dataset the configured tables of this suite point at. Nothing of it is staged in
    /// the Data Catalog: a reference whose schema this service cannot resolve refuses no
    /// column ([`crate::state::underlying_table`]), so the column lists below stand as sent.
    const DATABASE: &str = "custom_control_db";
    const CATALOG_TABLE: &str = "baskets";

    /// The columns the policies of this suite name, all of them in the tables'
    /// `allowedColumns` so that the column-reference rule refuses nothing here.
    const ALLOWED_COLUMNS: [&str; 3] = ["shopper", "visitor", "tier"];

    /// The PySpark analysis the templates of this suite hold: it raises at once, so an
    /// accepted job needs no data plane to settle.
    const RAISING_ANALYSIS: &str = "def entrypoint(context):\n    raise ValueError(\"no rows\")\n";

    /// A role this account can pass, which `CreateConfiguredTableAssociation` requires.
    fn role_arn() -> String {
        format!(
            "arn:aws:iam::{}:role/clean-rooms-associations",
            st::caller_account_id()
        )
    }

    /// A collaboration whose creator may query, run jobs and receive results, and the
    /// caller's membership in it. Answers the membership id.
    async fn given_membership(emulator: &Emulator, name: &str) -> String {
        let (status, collaboration) = emulator
            .cleanrooms(
                "POST",
                "/collaborations",
                Some(json!({
                    "name": name,
                    "creatorDisplayName": "control-owner",
                    "creatorMemberAbilities": ["CAN_QUERY", "CAN_RUN_JOB", "CAN_RECEIVE_RESULTS"],
                    "members": [],
                    "queryLogStatus": "DISABLED",
                    "jobLogStatus": "ENABLED",
                    "analyticsEngine": "SPARK",
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: CreateCollaboration answered {collaboration}"
        );
        let (status, membership) = emulator
            .cleanrooms(
                "POST",
                "/memberships",
                Some(json!({
                    "collaborationIdentifier": at(&collaboration, "/collaboration/id"),
                    "queryLogStatus": "DISABLED",
                    "jobLogStatus": "ENABLED",
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: CreateMembership answered {membership}"
        );
        at(&membership, "/membership/id").to_string()
    }

    /// A configured table that may be queried and analysed by a job. Answers its id.
    async fn given_configured_table(emulator: &Emulator, name: &str) -> String {
        let (status, created) = emulator
            .cleanrooms(
                "POST",
                "/configuredTables",
                Some(json!({
                    "name": name,
                    "tableReference": {
                        "glue": { "tableName": CATALOG_TABLE, "databaseName": DATABASE },
                    },
                    "allowedColumns": ALLOWED_COLUMNS,
                    "analysisMethod": "MULTIPLE",
                    "selectedAnalysisMethods": ["DIRECT_QUERY", "DIRECT_JOB"],
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: CreateConfiguredTable answered {created}"
        );
        at(&created, "/configuredTable/id").to_string()
    }

    /// `POST /configuredTables/{configuredTableIdentifier}/analysisRule` with a CUSTOM
    /// policy carrying `custom`.
    async fn create_custom_rule(
        emulator: &Emulator,
        configured_table_id: &str,
        custom: &Value,
    ) -> (u16, Value) {
        emulator
            .cleanrooms(
                "POST",
                &format!("/configuredTables/{configured_table_id}/analysisRule"),
                Some(json!({
                    "analysisRuleType": "CUSTOM",
                    "analysisRulePolicy": { "v1": { "custom": custom } },
                })),
            )
            .await
    }

    /// `PATCH /configuredTables/{configuredTableIdentifier}/analysisRule/CUSTOM`.
    async fn update_custom_rule(
        emulator: &Emulator,
        configured_table_id: &str,
        custom: &Value,
    ) -> (u16, Value) {
        emulator
            .cleanrooms(
                "PATCH",
                &format!("/configuredTables/{configured_table_id}/analysisRule/CUSTOM"),
                Some(json!({
                    "analysisRulePolicy": { "v1": { "custom": custom } },
                })),
            )
            .await
    }

    /// `GET /configuredTables/{configuredTableIdentifier}/analysisRule/CUSTOM`.
    async fn read_custom_rule(emulator: &Emulator, configured_table_id: &str) -> (u16, Value) {
        emulator
            .cleanrooms(
                "GET",
                &format!("/configuredTables/{configured_table_id}/analysisRule/CUSTOM"),
                None,
            )
            .await
    }

    /// Associate `configured_table_id` with `membership_id` under the alias `name`.
    async fn given_association(
        emulator: &Emulator,
        membership_id: &str,
        configured_table_id: &str,
        name: &str,
    ) {
        let (status, created) = emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/configuredTableAssociations"),
                Some(json!({
                    "configuredTableIdentifier": configured_table_id,
                    "name": name,
                    "roleArn": role_arn(),
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: CreateConfiguredTableAssociation answered {created}"
        );
    }

    /// A PySpark analysis template under `membership_id`, declaring `referenced` as the
    /// tables it reads (nothing at all for `None`). Answers its ARN.
    async fn given_analysis_template(
        emulator: &Emulator,
        membership_id: &str,
        name: &str,
        referenced: Option<&[&str]>,
    ) -> String {
        let mut body = json!({
            "name": name,
            "format": "PYSPARK_1_0",
            "source": { "text": RAISING_ANALYSIS },
        });
        if let Some(referenced) = referenced {
            body["schema"] = json!({ "referencedTables": referenced });
        }
        let (status, created) = emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/analysistemplates"),
                Some(body),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: CreateAnalysisTemplate answered {created}"
        );
        at(&created, "/analysisTemplate/arn").to_string()
    }

    /// `POST /memberships/{membershipIdentifier}/protectedJobs` naming `template_arn`.
    async fn start_job(emulator: &Emulator, membership_id: &str, template_arn: &str) -> (u16, Value) {
        emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/protectedJobs"),
                Some(json!({
                    "type": "PYSPARK",
                    "jobParameters": { "analysisTemplateArn": template_arn },
                })),
            )
            .await
    }

    /// The ids `ListProtectedJobs` reports for `membership_id`.
    async fn listed_jobs(emulator: &Emulator, membership_id: &str) -> Vec<String> {
        let (status, answered) = emulator
            .cleanrooms(
                "GET",
                &format!("/memberships/{membership_id}/protectedJobs"),
                None,
            )
            .await;
        assert_eq!(status, 200, "ListProtectedJobs answered {answered}");
        answered["protectedJobs"]
            .as_array()
            .unwrap_or_else(|| panic!("protectedJobs is a list: {answered}"))
            .iter()
            .map(|summary| at(summary, "/id").to_string())
            .collect()
    }

    /// A custom policy allowing both a query and a job, plus `control` where one is given.
    fn policy_allowing_queries_and_jobs(control: Option<(&str, Value)>) -> Value {
        let mut custom = json!({
            "allowedAnalyses": ["ANY_QUERY", "ANY_JOB"],
            "allowedAnalysisProviders": [st::caller_account_id()],
        });
        if let Some((member, value)) = control {
            custom[member] = value;
        }
        custom
    }

    /// The value each query-only control is configured with here, over columns the tables
    /// allow. The shapes are the model's: `AggregationThresholdList` carries at most one
    /// threshold, `ComparisonControls` requires both of its column lists, and
    /// `disallowedOutputColumns` is a plain column list.
    fn control_value(member: &str) -> Value {
        match member {
            super::CUSTOM_CONTROL_DISALLOWED_OUTPUT_COLUMNS => json!(["visitor"]),
            super::CUSTOM_CONTROL_AGGREGATION_THRESHOLDS => json!([{
                "identityColumns": ["shopper"],
                "minimumIdentityCount": 2,
                "type": "COUNT_DISTINCT",
                "allowedAggregateExpressionType": "COLUMNS_ONLY",
            }]),
            super::CUSTOM_CONTROL_COMPARISON_CONTROLS => json!({
                "allowedLiteralComparisonColumns": ["tier"],
                "allowedColumnComparisonColumns": ["shopper"],
            }),
            other => panic!("no value is configured for the control {other:?}"),
        }
    }

    /// One row of the protected-job table: the control the referenced table's stored rule
    /// carries, and whether the analysis template DECLARES the table it reads.
    struct JobCase {
        label: &'static str,
        control: Option<&'static str>,
        declares_referenced_table: bool,
    }

    /// RULE: a custom analysis rule's query-only controls — the columns a query's output may
    /// not show, the thresholds its output groups must satisfy, how it may compare columns —
    /// state something only a QUERY can honour, so a protected job whose analysis references
    /// a configured table whose stored CUSTOM rule carries one is refused with the modelled
    /// 400 naming that member, and no job is recorded; a job over the same table with the
    /// control removed is accepted.
    ///
    /// The rows span the class: every control of the catalog, each refused with the sentence
    /// its class is refused with, plus a template that declares the table it reads and one
    /// that declares none, plus the policy carrying no such control at all.
    #[tokio::test]
    async fn a_job_over_a_table_carrying_a_query_only_control_is_refused() {
        let cases = [
            JobCase {
                label: "aggregation thresholds on the referenced table",
                control: Some(super::CUSTOM_CONTROL_AGGREGATION_THRESHOLDS),
                declares_referenced_table: true,
            },
            JobCase {
                label: "disallowed output columns on the referenced table",
                control: Some(super::CUSTOM_CONTROL_DISALLOWED_OUTPUT_COLUMNS),
                declares_referenced_table: true,
            },
            JobCase {
                label: "comparison controls on the referenced table",
                control: Some(super::CUSTOM_CONTROL_COMPARISON_CONTROLS),
                declares_referenced_table: true,
            },
            JobCase {
                // A template declaring no table reads every table its membership associated,
                // so the stored rule of that table decides the job just the same.
                label: "aggregation thresholds, with no declared referenced table",
                control: Some(super::CUSTOM_CONTROL_AGGREGATION_THRESHOLDS),
                declares_referenced_table: false,
            },
            JobCase {
                label: "a policy carrying no query-only control",
                control: None,
                declares_referenced_table: true,
            },
        ];

        for case in cases {
            let JobCase {
                label,
                control,
                declares_referenced_table,
            } = case;
            let emulator = Emulator::new();
            let membership_id = given_membership(&emulator, "job-control-collab").await;
            let configured_table_id = given_configured_table(&emulator, CATALOG_TABLE).await;
            let custom = policy_allowing_queries_and_jobs(
                control.map(|member| (member, control_value(member))),
            );
            let (status, rule) = create_custom_rule(&emulator, &configured_table_id, &custom).await;
            assert_eq!(
                status, 200,
                "case {label:?}: the rule under test must store, got {status} with {rule}"
            );
            let alias = "shopping_baskets";
            given_association(&emulator, &membership_id, &configured_table_id, alias).await;
            let referenced = declares_referenced_table.then_some([alias]);
            let template_arn = given_analysis_template(
                &emulator,
                &membership_id,
                "control-template",
                referenced.as_ref().map(|names| &names[..]),
            )
            .await;

            let (status, answered) = start_job(&emulator, &membership_id, &template_arn).await;
            match control {
                Some(member) => {
                    assert_eq!(
                        status, 400,
                        "case {label:?}: a job over a table carrying {member} is refused, got \
                         {status} with {answered}"
                    );
                    let code = error_code(&answered);
                    assert_eq!(
                        code, "ValidationException",
                        "case {label:?}: expected ValidationException, got {code:?} in {answered}"
                    );
                    let stated = error_message(&answered);
                    let expected = super::protected_job_control_refusal_message(member);
                    assert_eq!(
                        stated, expected,
                        "case {label:?}: expected {expected:?}, got {stated:?}"
                    );
                    assert!(
                        answered.get("protectedJob").is_none(),
                        "case {label:?}: a refused start answers with no job, got {answered}"
                    );
                    let listed = listed_jobs(&emulator, &membership_id).await;
                    assert!(
                        listed.is_empty(),
                        "case {label:?}: a refused start records no job, got {listed:?}"
                    );
                }
                None => {
                    assert_eq!(
                        status, 200,
                        "case {label:?}: a job over a table carrying no query-only control is \
                         accepted, got {status} with {answered}"
                    );
                    let started = at(&answered, "/protectedJob/id").to_string();
                    let listed = listed_jobs(&emulator, &membership_id).await;
                    assert_eq!(
                        listed,
                        vec![started.clone()],
                        "case {label:?}: the accepted job must be the one recorded, got \
                         {listed:?} for {started:?}"
                    );
                }
            }
        }
    }

    /// RULE: a job over a table whose stored rule carried a query-only control is accepted
    /// once the rule is relaxed — the refusal is about the control the rule holds NOW, read
    /// from state at each start, and not about the table.
    #[tokio::test]
    async fn relaxing_the_rule_lets_the_same_job_start() {
        let case = "relaxed rule";
        let emulator = Emulator::new();
        let membership_id = given_membership(&emulator, "job-relaxed-collab").await;
        let configured_table_id = given_configured_table(&emulator, CATALOG_TABLE).await;
        let member = super::CUSTOM_CONTROL_DISALLOWED_OUTPUT_COLUMNS;
        let (status, rule) = create_custom_rule(
            &emulator,
            &configured_table_id,
            &policy_allowing_queries_and_jobs(Some((member, control_value(member)))),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the rule under test must store, got {status} with {rule}"
        );
        let alias = "relaxed_baskets";
        given_association(&emulator, &membership_id, &configured_table_id, alias).await;
        let template_arn =
            given_analysis_template(&emulator, &membership_id, "relaxed-template", Some(&[alias]))
                .await;

        let (status, refused) = start_job(&emulator, &membership_id, &template_arn).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the job is refused while the control is present, got {status} with \
             {refused}"
        );
        assert_eq!(
            error_message(&refused),
            super::protected_job_control_refusal_message(member),
            "case {case:?}: expected the control sentence, got {refused}"
        );

        let (status, relaxed) = update_custom_rule(
            &emulator,
            &configured_table_id,
            &policy_allowing_queries_and_jobs(None),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: relaxing the rule answered {status} with {relaxed}"
        );
        let (status, accepted) = start_job(&emulator, &membership_id, &template_arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the same job is accepted once the control is gone, got {status} \
             with {accepted}"
        );
        let listed = listed_jobs(&emulator, &membership_id).await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: only the accepted job is recorded, got {listed:?}"
        );
    }

    /// One row of the job-only-policy table: the analyses a custom policy allows, the
    /// control it carries beside them, and whether that combination is refused.
    struct PolicyCase {
        label: &'static str,
        allowed_analyses: &'static [&'static str],
        control: &'static str,
        refused: bool,
    }

    /// A custom policy allowing `allowed_analyses` and carrying `control`.
    fn policy_with(allowed_analyses: &[&str], control: &str) -> Value {
        let mut custom = json!({
            "allowedAnalyses": allowed_analyses,
            "allowedAnalysisProviders": [st::caller_account_id()],
        });
        custom[control] = control_value(control);
        custom
    }

    /// RULE: `aggregationThresholds` and `comparisonControls` are the two controls the model
    /// bars from a custom analysis rule whose `allowedAnalyses` allows only jobs ("You can't
    /// use ... when allowedAnalyses allows only jobs"), so a create or an update that would
    /// store either beside the job wildcard alone is refused with the modelled 400 and
    /// commits nothing: the refused create leaves the table with no rule at all, and the
    /// refused update leaves the stored policy as it was.
    ///
    /// The rows span the class: both barred controls against a job-only policy, the same
    /// controls against a policy that allows a query too, and the control the model does NOT
    /// bar from a job-only policy.
    #[tokio::test]
    async fn a_job_only_custom_rule_cannot_carry_a_query_only_control() {
        let cases = [
            PolicyCase {
                label: "comparison controls beside the job wildcard alone",
                allowed_analyses: &["ANY_JOB"],
                control: super::CUSTOM_CONTROL_COMPARISON_CONTROLS,
                refused: true,
            },
            PolicyCase {
                label: "aggregation thresholds beside the job wildcard alone",
                allowed_analyses: &["ANY_JOB"],
                control: super::CUSTOM_CONTROL_AGGREGATION_THRESHOLDS,
                refused: true,
            },
            PolicyCase {
                label: "comparison controls where a query is allowed too",
                allowed_analyses: &["ANY_QUERY", "ANY_JOB"],
                control: super::CUSTOM_CONTROL_COMPARISON_CONTROLS,
                refused: false,
            },
            PolicyCase {
                label: "aggregation thresholds where only a query is allowed",
                allowed_analyses: &["ANY_QUERY"],
                control: super::CUSTOM_CONTROL_AGGREGATION_THRESHOLDS,
                refused: false,
            },
            PolicyCase {
                // The model states the caveat on two members only, so the third is stored
                // beside the job wildcard just as it is beside a query one.
                label: "disallowed output columns beside the job wildcard alone",
                allowed_analyses: &["ANY_JOB"],
                control: super::CUSTOM_CONTROL_DISALLOWED_OUTPUT_COLUMNS,
                refused: false,
            },
        ];

        let emulator = Emulator::new();
        for (index, case) in cases.into_iter().enumerate() {
            let PolicyCase {
                label,
                allowed_analyses,
                control,
                refused,
            } = case;
            let configured_table_id =
                given_configured_table(&emulator, &format!("{CATALOG_TABLE}_{index}")).await;
            let policy = policy_with(allowed_analyses, control);
            let (status, answered) =
                create_custom_rule(&emulator, &configured_table_id, &policy).await;
            if !refused {
                assert_eq!(
                    status, 200,
                    "case {label:?}: this combination is stored, got {status} with {answered}"
                );
                assert_eq!(
                    answered.pointer(&format!("/analysisRule/policy/v1/custom/{control}")),
                    Some(&control_value(control)),
                    "case {label:?}: the stored rule must carry the control, got {answered}"
                );
                continue;
            }

            let expected = super::control_barred_from_a_job_only_policy_message(control);
            assert_eq!(
                status, 400,
                "case {label:?}: this combination is refused, got {status} with {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "ValidationException",
                "case {label:?}: expected ValidationException, got {answered}"
            );
            assert_eq!(
                error_message(&answered),
                expected,
                "case {label:?}: expected {expected:?}, got {answered}"
            );
            // Nothing was committed: the pair addresses no rule at all.
            let (status, read) = read_custom_rule(&emulator, &configured_table_id).await;
            assert_eq!(
                status, 404,
                "case {label:?}: the refused create stores no rule, got {status} with {read}"
            );
            assert_eq!(
                error_message(&read),
                st::no_such_configured_table_analysis_rule_message(
                    &configured_table_id,
                    st::ANALYSIS_RULE_TYPE_CUSTOM
                ),
                "case {label:?}: expected the no-such-rule sentence, got {read}"
            );

            // The same combination reached by an UPDATE is refused the same way, and leaves
            // the stored policy untouched.
            let stored = policy_with(allowed_analyses, super::CUSTOM_CONTROL_DISALLOWED_OUTPUT_COLUMNS);
            let (status, created) =
                create_custom_rule(&emulator, &configured_table_id, &stored).await;
            assert_eq!(
                status, 200,
                "case {label:?}: the policy without the control must store, got {status} with \
                 {created}"
            );
            let (status, answered) =
                update_custom_rule(&emulator, &configured_table_id, &policy).await;
            assert_eq!(
                status, 400,
                "case {label:?}: the update is refused too, got {status} with {answered}"
            );
            assert_eq!(
                error_message(&answered),
                expected,
                "case {label:?}: expected {expected:?} from the update, got {answered}"
            );
            let (status, read) = read_custom_rule(&emulator, &configured_table_id).await;
            assert_eq!(
                status, 200,
                "case {label:?}: the stored rule is still there, got {status} with {read}"
            );
            assert!(
                read.pointer(&format!("/analysisRule/policy/v1/custom/{control}"))
                    .is_none(),
                "case {label:?}: the refused update must store no {control}, got {read}"
            );
        }
    }
}
