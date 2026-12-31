// SPDX-License-Identifier: CC0-1.0

//! The members a METADATA-ONLY read of an evaluator does not report at all.
//!
//! `GetEvaluator` takes `includedData`, and `METADATA_ONLY` "returns evaluator metadata and
//! model configuration without instructions or rating scale"
//! (`smithy_query(query="doc",shape="GetEvaluatorRequest",member="includedData")`): those two
//! members are the ones an evaluator's key WRAPS, so a projection that asks not to be served
//! them is answered WITHOUT them — a client reads an absent member, not an empty one, and a
//! caller the key does not admit is served nothing the key protects rather than a blank where
//! it stood.
//!
//! WHY this is a wire-level rewrite rather than a field the handler leaves unset:
//! `LlmAsAJudgeEvaluatorConfig` declares both members `@required`
//! (`smithy_query(query="shape",shape="LlmAsAJudgeEvaluatorConfig")`), so the generated shape
//! carries them as plain fields and the schema serializer writes both on every response — a
//! required member has no "absent" to write. The only layer that can leave a member out of
//! such a body is the one holding the bytes the serializer produced, which is this one. WHICH
//! members those are is read off the one decision about the projection this crate takes
//! ([`crate::state::evaluator_read_decrypts`] and the record's own projection), and nothing
//! here decides whether a read is a metadata-only one.
//!
//! The rewrite goes through the tree's one rewriter of a rendered success body
//! ([`service_common::success_body_members`]), so every value the renderer wrote is written
//! back byte for byte and the `content-length` it advertised is corrected to describe what is
//! left. A failure, a streamed body, a body that is not the object this read renders, and a
//! read that asked for anything else are returned exactly as the renderer wrote them.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_common::success_body_members::{with_rewritten_success_body, RawObject};

/// The operation whose answer carries this projection.
const PROJECTED_OPERATION: &str = "GetEvaluator";

/// The member `GetEvaluatorOutput` carries the evaluator's configuration in
/// (`smithy_query(query="operation",operation="GetEvaluator")`).
const EVALUATOR_CONFIG_MEMBER: &str = "evaluatorConfig";

/// The `EvaluatorConfig` member whose configuration holds key-wrapped material: the
/// LLM-as-a-judge configuration, the one variant of that union carrying the instructions and
/// the rating scale (`smithy_query(query="shape",shape="EvaluatorConfig")`).
const LLM_AS_A_JUDGE_MEMBER: &str = "llmAsAJudge";

/// The members of that configuration a `METADATA_ONLY` read does not report — the two the
/// model's own documentation names ("without instructions or rating scale") and the two the
/// evaluator's key wraps.
const WITHHELD_MEMBERS: [&str; 2] = ["instructions", "ratingScale"];

/// The query parameter `GetEvaluator` binds `includedData` to (`@httpQuery`,
/// `smithy_query(query="operation",operation="GetEvaluator")`).
const INCLUDED_DATA_PARAMETER: &str = "includedData";

/// `answered`, the response the framework rendered for `name`, with the members a
/// metadata-only read of an evaluator does not report removed from it.
///
/// Every other answer is returned untouched: another operation, a read that asked for the
/// full projection, and a body that is not the object this read renders.
#[must_use]
pub(super) fn projected(name: &str, req: &RtRequest, answered: RtResponse) -> RtResponse {
    if name != PROJECTED_OPERATION || !asks_for_metadata_only(req) {
        return answered;
    }
    with_rewritten_success_body(answered, without_withheld_members)
}

/// Whether this request asked for the projection that reports neither member: the
/// `includedData` the query carries, read through the tree's one reader of a query-bound
/// member (`service_common::bound_query_parameter`) and judged by the ONE reading of that
/// member this crate makes ([`crate::state::evaluator_read_decrypts`]), so the body a read is
/// answered with and the key question that read is gated on cannot disagree about which
/// projection it is.
fn asks_for_metadata_only(req: &RtRequest) -> bool {
    let asked = req
        .uri()
        .split_once('?')
        .and_then(|(_, query)| {
            ::service_common::bound_query_parameter(query, INCLUDED_DATA_PARAMETER)
        });
    !crate::state::evaluator_read_decrypts(asked.as_deref())
}

/// `body` with [`WITHHELD_MEMBERS`] removed from the LLM-as-a-judge configuration it
/// carries, or `None` when there is nothing of the sort in it to remove — a body that is
/// not a JSON object, one carrying another variant of the union, and one that already
/// reports neither member.
fn without_withheld_members(body: &[u8]) -> Option<Vec<u8>> {
    let mut answer: RawObject = ::serde_json::from_slice(body).ok()?;
    let mut config: RawObject =
        ::serde_json::from_str(answer.get(EVALUATOR_CONFIG_MEMBER)?.get()).ok()?;
    let mut judge: RawObject = ::serde_json::from_str(config.get(LLM_AS_A_JUDGE_MEMBER)?.get()).ok()?;
    // `any` would stop at the first member it removed, leaving the other in place: every
    // withheld member has to go, so each is removed before the answer is read.
    let removed: Vec<bool> = WITHHELD_MEMBERS
        .iter()
        .map(|member| judge.remove(*member).is_some())
        .collect();
    if !removed.iter().any(|removed| *removed) {
        return None;
    }
    // Each rewritten value is put back as its own bytes, so the members neither this nor the
    // enclosing object looked inside are the renderer's own.
    let judge = ::serde_json::to_vec(&judge).ok()?;
    let judge = ::service_common::success_body_members::raw_value(&judge)?;
    config.insert(LLM_AS_A_JUDGE_MEMBER.to_string(), judge);
    let config = ::serde_json::to_vec(&config).ok()?;
    let config = ::service_common::success_body_members::raw_value(&config)?;
    answer.insert(EVALUATOR_CONFIG_MEMBER.to_string(), config);
    ::serde_json::to_vec(&answer).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rendered answer carrying `config` as the evaluator's configuration.
    fn rendered(config: &str) -> String {
        format!(r#"{{"evaluatorId":"Judge-0123456789","evaluatorConfig":{config}}}"#)
    }

    /// RULE: a metadata-only read reports neither of the key-wrapped members at all, while
    /// every other answer keeps every byte the renderer wrote.
    ///
    /// The rows differ along what the rule generalises over: which variant of the
    /// configuration union the answer carries, whether the withheld members are in it, and a
    /// body that is no configuration at all.
    #[test]
    fn a_metadata_only_answer_carries_neither_withheld_member() {
        for (case, config, expected) in [
            (
                "the judge configuration carrying both withheld members",
                r#"{"llmAsAJudge":{"instructions":"","ratingScale":{"Numerical":[]},"modelConfig":{"bedrockModel":{"modelId":"m"}}}}"#,
                Some(vec!["modelConfig"]),
            ),
            (
                "a judge configuration already reporting neither",
                r#"{"llmAsAJudge":{"modelConfig":{"bedrockModel":{"modelId":"m"}}}}"#,
                None,
            ),
            (
                "another variant of the union",
                r#"{"codeBased":{"lambdaArn":"arn:aws:lambda:us-west-2:000000000000:function:f"}}"#,
                None,
            ),
        ] {
            let body = rendered(config);
            let rewritten = without_withheld_members(body.as_bytes());
            match expected {
                None => assert!(
                    rewritten.is_none(),
                    "case {case:?}: expected the body to be left alone, got {rewritten:?}"
                ),
                Some(kept) => {
                    let rewritten = rewritten.expect("the body is rewritten");
                    let answer: ::serde_json::Value =
                        ::serde_json::from_slice(&rewritten).expect("the rewrite is JSON");
                    let judge = &answer[EVALUATOR_CONFIG_MEMBER][LLM_AS_A_JUDGE_MEMBER];
                    for member in WITHHELD_MEMBERS {
                        assert!(
                            judge.get(member).is_none(),
                            "case {case:?}: expected {member:?} to be absent, got {judge}"
                        );
                    }
                    for member in kept {
                        assert!(
                            judge.get(member).is_some(),
                            "case {case:?}: expected {member:?} to be kept, got {judge}"
                        );
                    }
                    assert_eq!(
                        answer["evaluatorId"].as_str(),
                        Some("Judge-0123456789"),
                        "case {case:?}: every other member is the renderer's own, got {answer}"
                    );
                }
            }
        }
    }
}
