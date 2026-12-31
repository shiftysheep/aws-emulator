// SPDX-License-Identifier: CC0-1.0

//! What a run's cases MAKE of it: the case summary and the evaluator metrics every read of a
//! run reports, and the verdict its rule's gates decide when it ends.
//!
//! All of it is a READING of the cases the run holds ([`super::StoredCase`]) rather than a
//! number anyone stores, for the same reason `runCount` and `latestRun` are readings of the
//! runs an experiment holds: a case reported into the run moves the counts, the rates and the
//! metrics without any reader recomputing one of them, and the verdict is decided from exactly
//! the numbers the response reports.

use crate::ops::types::{
    EvaluatorCount, EvaluatorMetric, ExperimentCaseSummary, ExperimentRule, GateBound, RunGate,
    RunMetric, VerdictCheck,
};

use super::experiment_run_report::{
    is_scored, meets_threshold, CASE_STATUS_COMPLETED, CASE_STATUS_FAILED, CASE_STATUS_NOT_RUN,
    CASE_STATUS_NOT_SCORED, CASE_STATUS_PASSED, CASE_STATUS_TARGET_ERROR, CASE_STATUS_TIMED_OUT,
};
use super::{StoredExperimentRun, RUN_STATUS_COMPLETED};

/// `Verdict`'s value for a run that held every gate of its rule.
pub const VERDICT_PASSED: &str = "PASSED";

/// `Verdict`'s value for a run that did not hold one.
pub const VERDICT_FAILED: &str = "FAILED";

/// `Verdict`'s value for a run that ended without finishing.
pub const VERDICT_DID_NOT_FINISH: &str = "DID_NOT_FINISH";

/// `VerdictReasonCode`'s value for a run that held every gate.
pub const VERDICT_REASON_PASSED: &str = "PASSED";

/// `VerdictReasonCode`'s and `ExperimentRunStatusReason`'s value for a run that was stopped.
pub const VERDICT_REASON_STOPPED: &str = "STOPPED";

/// `VerdictReasonCode`'s value for a gate that could only be checked against a control run the
/// experiment no longer holds.
pub const VERDICT_REASON_CONTROL_DID_NOT_FINISH: &str = "CONTROL_DID_NOT_FINISH";

/// `ScoreDirection`'s value for an evaluator a LOWER score is better on; the other value,
/// HIGHER_IS_BETTER, is what an evaluator that declares no direction is read as.
pub const SCORE_DIRECTION_LOWER_IS_BETTER: &str = "LOWER_IS_BETTER";

/// `DeltaMode`'s value for a control bound stated as a ratio of the control's own value; the
/// other value, ABSOLUTE, is the plain difference.
pub const DELTA_MODE_RATIO: &str = "RATIO";

/// `ExperimentCaseSummary` for `run`: the counts of its cases by status and the rates read off
/// those counts.
///
/// "Rates use casesTotal as the denominator once the run is COMPLETED, and casesDone while it
/// is RUNNING or STOPPING or when it is DID_NOT_FINISH. A rate is absent when its denominator
/// is 0." `casesTotal` is the number of cases the run tests — the dataset's own `caseCount`,
/// or the number reported when it declares none or fewer than were reported — and `notRun`
/// counts "cases with status NOT_RUN, including cases that were never reported", so a declared
/// case the producer has not reported is one of them whatever status the run itself carries.
/// `casesDone` counts the cases that reached an outcome of their own — the ones the run
/// reports under `passed`, `failed` and `completed` — and not those it reports under `notRun`,
/// `notScored`, `targetError` or `timedOut`.
pub fn case_summary(run: &StoredExperimentRun) -> ExperimentCaseSummary {
    let reported = run.detail.cases.len();
    let declared = run
        .detail
        .dataset
        .as_ref()
        .and_then(|dataset| dataset.case_count)
        .and_then(|count| usize::try_from(count).ok())
        .unwrap_or(0);
    let total = declared.max(reported);
    let completed_run = run.summary.status == RUN_STATUS_COMPLETED;
    // A declared case the producer never reported was never run, whether the run is still open
    // or has ended.
    let never_reported = total - reported;
    let counted = |status: &str| {
        run.detail
            .cases
            .iter()
            .filter(|case| case.status == status)
            .count()
    };
    let not_run = counted(CASE_STATUS_NOT_RUN) + never_reported;
    let passed = counted(CASE_STATUS_PASSED);
    let failed = counted(CASE_STATUS_FAILED);
    let completed = counted(CASE_STATUS_COMPLETED);
    let done = passed + failed + completed;
    let denominator = if completed_run { total } else { done };
    let not_scored = counted(CASE_STATUS_NOT_SCORED);
    let rate = |part: usize| {
        (denominator > 0).then(|| {
            #[allow(clippy::cast_precision_loss)]
            {
                part as f64 / denominator as f64
            }
        })
    };
    ExperimentCaseSummary {
        cases_total: Some(count(total)),
        cases_reported: Some(count(reported)),
        cases_done: Some(count(done)),
        passed: Some(count(passed)),
        failed: Some(count(failed)),
        completed: Some(count(completed)),
        target_error: Some(count(counted(CASE_STATUS_TARGET_ERROR))),
        timed_out: Some(count(counted(CASE_STATUS_TIMED_OUT))),
        not_scored: Some(count(not_scored)),
        not_run: Some(count(not_run)),
        // "The share of cases that passed, from 0 to 1. Present only for runs with a rule" —
        // a run with no rule has nothing to pass, so it reports no pass rate.
        pass_rate: run.detail.rule.as_ref().and_then(|_| rate(passed)),
        not_scored_rate: rate(not_scored),
    }
}

/// One count as the model types it.
fn count(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// `EvaluatorMetricList` for `run`: "Statistics for each of the run's evaluators" across the
/// cases reported into it.
///
/// One entry per evaluator the run is scored with, in the order the creating call declared
/// them, each read off the results that evaluator reported: the average, the lowest and the
/// highest score for a numeric evaluator, the counts per label for a categorical one, how many
/// cases it scored at all, and — for a run with a rule naming it — how many of those met the
/// rule's criterion for it.
pub fn evaluator_metrics(run: &StoredExperimentRun) -> Vec<EvaluatorMetric> {
    run.detail
        .evaluators
        .iter()
        .map(|evaluator| {
            let scored: Vec<&crate::ops::types::CaseEvaluatorResult> = run
                .detail
                .cases
                .iter()
                .filter_map(|case| {
                    case.result
                        .evaluators
                        .iter()
                        .flatten()
                        .find(|scoring| scoring.evaluator_id == evaluator.evaluator_id)
                })
                .filter(|scoring| is_scored(scoring))
                .collect();
            let scores: Vec<f64> = scored.iter().filter_map(|scoring| scoring.score).collect();
            let mut label_counts: ::std::collections::HashMap<String, i32> =
                ::std::collections::HashMap::new();
            for label in scored.iter().filter_map(|scoring| scoring.label.clone()) {
                *label_counts.entry(label).or_insert(0) += 1;
            }
            let criterion = rule_criterion(run.detail.rule.as_ref(), &evaluator.evaluator_id);
            EvaluatorMetric {
                evaluator_id: evaluator.evaluator_id.clone(),
                average: mean_score(&scores),
                min: scores
                    .iter()
                    .copied()
                    .reduce(f64::min),
                max: scores
                    .iter()
                    .copied()
                    .reduce(f64::max),
                label_counts: (!label_counts.is_empty()).then_some(label_counts),
                scored_count: Some(count(scored.len())),
                // "The number of cases that met the rule's criterion for this evaluator. Runs
                // with a rule only."
                passed_count: criterion.map(|threshold| {
                    count(
                        scored
                            .iter()
                            .filter(|scoring| meets_threshold(scoring, threshold))
                            .count(),
                    )
                }),
            }
        })
        .collect()
}

/// `EvaluatorMetric$average` for the scores one evaluator gave: "The average score across the
/// scored cases".
///
/// The mean is taken over the DECIMAL value the service keeps for each score
/// (`CaseEvaluatorResult$score`: "The numeric score … The service keeps up to 12 decimal
/// places"), so the figure answered is the one nearest the mean of the scores themselves.
/// Adding the scores one after another in binary instead reports the error that accumulation
/// leaves in the last place — a mean of 0.6 answered as 0.6000000000000001 — which no client
/// averaging the same scores arrives at.
fn mean_score(scores: &[f64]) -> Option<f64> {
    let count = u32::try_from(scores.len()).ok().filter(|count| *count > 0)?;
    let mut total = ::bigdecimal::BigDecimal::from(0);
    for score in scores {
        total += score.to_string().parse::<::bigdecimal::BigDecimal>().ok()?;
    }
    (total / ::bigdecimal::BigDecimal::from(count))
        .to_string()
        .parse::<f64>()
        .ok()
}

/// The rule's case criterion for one evaluator, or `None` when the rule names none for it.
fn rule_criterion<'r>(
    rule: Option<&'r ExperimentRule>,
    evaluator_id: &str,
) -> Option<&'r crate::ops::types::RuleThreshold> {
    rule.and_then(|rule| rule.case_criteria.as_ref())
        .into_iter()
        .flatten()
        .find_map(|criterion| {
            let crate::ops::types::CaseCriterion::Evaluator(criterion) = criterion;
            (criterion.evaluator_id == evaluator_id).then_some(&criterion.threshold)
        })
}

/// What a run's rule makes of the run when it ends: the verdict, the reason code behind it, the
/// readable explanation of that code, and the check of every one of the rule's gates.
///
/// `ExperimentRunDetails$verdict` is "Present only for runs with a rule, once the run has
/// ended", so a run with no rule gets none of it. Each gate is checked against the numbers this
/// run reports — the case summary and the evaluator metrics above — and against `control` where
/// the gate is one that can only be checked against a control run. The verdict is PASSED when
/// every gate held and FAILED otherwise, and the DECISIVE check is the first gate that did not
/// hold, which is the one the reason code and the explanation are taken from.
pub struct RunOutcome {
    /// `ExperimentRunDetails$verdict`.
    pub verdict: String,
    /// `ExperimentRunDetails$verdictReasonCode`.
    pub verdict_reason_code: String,
    /// `ExperimentRunDetails$verdictReason`.
    pub verdict_reason: String,
    /// `ExperimentRunDetails$checks`, one per gate the run was checked against, in order.
    pub checks: Vec<VerdictCheck>,
}

/// `ExperimentRunDetails$verdictReason` for a run every gate of which held, the readable
/// explanation of the `PASSED` reason code.
pub const VERDICT_REASON_TEXT_PASSED: &str = "all checks passed";

/// `ExperimentRunDetails$checks` for a run that has NOT ended — "The result of checking each of
/// the rule's gates" as they read over the cases the run holds so far — or `None` for a run with
/// no rule to check.
///
/// `checks` is a reading of the rule's gates, which a run with a rule has whether or not it has
/// ended: the member carries no "once the run has ended" of its own, unlike
/// `ExperimentRunDetails$verdict`, so a producer polling an open run sees what each gate reads
/// against the cases reported into it. No check of such a reading is `decisive` — "Whether this
/// check decided a FAILED verdict" — because a run still open has decided no verdict.
pub fn run_checks(
    run: &StoredExperimentRun,
    control: Option<&StoredExperimentRun>,
) -> Option<Vec<VerdictCheck>> {
    let outcome = run_verdict(run, control)?;
    Some(
        outcome
            .checks
            .into_iter()
            .map(|check| VerdictCheck {
                decisive: false,
                ..check
            })
            .collect(),
    )
}

/// The verdict `run`'s rule reaches, or `None` for a run with no rule to reach one.
///
/// One check is reported for each gate the run is CHECKED against — the gates the rule declares
/// and the bound the service applies to a rule that bounds the unscored share in no other way
/// ([`super::checked_gates`]) — in that order, each carrying its own gate's metric and bound.
///
/// What the run and its control measured is read ONCE here and handed to every gate: the
/// summary, the metrics and the pairing of the two runs' cases are the same numbers whichever
/// gate is checked against them, so the work is linear in the cases the two runs hold rather
/// than multiplied by how many gates the rule declares.
pub fn run_verdict(
    run: &StoredExperimentRun,
    control: Option<&StoredExperimentRun>,
) -> Option<RunOutcome> {
    let rule = run.detail.rule.clone()?;
    let gates = super::checked_gates(&rule);
    let summary = case_summary(run);
    let metrics = evaluator_metrics(run);
    let paired = control.map(|control| paired_cases(run, control));
    let control_measures = control.map(|control| ControlMeasures {
        summary: case_summary(control),
        metrics: evaluator_metrics(control),
    });
    let mut checks: Vec<VerdictCheck> = gates
        .iter()
        .map(|gate| {
            check_gate(
                gate,
                &summary,
                &metrics,
                &run.detail.evaluators,
                paired.as_ref(),
                control_measures.as_ref(),
            )
        })
        .collect();
    let decisive = checks.iter().position(|check| !check.passed);
    if let Some(check) = decisive.and_then(|index| checks.get_mut(index)) {
        check.decisive = true;
    }
    // The DECISIVE check — the first gate that did not hold — is the one the verdict's reason
    // code and its readable explanation are taken from; a run every gate of which held has none.
    let failed = decisive
        .and_then(|index| checks.get(index).zip(gates.get(index)))
        .map(|(check, gate)| (reason_code(gate, check), reason_text(gate, check)));
    Some(match failed {
        None => RunOutcome {
            verdict: VERDICT_PASSED.to_string(),
            verdict_reason_code: VERDICT_REASON_PASSED.to_string(),
            verdict_reason: VERDICT_REASON_TEXT_PASSED.to_string(),
            checks,
        },
        Some((verdict_reason_code, verdict_reason)) => RunOutcome {
            verdict: VERDICT_FAILED.to_string(),
            verdict_reason_code,
            verdict_reason,
            checks,
        },
    })
}

/// What the CONTROL run measured, read once per completion: the same numbers whichever of the
/// rule's gates is checked against them.
struct ControlMeasures {
    /// The control's own case summary.
    summary: ExperimentCaseSummary,
    /// The control's own evaluator statistics.
    metrics: Vec<EvaluatorMetric>,
}

/// The check of ONE gate: what this run measured for the gate's metric, what the control
/// measured for it where the bound is against a control, and whether the gate held.
fn check_gate(
    gate: &RunGate,
    summary: &ExperimentCaseSummary,
    metrics: &[EvaluatorMetric],
    evaluators: &[crate::ops::types::ExperimentEvaluator],
    paired: Option<&PairedCases>,
    control_measures: Option<&ControlMeasures>,
) -> VerdictCheck {
    let observed = measured(&gate.metric, summary, metrics, paired);
    let control_observed = control_measures.and_then(|control| {
        measured(&gate.metric, &control.summary, &control.metrics, None)
    });
    let by_evaluator = matches!(gate.metric, RunMetric::regressedScores(_))
        .then(|| paired.map(regressed_by_evaluator))
        .flatten();
    let delta = match (&gate.bound, observed, control_observed) {
        (Some(GateBound::vsControl(bound)), Some(observed), Some(control_observed)) => delta_of(
            observed,
            control_observed,
            &bound.mode,
            higher_is_better(&gate.metric, evaluators),
        ),
        _ => None,
    };
    VerdictCheck {
        metric: gate.metric.clone(),
        bound: gate.bound.clone(),
        observed,
        // "Present for vsControl checks."
        control_observed: matches!(gate.bound, Some(GateBound::vsControl(_)))
            .then_some(control_observed)
            .flatten(),
        delta,
        passed: gate_held(gate, observed, delta),
        // Set by the caller for the one check that decided a FAILED verdict.
        decisive: false,
        observed_by_evaluator: by_evaluator,
    }
}

/// Whether a gate HELD, given what this run measured for its metric.
///
/// A metric with no value — a rate whose denominator is 0, an average no case was scored for,
/// or a paired metric whose control the experiment no longer holds — is not a value the bound
/// is met by, so the gate did not hold. A gate with no bound at all is `regressedScores`,
/// "which takes none" (`VerdictCheck$bound`): it holds when nothing regressed.
fn gate_held(gate: &RunGate, observed: Option<f64>, delta: Option<f64>) -> bool {
    match (&gate.bound, observed) {
        (Some(GateBound::Min(min)), Some(observed)) => observed >= *min,
        (Some(GateBound::Max(max)), Some(observed)) => observed <= *max,
        (Some(GateBound::vsControl(bound)), Some(_)) => {
            delta.is_some_and(|delta| delta >= bound.min_delta)
        }
        (None, Some(observed)) => observed == 0.0,
        (_, None) => false,
    }
}

/// Whether a HIGHER value of a metric is a better run.
///
/// What "better" means belongs to the metric: a greater share of cases passing or fixed is
/// better, while more cases unscored, regressed or unpaired is worse. An evaluator's average is
/// the one metric whose direction the RUN declares, in `ExperimentEvaluator$scoreDirection` —
/// HIGHER_IS_BETTER or LOWER_IS_BETTER — and an evaluator that declares none is read as the
/// former.
fn higher_is_better(
    metric: &RunMetric,
    evaluators: &[crate::ops::types::ExperimentEvaluator],
) -> bool {
    match metric {
        RunMetric::passRate(_) | RunMetric::fixedCases(_) => true,
        RunMetric::notScoredRate(_)
        | RunMetric::regressedCases(_)
        | RunMetric::regressedScores(_)
        | RunMetric::unpairedCaseRate(_) => false,
        RunMetric::evaluatorAverage(reference) => evaluators
            .iter()
            .find(|evaluator| evaluator.evaluator_id == reference.evaluator_id)
            .is_none_or(|evaluator| {
                evaluator.score_direction.as_deref() != Some(SCORE_DIRECTION_LOWER_IS_BETTER)
            }),
    }
}

/// The change from the control "in the bound's mode, signed so that positive is better",
/// `None` "when the change is not finite, such as in RATIO mode against a control value of 0"
/// (`VerdictCheck$delta`).
///
/// The SIGN is what makes one bound serve both directions: for a metric a higher value of which
/// is the better run the change is the run's own value less the control's, and for one a lower
/// value of which is better it is the other way round — so `minDelta` always reads as "this much
/// better than the control".
fn delta_of(observed: f64, control_observed: f64, mode: &str, higher_is_better: bool) -> Option<f64> {
    let change = if mode == DELTA_MODE_RATIO {
        (control_observed != 0.0).then(|| (observed - control_observed) / control_observed)?
    } else {
        observed - control_observed
    };
    Some(if higher_is_better { change } else { -change })
}

/// What a run measured for one gate's metric, or `None` when it measured nothing for it.
fn measured(
    metric: &RunMetric,
    summary: &ExperimentCaseSummary,
    metrics: &[EvaluatorMetric],
    paired: Option<&PairedCases>,
) -> Option<f64> {
    match metric {
        RunMetric::passRate(_) => summary.pass_rate,
        RunMetric::notScoredRate(_) => summary.not_scored_rate,
        RunMetric::evaluatorAverage(reference) => metrics
            .iter()
            .find(|metric| metric.evaluator_id == reference.evaluator_id)
            .and_then(|metric| metric.average),
        RunMetric::regressedCases(_) => paired.map(|paired| f64::from(paired.regressed)),
        RunMetric::fixedCases(_) => paired.map(|paired| f64::from(paired.fixed)),
        RunMetric::regressedScores(_) => paired.map(|paired| {
            f64::from(paired.regressed_scores.values().copied().sum::<i32>())
        }),
        RunMetric::unpairedCaseRate(_) => paired.and_then(|paired| paired.unpaired_rate),
    }
}

/// How this run's cases compare with the control's, which is what every PAIRED metric is read
/// off: a case the two runs share is compared, and a case only one of them holds is unpaired.
pub struct PairedCases {
    /// "How many cases the control passed and this run did not."
    pub regressed: i32,
    /// "How many cases the control failed and this run passed."
    pub fixed: i32,
    /// Per evaluator, "the number of cases the target scored worse than the control".
    pub regressed_scores: ::std::collections::BTreeMap<String, i32>,
    /// "The share of cases this run and its control do not share", or `None` when neither
    /// holds a case at all.
    pub unpaired_rate: Option<f64>,
}

/// [`PairedCases`] for `run` against `control`.
///
/// The control's cases are indexed by the id that identifies a case within a run BEFORE the
/// comparison, so the work is linear in the cases the two runs hold rather than quadratic in
/// them, and the cases they SHARE are counted as the distinct ids both runs hold — a count
/// neither run's own case count can be exceeded by, whatever ids a producer reported.
fn paired_cases(run: &StoredExperimentRun, control: &StoredExperimentRun) -> PairedCases {
    let counterparts: ::std::collections::HashMap<&str, &super::StoredCase> = control
        .detail
        .cases
        .iter()
        .map(|case| (case.result.case_id.as_str(), case))
        .collect();
    let mut regressed = 0;
    let mut fixed = 0;
    let mut regressed_scores: ::std::collections::BTreeMap<String, i32> =
        ::std::collections::BTreeMap::new();
    let mut matched: ::std::collections::BTreeSet<&str> = ::std::collections::BTreeSet::new();
    for case in &run.detail.cases {
        let Some(counterpart) = counterparts.get(case.result.case_id.as_str()) else {
            continue;
        };
        matched.insert(case.result.case_id.as_str());
        let here = case.status == CASE_STATUS_PASSED;
        let there = counterpart.status == CASE_STATUS_PASSED;
        if there && !here {
            regressed += 1;
        }
        if here && !there {
            fixed += 1;
        }
        for evaluator in &run.detail.evaluators {
            let score = case_score(case, &evaluator.evaluator_id);
            let control_score = case_score(counterpart, &evaluator.evaluator_id);
            if let (Some(score), Some(control_score)) = (score, control_score) {
                let worse = if evaluator.score_direction.as_deref()
                    == Some(SCORE_DIRECTION_LOWER_IS_BETTER)
                {
                    score > control_score
                } else {
                    score < control_score
                };
                if worse {
                    *regressed_scores
                        .entry(evaluator.evaluator_id.clone())
                        .or_insert(0) += 1;
                }
            }
        }
    }
    // The cases the two runs do NOT share, counted on each side: what one holds and the other
    // does not. The share is of every case either run holds, which is that count plus the
    // shared ones.
    let shared = matched.len();
    let unpaired = run
        .detail
        .cases
        .len()
        .saturating_sub(shared)
        .saturating_add(control.detail.cases.len().saturating_sub(shared));
    let union = unpaired.saturating_add(shared);
    PairedCases {
        regressed,
        fixed,
        regressed_scores,
        #[allow(clippy::cast_precision_loss)]
        unpaired_rate: (union > 0).then(|| unpaired as f64 / union as f64),
    }
}

/// One evaluator's score for one case, when that evaluator scored it.
fn case_score(case: &super::StoredCase, evaluator_id: &str) -> Option<f64> {
    case.result
        .evaluators
        .iter()
        .flatten()
        .find(|scoring| scoring.evaluator_id == evaluator_id && is_scored(scoring))
        .and_then(|scoring| scoring.score)
}

/// `VerdictCheck$observedByEvaluator` — "one entry for each evaluator both runs have on which
/// the target scored at least one case worse than the control".
fn regressed_by_evaluator(paired: &PairedCases) -> Vec<EvaluatorCount> {
    paired
        .regressed_scores
        .iter()
        .map(|(evaluator_id, count)| EvaluatorCount {
            evaluator_id: evaluator_id.clone(),
            count: *count,
        })
        .collect()
}

/// `VerdictReasonCode` for the gate that decided a FAILED verdict.
///
/// A gate bounded against the control is reported as the run falling short OF THAT CONTROL,
/// whichever metric it measures; a gate with its own bound is reported by the metric it
/// measures, with the minimum and maximum forms of an evaluator average told apart because the
/// model declares a code for each. A paired gate whose control the experiment no longer holds
/// was not measured at all, which is the one code that states exactly that.
fn reason_code(gate: &RunGate, check: &VerdictCheck) -> String {
    if check.observed.is_none() && super::gate_needs_control(gate) {
        return VERDICT_REASON_CONTROL_DID_NOT_FINISH.to_string();
    }
    if matches!(gate.bound, Some(GateBound::vsControl(_))) {
        return "BELOW_CONTROL".to_string();
    }
    match (&gate.metric, &gate.bound) {
        (RunMetric::passRate(_), _) => "PASS_RATE_BELOW_MIN",
        (RunMetric::notScoredRate(_), _) => "NOT_SCORED_RATE_ABOVE_MAX",
        (RunMetric::evaluatorAverage(_), Some(GateBound::Max(_))) => "AVERAGE_ABOVE_MAX",
        (RunMetric::evaluatorAverage(_), _) => "AVERAGE_BELOW_MIN",
        (RunMetric::regressedCases(_), _) => "REGRESSED_CASES_ABOVE_MAX",
        (RunMetric::fixedCases(_), _) => "FIXED_CASES_BELOW_MIN",
        (RunMetric::regressedScores(_), _) => "SCORE_REGRESSED",
        (RunMetric::unpairedCaseRate(_), _) => "UNPAIRED_CASE_RATE_ABOVE_MAX",
    }
    .to_string()
}

/// `ExperimentRunDetails$verdictReason` — "A readable explanation of verdictReasonCode, such as
/// \"pass rate 82% (required 90%)\"".
///
/// The sentence names the metric, what this run measured for it and the bound it was held to,
/// in the units the metric is measured in: a rate as a percentage, a count as a count, and an
/// average as the score it is. A gate that could not be measured says so instead of stating a
/// value it does not have.
fn reason_text(gate: &RunGate, check: &VerdictCheck) -> String {
    let metric = match &gate.metric {
        RunMetric::passRate(_) => "pass rate".to_string(),
        RunMetric::notScoredRate(_) => "not scored rate".to_string(),
        RunMetric::evaluatorAverage(reference) => {
            format!("average score for {}", reference.evaluator_id)
        }
        RunMetric::regressedCases(_) => "regressed cases".to_string(),
        RunMetric::fixedCases(_) => "fixed cases".to_string(),
        RunMetric::regressedScores(_) => "regressed scores".to_string(),
        RunMetric::unpairedCaseRate(_) => "unpaired case rate".to_string(),
    };
    let Some(observed) = check.observed else {
        return format!("{metric} could not be measured against the run's control");
    };
    let rendered = render(&gate.metric, observed);
    match &gate.bound {
        Some(GateBound::Min(min)) => format!(
            "{metric} {rendered} (required {})",
            render(&gate.metric, *min)
        ),
        Some(GateBound::Max(max)) => format!(
            "{metric} {rendered} (allowed {})",
            render(&gate.metric, *max)
        ),
        Some(GateBound::vsControl(bound)) => format!(
            "{metric} {rendered} against the control's {} (required {} better)",
            check
                .control_observed
                .map_or_else(|| "unknown".to_string(), |value| render(
                    &gate.metric,
                    value
                )),
            render(&gate.metric, bound.min_delta)
        ),
        None => format!("{metric} {rendered}"),
    }
}

/// One measured value in the units its metric is measured in: a rate as a whole percentage, a
/// count as a count, and a score as the number it is.
fn render(metric: &RunMetric, value: f64) -> String {
    match metric {
        RunMetric::passRate(_) | RunMetric::notScoredRate(_) | RunMetric::unpairedCaseRate(_) => {
            format!("{:.0}%", value * 100.0)
        }
        RunMetric::regressedCases(_) | RunMetric::fixedCases(_) | RunMetric::regressedScores(_) => {
            format!("{value:.0}")
        }
        RunMetric::evaluatorAverage(_) => {
            let rendered = format!("{value:.2}");
            rendered
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        CaseCriterion, CaseEvaluatorResult, CaseTurn, EvaluatorCriterion, EvaluatorRef,
        ExperimentCaseResult, ExperimentEvaluator, ExperimentRunDataset, ExperimentRunSummary,
        RuleThreshold, TargetUnitValue,
    };
    use crate::state::experiment_run_report::derived_case_status;
    use crate::state::{ReportedRun, StoredCase};

    /// The evaluator every run below is scored with.
    const EVALUATOR: &str = "helpfulness";

    /// A rule whose case criterion requires the evaluator to score at least 0.5, and whose
    /// `gates` are the ones given.
    fn rule(gates: Vec<RunGate>) -> ExperimentRule {
        ExperimentRule {
            source: "INLINE".to_string(),
            name: Some("answers must help".to_string()),
            case_criteria: Some(vec![CaseCriterion::Evaluator(EvaluatorCriterion {
                evaluator_id: EVALUATOR.to_string(),
                threshold: RuleThreshold::minScore(0.5),
            })]),
            gates,
            content_hash: None,
        }
    }

    /// A run of `declared` cases holding one case per score in `scores`, at `status`, under the
    /// rule `rule` (when it has one). Each case's status is the one the service derives for it,
    /// so the summary below is read off exactly what a report would have written.
    fn run(
        status: &str,
        declared: i32,
        scores: &[Option<f64>],
        rule: Option<ExperimentRule>,
    ) -> StoredExperimentRun {
        let cases = scores
            .iter()
            .enumerate()
            .map(|(index, score)| {
                let result = ExperimentCaseResult {
                    case_id: format!("case-{index}"),
                    session_id: None,
                    execution_status: "COMPLETED".to_string(),
                    status_reason: None,
                    turns: Some(vec![CaseTurn {
                        trace_id: None,
                        input: Some("ask".to_string()),
                        output: Some("answer".to_string()),
                        truncated: None,
                    }]),
                    evaluators: Some(vec![CaseEvaluatorResult {
                        evaluator_id: EVALUATOR.to_string(),
                        score: *score,
                        label: None,
                        explanation: None,
                        explanation_truncated: None,
                        error: score.is_none().then(|| crate::ops::types::ScoringError {
                            code: "SCORING_ERROR".to_string(),
                        }),
                    }]),
                };
                let (status, status_reason) = derived_case_status(rule.as_ref(), &result);
                StoredCase {
                    result,
                    status,
                    status_reason,
                    reported_at: ::aws_smithy_types::DateTime::from_secs(1_700_000_000),
                }
            })
            .collect();
        StoredExperimentRun {
            seq: 1,
            started_at: ::aws_smithy_types::DateTime::from_secs(1_700_000_000),
            summary: ExperimentRunSummary {
                run_id: "run-1".to_string(),
                source: "REPORTED".to_string(),
                status: status.to_string(),
                status_reason: None,
                producer_kind: Some("SDK".to_string()),
                target_version: None,
                dataset_source: Some("FILE".to_string()),
                dataset_id: None,
                dataset_name: None,
                dataset_version: None,
                rule_name: None,
                rule_content_hash: None,
                metadata: None,
                description: None,
                trace_stats: None,
                verdict: None,
                verdict_reason_code: None,
                verdict_reason: None,
                pass_rate: None,
                control_pass_rate: None,
                role: super::super::RUN_ROLE_TARGET.to_string(),
                control_run_id: None,
                cases_total: None,
                passed: None,
                created_at: ::aws_smithy_types::DateTime::from_secs(1_700_000_000),
                completed_at: None,
            },
            detail: ReportedRun {
                rule,
                evaluators: vec![ExperimentEvaluator {
                    evaluator_id: EVALUATOR.to_string(),
                    rating_scale: Some("NUMERIC".to_string()),
                    score_direction: None,
                }],
                dataset: Some(ExperimentRunDataset {
                    source: "FILE".to_string(),
                    id: None,
                    name: None,
                    version: None,
                    case_count: Some(declared),
                    content_hash: None,
                }),
                cases,
                ..ReportedRun::default()
            },
        }
    }

    /// A gate on the run's pass rate, bounded below.
    fn pass_rate_at_least(min: f64) -> RunGate {
        RunGate {
            metric: RunMetric::passRate(TargetUnitValue {}),
            bound: Some(GateBound::Min(min)),
        }
    }

    /// A gate on one evaluator's average score, bounded below.
    fn average_at_least(min: f64) -> RunGate {
        RunGate {
            metric: RunMetric::evaluatorAverage(EvaluatorRef {
                evaluator_id: EVALUATOR.to_string(),
            }),
            bound: Some(GateBound::Min(min)),
        }
    }

    /// The counts and the rates are a reading of the cases the run holds: a declared case the
    /// producer never reported counts as not run whatever status the run carries, and only the
    /// cases that reached an outcome of their own are done. The rows differ along how many
    /// cases the dataset declares against how many were reported, along the mix of statuses
    /// those reports produce, and along whether the run has ended.
    #[test]
    fn the_case_summary_is_read_off_the_cases_the_run_holds() {
        for (case, run, expected_total, expected_not_run, expected_done, expected_pass_rate) in [
            (
                "a run still open, every declared case reported",
                run(super::super::RUN_STATUS_RUNNING, 2, &[Some(0.9), Some(0.1)], Some(rule(vec![]))),
                2,
                0,
                2,
                Some(0.5),
            ),
            (
                "a run still open, half its cases reported",
                run(super::super::RUN_STATUS_RUNNING, 4, &[Some(0.9), Some(0.9)], Some(rule(vec![]))),
                4,
                2,
                2,
                Some(1.0),
            ),
            (
                "a completed run whose remaining cases were never reported",
                run(RUN_STATUS_COMPLETED, 4, &[Some(0.9), Some(0.9)], Some(rule(vec![]))),
                4,
                2,
                2,
                Some(0.5),
            ),
            (
                "a run that ended without finishing counts its unreported cases too",
                run(
                    super::super::RUN_STATUS_DID_NOT_FINISH,
                    4,
                    &[Some(0.9), Some(0.9)],
                    Some(rule(vec![])),
                ),
                4,
                2,
                2,
                Some(1.0),
            ),
            (
                "a run with no rule reports no pass rate",
                run(RUN_STATUS_COMPLETED, 2, &[Some(0.9), Some(0.1)], None),
                2,
                0,
                2,
                None,
            ),
            (
                "a run whose cases could not be scored",
                run(RUN_STATUS_COMPLETED, 2, &[None, None], Some(rule(vec![]))),
                2,
                0,
                0,
                Some(0.0),
            ),
        ] {
            let summary = case_summary(&run);
            assert_eq!(
                (
                    summary.cases_total,
                    summary.not_run,
                    summary.cases_done,
                    summary.pass_rate
                ),
                (
                    Some(expected_total),
                    Some(expected_not_run),
                    Some(expected_done),
                    expected_pass_rate
                ),
                "case {case:?}: expected total {expected_total}, not run {expected_not_run}, \
                 done {expected_done} and pass rate {expected_pass_rate:?}, got {summary:?}"
            );
        }
    }

    /// An evaluator's statistics are read off the scores its results carried, and the count of
    /// cases that met the rule's criterion is reported only for a run with a rule.
    #[test]
    fn the_evaluator_metrics_are_read_off_the_scores_the_cases_carried() {
        for (case, run, expected_average, expected_scored, expected_passed) in [
            (
                "two scored cases under a rule",
                run(RUN_STATUS_COMPLETED, 2, &[Some(0.9), Some(0.1)], Some(rule(vec![]))),
                Some(0.5),
                Some(2),
                Some(1),
            ),
            (
                "the same scores with no rule to meet",
                run(RUN_STATUS_COMPLETED, 2, &[Some(0.9), Some(0.1)], None),
                Some(0.5),
                Some(2),
                None,
            ),
            (
                "a case whose scorer errored is not a score",
                run(RUN_STATUS_COMPLETED, 2, &[Some(1.0), None], Some(rule(vec![]))),
                Some(1.0),
                Some(1),
                Some(1),
            ),
        ] {
            let metrics = evaluator_metrics(&run);
            let metric = metrics
                .first()
                .unwrap_or_else(|| panic!("case {case:?}: expected one metric, got {metrics:?}"));
            assert_eq!(
                (metric.average, metric.scored_count, metric.passed_count),
                (expected_average, expected_scored, expected_passed),
                "case {case:?}: expected average {expected_average:?}, scored \
                 {expected_scored:?} and passed {expected_passed:?}, got {metric:?}"
            );
        }
    }

    /// A run's verdict is PASSED exactly when every gate of its rule held, and the gate that did
    /// not hold is the one the reason code and the readable explanation are taken from. The rows
    /// differ along which metric a gate measures, whether it held, and whether the run has a rule
    /// to reach a verdict at all.
    #[test]
    fn the_verdict_follows_from_the_gates_the_rule_declares() {
        for (case, run, expected) in [
            (
                "a run with no rule reaches no verdict",
                run(RUN_STATUS_COMPLETED, 2, &[Some(0.9), Some(0.1)], None),
                None,
            ),
            (
                "every gate held",
                run(
                    RUN_STATUS_COMPLETED,
                    2,
                    &[Some(0.9), Some(0.9)],
                    Some(rule(vec![pass_rate_at_least(0.9), average_at_least(0.5)])),
                ),
                Some((VERDICT_PASSED, VERDICT_REASON_PASSED, String::new())),
            ),
            (
                "the pass rate fell short of its minimum",
                run(
                    RUN_STATUS_COMPLETED,
                    2,
                    &[Some(0.9), Some(0.1)],
                    Some(rule(vec![pass_rate_at_least(0.9)])),
                ),
                Some((
                    VERDICT_FAILED,
                    "PASS_RATE_BELOW_MIN",
                    "pass rate 50% (required 90%)".to_string(),
                )),
            ),
            (
                "the evaluator's average fell short of its minimum",
                run(
                    RUN_STATUS_COMPLETED,
                    2,
                    &[Some(0.9), Some(0.1)],
                    Some(rule(vec![pass_rate_at_least(0.1), average_at_least(0.8)])),
                ),
                Some((
                    VERDICT_FAILED,
                    "AVERAGE_BELOW_MIN",
                    "average score for helpfulness 0.5 (required 0.8)".to_string(),
                )),
            ),
        ] {
            let outcome = run_verdict(&run, None);
            match (outcome, expected) {
                (None, None) => {}
                (Some(outcome), Some((verdict, code, reason))) => {
                    assert_eq!(
                        (outcome.verdict.as_str(), outcome.verdict_reason_code.as_str()),
                        (verdict, code),
                        "case {case:?}: expected {verdict} ({code}), got {:?} ({:?})",
                        outcome.verdict,
                        outcome.verdict_reason_code
                    );
                    if !reason.is_empty() {
                        assert_eq!(
                            outcome.verdict_reason, reason,
                            "case {case:?}: expected the explanation {reason:?}, got {:?}",
                            outcome.verdict_reason
                        );
                    }
                    assert_eq!(
                        outcome.checks.iter().filter(|check| check.decisive).count(),
                        usize::from(verdict == VERDICT_FAILED),
                        "case {case:?}: exactly the failing verdict has a decisive check, got \
                         {:?}",
                        outcome.checks
                    );
                }
                (outcome, expected) => panic!(
                    "case {case:?}: expected {:?}, got a verdict {:?}",
                    expected.map(|(verdict, _, _)| verdict),
                    outcome.map(|outcome| outcome.verdict)
                ),
            }
        }
    }
}
