// SPDX-License-Identifier: CC0-1.0

//! The AUDIO a session's events configure: the voices the speech line answers in, the
//! format it carries audio in, and the clause a configuration outside either earns.
//!
//! The session protocol is opaque to the Smithy model — the operation binds a blob
//! carrying `chunk` union in BOTH directions
//! (`smithy_query(query="shape",shape="InvokeModelWithBidirectionalStreamInput")`) — so
//! neither the voice catalogue nor the audio format is a modelled constraint. They are the
//! speech line's own published surface, and this module holds them in one place:
//!
//! * the voice ids a spoken answer may be asked for ([`SERVED_VOICE_IDS`]), from the voice
//!   table Amazon Nova Sonic publishes for `audioOutputConfiguration.voiceId`;
//! * the one audio format a configuration may name — linear PCM at one of three sample
//!   rates ([`ACCEPTED_SAMPLE_RATES_HERTZ`]), [`ACCEPTED_SAMPLE_SIZE_BITS`] bits a sample
//!   and [`ACCEPTED_CHANNEL_COUNT`] channel — which is the format the same table publishes
//!   for both the audio a client sends and the audio it asks for.
//!
//! A configuration outside either is refused IN BAND, as one
//! `validationException` frame on the open stream: the event carrying it is part of the
//! SESSION rather than of the request that opened the stream, so by the time it arrives
//! the status is already 200 (see the module docs of [`super`]).
//!
//! Only the members an event NAMES are held to the format: a configuration that leaves a
//! member out has not named a format outside the served one, and the service's own
//! default stands in for it.

use serde_json::Value;

use super::Clause;

/// The sample rates, in hertz, an audio configuration may name — the accepted set the
/// refusal states, in the order it states them.
pub const ACCEPTED_SAMPLE_RATES_HERTZ: [u64; 3] = [8_000, 16_000, 24_000];

/// The bits one sample of the served audio format carries.
pub const ACCEPTED_SAMPLE_SIZE_BITS: u64 = 16;

/// The channels the served audio format carries: one, so the audio is monophonic.
pub const ACCEPTED_CHANNEL_COUNT: u64 = 1;

/// The voice ids this plane's speech line answers in, as
/// `audioOutputConfiguration.voiceId` spells them.
///
/// The ids Amazon Nova Sonic publishes for that member: the English voices the line opened
/// with, and the voices of each language it went on to speak.
pub const SERVED_VOICE_IDS: [&str; 11] = [
    // English
    "matthew", "tiffany", "amy", // French
    "ambre", "florian", // Italian
    "beatrice", "lorenzo", // German
    "greta", "lennart", // Spanish
    "lupe", "carlos",
];

/// Whether `voice_id` names a voice this plane answers in.
///
/// Compared as spelled: the catalogue publishes each id in one spelling, so an id spelled
/// another way names no voice.
#[must_use]
pub fn is_served_voice(voice_id: &str) -> bool {
    SERVED_VOICE_IDS.contains(&voice_id)
}

/// What is wrong with the audio configuration `configuration` — the format it names, or
/// the voice it asks for — or `None` when every member it names is one this plane serves.
///
/// `None` for an event that carries no configuration at all: nothing was asked for.
#[must_use]
pub fn fault(configuration: Option<&Value>) -> Option<Clause> {
    let configuration = configuration?;
    if !names_served_format(configuration) {
        return Some(Clause::InvalidAudioFormat(format_descriptor(configuration)));
    }
    let voice = rendered(configuration.get("voiceId")?);
    (!is_served_voice(&voice)).then_some(Clause::InvalidVoiceId(voice))
}

/// Whether every format member `configuration` NAMES is the served audio format's.
fn names_served_format(configuration: &Value) -> bool {
    named_as(configuration, "sampleRateHertz", &ACCEPTED_SAMPLE_RATES_HERTZ)
        && named_as(configuration, "sampleSizeBits", &[ACCEPTED_SAMPLE_SIZE_BITS])
        && named_as(configuration, "channelCount", &[ACCEPTED_CHANNEL_COUNT])
}

/// Whether the member `name` of `configuration` is absent, or is one of `accepted`.
///
/// A member carrying anything other than a whole number of the accepted set — a fraction,
/// a negative count, text — names a format this plane does not serve, exactly as a number
/// outside the set does.
fn named_as(configuration: &Value, name: &str, accepted: &[u64]) -> bool {
    match configuration.get(name) {
        None => true,
        Some(value) => value.as_u64().is_some_and(|named| accepted.contains(&named)),
    }
}

/// The audio format `configuration` names, as the refusal spells it out: the media type it
/// declared and each format member it carried, in the order the refusal states them.
fn format_descriptor(configuration: &Value) -> String {
    let member = |name: &str| {
        configuration
            .get(name)
            .map(rendered)
            .unwrap_or_default()
    };
    format!(
        "{};sample-rate={};sample-size-bits={};channel-count={};encoding={}",
        member("mediaType"),
        member("sampleRateHertz"),
        member("sampleSizeBits"),
        member("channelCount"),
        member("encoding"),
    )
}

/// One member of a configuration as the request spelled it: text as its own characters,
/// anything else as the JSON it arrived as, so a refusal states the value that was sent.
fn rendered(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), ToString::to_string)
}

/// Amazon Bedrock's fixed sentence for a configuration naming an audio format the speech
/// line does not carry: the format as the request spelled it, and the format that is
/// served.
#[must_use]
pub fn invalid_audio_format_clause(descriptor: &str) -> String {
    format!(
        "Invalid audio format: {descriptor}. Expected LPCM format with sample rate in \
         [{}], sample size bits of {ACCEPTED_SAMPLE_SIZE_BITS} and channel count of \
         {ACCEPTED_CHANNEL_COUNT}",
        accepted_sample_rates(),
    )
}

/// The accepted sample rates as the refusal lists them.
fn accepted_sample_rates() -> String {
    ACCEPTED_SAMPLE_RATES_HERTZ
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Amazon Bedrock's fixed sentence for a voice id that names no voice: the id from the
/// request, and where the ids that do name one are published.
#[must_use]
pub fn invalid_voice_id_sentence(voice_id: &str) -> String {
    format!(
        "Received invalid id: '{voice_id}'. Please check AWS documentation for valid \
         voiceIds."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A configuration naming nothing but served values earns no clause, whichever of the
    /// published rates and voices it names.
    #[test]
    fn a_served_configuration_earns_no_clause() {
        for rate in ACCEPTED_SAMPLE_RATES_HERTZ {
            for voice in SERVED_VOICE_IDS {
                let configuration = json!({
                    "mediaType": "audio/lpcm",
                    "sampleRateHertz": rate,
                    "sampleSizeBits": ACCEPTED_SAMPLE_SIZE_BITS,
                    "channelCount": ACCEPTED_CHANNEL_COUNT,
                    "voiceId": voice,
                    "encoding": "base64",
                });
                let actual = fault(Some(&configuration));
                assert!(
                    actual.is_none(),
                    "case {voice} at {rate} Hz: expected no clause, got {actual:?}"
                );
            }
        }
    }

    /// The format a refusal spells out is the one the request sent, member by member.
    #[test]
    fn the_descriptor_states_the_format_the_request_sent() {
        let configuration = json!({
            "mediaType": "audio/lpcm",
            "sampleRateHertz": 44_100,
            "sampleSizeBits": 24,
            "channelCount": 2,
            "encoding": "base64",
        });
        let actual = fault(Some(&configuration));
        assert_eq!(
            actual,
            Some(Clause::InvalidAudioFormat(
                "audio/lpcm;sample-rate=44100;sample-size-bits=24;channel-count=2;\
                 encoding=base64"
                    .to_string()
            )),
            "case a configuration outside every format member: got {actual:?}"
        );
    }

    /// An event carrying no configuration asked for nothing, so nothing is refused.
    #[test]
    fn no_configuration_is_no_clause() {
        let actual = fault(None);
        assert!(
            actual.is_none(),
            "case no configuration: expected no clause, got {actual:?}"
        );
    }
}
