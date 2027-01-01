// SPDX-License-Identifier: CC0-1.0

//! The generation stage every inference surface of this service answers from:
//! the one place the text a served turn carries is decided.
//!
//! NO LANGUAGE MODEL RUNS IN THIS EMULATOR, and nothing here pretends otherwise.
//! The completion is the notice in [`EMULATED_COMPLETION_FLOOR`], which says in
//! so many words that no model ran, extended with the further clauses the
//! caller's generation budget still admits. It is never text synthesised to look
//! like inference: not the request's own words answered back as the model's, not
//! a value inferred from the prompt, not output derived from a digest or a word
//! list. A client reading a completion can therefore always tell that no
//! inference happened.
//!
//! What a turn may state BESIDE that notice is what it was HANDED and what it can
//! say about the call it served: the result a tool returned
//! ([`super::tool_use_turn::tool_result_clauses`]), the text an attached document
//! holds ([`super::attached_content::document_clauses`]), which model was invoked
//! and how large the request was. None of those is inference and none is dressed
//! up as it — each is reported after the notice, and each is a fact of the
//! request that was actually served — but an exchange whose material the turn
//! never mentions is an exchange a client cannot tell apart from one that was
//! ignored, which is why a turn reports it.
//!
//! `Converse`, `ConverseStream`, `InvokeModel` and `InvokeModelWithResponseStream`
//! all answer from [`emulated_completion`], so the four serve identical text for
//! identical input and the streaming pair frame exactly what their unary siblings
//! return. Everything AROUND the text — the turn semantics, the token accounting,
//! the stop reason, the latency and the invocation log — is real and computed
//! from the request that was actually served.

use super::{count_text_tokens, halt_at_stop_sequence, truncate_to_tokens};

/// The shortest completion this emulator answers an inference call with.
///
/// A generation cap is a CEILING on the response, not a target, so a completion
/// is composed to FIT the budget the caller allowed: this sentence is the part
/// that is always said, and [`emulated_completion`] appends the further clauses
/// that still fit.
pub const EMULATED_COMPLETION_FLOOR: &str = "No language model runs in this emulator.";

/// One synthesized completion: the text served, and whether the generation cap
/// cut it off before it was finished.
#[derive(Debug, Clone)]
pub struct EmulatedCompletion {
    /// The assistant text. Never text synthesised to look like inference; the
    /// material a turn REPORTS is reported as such, after the notice that no model
    /// ran.
    pub text: String,
    /// `true` when the generation cap, rather than the completion itself, is what
    /// ended generation: there was more of the completion left to say and the
    /// whole budget the caller allowed had been used saying what came before it.
    pub truncated: bool,
    /// The configured stop sequence that completed inside this text, when one of
    /// the request's did: generation ended ON that sequence rather than because
    /// the completion had nothing left to say or because the cap cut it off. It
    /// is what a turn reports as the CAUSE of its stop
    /// ([`super::stop_reason::TurnStop`]), and the sequence a model family whose
    /// response fields name the generated one reports there.
    pub halted_on: Option<String>,
}

/// The completion a synchronous inference call answers with, composed to fit
/// `max_output_tokens` and halted at the first stop sequence it carries.
///
/// No language model runs in this emulator, so the text says so, and carries
/// only facts about the request that was actually served: how many messages it
/// held and how many tokens of input they were. It is never the request's own
/// text echoed back as if generated.
///
/// The caller's cap is the maximum number of tokens to ALLOW in the generated
/// response, so the clauses are appended in order while the next one still fits,
/// and a completion that has nothing left to say has finished (`truncated` is
/// `false`) however much room is left over.
///
/// Generation ran into the ceiling — which is what a length stop reason reports —
/// exactly when there was more of the completion left to say and the ceiling is what
/// stopped it being said. Generation is token by token, so such a completion ends AT
/// the ceiling: the text runs on into the clause the budget cannot carry whole and is
/// cut at the last token the budget allows ([`truncate_to_tokens`]), which is a turn
/// that spent its budget in full with more left to say and is reported as cut off
/// (`truncated` is `true`). Only a completion that had nothing left to say has
/// finished (`truncated` is `false`), however much room the budget still held. A
/// budget too small even for [`EMULATED_COMPLETION_FLOOR`] cuts that sentence itself
/// where the ceiling falls, and is reported as truncation like any other.
///
/// `stop_sequences` are the sequences the request configured, applied by
/// [`halt_at_stop_sequence`]: generation ends where the first of them completes,
/// so a halted completion is NOT one the ceiling cut off however little of the
/// budget it used — it is reported in
/// [`EmulatedCompletion::halted_on`], which is the CAUSE a served turn names as
/// its stop reason — in the vocabulary of the model family serving it
/// ([`super::stop_reason`]).
pub fn emulated_completion(
    model_id: &str,
    messages: u32,
    input_tokens: u32,
    max_output_tokens: u32,
    stop_sequences: &[String],
) -> EmulatedCompletion {
    emulated_completion_with(
        model_id,
        messages,
        input_tokens,
        max_output_tokens,
        stop_sequences,
        &[],
    )
}

/// The same completion with further clauses the CALLER computed appended, each admitted
/// only while the generation budget still has room for it.
///
/// The clauses a caller adds are facts about the request that was served which the turn
/// has to state for the exchange to mean anything — the result a `toolResult` handed back
/// ([`super::tool_use_turn::tool_result_clauses`]), which is the whole point of a tool-use
/// round trip. They are appended AFTER the notice that no model ran, so a completion can
/// never be read as inference, and they are subject to the same budget rule as the clauses
/// above: a clause the ceiling the caller allowed cannot carry whole is cut where that
/// ceiling falls, and the turn reports the ceiling as what ended it.
pub fn emulated_completion_with(
    model_id: &str,
    messages: u32,
    input_tokens: u32,
    max_output_tokens: u32,
    stop_sequences: &[String],
    closing: &[String],
) -> EmulatedCompletion {
    composed(
        model_id,
        messages,
        input_tokens,
        max_output_tokens,
        stop_sequences,
        &[],
        closing,
    )
}

/// The same completion STATING what the caller computed, before the facts of the request it
/// was served for.
///
/// For a surface whose caller asked for a value rather than for an account of the request:
/// a managed agent loop answering the instruction a conversation carries
/// (`…bedrockagentcore…::state::computed_answer_clauses`). The clauses are what that caller
/// computed — not inference, and not the request's own text echoed back — so they are
/// stated first among the clauses and get the generation budget ahead of the model id and
/// the message counts, which are facts about the call rather than the answer to it. The
/// notice that no model ran still OPENS the completion, so it can never be read as
/// inference, and every clause is admitted under the same budget rule as the ones above.
pub fn emulated_completion_stating(
    model_id: &str,
    messages: u32,
    input_tokens: u32,
    max_output_tokens: u32,
    stop_sequences: &[String],
    stated: &[String],
) -> EmulatedCompletion {
    composed(
        model_id,
        messages,
        input_tokens,
        max_output_tokens,
        stop_sequences,
        stated,
        &[],
    )
}

/// The completion a turn serves when it REPORTS material the request handed it, instead of
/// saying what it can about the call.
///
/// `reported` is that material, quoted verbatim and already bounded by the caller that
/// collected it (`super::attached_content::document_clauses` quotes at most a fixed number
/// of characters of at most a fixed number of attachments). Two things follow from its
/// being quoted rather than generated:
///
/// * it is the WHOLE of what the turn says after the notice that no model ran. The clauses
///   about the call — which model was invoked, how many messages and input tokens the
///   request carried — are what a turn says when it has nothing else to say; a turn that
///   reports the material it was handed says that instead;
/// * the generation ceiling does not cut it. `maxTokens` is "the maximum number of tokens
///   to allow in the generated response"
///   (`smithy_query(query="doc",shape="InferenceConfiguration",member="maxTokens")`), and
///   material quoted out of the request is not generated, so a turn that reported it
///   ended because it had reported it — not at a ceiling, which cut nothing. A ceiling too
///   small even for the notice itself still cuts that sentence, exactly as it does for
///   every other completion: there is no room for a turn at all under one.
///
/// A turn reporting NOTHING composes exactly as [`emulated_completion_with`] does, so this
/// is the one entry point a surface that may report material calls either way.
pub fn emulated_completion_reporting(
    model_id: &str,
    messages: u32,
    input_tokens: u32,
    max_output_tokens: u32,
    stop_sequences: &[String],
    reported: &[String],
    closing: &[String],
) -> EmulatedCompletion {
    if reported.is_empty() {
        return composed(
            model_id,
            messages,
            input_tokens,
            max_output_tokens,
            stop_sequences,
            &[],
            closing,
        );
    }
    if count_text_tokens(EMULATED_COMPLETION_FLOOR) > max_output_tokens {
        return halted(
            truncate_to_tokens(EMULATED_COMPLETION_FLOOR, max_output_tokens),
            true,
            stop_sequences,
        );
    }
    let mut text = EMULATED_COMPLETION_FLOOR.to_string();
    for clause in reported.iter().chain(closing.iter()) {
        text.push_str(clause);
    }
    halted(text, false, stop_sequences)
}

/// One composed completion, with the stop sequences the request configured applied to it:
/// generation ends where the first of them completes, and such a turn ended ON that
/// sequence rather than at the ceiling however much of the budget it used.
fn halted(text: String, truncated: bool, stop_sequences: &[String]) -> EmulatedCompletion {
    match halt_at_stop_sequence(&text, stop_sequences) {
        Some(halt) => EmulatedCompletion {
            text: halt.text,
            truncated: false,
            halted_on: Some(halt.sequence),
        },
        None => EmulatedCompletion {
            text,
            truncated,
            halted_on: None,
        },
    }
}

/// The one composition behind the two entry points above: the notice, the clauses `stated`
/// ahead of the facts of the request, those facts, and the clauses `closing` after them —
/// each admitted only while the budget still has room for the WHOLE of it, the completion
/// running on into the first clause the budget cannot carry and ending where it runs out,
/// and reported as cut off by the ceiling wherever a clause was still left to say.
fn composed(
    model_id: &str,
    messages: u32,
    input_tokens: u32,
    max_output_tokens: u32,
    stop_sequences: &[String],
    stated: &[String],
    closing: &[String],
) -> EmulatedCompletion {
    if count_text_tokens(EMULATED_COMPLETION_FLOOR) > max_output_tokens {
        return halted(
            truncate_to_tokens(EMULATED_COMPLETION_FLOOR, max_output_tokens),
            true,
            stop_sequences,
        );
    }
    let mut text = EMULATED_COMPLETION_FLOOR.to_string();
    for clause in stated
        .iter()
        .chain(
            [
                format!(" {model_id} generated no text for this request."),
                format!(
                    " The request carried {messages} message(s) and {input_tokens} input \
                     token(s)."
                ),
            ]
            .iter(),
        )
        .chain(closing.iter())
    {
        let extended = format!("{text}{clause}");
        if count_text_tokens(&extended) > max_output_tokens {
            // There is more of the completion to say and the budget cannot carry it:
            // the CEILING is what ends generation here, so the text runs on into the
            // clause and stops at the last token the budget allows, leaving a turn that
            // spent the whole of it with more left to say. Generation is token by
            // token, so the cut falls where the budget runs out rather than at the end
            // of the last clause that happened to fit whole: a turn stopping short of
            // the ceiling with something still to say would report a ceiling that ended
            // nothing.
            return halted(
                truncate_to_tokens(&extended, max_output_tokens),
                true,
                stop_sequences,
            );
        }
        text = extended;
    }
    // Every clause was said: the completion stopped because it was finished.
    halted(text, false, stop_sequences)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A model id and a request shape to compose a completion for, which fixes the
    /// whole completion every cap below is swept against.
    const MODEL_ID: &str = "amazon.nova-lite-v1:0";

    /// RULE: a cap the completion does not fit inside cuts it where the cap falls and
    /// reports the cap as what ended generation; only a cap the whole completion fits
    /// inside finishes, and what is served under any cap is a prefix of the whole
    /// completion.
    ///
    /// The cases sweep the cap over every value from none at all to past the whole
    /// completion, which is the interval the rule is stated over — the wire's own
    /// `@range(min: 1)` cannot express the lowest of them.
    #[test]
    fn a_cap_shorter_than_the_completion_cuts_it_and_reports_the_cap() {
        let whole = emulated_completion(MODEL_ID, 1, 7, u32::MAX, &[]);
        let whole_tokens = count_text_tokens(&whole.text);
        assert!(
            !whole.truncated && whole_tokens > count_text_tokens(EMULATED_COMPLETION_FLOOR),
            "case \"no cap\": expected a finished completion longer than the sentence it \
             opens with, got {whole:?}"
        );

        for cap in 0..=whole_tokens + 2 {
            let served = emulated_completion(MODEL_ID, 1, 7, cap, &[]);
            let served_tokens = count_text_tokens(&served.text);
            let cut = cap < whole_tokens;
            assert_eq!(
                served.truncated, cut,
                "case \"a cap of {cap} of {whole_tokens}\": expected truncated={cut}, got \
                 {served:?}"
            );
            assert!(
                served_tokens <= cap,
                "case \"a cap of {cap} of {whole_tokens}\": the cap is a ceiling, got \
                 {served_tokens} token(s) in {:?}",
                served.text
            );
            assert!(
                whole.text.starts_with(&served.text),
                "case \"a cap of {cap} of {whole_tokens}\": expected a prefix of the whole \
                 completion, got {:?}",
                served.text
            );
            match cut {
                // The budget was spent, less at most the one trailing space the cut is
                // trimmed of.
                true => assert!(
                    served_tokens + 1 >= cap,
                    "case \"a cap of {cap} of {whole_tokens}\": a cut completion spends the \
                     budget, got {served_tokens} token(s) in {:?}",
                    served.text
                ),
                false => assert_eq!(
                    served.text, whole.text,
                    "case \"a cap of {cap} of {whole_tokens}\": a completion the cap did not \
                     bite is the whole of it, got {:?}",
                    served.text
                ),
            }
        }
    }

    /// RULE: a turn that REPORTS material it was handed reports the whole of it after the
    /// notice that no model ran, says nothing about the call beside it, and has not been cut
    /// off by the ceiling — a ceiling bounds what a turn generates, and quoted material is
    /// not generated. A turn that reports nothing composes as it always did.
    #[test]
    fn reported_material_is_the_whole_turn_and_the_ceiling_cuts_none_of_it() {
        let material = vec![
            " Shelf 1 holds 3 boxes. Batch label: BL-131C0F8A6D9E-A".to_string(),
            " Shelf 2 holds 9 crates.".to_string(),
        ];
        let whole: String = material.concat();
        // The caps swept run from one that cannot carry even the material's first clause to
        // one with room to spare, which is the interval the rule is stated over: none of
        // them cuts the material or ends the turn at the ceiling.
        let floor = count_text_tokens(EMULATED_COMPLETION_FLOOR);
        for cap in [floor, floor + 1, floor + 12, count_text_tokens(&whole) + floor, u32::MAX] {
            let served = emulated_completion_reporting(MODEL_ID, 1, 7, cap, &[], &material, &[]);
            assert_eq!(
                (served.text.as_str(), served.truncated, served.halted_on.as_deref()),
                (
                    format!("{EMULATED_COMPLETION_FLOOR}{whole}").as_str(),
                    false,
                    None
                ),
                "case \"material under a cap of {cap}\": expected the whole material and a \
                 finished turn, got {served:?}"
            );
        }
        // A ceiling too small even for the notice itself leaves no room for a turn at all,
        // and cuts that sentence exactly as it does for every other completion.
        let served = emulated_completion_reporting(MODEL_ID, 1, 7, 2, &[], &material, &[]);
        assert!(
            served.truncated && EMULATED_COMPLETION_FLOOR.starts_with(&served.text),
            "case \"a cap below the notice\": expected the notice itself cut, got {served:?}"
        );
        // Reporting nothing is the composition every other turn of this service serves.
        let reported_nothing = emulated_completion_reporting(MODEL_ID, 1, 7, u32::MAX, &[], &[], &[]);
        let plain = emulated_completion(MODEL_ID, 1, 7, u32::MAX, &[]);
        assert_eq!(
            reported_nothing.text, plain.text,
            "case \"a turn reporting nothing\": expected the plain completion, got {:?}",
            reported_nothing.text
        );
    }

    /// RULE: a stop sequence ends generation ON that sequence, whatever the cap did —
    /// such a turn is not one the cap cut off, so it carries the sequence rather than
    /// the cap as its cause.
    ///
    /// The caps swept are the ones the sequence is reached under: a cap that ends the
    /// text before the sequence is said cut the turn off and nothing halted it.
    #[test]
    fn a_halt_is_the_cause_whatever_the_cap_allowed() {
        let sequences = vec!["emulator".to_string()];
        let floor = count_text_tokens(EMULATED_COMPLETION_FLOOR);
        for cap in [floor, floor + 1, floor + 12, u32::MAX] {
            let served = emulated_completion(MODEL_ID, 1, 7, cap, &sequences);
            assert_eq!(
                (served.truncated, served.halted_on.as_deref()),
                (false, Some("emulator")),
                "case \"a halt under a cap of {cap}\": a halted turn ended on the sequence \
                 rather than at the cap, got {served:?}"
            );
        }
    }
}
