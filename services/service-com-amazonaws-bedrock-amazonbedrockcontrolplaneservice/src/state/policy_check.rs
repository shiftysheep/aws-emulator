// SPDX-License-Identifier: CC0-1.0

//! What a RUN of an Automated Reasoning policy test reports: the finding the run reached, the
//! result those findings aggregate to, and whether the run passed the result the test expects.
//!
//! One file per concern of this service's store: the run's record and its lifecycle live with
//! the rest of the Automated Reasoning family ([`super::automated_reasoning_policies`]), the
//! projection of a run onto the `AutomatedReasoningPolicyTestResult` a read reports lives in
//! [`super::projections`], the reading of the test's prose in
//! [`super::policy_translation`], the reading of a rule's formal logic in
//! [`super::policy_logic`] and the deciding of one rule under the claims in
//! [`super::policy_decision`], and what a completed run DECIDED is decided here.
//!
//! A run checks the test's content against the policy the build workflow it ran against
//! built: the content is read as statements about that policy's concepts, and each rule of
//! that policy is then decided under them.
//!
//! * A rule the statements CONTRADICT — it fails under every value they leave open — makes
//!   the claims false: `invalid` is "the claims are logically false and contradictory to the
//!   established rules", carrying the rules "that contradict the claims in the input"
//!   (`smithy_query(query="shape",shape="AutomatedReasoningCheckFinding")`), aggregating to
//!   `INVALID`. A rule the PREMISES alone contradict leaves nothing to say about the claims at
//!   all, which is `impossible` — "no valid claims can be made due to logical contradictions
//!   in the premises or rules" — aggregating to `IMPOSSIBLE`.
//! * A rule the statements FIRE — its condition is met by them, and what it then requires
//!   holds — supports them: `valid` is "the claims are true … implied by the premises and the
//!   Automated Reasoning policy", carrying the rules "that support why this result is
//!   considered valid", aggregating to `VALID`. A rule that holds only because the claims
//!   never met its condition constrains nothing about them, so it supports nothing
//!   ([`super::policy_decision::fires`]).
//! * Statements that neither contradict a rule nor fire one leave the claims open:
//!   `satisfiable` is "the claims can be true or false … depending on what assumptions are
//!   made", aggregating to `SATISFIABLE`.
//! * Content stating nothing about the policy's concepts translates to no claim: that is
//!   `noTranslations`, "some or all of the input prompt wasn't translated into logic … if the
//!   input isn't relevant to the Automated Reasoning policy", aggregating to
//!   `NO_TRANSLATION`.
//!
//! `TRANSLATION_AMBIGUOUS` and `TOO_COMPLEX` are reached by nothing here: the first is an
//! ambiguity "detected in the translation" by the model that performed it and the second is
//! input "too much information … to process within its latency limits", neither of which is a
//! property of the policy or the content this reading decides over.
//!
//! What IS decided beside the finding is the run's verdict: `testRunResult` compares the
//! result the run reached with the `expectedAggregatedFindingsResult` the test was stored
//! with, so a caller polling a run reads a terminal PASSED or FAILED that follows from the
//! test it created. A run the clock still owes its completion reports none of the three
//! members, because it has reached nothing yet.

use std::collections::{BTreeMap, BTreeSet};

use crate::ops::types::{
    AutomatedReasoningCheckFinding, AutomatedReasoningCheckImpossibleFinding,
    AutomatedReasoningCheckInputTextReference, AutomatedReasoningCheckInvalidFinding,
    AutomatedReasoningCheckNoTranslationsFinding, AutomatedReasoningCheckRule,
    AutomatedReasoningCheckSatisfiableFinding, AutomatedReasoningCheckTranslation,
    AutomatedReasoningCheckValidFinding, AutomatedReasoningLogicStatement,
    AutomatedReasoningPolicyDefinition,
};

use super::automated_reasoning_policies::AutomatedReasoningPolicyTestCaseRecord;
use super::policy_decision::{decide, fires, named_concepts, DecisionContext, Truth};
use super::policy_logic::{read_expression, Term};
use super::policy_translation::{
    policy_concepts, translate_content, ContentTranslation, PolicyVocabulary,
    TranslatedStatement,
};
use super::projections::automated_reasoning_policy_arn_parts;

/// `AutomatedReasoningCheckResult$VALID` — the claims hold under the policy's rules
/// (`smithy_query(query="shape",shape="AutomatedReasoningCheckResult")`).
pub const CHECK_RESULT_VALID: &str = "VALID";

/// `AutomatedReasoningCheckResult$INVALID` — a rule of the policy contradicts them.
pub const CHECK_RESULT_INVALID: &str = "INVALID";

/// `AutomatedReasoningCheckResult$SATISFIABLE` — the policy's rules decide them neither way.
pub const CHECK_RESULT_SATISFIABLE: &str = "SATISFIABLE";

/// `AutomatedReasoningCheckResult$IMPOSSIBLE` — the premises themselves contradict a rule, so
/// nothing can be stated about the claims.
pub const CHECK_RESULT_IMPOSSIBLE: &str = "IMPOSSIBLE";

/// `AutomatedReasoningCheckResult$NO_TRANSLATION` — nothing of the content was translated
/// into logic.
pub const CHECK_RESULT_NO_TRANSLATION: &str = "NO_TRANSLATION";

/// `AutomatedReasoningPolicyTestRunResult$PASSED` — the run's aggregated result is the one
/// the test expects
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyTestRunResult")`).
pub const TEST_RUN_RESULT_PASSED: &str = "PASSED";

/// `AutomatedReasoningPolicyTestRunResult$FAILED` — it is not.
pub const TEST_RUN_RESULT_FAILED: &str = "FAILED";

/// The longest a logical statement's renderings and a reference to untranslated input text
/// may be: `@length(max: 1000)` on `AutomatedReasoningLogicStatementContent`,
/// `AutomatedReasoningNaturalLanguageStatementContent`
/// (`smithy_query(query="shape",shape="AutomatedReasoningLogicStatement")`) — while
/// `guardContent` is `@length(max: 2048)`, so a span of it can be longer than the statement
/// read from it may state.
const MAX_STATEMENT_CHARS: usize = 1000;

/// How many statements one REQUEST may decide, and how many spans of content it may read, over
/// everything it answers.
///
/// The budget is the request's and not one rule's: a read of ONE result checks one test against
/// the policy, while a listing checks every test of its page against it, so the work a request
/// buys is the product of its page and the policy — which is what this bounds, by a number
/// stated here rather than by the size of the policy a caller stored. It is far above what any
/// policy the model admits costs to decide: a definition states at most 1500 rules
/// (`AutomatedReasoningPolicyDefinition$rules`) over at most 600 concepts, and one rule of it
/// costs a step per statement it is made of, so a page of a hundred tests against the largest
/// policy stays inside it; a request that does spend it reports what it did not reach as
/// undecided ([`super::policy_decision::decide`]) rather than deciding it unread.
pub const CHECK_STEPS_PER_REQUEST: u32 = 50_000_000;

/// The policy a test is checked AGAINST, read ONCE for the request that checks it: the rules
/// the build workflow under test built, the vocabulary its concepts are named by, and how a
/// rule of it is addressed.
///
/// Read once rather than per test, because a LISTING of a build workflow's results checks
/// every test of its page against the one policy: the rules are read
/// ([`super::policy_logic::read_expression`]) and the vocabulary stemmed
/// ([`super::policy_translation::PolicyVocabulary`]) where this is built, so a page of results
/// costs one reading of the policy and one pass over each test's own content.
#[derive(Debug)]
pub struct AutomatedReasoningPolicyUnderTest<'a> {
    /// The `AutomatedReasoningPolicyArn` of the policy itself, as the request addressed it.
    pub policy_arn: &'a str,
    /// The `buildWorkflowId` of the build workflow the run was checked against — the REVISION
    /// of the policy that holds the rules the check decided, for every rule no numbered
    /// version froze ([`AutomatedReasoningPolicyUnderTest::revision_arn`]).
    pub build_workflow_id: &'a str,
    /// The versioned ARN of each rule a numbered version of this policy froze, keyed by rule
    /// id ([`super::ComAmazonawsBedrockAmazonbedrockcontrolplaneserviceState::automated_reasoning_policy_rule_version_arns`])
    /// — `AutomatedReasoningCheckRule$policyVersionArn` is "the ARN of the automated
    /// reasoning policy version that contains this rule".
    pub rule_version_arns: &'a BTreeMap<String, String>,
    /// Each rule of the definition under test that this service can READ, with the statement
    /// it was read as. A rule whose text is no statement this service reads decides nothing,
    /// so it is not held here at all.
    rules: Vec<(String, Term)>,
    /// The vocabulary a test's content is read against.
    vocabulary: PolicyVocabulary<'a>,
    /// The names the definition declares as its concepts.
    concepts: BTreeSet<String>,
}

impl<'a> AutomatedReasoningPolicyUnderTest<'a> {
    /// The policy `definition` states, as the request that checks a test against it addresses
    /// it.
    ///
    /// `definition` is the one the build workflow published
    /// ([`super::AutomatedReasoningPolicyBuildWorkflowRecord::built_definition`]), and `None`
    /// for a build that published none.
    #[must_use]
    pub fn read(
        definition: Option<&'a AutomatedReasoningPolicyDefinition>,
        policy_arn: &'a str,
        build_workflow_id: &'a str,
        rule_version_arns: &'a BTreeMap<String, String>,
    ) -> Self {
        Self {
            policy_arn,
            build_workflow_id,
            rule_version_arns,
            rules: definition
                .iter()
                .flat_map(|definition| definition.rules.iter().flatten())
                .filter_map(|rule| {
                    read_expression(&rule.expression)
                        .map(|statement| (rule.id.clone(), statement))
                })
                .collect(),
            vocabulary: PolicyVocabulary::of(definition),
            concepts: policy_concepts(definition),
        }
    }

    /// The ARN the rule `rule_id` is reported under: the numbered version that froze it, and
    /// otherwise the revision the run was checked against.
    fn rule(&self, rule_id: &str) -> AutomatedReasoningCheckRule {
        AutomatedReasoningCheckRule {
            id: Some(rule_id.to_string()),
            policy_version_arn: Some(
                self.rule_version_arns
                    .get(rule_id)
                    .cloned()
                    .unwrap_or_else(|| self.revision_arn()),
            ),
        }
    }

    /// The ARN of the revision this run was checked against: the policy's own ARN with the
    /// build workflow that built those rules as its revision suffix.
    ///
    /// RECORDED behaviour: a rule a test run decided is addressed under the revision the run
    /// checked, which for a build workflow's own definition is that build workflow — an
    /// `AutomatedReasoningPolicyArn` carries the revision after the policy
    /// (`smithy_query(query="shape",shape="AutomatedReasoningCheckRule")`), and the revision a
    /// run checked is the one its request named. An ARN the request already spelled a version
    /// on carries that policy's base ARN here, so the revision is named once.
    fn revision_arn(&self) -> String {
        let (base, _) = automated_reasoning_policy_arn_parts(self.policy_arn);
        format!("{base}:{}", self.build_workflow_id)
    }
}

/// What a completed run of one test reported: the findings it reached and the result they
/// aggregate to.
#[derive(Debug, Clone)]
pub struct AutomatedReasoningPolicyCheck {
    /// The `AutomatedReasoningCheckResult` the findings aggregate to.
    pub result: &'static str,
    /// The `testFindings` of the run — one finding per checked content, since one test
    /// carries one piece of content to validate.
    pub findings: Vec<AutomatedReasoningCheckFinding>,
}

impl AutomatedReasoningPolicyCheck {
    /// The `testRunResult` a run of a test whose `expectedAggregatedFindingsResult` is
    /// `expected` reports: PASSED when the run reached the result the test expects, FAILED
    /// when it did not.
    ///
    /// The ONE use the expected result is put to: it decides whether the run passed, never
    /// what the run found.
    #[must_use]
    pub fn test_run_result(&self, expected: &str) -> &'static str {
        if self.result == expected {
            TEST_RUN_RESULT_PASSED
        } else {
            TEST_RUN_RESULT_FAILED
        }
    }
}

/// What a completed run of `test_case` against `policy` reports, as this module's
/// documentation states the derivation, spending `steps` of the request's own budget
/// ([`CHECK_STEPS_PER_REQUEST`]).
#[must_use]
pub fn automated_reasoning_policy_check(
    policy: &AutomatedReasoningPolicyUnderTest,
    test_case: &AutomatedReasoningPolicyTestCaseRecord,
    steps: &mut u32,
) -> AutomatedReasoningPolicyCheck {
    // The content the policy validates is the CLAIMS, and the prompt that produced it the
    // PREMISES the claims are validated under
    // (`smithy_query(query="shape",shape="AutomatedReasoningCheckTranslation")`).
    let claims = translate_content(&policy.vocabulary, &test_case.guard_content, steps);
    let premises = test_case
        .query_content
        .as_deref()
        .map(|query| translate_content(&policy.vocabulary, query, steps))
        .unwrap_or_default();

    // Content that states nothing about the policy's own concepts has no claim to decide, so
    // what the run reached is exactly the finding the model defines for that.
    if claims.is_empty() {
        return AutomatedReasoningPolicyCheck {
            result: CHECK_RESULT_NO_TRANSLATION,
            findings: vec![AutomatedReasoningCheckFinding::noTranslations(
                AutomatedReasoningCheckNoTranslationsFinding::default(),
            )],
        };
    }

    let premise_values = premises.values();
    // The claims are decided under the premises they were stated against, and a concept both
    // speak about holds what the CLAIMS say: the content being validated is what is checked.
    let mut claim_values = premise_values.clone();
    claim_values.extend(claims.values());
    let stated: BTreeSet<String> = claims.values().into_keys().collect();

    let mut contradicting: Vec<AutomatedReasoningCheckRule> = Vec::new();
    let mut impossible: Vec<AutomatedReasoningCheckRule> = Vec::new();
    let mut supporting: Vec<AutomatedReasoningCheckRule> = Vec::new();
    for (id, statement) in &policy.rules {
        let under_premises = decide(
            statement,
            &DecisionContext {
                values: &premise_values,
                concepts: &policy.concepts,
            },
            steps,
        );
        if under_premises == Truth::False {
            impossible.push(policy.rule(id));
            continue;
        }
        let claim_context = DecisionContext {
            values: &claim_values,
            concepts: &policy.concepts,
        };
        let under_claims = decide(statement, &claim_context, steps);
        match under_claims {
            Truth::False => contradicting.push(policy.rule(id)),
            // A rule the claims decide SUPPORTS them only where it is a rule ABOUT them: it
            // FIRES under them ([`super::policy_decision::fires`]) and it speaks about a
            // concept the content itself states. A rule whose condition the claims never met,
            // or one about concepts only the prompt stated, justifies nothing about this
            // content, so it is named by no finding.
            Truth::True
                if fires(statement, &claim_context, steps)
                    && named_concepts(statement)
                        .iter()
                        .any(|name| stated.contains(name)) =>
            {
                supporting.push(policy.rule(id));
            }
            Truth::True | Truth::Unknown => {}
        }
    }

    if !impossible.is_empty() {
        return AutomatedReasoningPolicyCheck {
            result: CHECK_RESULT_IMPOSSIBLE,
            findings: vec![AutomatedReasoningCheckFinding::Impossible(
                AutomatedReasoningCheckImpossibleFinding {
                    translation: Some(translation(&claims, &premises)),
                    contradicting_rules: Some(impossible),
                    logic_warning: None,
                },
            )],
        };
    }
    if !contradicting.is_empty() {
        return AutomatedReasoningPolicyCheck {
            result: CHECK_RESULT_INVALID,
            findings: vec![AutomatedReasoningCheckFinding::Invalid(
                AutomatedReasoningCheckInvalidFinding {
                    translation: Some(translation(&claims, &premises)),
                    contradicting_rules: Some(contradicting),
                    logic_warning: None,
                },
            )],
        };
    }
    if !supporting.is_empty() {
        return AutomatedReasoningPolicyCheck {
            result: CHECK_RESULT_VALID,
            findings: vec![AutomatedReasoningCheckFinding::Valid(
                AutomatedReasoningCheckValidFinding {
                    // RECORDED behaviour: a finding that reports the claims as TRUE carries the
                    // rules that justify them and nothing else, while the findings that report
                    // a claim the policy does not bear out carry the translation they were
                    // decided from — which is what shows a reviewer what was read and why it
                    // did not hold.
                    translation: None,
                    claims_true_scenario: None,
                    supporting_rules: Some(supporting),
                    logic_warning: None,
                },
            )],
        };
    }
    AutomatedReasoningPolicyCheck {
        result: CHECK_RESULT_SATISFIABLE,
        findings: vec![AutomatedReasoningCheckFinding::Satisfiable(
            AutomatedReasoningCheckSatisfiableFinding {
                translation: Some(translation(&claims, &premises)),
                claims_true_scenario: None,
                claims_false_scenario: None,
                logic_warning: None,
            },
        )],
    }
}

/// The `AutomatedReasoningCheckTranslation` a finding carries: the claims the content was
/// read as, the premises the prompt was read as, the spans of either that were not
/// translated, and how much of the content was.
fn translation(
    claims: &ContentTranslation,
    premises: &ContentTranslation,
) -> AutomatedReasoningCheckTranslation {
    AutomatedReasoningCheckTranslation {
        premises: Some(premises.statements.iter().map(statement).collect()),
        claims: claims.statements.iter().map(statement).collect(),
        untranslated_premises: Some(
            premises
                .untranslated
                .iter()
                .map(|text| reference(text))
                .collect(),
        ),
        untranslated_claims: Some(
            claims
                .untranslated
                .iter()
                .map(|text| reference(text))
                .collect(),
        ),
        confidence: claims.confidence(),
    }
}

/// One translated statement, as the pair of renderings
/// `AutomatedReasoningLogicStatement` is: the policy's own logic, and the span of the content
/// it was read from.
fn statement(statement: &TranslatedStatement) -> AutomatedReasoningLogicStatement {
    AutomatedReasoningLogicStatement {
        logic: clipped(&statement.logic()),
        natural_language: Some(clipped(&statement.text)),
    }
}

/// One span of the input no statement was read from.
fn reference(text: &str) -> AutomatedReasoningCheckInputTextReference {
    AutomatedReasoningCheckInputTextReference {
        text: Some(clipped(text)),
    }
}

/// `text` at the length the statement shapes admit ([`MAX_STATEMENT_CHARS`]), cut on a
/// character boundary — a span of content longer than that is reported as far as the shape
/// carries it rather than making a response the model does not admit.
fn clipped(text: &str) -> String {
    text.chars().take(MAX_STATEMENT_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use crate::ops::types::{
        AutomatedReasoningPolicyDefinitionRule, AutomatedReasoningPolicyDefinitionType,
        AutomatedReasoningPolicyDefinitionTypeValue, AutomatedReasoningPolicyDefinitionVariable,
    };

    use super::*;

    /// The policy the rows below are checked against: a numeric concept, a boolean one and
    /// one of a custom type, with one rule over each of two of them — the logic a stay is
    /// validated against.
    fn definition(rules: &[(&str, &str)]) -> AutomatedReasoningPolicyDefinition {
        AutomatedReasoningPolicyDefinition {
            version: "1".to_string(),
            types: Some(vec![AutomatedReasoningPolicyDefinitionType {
                name: "Room grade".to_string(),
                description: Some("the grade of room a booking is for".to_string()),
                values: vec![
                    AutomatedReasoningPolicyDefinitionTypeValue {
                        value: "standard".to_string(),
                        description: Some("the usual room".to_string()),
                    },
                    AutomatedReasoningPolicyDefinitionTypeValue {
                        value: "suite".to_string(),
                        description: Some("the large room".to_string()),
                    },
                ],
            }]),
            variables: Some(vec![
                AutomatedReasoningPolicyDefinitionVariable {
                    name: "nightsBooked".to_string(),
                    r#type: "int".to_string(),
                    description: "how many nights the booking covers".to_string(),
                },
                AutomatedReasoningPolicyDefinitionVariable {
                    name: "breakfastIncluded".to_string(),
                    r#type: "bool".to_string(),
                    description: "whether the booking includes breakfast".to_string(),
                },
                AutomatedReasoningPolicyDefinitionVariable {
                    name: "roomGrade".to_string(),
                    r#type: "Room grade".to_string(),
                    description: "the grade of room the booking is for".to_string(),
                },
            ]),
            rules: Some(
                rules
                    .iter()
                    .map(|(id, expression)| AutomatedReasoningPolicyDefinitionRule {
                        id: (*id).to_string(),
                        expression: (*expression).to_string(),
                        alternate_expression: None,
                    })
                    .collect(),
            ),
        }
    }

    /// The two rules of that policy.
    const STAY_RULES: [(&str, &str); 2] = [
        ("STAY00000001", "(=> (>= nightsBooked 7) breakfastIncluded)"),
        ("STAY00000002", "(=> (= roomGrade suite) breakfastIncluded)"),
    ];

    /// The budget one of these checks is given: what one REQUEST is given
    /// ([`CHECK_STEPS_PER_REQUEST`]), since each of them stands for one such request.
    fn budget() -> u32 {
        CHECK_STEPS_PER_REQUEST
    }

    /// The build workflow the runs below were checked against, as
    /// `AutomatedReasoningPolicyBuildWorkflowId` spells one.
    const BUILD_WORKFLOW_ID: &str = "0f1e2d3c-4b5a-4987-8765-43210fedcba9";

    /// One stored test, as a row below writes it.
    fn test_case(
        guard_content: &str,
        query_content: Option<&str>,
        expected: &str,
    ) -> AutomatedReasoningPolicyTestCaseRecord {
        AutomatedReasoningPolicyTestCaseRecord {
            id: "TESTCASE0001".to_string(),
            guard_content: guard_content.to_string(),
            query_content: query_content.map(ToString::to_string),
            expected_aggregated_findings_result: expected.to_string(),
            confidence_threshold: None,
            created_at: SystemTime::UNIX_EPOCH,
            updated_at: SystemTime::UNIX_EPOCH,
            update_client_request_token: None,
        }
    }

    /// The union member a finding carries, and the rules it names.
    fn finding_of(check: &AutomatedReasoningPolicyCheck) -> (&'static str, Vec<String>) {
        let named = |rules: &Option<Vec<AutomatedReasoningCheckRule>>| {
            rules
                .iter()
                .flatten()
                .filter_map(|rule| rule.id.clone())
                .collect::<Vec<String>>()
        };
        match check.findings.first() {
            Some(AutomatedReasoningCheckFinding::Valid(finding)) => {
                ("valid", named(&finding.supporting_rules))
            }
            Some(AutomatedReasoningCheckFinding::Invalid(finding)) => {
                ("invalid", named(&finding.contradicting_rules))
            }
            Some(AutomatedReasoningCheckFinding::Impossible(finding)) => {
                ("impossible", named(&finding.contradicting_rules))
            }
            Some(AutomatedReasoningCheckFinding::Satisfiable(_)) => ("satisfiable", Vec::new()),
            Some(AutomatedReasoningCheckFinding::noTranslations(_)) => {
                ("noTranslations", Vec::new())
            }
            other => panic!("the check reported no finding this rule admits: {other:?}"),
        }
    }

    /// One row of the rule below: a content to validate, the prompt it answered, the rules
    /// the policy states, and what the check must reach — the aggregated result, the union
    /// member of the finding, and the rules that finding names.
    type CheckRow = (
        &'static str,
        &'static str,
        Option<&'static str>,
        &'static [(&'static str, &'static str)],
        &'static str,
        &'static str,
        &'static [&'static str],
    );

    /// RULE: a completed run DERIVES its result from the test's content and the rules of the
    /// policy the build workflow under test built — the content is read as statements about
    /// the policy's concepts and each rule is decided under them, so the aggregated result,
    /// the finding's union member and the rules that finding names all follow from the policy
    /// and the content, never from what the test expects.
    #[test]
    fn a_run_derives_its_result_from_the_policy_and_the_content() {
        let rows: Vec<CheckRow> = vec![
            (
                "content the rules imply",
                "The stay covers 10 nights. Breakfast is included.",
                Some("What does the booking include?"),
                &STAY_RULES,
                CHECK_RESULT_VALID,
                "valid",
                &["STAY00000001"],
            ),
            (
                "content a rule contradicts",
                "The stay covers 10 nights but breakfast is not included.",
                None,
                &STAY_RULES,
                CHECK_RESULT_INVALID,
                "invalid",
                &["STAY00000001"],
            ),
            (
                "content a rule over a custom type contradicts",
                "The room grade is suite and breakfast is not included.",
                None,
                &STAY_RULES,
                CHECK_RESULT_INVALID,
                "invalid",
                &["STAY00000002"],
            ),
            (
                "content the contracted negative denies",
                "The stay covers 10 nights, breakfast isn't included.",
                None,
                &STAY_RULES,
                CHECK_RESULT_INVALID,
                "invalid",
                &["STAY00000001"],
            ),
            (
                "content that meets no rule's condition",
                "The stay covers 3 nights and breakfast is not included.",
                None,
                &STAY_RULES,
                CHECK_RESULT_SATISFIABLE,
                "satisfiable",
                &[],
            ),
            (
                "content the rules decide neither way",
                "The stay covers 10 nights.",
                None,
                &STAY_RULES,
                CHECK_RESULT_SATISFIABLE,
                "satisfiable",
                &[],
            ),
            (
                "content about nothing the policy declares",
                "The weather over the weekend was pleasant.",
                None,
                &STAY_RULES,
                CHECK_RESULT_NO_TRANSLATION,
                "noTranslations",
                &[],
            ),
            (
                "a prompt that contradicts a rule leaves nothing to say about the claims",
                "The room grade is standard.",
                Some("The stay covers 10 nights but breakfast is not included."),
                &STAY_RULES,
                CHECK_RESULT_IMPOSSIBLE,
                "impossible",
                &["STAY00000001"],
            ),
            (
                "a policy stating no rules decides nothing about content it translates",
                "The stay covers 10 nights and breakfast is included.",
                None,
                &[],
                CHECK_RESULT_SATISFIABLE,
                "satisfiable",
                &[],
            ),
            (
                "a rule this reading cannot make sense of decides nothing",
                "The stay covers 10 nights and breakfast is not included.",
                None,
                &[("STAY00000003", "(=> (>= nightsBooked 7)")],
                CHECK_RESULT_SATISFIABLE,
                "satisfiable",
                &[],
            ),
        ];

        let arns: BTreeMap<String, String> = BTreeMap::new();
        for (case, guard_content, query_content, rules, result, member, named) in rows {
            let definition = definition(rules);
            let policy = AutomatedReasoningPolicyUnderTest::read(
                Some(&definition),
                "arn:aws:bedrock:us-east-1:111122223333:\
                 automated-reasoning-policy/abcdefghijkl",
                BUILD_WORKFLOW_ID,
                &arns,
            );
            // What the test EXPECTS is deliberately the result the run must NOT reach for
            // most rows: nothing about the finding may follow from it.
            let stored = test_case(guard_content, query_content, CHECK_RESULT_VALID);
            let check =
                automated_reasoning_policy_check(&policy, &stored, &mut budget());
            assert_eq!(
                check.result, result,
                "case {case:?}: expected {result}, got {:?}",
                check.result
            );
            let (reported, rules_named) = finding_of(&check);
            assert_eq!(
                reported, member,
                "case {case:?}: expected the {member} member, got {:?}",
                check.findings
            );
            assert_eq!(
                rules_named,
                named.iter().map(ToString::to_string).collect::<Vec<String>>(),
                "case {case:?}: expected the finding to name {named:?}, got {rules_named:?}"
            );
            // The verdict is the comparison with the stored test's expected result, whatever
            // the run reached.
            assert_eq!(
                check.test_run_result(result),
                TEST_RUN_RESULT_PASSED,
                "case {case:?}: a test expecting {result} must pass, got {:?}",
                check.test_run_result(result)
            );
            let other = if result == CHECK_RESULT_VALID {
                CHECK_RESULT_INVALID
            } else {
                CHECK_RESULT_VALID
            };
            assert_eq!(
                check.test_run_result(other),
                TEST_RUN_RESULT_FAILED,
                "case {case:?}: a test expecting {other} must fail, got {:?}",
                check.test_run_result(other)
            );
        }
    }

    /// One row of the rule below: a case, the rule-to-version ARNs a policy's versions hold,
    /// and the ARN the finding must address the rule by.
    type VersionRow = (&'static str, Vec<(String, String)>, String);

    /// RULE: a rule a finding names is addressed by the policy version that contains it, and
    /// by the policy's own ARN for a rule no numbered version holds.
    #[test]
    fn a_named_rule_is_addressed_by_the_revision_that_holds_it() {
        let policy_arn = "arn:aws:bedrock:us-east-1:111122223333:\
                          automated-reasoning-policy/abcdefghijkl";
        // (case, the versions holding the rule, the ARN the finding must name)
        let version_arn = format!("{policy_arn}:2");
        let rows: Vec<VersionRow> = vec![
            (
                "a rule no numbered version holds, addressed by the revision under test",
                Vec::new(),
                format!("{policy_arn}:{BUILD_WORKFLOW_ID}"),
            ),
            (
                "a rule a version froze",
                vec![("STAY00000001".to_string(), version_arn.clone())],
                version_arn.clone(),
            ),
        ];
        let definition = definition(&STAY_RULES);
        for (case, versions, expected) in rows {
            let arns: BTreeMap<String, String> = versions.into_iter().collect();
            let policy = AutomatedReasoningPolicyUnderTest::read(
                Some(&definition),
                policy_arn,
                BUILD_WORKFLOW_ID,
                &arns,
            );
            let check = automated_reasoning_policy_check(
                &policy,
                &test_case(
                    "The stay covers 10 nights but breakfast is not included.",
                    None,
                    CHECK_RESULT_INVALID,
                ),
                &mut budget(),
            );
            let Some(AutomatedReasoningCheckFinding::Invalid(finding)) = check.findings.first()
            else {
                panic!("case {case:?}: expected an invalid finding, got {:?}", check.findings);
            };
            let named: Vec<String> = finding
                .contradicting_rules
                .iter()
                .flatten()
                .filter_map(|rule| rule.policy_version_arn.clone())
                .collect();
            assert_eq!(
                named,
                vec![expected.clone()],
                "case {case:?}: expected the rule to be addressed by {expected:?}, got {named:?}"
            );
        }
    }

    /// RULE: a finding over translated content carries the TRANSLATION it was decided from —
    /// each claim in the policy's own logic beside the span it was read from, the premises the
    /// prompt supplied, the spans that translated to nothing, and how much of the content
    /// translated.
    #[test]
    fn a_finding_carries_the_translation_it_was_decided_from() {
        let definition = definition(&STAY_RULES);
        let arns: BTreeMap<String, String> = BTreeMap::new();
        let policy = AutomatedReasoningPolicyUnderTest::read(
            Some(&definition),
            "arn:aws:bedrock:us-east-1:111122223333:automated-reasoning-policy/abcdefghijkl",
            BUILD_WORKFLOW_ID,
            &arns,
        );
        let check = automated_reasoning_policy_check(
            &policy,
            &test_case(
                "The stay covers 10 nights but breakfast is not included. The weather was \
                 pleasant.",
                Some("The room grade is suite."),
                CHECK_RESULT_INVALID,
            ),
            &mut budget(),
        );
        let Some(AutomatedReasoningCheckFinding::Invalid(finding)) = check.findings.first() else {
            panic!("expected an invalid finding, got {:?}", check.findings);
        };
        let translation = finding
            .translation
            .as_ref()
            .unwrap_or_else(|| panic!("the finding carries no translation: {finding:?}"));
        let claims: Vec<(String, Option<String>)> = translation
            .claims
            .iter()
            .map(|claim| (claim.logic.clone(), claim.natural_language.clone()))
            .collect();
        assert_eq!(
            claims,
            vec![
                (
                    "(= nightsBooked 10)".to_string(),
                    Some("The stay covers 10 nights".to_string())
                ),
                (
                    "(not breakfastIncluded)".to_string(),
                    Some("breakfast is not included".to_string())
                ),
            ],
            "the claims must be the statements the content was read as, got {claims:?}"
        );
        let premises: Vec<String> = translation
            .premises
            .iter()
            .flatten()
            .map(|premise| premise.logic.clone())
            .collect();
        assert_eq!(
            premises,
            vec!["(= roomGrade suite)".to_string()],
            "the premises must be the statements the prompt was read as, got {premises:?}"
        );
        let untranslated: Vec<Option<String>> = translation
            .untranslated_claims
            .iter()
            .flatten()
            .map(|reference| reference.text.clone())
            .collect();
        assert_eq!(
            untranslated,
            vec![Some("The weather was pleasant".to_string())],
            "a span stating nothing about the policy must be reported as untranslated, got \
             {untranslated:?}"
        );
        // Two of the content's three spans translated, so the confidence is that share — a
        // value of the modelled range, and a function of the content and the policy alone.
        assert!(
            (translation.confidence - 2.0 / 3.0).abs() < 1e-9,
            "the confidence must be the share of the content that translated, got {}",
            translation.confidence
        );
    }
}

