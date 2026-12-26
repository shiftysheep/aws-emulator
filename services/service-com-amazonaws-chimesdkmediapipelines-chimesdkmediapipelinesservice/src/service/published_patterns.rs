// SPDX-License-Identifier: CC0-1.0

//! The expression a constraint clause of this service QUOTES for a member, where the
//! expression this service publishes is not the one the model declares.
//!
//! ## The rule
//!
//! A clause about a value outside its member's `@pattern` quotes the expression the SERVICE
//! publishes for that member's shape. That text is reference data about the shape rather
//! than the modelled expression re-serialized: this model is published in three forms — the
//! model's own text, anchors and all; the same text without EITHER anchor (the bare grammar
//! a value of the shape has to be made of); and the same text without the anchor that
//! CLOSES it — and which form a shape takes cannot be read off the text, because all three
//! are spelled `^…$` in the model.
//!
//! So each form is a table here, keyed by the EXPRESSION the model declares: every shape of
//! this model declaring one of those expressions is published in the one form recorded for
//! it, so a row holds for every member targeting such a shape — in any operation, in whatever
//! binding carried the value, and inside the constraint set a clause nests at a collection of
//! them.
//!
//! The DROPS themselves are the tree-wide reading of those anchors
//! ([`::service_common::validation::unanchored`] and
//! [`::service_common::validation::unanchored_at_the_close`]), so nothing about how an
//! anchor is recognised is decided here, and the CHECK is always the model's expression as
//! written: this module changes what a refusal QUOTES and never which values are refused.
//!
//! ## Where it is applied
//!
//! Through [`super::EmulatedService`]'s one `override_refusal`, which is the single path
//! every boundary constraint refusal of this service is worded on, so one rendering serves
//! every member whatever binding carried its value: [`published_pattern`] is the quoting seam
//! the shared envelope asks for each `@pattern` requirement it states.

/// The expressions this service publishes WITHOUT EITHER of the anchors the model wraps them
/// in: the bare grammar a value of the shape has to be made of.
///
/// One row, the identifier shape this service's GUIDs are declared as:
///
/// * `GuidString` (`smithy_query(query="shape",shape="GuidString")`, `@length` 36..36) — the
///   shape every `@httpLabel` task and pipeline id of this service targets
///   (`DeleteMediaPipeline$MediaPipelineId`, `StopSpeakerSearchTask$SpeakerSearchTaskId`,
///   `GetSpeakerSearchTask$SpeakerSearchTaskId`,
///   `StopVoiceToneAnalysisTask$VoiceToneAnalysisTaskId`,
///   `GetVoiceToneAnalysisTask$VoiceToneAnalysisTaskId`), whose recorded refusals quote
///   `[a-fA-F0-9]{8}(?:-[a-fA-F0-9]{4}){3}-[a-fA-F0-9]{12}`.
const PUBLISHED_UNANCHORED: &[&str] = &[r"^[a-fA-F0-9]{8}(?:-[a-fA-F0-9]{4}){3}-[a-fA-F0-9]{12}$"];

/// The expressions this service publishes without the anchor that CLOSES them: the model's
/// text, its leading `^` kept and its trailing `$` dropped.
///
/// Two rows, the NAME grammar of this model and its PII-entity-type grammar:
///
/// * `^[0-9a-zA-Z._-]+$`, the text both name shapes of this model declare
///   (`smithy_query(query="shape",
///   shape="MediaInsightsPipelineConfigurationNameString,KinesisVideoStreamPoolName")` —
///   `@length` 2..64 and 1..128). The recorded refusals of BOTH members targeting them
///   (`CreateMediaInsightsPipelineConfiguration$MediaInsightsPipelineConfigurationName` and
///   `CreateMediaPipelineKinesisVideoStreamPool$PoolName`) quote `^[0-9a-zA-Z._-]+`, so the
///   two shapes are published in one form and the row is about the expression rather than
///   about either member.
/// * `^[A-Z_, ]+$`, the text the PII entity type shape declares
///   (`smithy_query(query="shape",shape="PiiEntityTypes")` — `@length` 1..300), which both
///   transcription processor configurations of this model target
///   (`AmazonTranscribeProcessorConfiguration$PiiEntityTypes` and
///   `AmazonTranscribeCallAnalyticsProcessorConfiguration$PiiEntityTypes`). The recorded
///   refusals of both quote `^[A-Z_, ]+`, terminating at the quantifier with no closing
///   anchor, whichever operation carried the element the value sat in.
const PUBLISHED_UNANCHORED_AT_THE_CLOSE: &[&str] = &[r"^[0-9a-zA-Z._-]+$", r"^[A-Z_, ]+$"];

/// The expression a clause QUOTES for the modelled expression `declared`: the bare grammar
/// for a shape this service publishes without either anchor, that text less the anchor that
/// closes it for a shape published that way, and the model's own text for every other.
#[must_use]
pub fn published_pattern(declared: &str) -> String {
    if PUBLISHED_UNANCHORED.contains(&declared) {
        return ::service_common::validation::unanchored(declared);
    }
    if PUBLISHED_UNANCHORED_AT_THE_CLOSE.contains(&declared) {
        return ::service_common::validation::unanchored_at_the_close(declared);
    }
    declared.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a clause quotes the expression the service publishes for the violated member's
    /// shape — the bare grammar for the shapes published with neither anchor, that text less
    /// its closing anchor for the name grammar, and the model's text for every other — and a
    /// drop touches no anchor the expression writes inside itself.
    ///
    /// The rows are every `@pattern` text this model declares on an input member
    /// (`smithy_query(query="digest")`), one per form.
    #[test]
    fn a_clause_quotes_the_published_expression() {
        // (case, the model's expression, what a clause quotes)
        let rows: [(&str, &str, &str); 6] = [
            (
                "a GUID identifier, published without either anchor",
                r"^[a-fA-F0-9]{8}(?:-[a-fA-F0-9]{4}){3}-[a-fA-F0-9]{12}$",
                r"[a-fA-F0-9]{8}(?:-[a-fA-F0-9]{4}){3}-[a-fA-F0-9]{12}",
            ),
            (
                "the name grammar, published without its closing anchor",
                r"^[0-9a-zA-Z._-]+$",
                r"^[0-9a-zA-Z._-]+",
            ),
            (
                "the PII entity type grammar, published without its closing anchor",
                r"^[A-Z_, ]+$",
                r"^[A-Z_, ]+",
            ),
            (
                "an ARN, published as the model declares it",
                r"^arn[\/\:\-\_\.a-zA-Z0-9]+$",
                r"^arn[\/\:\-\_\.a-zA-Z0-9]+$",
            ),
            (
                "an idempotency token, published as the model declares it",
                r"^[-_a-zA-Z0-9]*$",
                r"^[-_a-zA-Z0-9]*$",
            ),
            (
                "an expression the model anchors at neither end",
                r"\S",
                r"\S",
            ),
        ];
        for (case, declared, expected) in rows {
            let published = published_pattern(declared);
            assert_eq!(
                published, expected,
                "case {case:?}: expected {expected:?}, got {published:?}"
            );
        }
    }
}
