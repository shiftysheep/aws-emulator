// SPDX-License-Identifier: CC0-1.0

//! The auto-scaling trigger timing a configuration STORES, read back over this
//! service's awsQuery surface.
//!
//! RULE: Elastic Beanstalk keeps the scaling trigger's timing consistent — the alarm is
//! measured over a `Period`, evaluated over `EvaluationPeriods` of them and fires once
//! the threshold has been breached for `BreachDuration`, so a stored configuration has
//! `BreachDuration` equal to `Period` times `EvaluationPeriods`
//! ("Configuration options", `aws:autoscaling:trigger`, whose three published defaults
//! 5, 5 and 1 satisfy it). A request whose values disagree is stored with the member
//! that does not follow from the other two recomputed, so a client reading its
//! configuration back is never handed timing the service would not keep.
//!
//! The rows span what the rule generalises over: WHICH of the three members the request
//! states, and whether the span it states is a whole number of periods. The values are
//! the ones the relation itself determines, computed in the test rather than
//! transcribed.
//!
//! Where the relation is kept is every path that STORES a configuration, so the rule is
//! asserted through the saved configuration a create writes, through the update that
//! rewrites one, and through the configuration an environment is launched with.
//!
//! The HTTP harness ([`crate::lifecycle::Emulator`]) is the one the other configuration
//! suites use.

use crate::lifecycle::{wait_for_status, Emulator, SOLUTION_STACK, TEST_REGION};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every configuration below belongs to.
const APPLICATION: &str = "trigger-timing-app";

/// The namespace the three timing options live in.
const NAMESPACE: &str = "aws:autoscaling:trigger";

/// The three options the relation is about.
const BREACH_DURATION: &str = "BreachDuration";
const PERIOD: &str = "Period";
const EVALUATION_PERIODS: &str = "EvaluationPeriods";

/// One row: the timing the request states, and the timing the configuration then holds.
struct Row {
    case: &'static str,
    /// `(option name, value)` for each member the request states.
    sent: &'static [(&'static str, &'static str)],
    /// `(BreachDuration, Period, EvaluationPeriods)` the stored configuration reports.
    stored: (&'static str, &'static str, &'static str),
}

/// The rows. The expected triples satisfy `BreachDuration = Period x EvaluationPeriods`
/// — which the test asserts of each row before driving it, so no row can state a
/// contradiction of the rule it is checking.
const ROWS: &[Row] = &[
    Row {
        case: "nothing stated, which the published defaults already satisfy",
        sent: &[],
        stored: ("5", "5", "1"),
    },
    Row {
        case: "a breach duration the stated period does not divide",
        sent: &[
            (BREACH_DURATION, "7"),
            (PERIOD, "2"),
            (EVALUATION_PERIODS, "1"),
        ],
        stored: ("2", "2", "1"),
    },
    Row {
        case: "a breach duration alone, a whole number of default periods",
        sent: &[(BREACH_DURATION, "10")],
        stored: ("10", "5", "2"),
    },
    Row {
        case: "a period alone",
        sent: &[(PERIOD, "3")],
        stored: ("3", "3", "1"),
    },
    Row {
        case: "an evaluation count alone",
        sent: &[(EVALUATION_PERIODS, "4")],
        stored: ("20", "5", "4"),
    },
    Row {
        case: "a consistent triple",
        sent: &[
            (BREACH_DURATION, "20"),
            (PERIOD, "10"),
            (EVALUATION_PERIODS, "2"),
        ],
        stored: ("20", "10", "2"),
    },
    Row {
        case: "a breach duration and a period that divides it",
        sent: &[(BREACH_DURATION, "12"), (PERIOD, "4")],
        stored: ("12", "4", "3"),
    },
];

/// The request parameters naming the option settings `sent`, as the awsQuery surface
/// takes a `ConfigurationOptionSettingsList`.
fn option_settings(sent: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut params = Vec::new();
    for (at, (option_name, value)) in sent.iter().enumerate() {
        let position = at + 1;
        params.push((
            format!("OptionSettings.member.{position}.Namespace"),
            NAMESPACE.to_string(),
        ));
        params.push((
            format!("OptionSettings.member.{position}.OptionName"),
            (*option_name).to_string(),
        ));
        params.push((
            format!("OptionSettings.member.{position}.Value"),
            (*value).to_string(),
        ));
    }
    params
}

/// `params` as the harness takes them.
fn borrowed(params: &[(String, String)]) -> Vec<(&str, &str)> {
    params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect()
}

/// The three timing values the configuration set in `answer` reports.
fn timing(answer: &crate::lifecycle::Answer) -> (String, String, String) {
    let value_of = |option_name: &str| {
        answer
            .elements_at("ConfigurationSettings/member/OptionSettings/member")
            .iter()
            .find(|setting| {
                setting.value("Namespace") == Some(NAMESPACE)
                    && setting.value("OptionName") == Some(option_name)
            })
            .and_then(|setting| setting.value("Value").map(str::to_string))
            .unwrap_or_default()
    };
    (
        value_of(BREACH_DURATION),
        value_of(PERIOD),
        value_of(EVALUATION_PERIODS),
    )
}

/// The configuration set `DescribeConfigurationSettings` reports for the saved
/// configuration `template`.
async fn described_template(emulator: &Emulator, case: &str, template: &str) -> crate::lifecycle::Answer {
    let answer = emulator
        .call(
            "DescribeConfigurationSettings",
            &[
                ("ApplicationName", APPLICATION),
                ("TemplateName", template),
            ],
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from DescribeConfigurationSettings, got {} and body {}",
        answer.status, answer.body
    );
    answer
}

/// Create the fixture application.
async fn application(emulator: &Emulator) {
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", APPLICATION)])
        .await;
    assert!(
        created.status == 200 || created.error_code() == "InvalidParameterValue",
        "expected the fixture application, got {} and body {}",
        created.status,
        created.body
    );
}

/// Whether a row's expected triple satisfies the relation, which is what every row has
/// to state.
fn satisfies_the_relation(stored: (&str, &str, &str)) -> bool {
    let figure = |value: &str| value.parse::<i64>().unwrap_or_default();
    figure(stored.0) == figure(stored.1) * figure(stored.2)
}

/// RULE, through the saved configuration a `CreateConfigurationTemplate` writes.
#[tokio::test]
async fn a_created_template_stores_the_reconciled_trigger_timing() {
    let emulator = Emulator::new();
    application(&emulator).await;

    for (at, row) in ROWS.iter().enumerate() {
        let case = row.case;
        assert!(
            satisfies_the_relation(row.stored),
            "case {case:?}: the expected timing {:?} must satisfy BreachDuration = Period x \
             EvaluationPeriods",
            row.stored
        );
        let template = format!("trigger-created-{at}");
        let mut params: Vec<(String, String)> = vec![
            ("ApplicationName".to_string(), APPLICATION.to_string()),
            ("TemplateName".to_string(), template.clone()),
            (
                "SolutionStackName".to_string(),
                SOLUTION_STACK.as_str().to_string(),
            ),
        ];
        params.extend(option_settings(row.sent));
        let created = emulator
            .call("CreateConfigurationTemplate", &borrowed(&params))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateConfigurationTemplate, got {} and body {}",
            created.status, created.body
        );

        let described = described_template(&emulator, case, &template).await;
        let actual = timing(&described);
        let expected = (
            row.stored.0.to_string(),
            row.stored.1.to_string(),
            row.stored.2.to_string(),
        );
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the stored (BreachDuration, Period, EvaluationPeriods) \
             {expected:?}, got {actual:?} in body {}",
            described.body
        );
    }
}

/// RULE, through the configuration an `UpdateConfigurationTemplate` rewrites: the
/// relation is kept over the configuration the record would HOLD, inherited settings
/// included, so an update that states ONE member is reconciled against the two the
/// template already holds.
#[tokio::test]
async fn an_updated_template_keeps_the_relation_over_the_configuration_it_holds() {
    let emulator = Emulator::new();
    application(&emulator).await;
    let template = "trigger-updated";

    // A template whose timing is already consistent at 20 = 10 x 2.
    let mut params: Vec<(String, String)> = vec![
        ("ApplicationName".to_string(), APPLICATION.to_string()),
        ("TemplateName".to_string(), template.to_string()),
        (
            "SolutionStackName".to_string(),
            SOLUTION_STACK.as_str().to_string(),
        ),
    ];
    params.extend(option_settings(&[
        (BREACH_DURATION, "20"),
        (PERIOD, "10"),
        (EVALUATION_PERIODS, "2"),
    ]));
    let created = emulator
        .call("CreateConfigurationTemplate", &borrowed(&params))
        .await;
    assert_eq!(
        created.status, 200,
        "case \"the template to update\": expected 200, got {} and body {}",
        created.status, created.body
    );

    // The update states the PERIOD alone, so the breach duration the other two
    // determine is recomputed: 5 x 2 = 10.
    let mut params: Vec<(String, String)> = vec![
        ("ApplicationName".to_string(), APPLICATION.to_string()),
        ("TemplateName".to_string(), template.to_string()),
    ];
    params.extend(option_settings(&[(PERIOD, "5")]));
    let updated = emulator
        .call("UpdateConfigurationTemplate", &borrowed(&params))
        .await;
    assert_eq!(
        updated.status, 200,
        "case \"an update of one member\": expected 200, got {} and body {}",
        updated.status, updated.body
    );

    let described = described_template(&emulator, "an update of one member", template).await;
    let actual = timing(&described);
    let expected = (
        "10".to_string(),
        "5".to_string(),
        "2".to_string(),
    );
    assert_eq!(
        actual, expected,
        "case \"an update of one member\": expected the stored timing {expected:?}, got \
         {actual:?} in body {}",
        described.body
    );
}

/// RULE, through the configuration a `CreateEnvironment` is launched with — the third
/// path that stores a configuration, so the relation is one rule rather than one
/// handler's check.
#[tokio::test]
async fn a_launched_environment_stores_the_reconciled_trigger_timing() {
    let emulator = Emulator::new();
    application(&emulator).await;
    let environment = "trigger-env";

    let mut params: Vec<(String, String)> = vec![
        ("ApplicationName".to_string(), APPLICATION.to_string()),
        ("EnvironmentName".to_string(), environment.to_string()),
        (
            "SolutionStackName".to_string(),
            SOLUTION_STACK.as_str().to_string(),
        ),
    ];
    params.extend(option_settings(&[
        (BREACH_DURATION, "7"),
        (PERIOD, "2"),
        (EVALUATION_PERIODS, "1"),
    ]));
    let launched = emulator
        .call_in_region(TEST_REGION, "CreateEnvironment", &borrowed(&params))
        .await;
    assert_eq!(
        launched.status, 200,
        "case \"a launch\": expected 200 from CreateEnvironment, got {} and body {}",
        launched.status, launched.body
    );
    wait_for_status(&emulator, "a launch", environment, eb::state::STATUS_READY).await;

    let described = emulator
        .call(
            "DescribeConfigurationSettings",
            &[
                ("ApplicationName", APPLICATION),
                ("EnvironmentName", environment),
            ],
        )
        .await;
    assert_eq!(
        described.status, 200,
        "case \"a launch\": expected 200 from DescribeConfigurationSettings, got {} and body {}",
        described.status, described.body
    );
    let actual = timing(&described);
    let expected = ("2".to_string(), "2".to_string(), "1".to_string());
    assert_eq!(
        actual, expected,
        "case \"a launch\": expected the stored timing {expected:?}, got {actual:?} in body {}",
        described.body
    );
}
