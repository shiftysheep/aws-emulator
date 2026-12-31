// SPDX-License-Identifier: CC0-1.0

//! The LEADERBOARD CANDIDATE slice of this service's state: the [`LeaderboardCandidate`]
//! record `AddCandidate` writes, `GetCandidate` replays and `DeleteCandidate` releases, with
//! the identity SageMaker derives for it, its bound and its refusal wording.
//!
//! One submodule beside [`crate::state::leaderboard`] rather than more lines in it, because
//! a candidate is its own resource with its own key, quota and lookups: a reader looking for
//! how a candidate is stored finds all of it here, and the parent module carries a single map
//! field for it.
//!
//! Keyed by the leaderboard it belongs to and its own id. "The candidate configuration
//! (`CandidateConfig`) identifies the candidate. SageMaker derives the `CandidateId` from the
//! configuration, so the same configuration always produces the same `CandidateId` on a
//! leaderboard" (`AddCandidate`), so the id is a function of the configuration
//! ([`candidate_id_of_config`]) and the pair (leaderboard, id) is what every operation of the
//! family addresses — `GetCandidate` and `DeleteCandidate` both take exactly that pair.
//!
//! A candidate is returned READY: nothing about it is owed by the clock, because neither the
//! create nor the read models a status at all.

use super::*;

use crate::ops::types::{
    LeaderboardCandidateConfig, LeaderboardCandidateEvaluationResult, LeaderboardEvaluationResult,
};

/// How many candidates one leaderboard holds at most, past which `AddCandidate` answers the
/// `ResourceLimitExceeded` it models.
///
/// AWS publishes no limit for this resource, so the bound is this service's own — the one
/// every other store of this crate is bounded by ([`MODEL_QUOTA`]) — and it exists so a
/// caller varying `CandidateConfig` cannot grow one leaderboard without end.
pub const LEADERBOARD_CANDIDATE_QUOTA: usize = 1_000;

/// The entity label the candidate's own sentences name it by — the resource TYPE name, one
/// word, as this service spells a kind there: `Candidate not found: <id>`.
pub const LEADERBOARD_CANDIDATE_ENTITY: &str = "Candidate";

/// Why a reader could not resolve a candidate of a leaderboard that DOES exist: the family's
/// `<Entity> not found: <identifier>` template ([`leaderboard_not_found`]) over the
/// `CandidateId` the request carried.
///
/// A candidate is addressed by the leaderboard and the id, and the leaderboard half is
/// resolved first with its own sentence, so this one names the half that did not resolve.
pub fn leaderboard_candidate_not_found(candidate_id: &str) -> String {
    format!("{LEADERBOARD_CANDIDATE_ENTITY} not found: {candidate_id}")
}

/// Why a delete of a leaderboard that still holds candidates is refused: "You can't delete a
/// leaderboard that has candidates. Delete its candidates first with `DeleteCandidate`"
/// (`DeleteLeaderboard`), as the service words that refusal — the fact, the remedy, then the
/// ARN of the leaderboard the request named.
pub fn leaderboard_has_candidates(leaderboard_arn: &str) -> String {
    format!(
        "{LEADERBOARD_ENTITY} has candidates and cannot be deleted; delete its candidates \
         first: {leaderboard_arn}"
    )
}

/// Why an `AddCandidate` presenting a `ClientToken` already spent on a candidate of ANOTHER
/// configuration is refused: an idempotency token identifies one CALL, so a retry that asks
/// for a different candidate is not the original call and gets the operation's modelled
/// `ConflictException` rather than the id of a candidate it did not ask for. The sentence is
/// this family's idempotency-reuse template ([`leaderboard_client_token_reused`]).
pub fn leaderboard_candidate_client_token_reused(candidate_id: &str) -> String {
    format!(
        "Specified idempotent client token in Candidate with Id:{candidate_id} was used with \
         different request parameters within the idempotency window."
    )
}

/// Why an `AddCandidate` that would take a leaderboard past [`LEADERBOARD_CANDIDATE_QUOTA`]
/// is refused, on this service's account-level limit template.
pub fn leaderboard_candidates_quota_exceeded(held: usize) -> String {
    format!(
        "The leaderboard-level service limit for candidates is {LEADERBOARD_CANDIDATE_QUOTA}, \
         with current utilization of {held} and a request delta of 1."
    )
}

/// How many evaluation results ONE candidate accumulates at most, past which `AddCandidate`
/// answers the `ResourceLimitExceeded` it models.
///
/// A candidate keeps every result ever added to it, and a caller may add results to one
/// candidate as often as it likes, so this is what stops one candidate growing without end.
/// AWS publishes no limit for it, so the bound is this service's own — the same one its
/// resource stores take ([`LEADERBOARD_CANDIDATE_QUOTA`]) — and it is well above the 100 a
/// single request may carry (`LeaderboardEvaluationResultList`'s modelled maximum).
pub const LEADERBOARD_EVALUATION_RESULT_QUOTA: usize = 1_000;

/// How many `ClientToken`s one candidate remembers as spent, newest last, past which the
/// oldest are dropped.
///
/// A caller may add results to one candidate as often as it likes and each such call may
/// present a token of its own, so the history is capped — the same way the model-package
/// record caps the tokens of the updates applied to it
/// ([`MODEL_PACKAGE_UPDATE_TOKEN_HISTORY`]) — and a token older than the cap is simply one
/// the idempotency window no longer covers.
pub const LEADERBOARD_CANDIDATE_CLIENT_TOKEN_HISTORY: usize = 64;

/// Why an `AddCandidate` that would take one candidate past
/// [`LEADERBOARD_EVALUATION_RESULT_QUOTA`] is refused, on the same limit template.
pub fn leaderboard_evaluation_results_quota_exceeded(candidate_id: &str, held: usize) -> String {
    format!(
        "The candidate-level service limit for evaluation results is \
         {LEADERBOARD_EVALUATION_RESULT_QUOTA}, with current utilization of {held} for \
         candidate {candidate_id}."
    )
}

/// The `CandidateId` SageMaker derives for the candidate `config` identifies.
///
/// "SageMaker derives the `CandidateId` from the configuration, so the same configuration
/// always produces the same `CandidateId` on a leaderboard. The display name and labels
/// aren't part of the identity" (`AddCandidate`): the id is therefore a function of the
/// configuration's own members and of nothing else — not of the call, not of the clock — so
/// a caller that adds the same configuration twice addresses the one candidate both times.
///
/// The members are rendered in a FIXED order and the dimension list as a map ordered by key,
/// so two configurations that differ only in the order their dimensions arrived in are the
/// same configuration and derive the same id; the rendering is then digested and read as the
/// 32 hex digits an opaque SageMaker id carries ([`mint_opaque_resource_id`]), which is
/// inside `LeaderboardCandidateId`'s modelled length of 1..64 and matches its
/// `^[a-zA-Z0-9][a-zA-Z0-9\-]{0,63}$` form.
pub fn candidate_id_of_config(config: &LeaderboardCandidateConfig) -> String {
    let model = config.customer_model_config.as_ref();
    let dimensions: ::std::collections::BTreeMap<&str, &str> = model
        .and_then(|model| model.dimensions.as_ref())
        .map(|dimensions| {
            dimensions
                .iter()
                .map(|dimension| (dimension.key.as_str(), dimension.value.as_str()))
                .collect()
        })
        .unwrap_or_default();
    let identity = ::serde_json::json!({
        "CustomerModelConfig": model.map(|model| ::serde_json::json!({
            "ModelRef": model.model_ref,
            "DatasetArn": model.dataset_arn,
            "EvalCriteriaArn": model.eval_criteria_arn,
            "PromptTemplateArn": model.prompt_template_arn,
            "Dimensions": dimensions,
        })),
    })
    .to_string();
    let mut digest = <::sha2::Sha256 as ::sha2::Digest>::new();
    ::sha2::Digest::update(&mut digest, identity.as_bytes());
    let hashed = ::sha2::Digest::finalize(digest);
    ::hex::encode(&hashed[..16])
}

/// A candidate of one leaderboard, as `GetCandidate` replays it.
///
/// `evaluation_results` accumulates: "adds the evaluation metrics in the request to the
/// candidate's existing metrics" (`AddCandidate`), so what the record holds is every result
/// that was ever added to the candidate, in the order it arrived, and `GetCandidate` reports
/// "all of the evaluation metrics that were added to the candidate".
///
/// `labels` is the label map the candidate holds, resolved to the EMPTY map for a candidate
/// created without one, so a reader reports what it holds rather than deciding again what an
/// absent member meant. `display_name` stays as the create left it: "SageMaker uses this
/// value only when it creates the candidate".
#[derive(Debug, Clone)]
pub struct LeaderboardCandidate {
    /// The ARN of the leaderboard this candidate belongs to, which is half of its key.
    pub leaderboard_arn: String,
    /// The id derived from [`Self::config`] ([`candidate_id_of_config`]).
    pub candidate_id: String,
    /// The `CandidateConfig` that IDENTIFIES this candidate.
    pub config: LeaderboardCandidateConfig,
    pub display_name: Option<String>,
    pub labels: ::std::collections::HashMap<String, String>,
    pub evaluation_results: Vec<LeaderboardEvaluationResult>,
    /// The `@idempotencyToken`s of the calls already applied to this candidate, newest last,
    /// kept so a retry of any one of them answers the id it derived instead of adding its
    /// results a second time. Capped at [`LEADERBOARD_CANDIDATE_CLIENT_TOKEN_HISTORY`].
    pub client_tokens: Vec<String>,
    pub creation_time: SystemTime,
    pub last_modified_time: SystemTime,
}

/// One result per criterion of a candidate, as a LISTING reports them: how the most recent
/// evaluation run of each criterion measured it.
///
/// `GetCandidate` reports "all of the evaluation metrics that were added to the candidate"
/// while `ListCandidates` reports, "for each evaluation criterion, the metrics from the
/// candidate's most recent evaluation run", so the two readers of one record differ in
/// exactly this projection and it is stated once here.
impl LeaderboardCandidate {
    /// Whether `token` has already been applied to this candidate, i.e. the call presenting
    /// it is a retry of one this record has seen.
    pub fn client_token_is_spent(&self, token: &str) -> bool {
        self.client_tokens.iter().any(|seen| seen == token)
    }

    /// Remember `token` as applied to this candidate, dropping the oldest entries once the
    /// history is at [`LEADERBOARD_CANDIDATE_CLIENT_TOKEN_HISTORY`] so the record stays
    /// bounded. A call that presented no token leaves the history as it was.
    pub fn remember_client_token(&mut self, token: Option<String>) {
        let Some(token) = token else {
            return;
        };
        if self.client_token_is_spent(&token) {
            return;
        }
        self.client_tokens.push(token);
        let excess = self
            .client_tokens
            .len()
            .saturating_sub(LEADERBOARD_CANDIDATE_CLIENT_TOKEN_HISTORY);
        if excess > 0 {
            self.client_tokens.drain(..excess);
        }
    }

    /// The most recent result of each criterion this candidate holds, ordered by criterion.
    ///
    /// The most recent run of a criterion is the result with the greatest `RecordedAt` — the
    /// instant the evaluation was recorded at, which is what makes one run later than another
    /// — and, where two results of a criterion share that instant, the one that arrived last.
    pub fn latest_results_by_criterion(&self) -> Vec<LeaderboardCandidateEvaluationResult> {
        let mut latest: ::std::collections::BTreeMap<&str, &LeaderboardEvaluationResult> =
            ::std::collections::BTreeMap::new();
        for result in &self.evaluation_results {
            latest
                .entry(result.criterion_name.as_str())
                .and_modify(|held| {
                    if timestamp_key(result.recorded_at) >= timestamp_key(held.recorded_at) {
                        *held = result;
                    }
                })
                .or_insert(result);
        }
        latest
            .into_values()
            .map(|result| LeaderboardCandidateEvaluationResult {
                criterion_name: Some(result.criterion_name.clone()),
                metrics: Some(result.metrics.clone()),
                source_id: result.source_id.clone(),
                recorded_at: Some(result.recorded_at),
            })
            .collect()
    }
}

/// What `metric` of `criterion` measures in `latest`, or `None` when that projection reports
/// no such metric.
///
/// The one reading of a named metric out of a candidate's reported results, so the listing
/// that ORDERS candidates by a metric and the filter that leaves out the candidates reporting
/// none read the very same value.
pub fn reported_metric(
    latest: &[LeaderboardCandidateEvaluationResult],
    criterion: &str,
    metric: &str,
) -> Option<f64> {
    latest
        .iter()
        .find(|result| result.criterion_name.as_deref() == Some(criterion))?
        .metrics
        .as_ref()?
        .get(metric)
        .copied()
}

/// The key one candidate is held under: the leaderboard's ARN and the candidate's id, the
/// pair every operation of the family addresses a candidate by.
///
/// Ordered by the leaderboard first, so one leaderboard's candidates are a contiguous range
/// of the store and a reader of them walks exactly that range.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct LeaderboardCandidateKey {
    pub leaderboard_arn: String,
    pub candidate_id: String,
}

impl ComAmazonawsSagemakerSagemakerState {
    /// The candidates `leaderboard_arn` holds, in key order.
    pub fn leaderboard_candidates(&self, leaderboard_arn: &str) -> Vec<&LeaderboardCandidate> {
        self.leaderboard_candidates
            .iter()
            .filter(|(key, _)| key.leaderboard_arn == leaderboard_arn)
            .map(|(_, candidate)| candidate)
            .collect()
    }

    /// Whether `leaderboard_arn` still holds a candidate, which is what makes a delete of it
    /// a conflict ([`leaderboard_has_candidates`]).
    pub fn leaderboard_holds_candidates(&self, leaderboard_arn: &str) -> bool {
        self.leaderboard_candidates
            .keys()
            .any(|key| key.leaderboard_arn == leaderboard_arn)
    }

    /// The candidate `candidate_id` names on `leaderboard_arn`, or `None` when that
    /// leaderboard holds none under it.
    pub fn leaderboard_candidate(
        &self,
        leaderboard_arn: &str,
        candidate_id: &str,
    ) -> Option<&LeaderboardCandidate> {
        self.leaderboard_candidates.get(&LeaderboardCandidateKey {
            leaderboard_arn: leaderboard_arn.to_string(),
            candidate_id: candidate_id.to_string(),
        })
    }

    /// The candidate a call of `AddCandidate` presenting `client_token` has already been
    /// applied to on `leaderboard_arn`, or `None` when the token is new there.
    ///
    /// A token is spent by the call that presented it whether that call CREATED the candidate
    /// or added results to one already there, so both kinds of retry resolve here.
    pub fn leaderboard_candidate_by_client_token(
        &self,
        leaderboard_arn: &str,
        client_token: &str,
    ) -> Option<&LeaderboardCandidate> {
        self.leaderboard_candidates
            .iter()
            .filter(|(key, _)| key.leaderboard_arn == leaderboard_arn)
            .map(|(_, candidate)| candidate)
            .find(|candidate| candidate.client_token_is_spent(client_token))
    }

    /// Release the candidate `candidate_id` names on `leaderboard_arn`, answering the record
    /// that was taken away — "deletes a candidate and all of its evaluation metrics from a
    /// leaderboard" (`DeleteCandidate`), which the results being a field of the record is what
    /// makes true — or `None` when that leaderboard holds none under it.
    pub fn release_leaderboard_candidate(
        &mut self,
        leaderboard_arn: &str,
        candidate_id: &str,
    ) -> Option<LeaderboardCandidate> {
        self.leaderboard_candidates.remove(&LeaderboardCandidateKey {
            leaderboard_arn: leaderboard_arn.to_string(),
            candidate_id: candidate_id.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ops::types::{LeaderboardCandidateDimension, LeaderboardCustomerModelConfig};

    /// A configuration naming `model_ref`, the fixed criteria of this suite and `dimensions`.
    fn config(model_ref: &str, dimensions: &[(&str, &str)]) -> LeaderboardCandidateConfig {
        LeaderboardCandidateConfig {
            customer_model_config: Some(LeaderboardCustomerModelConfig {
                model_ref: model_ref.to_string(),
                dataset_arn: None,
                eval_criteria_arn:
                    "arn:aws:sagemaker:us-west-2:000000000000:hub-content/hub/JsonDoc/criteria"
                        .to_string(),
                prompt_template_arn: None,
                dimensions: (!dimensions.is_empty()).then(|| {
                    dimensions
                        .iter()
                        .map(|(key, value)| LeaderboardCandidateDimension {
                            key: (*key).to_string(),
                            value: (*value).to_string(),
                        })
                        .collect()
                }),
            }),
        }
    }

    /// RULE: the id is a function of the CONFIGURATION — the same configuration always
    /// derives the same id, two configurations differing in any identifying member derive
    /// different ones, and the order the dimensions arrived in is not part of the
    /// configuration.
    #[test]
    fn the_candidate_id_is_derived_from_the_configuration_alone() {
        let base = config("model-a", &[("REGION", "us-west-2"), ("SIZE", "large")]);
        let derived = candidate_id_of_config(&base);
        // Derived again from an equal configuration, and from one whose dimensions arrived
        // in the other order: the same candidate either way.
        for (case, other) in [
            (
                "the same configuration",
                config("model-a", &[("REGION", "us-west-2"), ("SIZE", "large")]),
            ),
            (
                "the dimensions in the other order",
                config("model-a", &[("SIZE", "large"), ("REGION", "us-west-2")]),
            ),
        ] {
            assert_eq!(
                candidate_id_of_config(&other),
                derived,
                "case {case}: the same configuration must derive the same id"
            );
        }
        // Rows differ along WHICH identifying member changed: the model, a dimension's
        // value, a dimension's key, and a dimension dropped altogether.
        for (case, other) in [
            ("another model", config("model-b", &[("REGION", "us-west-2"), ("SIZE", "large")])),
            ("another dimension value", config("model-a", &[("REGION", "eu-west-1"), ("SIZE", "large")])),
            ("another dimension key", config("model-a", &[("REGION", "us-west-2"), ("SCALE", "large")])),
            ("one dimension fewer", config("model-a", &[("REGION", "us-west-2")])),
            ("no dimensions at all", config("model-a", &[])),
        ] {
            assert_ne!(
                candidate_id_of_config(&other),
                derived,
                "case {case}: a different configuration must derive a different id"
            );
        }
        // The id is one `LeaderboardCandidateId` admits: 1..64 characters of
        // `^[a-zA-Z0-9][a-zA-Z0-9\-]{0,63}$`.
        assert!(
            !derived.is_empty()
                && derived.len() <= 64
                && derived.chars().all(|character| character.is_ascii_alphanumeric()),
            "the derived id must satisfy the modelled form, got {derived:?}"
        );
    }
}
