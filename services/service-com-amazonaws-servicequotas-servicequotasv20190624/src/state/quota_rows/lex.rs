// SPDX-License-Identifier: CC0-1.0

//! Amazon Lex's published default-quota catalog.

use super::*;

/// The sentence this service publishes for a plane counted on ONE PART of a bot definition
/// that a caller may HOLD, with what the plane counts and the part it is counted on named in
/// it.
///
/// SOURCE: the recorded default-quota listing of this service code, which words the custom
/// slot type values and the sample-utterance characters of a bot definition as exactly this
/// sentence around that plane's own counted phrase and its own scope — a plane of the account
/// in the current Region, counted per part of the bot. The rows this service publishes with
/// the CREATE voice instead take [`per_bot_part_created_description`], and a row whose own
/// sentence is in neither voice among the data available here carries this one around the
/// plane and the scope its own name states, marked where it is built (see the module header).
fn per_bot_part_description(counted: &str, scope: &str) -> String {
    format!(
        "The maximum number of {counted} that you can have per {scope} in this account in the \
         current Region."
    )
}

/// The same sentence for a plane this service words by what a caller may CREATE.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes the SLOT,
/// SAMPLE-UTTERANCE and VERSION planes in exactly this voice. Which of the two voices a plane
/// is published in is a fact of the code rather than of the class, so each row names the one
/// its own listing states: `create` bounds what may be added, `have` what may stand.
fn per_bot_part_created_description(counted: &str, scope: &str) -> String {
    format!(
        "The maximum number of {counted} that you can create per {scope} in this account in \
         the current Region."
    )
}

/// Amazon Lex's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `lex` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code lex` reports), and the
/// recorded default-quota listing of that code for which `QuotaCode` publishes which quota,
/// the name AWS words it with — which names the API version the quota belongs to, as that
/// listing states it — its limit, its `Unit` (`None` for every row of this catalog), its
/// adjustability and the sentence published under it.
///
/// The rows this catalog publishes are the ones that evidence binds to a code: the CUSTOM
/// SLOT TYPE values and synonyms one bot locale may carry (`L-824BBA1D`), the values and
/// synonyms of ONE custom slot type (`L-52297D95`), the CUSTOM SLOT TYPES one bot locale may
/// carry (`L-3D56827F`), the SLOTS one bot locale may carry (`L-9030FC28`), the CHARACTERS
/// one sample utterance may carry (`L-4F321B43`), the CHARACTERS one custom slot type VALUE
/// may carry (`L-9E828085`) and the VERSIONS one bot may have
/// (`L-BCD96794`), the SLOTS one intent may carry (`L-311093B9`), the sample-utterance
/// CHARACTERS one bot locale may carry in total (`L-606F3490`) and the CHANNEL ASSOCIATIONS
/// one bot alias may carry (`L-DA28F59B`) — the hard limits of a bot definition, which AWS
/// publishes as not adjustable — beside the SAMPLE UTTERANCES one intent (`L-ED50DA7C`) and
/// one slot (`L-77D6C60C`) may carry and the BOTS the account may hold (`L-36FA8BD2`), which
/// AWS publishes as adjustable. The rest of this service's published catalog names no code
/// this catalog can cite for the quota it publishes, so it is left to the default-quota-set
/// gap rather than published under a code this catalog would be guessing at.
pub(in crate::state) fn lex_quotas() -> Vec<QuotaRow> {
    vec![
        quota(
            "Custom slot type values and synonyms per bot locale (V2)",
            50_000.0,
        )
        .code("L-824BBA1D")
        .fixed()
        .describe(&per_bot_part_description(
            "custom slot type values and synonyms",
            "locale per bot",
        )),
        quota("Slots per bot locale (V2)", 2000.0)
            .code("L-9030FC28")
            .fixed()
            .describe(&per_bot_part_created_description("slots", "locale per bot")),
        // The BOTS of the account: its sentence words the plane by what the account may
        // CREATE rather than by what one part of a bot may hold, and names no part at all.
        quota("Bots per account (V2)", 100.0)
            .code("L-36FA8BD2")
            .describe("The maximum number of bots that you can create in this account in the current Region."),
        quota("Characters per sample utterance (V2)", 500.0)
            .code("L-4F321B43")
            .fixed()
            .describe(&per_bot_part_description(
                "characters",
                "intent or slot sample utterance",
            )),
        // The SAMPLE UTTERANCES one intent may carry, the one plane of a bot definition AWS
        // publishes as ADJUSTABLE: an increase can be asked for it where the other parts of
        // the definition are hard limits.
        quota("Sample utterances per intent (V2)", 1500.0)
            .code("L-ED50DA7C")
            .describe(&per_bot_part_created_description(
                "sample utterances",
                "intent",
            )),
        quota("Versions per bot (V2)", 100.0)
            .code("L-BCD96794")
            .fixed()
            .describe(&per_bot_part_created_description("versions", "bot")),
        // The values and synonyms of ONE custom slot type and the custom slot TYPES one bot
        // locale may carry, at the limits the recorded listing states for their codes: hard
        // limits of a bot definition, like the planes above. Neither row's own sentence is
        // among the data available here, so each carries the voice its own plane's sourced
        // sibling is published in — the HOLD voice of the custom-slot-type values beside it,
        // and the CREATE voice of the slots of a locale per bot — around the plane and the
        // scope its own name states, and is replaced the moment its own sentence can be
        // sourced (see the module header).
        quota("Values and synonyms per custom slot type (V2)", 10_000.0)
            .code("L-52297D95")
            .fixed()
            .describe(&per_bot_part_description(
                "values and synonyms",
                "custom slot type",
            )),
        quota("Custom slot types per bot locale (V2)", 100.0)
            .code("L-3D56827F")
            .fixed()
            .describe(&per_bot_part_created_description(
                "custom slot types",
                "locale per bot",
            )),
        // The SLOTS one intent may carry: a hard limit of the definition whose own sentence
        // the recorded listing states under its code, in this service's CREATE voice around
        // the intent the slots belong to.
        quota("Slots per intent (V2)", 100.0)
            .code("L-311093B9")
            .fixed()
            .describe(&per_bot_part_created_description("slots", "intent")),
        // The sample utterances of one SLOT, which AWS publishes as adjustable like the
        // utterances of an intent beside it; the total sample-utterance CHARACTERS of one bot
        // locale; and the CHANNEL ASSOCIATIONS of one bot alias, both hard limits. None of
        // these three sentences is among the data available here, so each carries the voice its
        // own plane's sourced sibling is published in — the CREATE voice of the utterances of
        // an intent and of the slots of a locale per bot, and the HOLD voice of the characters
        // of a sample utterance — around the plane and the scope its own name states, and is
        // replaced the moment its own sentence can be sourced (see the module header).
        quota("Sample utterances per slot (V2)", 10.0)
            .code("L-77D6C60C")
            .describe(&per_bot_part_created_description(
                "sample utterances",
                "slot",
            )),
        // The total sample-utterance CHARACTERS of one bot locale, with the sentence the
        // recorded listing states under its code: a voice of its own, which states what the
        // characters may be USED for and names every part of the definition the budget spans
        // rather than counting the characters of one part.
        quota(
            "Total characters in sample utterances per bot locale (V2)",
            200_000.0,
        )
        .code("L-606F3490")
        .fixed()
        .describe(
            "The maximum number of characters that you can use per locale per bot for all \
             intent and slot sample utterances in this account in the current Region.",
        ),
        quota("Bot channel associations per bot alias (V2)", 10.0)
            .code("L-DA28F59B")
            .fixed()
            .describe(&per_bot_part_created_description(
                "bot channel associations",
                "bot alias",
            )),
        // The CHARACTERS one custom slot type VALUE may carry, at the limit and the
        // adjustability the recorded listing states for its code: a hard limit of the bot
        // definition, like the characters of a sample utterance above. Its own sentence is not
        // among the data available here, so it carries the HOLD voice its own plane's sourced
        // sibling — the characters of a sample utterance — is published in, around the part its
        // own name states (see the module header).
        quota("Characters per custom slot type value (V2)", 500.0)
            .code("L-9E828085")
            .fixed()
            .describe(&per_bot_part_description(
                "characters",
                "custom slot type value",
            )),
    ]
}
