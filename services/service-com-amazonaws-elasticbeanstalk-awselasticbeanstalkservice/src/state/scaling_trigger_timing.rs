// SPDX-License-Identifier: CC0-1.0

//! The relations Elastic Beanstalk KEEPS between the option values a configuration
//! stores, applied to a configuration before it is stored.
//!
//! A configuration is not a verbatim copy of the request: the service stores the
//! values a client sent together with the ones they imply, so a configuration read
//! back is one the environment it configures could actually run. Where a request
//! states values that cannot hold together, the service stores the reconciled set
//! rather than the contradiction.
//!
//! ONE such relation lives here today, the auto-scaling trigger's timing: the alarm
//! the group scales on is measured over a `Period`, evaluated over
//! `EvaluationPeriods` of them, and scales once the threshold has been breached for
//! `BreachDuration`, so Elastic Beanstalk keeps `BreachDuration` equal to `Period`
//! times `EvaluationPeriods` ("Configuration options", `aws:autoscaling:trigger`,
//! where the three are published with the agreeing defaults 5, 5 and 1 minute). A
//! request whose three values disagree is stored with the member that does not
//! follow from the other two recomputed; a request whose values already agree, and
//! one that states none of the three, is stored as it stands.
//!
//! Every path that STORES a configuration passes through [`reconciled_option_settings`]
//! — the configuration a template is created or updated with, and the one an
//! environment is launched, composed or updated with — so no two of them keep the
//! relation differently, and a configuration read back through
//! `DescribeConfigurationSettings` reports the reconciled values whichever call wrote
//! it.

use crate::ops::types::ConfigurationOptionSetting;

/// `aws:autoscaling:trigger` / `BreachDuration` — "the amount of time, in minutes, a
/// metric can be beyond its defined limit … before the trigger fires".
pub(super) const OPTION_BREACH_DURATION: &str = "BreachDuration";
/// `aws:autoscaling:trigger` / `Period` — "specifies how frequently Amazon
/// CloudWatch measures the metrics for your trigger", in minutes.
pub(super) const OPTION_PERIOD: &str = "Period";
/// `aws:autoscaling:trigger` / `EvaluationPeriods` — "the number of consecutive
/// evaluation periods used to determine if a breach is occurring".
pub(super) const OPTION_EVALUATION_PERIODS: &str = "EvaluationPeriods";

/// The configuration `settings` as this service STORES it: every relation it keeps
/// between option values applied, and every other setting left exactly as written.
///
/// Called on the MERGED configuration — what the record would hold — so the relation
/// is kept over the configuration as a whole rather than over the members one request
/// happened to carry.
#[must_use]
pub fn reconciled_option_settings(
    settings: Vec<ConfigurationOptionSetting>,
) -> Vec<ConfigurationOptionSetting> {
    reconciled_scaling_trigger_timing(settings)
}

/// `settings` with the auto-scaling trigger's timing reconciled: `BreachDuration`
/// equal to `Period` times `EvaluationPeriods`.
///
/// WHICH member moves is the one that does not follow from the other two. Where the
/// caller stated a breach duration the period divides evenly and left the evaluation
/// count to the service, the count is what those two determine, so it is the member
/// recomputed; in every other disagreement the breach duration is the span the other
/// two determine, so that is the member recomputed. A configuration whose values
/// already satisfy the relation, and one that states none of the three, is returned
/// unchanged — the published defaults satisfy it already.
///
/// Nothing is stored that the option itself does not admit: a value outside the
/// bound the option publishes ([`super::MAX_PUBLISHED_TRIGGER_BOUND`]) is no value
/// for it, so where the relation would ask for one the configuration is left as it
/// stands.
fn reconciled_scaling_trigger_timing(
    mut settings: Vec<ConfigurationOptionSetting>,
) -> Vec<ConfigurationOptionSetting> {
    let stated = |option_name: &str| stated_minutes(&settings, option_name);
    let (breach, period, evaluations) = (
        stated(OPTION_BREACH_DURATION),
        stated(OPTION_PERIOD),
        stated(OPTION_EVALUATION_PERIODS),
    );
    if breach.is_none() && period.is_none() && evaluations.is_none() {
        return settings;
    }
    let in_force = |stated: Option<i64>, option_name: &str| {
        stated.or_else(|| published_default(option_name))
    };
    let (Some(breach_in_force), Some(period_in_force), Some(evaluations_in_force)) = (
        in_force(breach, OPTION_BREACH_DURATION),
        in_force(period, OPTION_PERIOD),
        in_force(evaluations, OPTION_EVALUATION_PERIODS),
    ) else {
        return settings;
    };
    if breach_in_force == period_in_force.saturating_mul(evaluations_in_force) {
        return settings;
    }
    // The evaluation count the stated breach duration and period determine, where
    // the caller left that count to the service and the period divides the span
    // evenly; otherwise the breach duration those two determine.
    let (option_name, value) = match (breach, evaluations, period_in_force) {
        (Some(breach), None, period) if period > 0 && breach % period == 0 => {
            (OPTION_EVALUATION_PERIODS, breach / period)
        }
        _ => (
            OPTION_BREACH_DURATION,
            period_in_force.saturating_mul(evaluations_in_force),
        ),
    };
    if !published_range().contains(&value) {
        return settings;
    }
    put_minutes(&mut settings, option_name, value);
    settings
}

/// The value the configuration STATES for the trigger option `option_name`, as the
/// figure it is stated in — or `None` where it states none, or states one that is no
/// figure (a value the option does not admit, which the service refuses before a
/// configuration carrying it is stored).
fn stated_minutes(settings: &[ConfigurationOptionSetting], option_name: &str) -> Option<i64> {
    settings
        .iter()
        .find(|setting| names_trigger_option(setting, option_name))
        .and_then(|setting| setting.value.as_deref())
        .and_then(|value| value.trim().parse::<i64>().ok())
}

/// Put `value` in force for the trigger option `option_name`: the setting the
/// configuration already holds for it takes the value, and one it does not hold is
/// appended — the same merge [`super::merge_option_settings`] performs, so the
/// reconciled configuration carries exactly one setting per option.
fn put_minutes(settings: &mut Vec<ConfigurationOptionSetting>, option_name: &str, value: i64) {
    let stated = format!("{value}");
    match settings
        .iter_mut()
        .find(|setting| names_trigger_option(setting, option_name))
    {
        Some(setting) => setting.value = Some(stated),
        None => settings.push(ConfigurationOptionSetting {
            resource_name: None,
            namespace: Some(super::NAMESPACE_AUTOSCALING_TRIGGER.to_string()),
            option_name: Some(option_name.to_string()),
            value: Some(stated),
        }),
    }
}

/// Whether `setting` is the configuration's setting of the trigger option
/// `option_name`.
fn names_trigger_option(setting: &ConfigurationOptionSetting, option_name: &str) -> bool {
    setting.namespace.as_deref() == Some(super::NAMESPACE_AUTOSCALING_TRIGGER)
        && setting.option_name.as_deref() == Some(option_name)
}

/// The DEFAULT the published option catalog states for the trigger option
/// `option_name` — the value in force for an option the configuration does not set,
/// read off the catalog `DescribeConfigurationOptions` reports rather than restated
/// here, so the relation is kept over the values a read of the configuration
/// reports.
fn published_default(option_name: &str) -> Option<i64> {
    super::GENERAL_CONFIGURATION_OPTIONS
        .iter()
        .find(|option| {
            option.namespace == super::NAMESPACE_AUTOSCALING_TRIGGER && option.name == option_name
        })
        .and_then(|option| option.default_value.parse::<i64>().ok())
}

/// The figures the trigger's timing options admit, as the catalog publishes them
/// ("1 to 600", [`super::MAX_PUBLISHED_TRIGGER_BOUND`]).
fn published_range() -> ::std::ops::RangeInclusive<i64> {
    1..=i64::from(super::MAX_PUBLISHED_TRIGGER_BOUND)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A configuration setting of the trigger namespace.
    fn trigger(option_name: &str, value: &str) -> ConfigurationOptionSetting {
        ConfigurationOptionSetting {
            resource_name: None,
            namespace: Some(super::super::NAMESPACE_AUTOSCALING_TRIGGER.to_string()),
            option_name: Some(option_name.to_string()),
            value: Some(value.to_string()),
        }
    }

    /// The three timing values in force in `settings`, with the published default
    /// standing behind an option the configuration does not set — the values a read
    /// of the configuration reports.
    fn timing(settings: &[ConfigurationOptionSetting]) -> (Option<i64>, Option<i64>, Option<i64>) {
        let in_force = |option_name: &str| {
            stated_minutes(settings, option_name).or_else(|| published_default(option_name))
        };
        (
            in_force(OPTION_BREACH_DURATION),
            in_force(OPTION_PERIOD),
            in_force(OPTION_EVALUATION_PERIODS),
        )
    }

    /// RULE: a stored configuration keeps `BreachDuration` equal to `Period` times
    /// `EvaluationPeriods`, whichever of the three the request stated.
    ///
    /// The rows differ along WHICH members the request states and whether the span
    /// it states is a whole number of periods — what the rule generalises over.
    #[test]
    fn the_stored_trigger_timing_satisfies_the_relation_the_service_keeps() {
        // (case, the settings as sent, the timing in force once stored)
        type TimingCase<'a> = (&'a str, &'a [(&'a str, &'a str)], (i64, i64, i64));
        let cases: &[TimingCase<'_>] = &[
            ("nothing stated", &[], (5, 5, 1)),
            (
                "a breach duration the period does not divide",
                &[
                    (OPTION_BREACH_DURATION, "7"),
                    (OPTION_PERIOD, "2"),
                    (OPTION_EVALUATION_PERIODS, "1"),
                ],
                (2, 2, 1),
            ),
            (
                "a breach duration alone, a whole number of default periods",
                &[(OPTION_BREACH_DURATION, "10")],
                (10, 5, 2),
            ),
            (
                "a period alone",
                &[(OPTION_PERIOD, "3")],
                (3, 3, 1),
            ),
            (
                "an evaluation count alone",
                &[(OPTION_EVALUATION_PERIODS, "4")],
                (20, 5, 4),
            ),
            (
                "a consistent triple",
                &[
                    (OPTION_BREACH_DURATION, "20"),
                    (OPTION_PERIOD, "10"),
                    (OPTION_EVALUATION_PERIODS, "2"),
                ],
                (20, 10, 2),
            ),
            (
                "a breach duration alone that the default period does not divide",
                &[(OPTION_BREACH_DURATION, "7")],
                (5, 5, 1),
            ),
            (
                "a breach duration and a period that divides it",
                &[(OPTION_BREACH_DURATION, "12"), (OPTION_PERIOD, "4")],
                (12, 4, 3),
            ),
            (
                "a relation the option's own bound does not admit",
                &[(OPTION_PERIOD, "600"), (OPTION_EVALUATION_PERIODS, "600")],
                (5, 600, 600),
            ),
        ];
        for (case, sent, expected) in cases {
            let settings: Vec<ConfigurationOptionSetting> = sent
                .iter()
                .map(|(option_name, value)| trigger(option_name, value))
                .collect();
            let stored = reconciled_option_settings(settings);
            let (breach, period, evaluations) = timing(&stored);
            let actual = (breach, period, evaluations);
            let expected = (Some(expected.0), Some(expected.1), Some(expected.2));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the stored timing {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: reconciling is idempotent and touches nothing else — a configuration
    /// already stored keeps its values when it is read, merged and stored again, and
    /// a setting of another option is never rewritten.
    #[test]
    fn reconciling_a_stored_configuration_again_changes_nothing() {
        let sent = vec![
            trigger(OPTION_BREACH_DURATION, "7"),
            trigger(OPTION_PERIOD, "2"),
            trigger("MeasureName", "CPUUtilization"),
        ];
        let once = reconciled_option_settings(sent);
        let twice = reconciled_option_settings(once.clone());
        // Compared as the settings READ — the option each names and the value in force —
        // since a configuration setting carries no equality of its own.
        let read = |settings: &[ConfigurationOptionSetting]| {
            settings
                .iter()
                .map(|setting| {
                    (
                        setting.namespace.clone(),
                        setting.option_name.clone(),
                        setting.value.clone(),
                    )
                })
                .collect::<Vec<(Option<String>, Option<String>, Option<String>)>>()
        };
        assert_eq!(
            read(&twice),
            read(&once),
            "case \"idempotence\": expected the same configuration, got {:?}",
            read(&twice)
        );
        let measure = stated_measure(&twice);
        assert_eq!(
            measure.as_deref(),
            Some("CPUUtilization"),
            "case \"another option\": expected the option the caller set to be kept, got \
             {measure:?}"
        );
    }

    /// The value the configuration states for the trigger's metric, which nothing
    /// here reconciles.
    fn stated_measure(settings: &[ConfigurationOptionSetting]) -> Option<String> {
        settings
            .iter()
            .find(|setting| names_trigger_option(setting, "MeasureName"))
            .and_then(|setting| setting.value.clone())
    }
}
