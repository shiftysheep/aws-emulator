// SPDX-License-Identifier: CC0-1.0

//! The CONVERSATION LOG one turn appends to the destination the addressed alias
//! configures.
//!
//! "Determines whether conversation logs should be stored for an alias"
//! (`TextLogSetting$enabled`): the destination is the ALIAS's, not the bot's and
//! not the intent's, so a turn's log record follows the alias it was addressed
//! through — one alias of a bot can log a conversation while another logs
//! nothing, which is how a client keeps its environments apart. The destination
//! is "the Amazon CloudWatch Logs log group where the text and metadata logs are
//! delivered. The log group must exist before you enable logging"
//! (`CloudWatchLogGroupLogDestination`), so the record goes into the group the
//! account already holds under that name and this service creates none.
//!
//! The write is made THROUGH THIS EMULATOR, over the in-process transport the
//! framework hands this crate, into the CloudWatch Logs it mounts: what a client
//! reads back with `GetLogEvents` is the record this turn delivered. It is BEST
//! EFFORT, as every vended-logs delivery is — a group the account has since
//! deleted, or a write CloudWatch Logs refuses, loses the record and is traced
//! rather than failing a turn the caller has already been answered.
//!
//! What a record carries is the turn itself, written from the model's own schemas
//! ([`super::code_hook::struct_json`]) so the log and the code-hook event cannot
//! describe one turn two ways — with ONE difference, which is the whole point of
//! the slot setting: `obfuscationSetting` "determines whether Amazon Lex obscures
//! slot values in conversation logs", so a slot the bot marked obfuscated is
//! masked in the LOGGED copy while the turn, its response and the event handed to
//! a code hook carry the value in clear.
//!
//! The turn a record describes is the one the CALL answered, so the record also
//! names the API operation that carried it and reports the attributes that
//! request sent ([`LoggedTurn`]): a client holds one conversation through more
//! than one of the runtime's doors and tags its turns to tell them apart, and the
//! logged copy of a turn says which call it was and what it was tagged with.

use std::collections::{BTreeMap, HashMap};
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2 as lexmodels;

use super::bot_model::BotLocaleModel;
use super::code_hook::{list_json, struct_json, INPUT_MODE_TEXT, MESSAGE_VERSION};
use super::{SessionKey, Turn};
use crate::ops::types::SessionState;

/// The `aws.api#service$arnNamespace` a CloudWatch Logs log-group ARN carries,
/// which is what [`::service_common::arn::region_of`] matches that ARN against to
/// read the Region the group lives in.
const LOGS_ARN_NAMESPACE: &str = "logs";

/// The most log destinations one turn delivers to.
///
/// `ConversationLogSettings$textLogSettings` is a list a client fills, and every
/// entry of it costs this turn one write, so the work one turn can be made to do
/// is bounded here. Well past the one destination a bot alias is configured with
/// in practice.
const MAX_LOG_DESTINATIONS: usize = 4;

/// How deeply nested a turn's JSON may be for the masking walk to go through it.
///
/// A slot's value is a SELF-RECURSIVE shape — `Slot$subSlots` is "the constituent
/// sub slots of a composite slot", a map of slots — so the document the walk
/// below descends is as deeply nested as the dialog state a caller supplied, and
/// the walk is one frame per level of it. The bound is what makes that walk's cost
/// this service's rather than a request's: it is checked ([`deeper_than`], itself
/// bounded by the same figure) before anything is walked, and a document past it
/// is not logged at all. Far beyond the nesting a bot's dialog holds, since a
/// composite slot's constituents are slots of the one intent.
const MAX_MASK_DEPTH: usize = 32;

/// How many DISTINCT spoken values one turn's dialog may carry for the masking to
/// rewrite out of the transcript.
///
/// The depth bound above holds how deep the caller-supplied document is walked; this
/// one holds how WIDE it is, since every value found under an obfuscated slot is a
/// value the transcript has to be scanned for. The two bounds together make the
/// masking's cost this service's rather than a request's: the values are collected
/// into a set, so repeated ones cost nothing, and a turn carrying more distinct ones
/// than this is not logged at all — the same conservative answer an over-deep
/// document gets, because a part-masked record would report a value the setting
/// obscures. Far beyond the values a bot's own dialog holds: a slot of an intent
/// reports one value, or one per entry of a list slot.
const MAX_MASKED_VALUES: usize = 64;

/// Where one turn's log record goes, and the Region of the service that holds it.
#[derive(Debug, Clone)]
pub struct LogDestination {
    /// The Region the log group lives in, read off its own ARN.
    pub region: String,
    /// The name of the group, read off that ARN.
    pub log_group: String,
    /// The configured `logPrefix`: "the prefix of the log stream name within the
    /// log group that you specified".
    pub log_prefix: String,
}

/// The text logging one bot alias is configured with, for one locale: the
/// identity a record names the bot by, and every destination the record goes to.
#[derive(Debug, Clone)]
pub struct TextLogging {
    bot_name: String,
    bot_alias_name: String,
    bot_version: String,
    destinations: Vec<LogDestination>,
}

/// The text logging the alias `bot_alias_id` of `bot_id` configures, or `None`
/// where it configures none that this turn can deliver to.
///
/// Every level of the setting is optional, and only an ENABLED entry whose
/// destination names a log group is a destination at all: an alias with no
/// conversation log settings, with audio settings alone, with the text setting
/// turned off, or naming something that is no log-group ARN logs nothing, which
/// is what a client that configured none observes.
pub fn text_logging<Eng: Send + Sync + 'static>(
    engine: &Eng,
    bot_id: &str,
    bot_alias_id: &str,
) -> Option<TextLogging> {
    let control_plane = lexmodels::state::service_state(engine)?;
    let mut control_plane = control_plane.lock();
    let bot_name = control_plane
        .settled_bot(bot_id)
        .map(|bot| bot.bot_name.clone())?;
    let alias = control_plane
        .bot_aliases
        .get(&lexmodels::state::bot_alias_key(bot_id, bot_alias_id))?;
    let destinations: Vec<LogDestination> = alias
        .conversation_log_settings
        .as_ref()?
        .text_log_settings
        .iter()
        .flatten()
        .filter(|setting| setting.enabled)
        .filter_map(|setting| destination(&setting.destination.cloud_watch))
        .take(MAX_LOG_DESTINATIONS)
        .collect();
    if destinations.is_empty() {
        return None;
    }
    Some(TextLogging {
        bot_name,
        bot_alias_name: alias.bot_alias_name.clone(),
        // A conversation log entry records the version the turn was served by, which is
        // the version the alias points at; an alias pointing at none serves no turn.
        bot_version: alias.bot_version.clone()?,
        destinations,
    })
}

/// The destination one configured CloudWatch Logs entry names, or `None` where it
/// names no log group at all.
///
/// The group is read off the ARN the setting carries — the name
/// ([`::service_common::cloudwatch_logs::log_group_of_arn`]) and the Region the
/// group lives in — because that ARN is what the account pointed the alias at.
fn destination(
    configured: &lexmodels::ops::types::CloudWatchLogGroupLogDestination,
) -> Option<LogDestination> {
    let arn = configured.cloud_watch_log_group_arn.trim();
    let log_group = ::service_common::cloudwatch_logs::log_group_of_arn(arn)?;
    let region = ::service_common::arn::region_of(arn, LOGS_ARN_NAMESPACE)
        .unwrap_or(lexmodels::state::DEFAULT_REGION);
    Some(LogDestination {
        region: region.to_string(),
        log_group: log_group.to_string(),
        log_prefix: configured.log_prefix.clone(),
    })
}

/// The TURN a record is of, as the call that took it describes it.
///
/// The three facts beside the turn itself are the call's, not the session's: which
/// operation carried it, what was said on it, and the attributes that request sent
/// — so one struct carries what the record says about the call and the handlers of
/// both doors hand over the same shape.
#[derive(Debug, Clone, Copy)]
pub struct LoggedTurn<'a> {
    /// The API operation the turn was taken through, which the record names it by.
    pub operation: &'a str,
    /// What was said on the turn, before the obfuscation rule rewrites it.
    pub transcript: &'a str,
    /// The attributes the REQUEST carried, which the turn reports where no code
    /// hook answered with a map of its own ([`reported_request_attributes`]).
    pub request_attributes: Option<&'a HashMap<String, String>>,
    /// The turn as it was answered.
    pub turn: &'a Turn,
}

/// APPEND this turn's record to every destination the addressed alias configures.
///
/// Call it with no state guard held: it awaits the writes. A turn whose alias
/// configures no text logging writes nothing and reaches CloudWatch Logs not at
/// all.
pub async fn log_turn<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    key: &SessionKey,
    model: &BotLocaleModel,
    now: SystemTime,
    logged: LoggedTurn<'_>,
) {
    let Some(logging) = text_logging(engine, &key.bot_id, &key.bot_alias_id) else {
        return;
    };
    let Some(record) = record(key, model, &logging, now, logged) else {
        ::tracing::warn!(
            session_id = %key.session_id,
            "this turn could not be written as a conversation log record, so none was \
             delivered"
        );
        return;
    };
    let message = record.to_string();
    for destination in &logging.destinations {
        let written = ::service_common::cloudwatch_logs::delivered_into_held_group(
            ctx,
            &destination.region,
            &destination.log_group,
            &log_stream_name(destination, key),
            ::std::slice::from_ref(&message),
        )
        .await;
        if !written {
            ::tracing::warn!(
                log_group = %destination.log_group,
                "the log group this alias's text log settings name did not take the turn's \
                 conversation log record"
            );
        }
    }
}

/// The stream one conversation's records are appended to.
///
/// It BEGINS with the configured prefix — "the prefix of the log stream name
/// within the log group that you specified" — and is completed by the address the
/// conversation was held at, so one group carries the records of every bot, alias
/// and locale pointed at it without two of them sharing a stream.
fn log_stream_name(destination: &LogDestination, key: &SessionKey) -> String {
    let address = format!(
        "{}/{}/{}",
        key.bot_id, key.bot_alias_id, key.locale_id
    );
    let prefix = destination.log_prefix.trim_end_matches('/');
    if prefix.is_empty() {
        return address;
    }
    format!("{prefix}/{address}")
}

/// One turn as the record its conversation log carries, or `None` when this
/// service could not write the turn as JSON at all.
///
/// The turn's own shapes are written from the model's schemas, so the record
/// describes the turn exactly as the response and the code-hook event do, and
/// then the obfuscation rule is applied to THIS copy alone. The `inputMode` is
/// the one this service interprets a turn in, for the same reason the event
/// reports it ([`INPUT_MODE_TEXT`]).
///
/// A turn whose dialog state is nested deeper than the masking walk goes
/// ([`MAX_MASK_DEPTH`]) or that carries more distinct spoken values than the
/// masking rewrites ([`MAX_MASKED_VALUES`]) is not written at all: the setting
/// promises the logged copy carries no obfuscated value, so a document this cannot
/// mask to the bottom of loses its record rather than being logged part-masked.
fn record(
    key: &SessionKey,
    model: &BotLocaleModel,
    logging: &TextLogging,
    now: SystemTime,
    logged: LoggedTurn<'_>,
) -> Option<Value> {
    let turn = logged.turn;
    let mut session_state = struct_json("sessionState", &SessionState::SCHEMA, &turn.session_state)
        .ok()?;
    let mut interpretations = list_json("interpretations", &turn.interpretations).ok()?;
    if deeper_than(&session_state, MAX_MASK_DEPTH) || deeper_than(&interpretations, MAX_MASK_DEPTH)
    {
        return None;
    }
    let mut said: BTreeMap<String, String> = BTreeMap::new();
    for slot in obfuscated_slots(model, turn) {
        if !mask_slot(&mut session_state, &slot, &mut said)
            || !mask_slot(&mut interpretations, &slot, &mut said)
        {
            return None;
        }
    }
    // ONE rewrite of the transcript for every value every obfuscated slot of the
    // turn holds, so the words the user said are masked once and no mask this put
    // in is scanned for again.
    let transcript = masked_transcript(logged.transcript, &said);
    Some(json!({
        "messageVersion": MESSAGE_VERSION,
        "bot": {
            "id": key.bot_id,
            "name": logging.bot_name,
            "aliasId": key.bot_alias_id,
            "aliasName": logging.bot_alias_name,
            "localeId": key.locale_id,
            "version": logging.bot_version,
        },
        "sessionId": turn.session_id,
        // The API operation this turn was taken through, which a reader of the
        // group tells one kind of turn from another by: one conversation can be
        // held partly in text and partly in speech, and the record says which call
        // carried each turn of it.
        "operationName": logged.operation,
        "inputTranscript": transcript,
        "inputMode": INPUT_MODE_TEXT,
        "interpretations": interpretations,
        "sessionState": session_state,
        // The attributes the turn was given — "request-specific information
        // passed between the client application and Amazon Lex V2"
        // (`requestAttributes`) — as the turn itself reports them
        // ([`reported_request_attributes`]): the record describes the whole turn,
        // so a client that tags its turns with an attribute reads that tag off
        // the logged copy of the turn it belongs to. They carry no slot value, so
        // the obfuscation rule reaches them nowhere — the same reason it reaches
        // no message below.
        "requestAttributes": reported_request_attributes(
            turn.request_attributes.as_ref(),
            logged.request_attributes,
        ),
        // What the bot SAID on this turn — "a list of messages last sent to the
        // user" — which is the bot's half of the conversation the record is of:
        // a log that held only what the user said would not describe the turn.
        // They are what was sent, the obfuscation rule reaching them nowhere:
        // the setting obscures a SLOT VALUE, and a message is a sentence the bot
        // author or a code hook wrote.
        "messages": list_json("messages", &turn.messages).ok()?,
        // Did the utterance match no intent of the bot — the turn Amazon Lex V2
        // answers with the locale's fallback intent, "the intent used when it
        // can't determine another intent to invoke"?
        "missedUtterance": missed_utterance(model, turn),
        "timestamp": timestamp(now),
    }))
}

/// The request attributes the turn REPORTS, which are the ones the logged copy of
/// it carries: `answered` is what a code hook of the turn replied with and `sent`
/// what the request itself carried.
///
/// "The attributes sent in the request" is what a turn answers with, unless a code
/// hook of that turn replaced them with a map of its own
/// ([`super::Turn::request_attributes`]) — in which case those are the attributes
/// the turn reports and so the ones its record describes, because the log and the
/// response cannot describe one turn two ways. A turn that carried none reports
/// the empty map, exactly as its response does.
fn reported_request_attributes(
    answered: Option<&HashMap<String, String>>,
    sent: Option<&HashMap<String, String>>,
) -> BTreeMap<String, String> {
    answered
        .or(sent)
        .map(|attributes| {
            attributes
                .iter()
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// The names of the slots of this turn's intent whose values are obscured in the
/// logs ([`super::bot_model::ModelSlot::obfuscated`]).
fn obfuscated_slots(model: &BotLocaleModel, turn: &Turn) -> Vec<String> {
    let Some(intent) = turn
        .session_state
        .intent
        .as_ref()
        .and_then(|intent| model.intent(&intent.name))
    else {
        return Vec::new();
    };
    intent
        .slots
        .iter()
        .filter(|slot| slot.obfuscated)
        .map(|slot| slot.name.clone())
        .collect()
}

/// Did this turn fall to the locale's fallback intent?
fn missed_utterance(model: &BotLocaleModel, turn: &Turn) -> bool {
    turn.session_state
        .intent
        .as_ref()
        .is_some_and(|intent| intent.name == model.fallback_intent_name())
}

/// The instant the turn was taken, as the ISO-8601 instant in UTC a log record
/// reports it at.
fn timestamp(now: SystemTime) -> String {
    ::chrono::DateTime::<::chrono::Utc>::from(now)
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

/// What an obfuscated slot's value reads as in the log: the slot's own NAME in
/// braces, which is what Amazon Lex puts in place of a value it obscures.
fn mask_of(slot: &str) -> String {
    format!("{{{slot}}}")
}

/// Is `document` nested deeper than `limit` levels?
///
/// Answered by looking only `limit` levels down, so this is bounded by the figure
/// it checks however deep the document itself goes: the level past the bound
/// answers `true` without being descended into. It is what lets the masking walk
/// recurse over a document a caller supplied ([`MAX_MASK_DEPTH`]).
fn deeper_than(document: &Value, limit: usize) -> bool {
    match document {
        Value::Object(members) => {
            limit == 0
                || members
                    .values()
                    .any(|member| deeper_than(member, limit - 1))
        }
        Value::Array(elements) => {
            limit == 0
                || elements
                    .iter()
                    .any(|element| deeper_than(element, limit - 1))
        }
        _ => false,
    }
}

/// Mask every value `slot` holds anywhere in `document`, and record what the user
/// said for it, so the transcript can be masked of those words.
///
/// A slot's value travels under the one modelled shape wherever it is reported —
/// the dialog state's intent and every interpretation's — so the masking walks
/// for the slot by NAME and replaces what it holds: a scalar value, each entry of
/// a list of values, and the values of the constituent sub slots below it. The
/// words that produced it go into `said` against this slot's mask, since logging
/// the utterance in clear would report the value the setting obscures.
///
/// `false` where the turn carries more distinct spoken values than
/// [`MAX_MASKED_VALUES`]: the caller writes no record for such a turn.
fn mask_slot(document: &mut Value, slot: &str, said: &mut BTreeMap<String, String>) -> bool {
    let mask = mask_of(slot);
    mask_entries(document, slot, &mask, said)
}

/// `transcript` with every value of `said` replaced by the mask recorded for it.
///
/// ONE left-to-right scan, longest value first so a value another contains is
/// masked whole: the text a mask puts in is appended to the answer rather than
/// scanned again, so no value can match what the masking itself wrote and the
/// answer cannot grow past one mask per matched value. The work is the
/// transcript's length times the values the turn carries, which
/// [`MAX_MASKED_VALUES`] bounds.
fn masked_transcript(transcript: &str, said: &BTreeMap<String, String>) -> String {
    let mut values: Vec<(&str, &str)> = said
        .iter()
        .map(|(words, mask)| (words.as_str(), mask.as_str()))
        .collect();
    values.sort_by_key(|(words, _)| std::cmp::Reverse(words.len()));
    let mut masked = String::with_capacity(transcript.len());
    let mut rest = transcript;
    'scan: while !rest.is_empty() {
        for (words, mask) in &values {
            if let Some(after) = rest.strip_prefix(words) {
                masked.push_str(mask);
                rest = after;
                continue 'scan;
            }
        }
        let character = rest.chars().next().expect("the remainder is not empty");
        masked.push(character);
        rest = &rest[character.len_utf8()..];
    }
    masked
}

/// Walk `document` for the `slots` maps it carries, mask what each holds for
/// `slot`, and collect the words the user said for it.
///
/// The walk is one frame per level of the document, which [`record`] has already
/// held to [`MAX_MASK_DEPTH`]. `false` where the collected values would pass
/// [`MAX_MASKED_VALUES`]; the document is left part-masked, which is why the
/// caller writes no record at all for that turn.
fn mask_entries(
    document: &mut Value,
    slot: &str,
    mask: &str,
    said: &mut BTreeMap<String, String>,
) -> bool {
    match document {
        Value::Object(members) => {
            for (name, member) in members.iter_mut() {
                if name == "slots" {
                    if let Some(entries) = member.as_object_mut() {
                        for (slot_name, entry) in entries.iter_mut() {
                            if slot_name.eq_ignore_ascii_case(slot) && !entry.is_null() {
                                if !collect_said(entry, mask, said) {
                                    return false;
                                }
                                mask_value(entry, mask);
                            }
                        }
                    }
                    continue;
                }
                if !mask_entries(member, slot, mask, said) {
                    return false;
                }
            }
        }
        Value::Array(elements) => {
            for element in elements.iter_mut() {
                if !mask_entries(element, slot, mask, said) {
                    return false;
                }
            }
        }
        _ => {}
    }
    true
}

/// The words the user said for the value `entry` holds, which are what the
/// transcript has to be masked of, against the mask that replaces them.
///
/// Bounded as [`mask_entries`] is: the entry is part of the document [`record`]
/// held to [`MAX_MASK_DEPTH`], and the distinct values collected are held to
/// [`MAX_MASKED_VALUES`] — `false` once a turn would pass that. The empty string
/// is no value to scan a transcript for, so it is not collected.
fn collect_said(entry: &Value, mask: &str, said: &mut BTreeMap<String, String>) -> bool {
    match entry {
        Value::Object(members) => {
            for (name, member) in members {
                if name == "originalValue" {
                    if let Some(words) = member.as_str().filter(|words| !words.is_empty()) {
                        if !said.contains_key(words) && said.len() >= MAX_MASKED_VALUES {
                            return false;
                        }
                        said.insert(words.to_string(), mask.to_string());
                    }
                    continue;
                }
                if !collect_said(member, mask, said) {
                    return false;
                }
            }
        }
        Value::Array(elements) => {
            for element in elements {
                if !collect_said(element, mask, said) {
                    return false;
                }
            }
        }
        _ => {}
    }
    true
}

/// Replace every value nested under a slot entry with `mask`.
///
/// Bounded as [`mask_entries`] is: the entry is part of the document [`record`]
/// held to [`MAX_MASK_DEPTH`].
fn mask_value(entry: &mut Value, mask: &str) {
    match entry {
        Value::Object(members) => {
            for (name, member) in members.iter_mut() {
                match name.as_str() {
                    "originalValue" | "interpretedValue" => *member = json!(mask),
                    "resolvedValues" => {
                        if member.is_array() {
                            *member = json!([mask]);
                        }
                    }
                    _ => mask_value(member, mask),
                }
            }
        }
        Value::Array(elements) => {
            for element in elements.iter_mut() {
                mask_value(element, mask);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    //! The masking itself, over the shapes a slot value is reported under, and
    //! which request attributes a record reports; the delivery is driven end to
    //! end against the CloudWatch Logs this emulator mounts in
    //! `core/router/tests/all/lexv2_runtime_conversation_text_logs.rs` and the
    //! suite beside it.

    use super::*;

    /// A map of request attributes, as a request or a code hook's reply carries
    /// one.
    fn attributes(entries: &[(&str, &str)]) -> HashMap<String, String> {
        entries
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect()
    }

    /// One row of [`a_record_reports_the_attributes_the_turn_reports`]: the case,
    /// what a code hook of the turn answered with, what the request sent, and the
    /// map the record owes. `None` is "supplied no map at all".
    type AttributeRow = (
        &'static str,
        Option<Vec<(&'static str, &'static str)>>,
        Option<Vec<(&'static str, &'static str)>>,
        Vec<(&'static str, &'static str)>,
    );

    /// RULE: the logged copy of a turn reports the attributes THE TURN reports —
    /// the map a code hook of it replied with, else the one the request carried,
    /// and the empty map where there was neither.
    ///
    /// The rows span what the rule generalises over: which side supplied a map
    /// (neither, the request, the hook, both), and how many entries it holds
    /// (none, one, several).
    #[test]
    fn a_record_reports_the_attributes_the_turn_reports() {
        let rows: [AttributeRow; 6] = [
            ("neither side supplied one", None, None, vec![]),
            (
                "the request alone, one entry",
                None,
                Some(vec![("probe", "turn-1")]),
                vec![("probe", "turn-1")],
            ),
            (
                "the request alone, several entries",
                None,
                Some(vec![("probe", "turn-2"), ("channel", "web")]),
                vec![("probe", "turn-2"), ("channel", "web")],
            ),
            (
                "the request alone, the empty map",
                None,
                Some(vec![]),
                vec![],
            ),
            (
                "a hook replaced what the request sent",
                Some(vec![("issued", "t-9")]),
                Some(vec![("probe", "turn-3")]),
                vec![("issued", "t-9")],
            ),
            (
                "a hook erased what the request sent",
                Some(vec![]),
                Some(vec![("probe", "turn-4")]),
                vec![],
            ),
        ];

        for (case, answered, sent, owed) in rows {
            let answered = answered.map(|entries| attributes(&entries));
            let sent = sent.map(|entries| attributes(&entries));
            let reported = reported_request_attributes(answered.as_ref(), sent.as_ref());
            let owed: BTreeMap<String, String> = owed
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                .collect();
            assert_eq!(
                reported, owed,
                "case {case:?}: expected the record to report {owed:?}, got {reported:?}"
            );
        }
    }

    #[test]
    fn an_obfuscated_slot_is_masked_wherever_the_turn_reports_it() {
        // The turn as JSON: the dialog state's intent and an interpretation of
        // the same utterance, each carrying the one slot map.
        let mut document = json!({
            "intent": {
                "name": "Enrol",
                "slots": {
                    "Member": {
                        "shape": "Scalar",
                        "value": {
                            "originalValue": "12345",
                            "interpretedValue": "12345",
                            "resolvedValues": ["12345"],
                        },
                    },
                    "Plan": {
                        "shape": "Scalar",
                        "value": {
                            "originalValue": "gold",
                            "interpretedValue": "gold",
                            "resolvedValues": ["gold"],
                        },
                    },
                },
            },
        });
        let mut said = BTreeMap::new();
        assert!(
            mask_slot(&mut document, "Member", &mut said),
            "a turn carrying one value per slot is well inside the bound"
        );
        let transcript = masked_transcript("enrol 12345 on gold", &said);

        let masked = &document["intent"]["slots"]["Member"]["value"];
        assert_eq!(
            (
                masked["originalValue"].as_str(),
                masked["interpretedValue"].as_str(),
                masked["resolvedValues"].as_array().map(Vec::len),
            ),
            (Some("{Member}"), Some("{Member}"), Some(1)),
            "the obfuscated slot must carry the mask in every member of its value, got \
             {masked}"
        );
        assert_eq!(
            document["intent"]["slots"]["Plan"]["value"]["interpretedValue"].as_str(),
            Some("gold"),
            "a slot the bot did not mark is logged in clear, got {document}"
        );
        assert_eq!(
            transcript, "enrol {Member} on gold",
            "the words the user said for the obfuscated slot must be masked in the \
             transcript too, got {transcript:?}"
        );
    }

    #[test]
    fn a_slot_reported_as_a_list_and_a_composite_is_masked_throughout() {
        let mut document = json!({
            "intent": {
                "slots": {
                    "Guests": {
                        "shape": "List",
                        "values": [
                            {"shape": "Scalar", "value": {"interpretedValue": "ana"}},
                            {"shape": "Scalar", "value": {"interpretedValue": "bo"}},
                        ],
                    },
                    "Pickup": {
                        "shape": "Composite",
                        "subSlots": {
                            "Time": {
                                "shape": "Scalar",
                                "value": {"interpretedValue": "15:30"},
                            },
                        },
                    },
                },
            },
        });
        let mut said = BTreeMap::new();
        assert!(
            mask_slot(&mut document, "Guests", &mut said)
                && mask_slot(&mut document, "Pickup", &mut said),
            "a turn carrying one value per slot entry is well inside the bound"
        );
        let _ = masked_transcript("ana and bo at 15:30", &said);

        let guests = &document["intent"]["slots"]["Guests"]["values"];
        assert_eq!(
            (
                guests[0]["value"]["interpretedValue"].as_str(),
                guests[1]["value"]["interpretedValue"].as_str(),
            ),
            (Some("{Guests}"), Some("{Guests}")),
            "every value of a list slot must be masked, got {guests}"
        );
        assert_eq!(
            document["intent"]["slots"]["Pickup"]["subSlots"]["Time"]["value"]
                ["interpretedValue"]
                .as_str(),
            Some("{Pickup}"),
            "the values below a composite slot must be masked, got {document}"
        );
    }

    #[test]
    fn a_turn_nested_past_the_bound_is_not_walked() {
        // A slot's value shape is self-recursive, so a document a caller can nest
        // without end is what the walk is bounded against: the check answers for
        // one past the bound without descending it, and [`record`] then writes no
        // record for that turn at all.
        let mut deep = json!({"value": {"interpretedValue": "12345"}});
        for _ in 0..=MAX_MASK_DEPTH {
            deep = json!({"slots": {"Member": {"subSlots": deep}}});
        }
        assert!(
            deeper_than(&deep, MAX_MASK_DEPTH),
            "a document nested past the bound must be reported as such, got {deep}"
        );
        let dialog = json!({
            "intent": {
                "slots": {
                    "Member": {
                        "shape": "Composite",
                        "subSlots": {
                            "Card": {"value": {"interpretedValue": "12345"}},
                        },
                    },
                },
            },
        });
        assert!(
            !deeper_than(&dialog, MAX_MASK_DEPTH),
            "the nesting a dialog of a bot holds is well within the bound, got {dialog}"
        );
    }

    #[test]
    fn a_turn_with_nothing_to_mask_is_logged_as_it_stands() {
        let before = json!({
            "intent": {"slots": {"Plan": {"value": {"interpretedValue": "gold"}}}},
        });
        let mut document = before.clone();
        let mut said = BTreeMap::new();
        assert!(
            mask_slot(&mut document, "Member", &mut said),
            "a turn with nothing to mask is inside every bound"
        );
        let transcript = masked_transcript("gold", &said);
        assert_eq!(
            (document, transcript.as_str()),
            (before, "gold"),
            "a slot the turn does not carry masks nothing"
        );
    }

    /// The masking's cost is this service's, not a request's: the values collected
    /// out of a caller-supplied dialog are deduplicated and bounded, the transcript
    /// is rewritten once, and a turn past the bound is not logged at all.
    ///
    /// The rows span what the bound generalises over: how many distinct values the
    /// dialog carries (one, the bound itself, one past it) and whether they repeat.
    #[test]
    fn the_values_one_turn_can_be_masked_of_are_bounded() {
        // (case, how many distinct values, how often each repeats, inside the bound)
        let rows: [(&str, usize, usize, bool); 5] = [
            ("one value", 1, 1, true),
            ("one value said many times", 1, 50, true),
            ("as many values as the bound admits", MAX_MASKED_VALUES, 1, true),
            ("one value past the bound", MAX_MASKED_VALUES + 1, 1, false),
            ("past the bound, each repeated", MAX_MASKED_VALUES + 1, 3, false),
        ];

        for (case, distinct, repeats, inside) in rows {
            let values: Vec<Value> = (0..distinct)
                .flat_map(|index| {
                    (0..repeats).map(move |_| {
                        json!({
                            "shape": "Scalar",
                            "value": {"originalValue": format!("said-{index}")},
                        })
                    })
                })
                .collect();
            let mut document = json!({
                "intent": {"slots": {"Member": {"shape": "List", "values": values}}},
            });
            let mut said = BTreeMap::new();
            assert_eq!(
                mask_slot(&mut document, "Member", &mut said),
                inside,
                "case {case:?}: a turn carrying {distinct} distinct value(s) must be \
                 {} the bound of {MAX_MASKED_VALUES}",
                if inside { "inside" } else { "outside" }
            );
            if !inside {
                continue;
            }
            assert_eq!(
                said.len(),
                distinct,
                "case {case:?}: a value said more than once is collected once, got {said:?}"
            );
            // The rewrite replaces every occurrence and puts in one mask for each,
            // so what it answers cannot grow past the mask's own length per value.
            let spoken: Vec<String> = (0..distinct).map(|index| format!("said-{index}")).collect();
            let transcript = spoken.join(" and ");
            let masked = masked_transcript(&transcript, &said);
            assert!(
                !masked.contains("said-"),
                "case {case:?}: every spoken value must be masked out of the transcript, \
                 got {masked:?}"
            );
            assert_eq!(
                masked.matches("{Member}").count(),
                distinct,
                "case {case:?}: one mask per occurrence and no more, got {masked:?}"
            );
        }
    }

    /// A value that is also part of the mask is not re-matched: the rewrite is one
    /// pass, so what the masking wrote is never scanned again and the transcript
    /// cannot grow pass after pass.
    #[test]
    fn a_value_inside_the_mask_is_not_masked_again() {
        let mut document = json!({
            "intent": {
                "slots": {
                    "Member": {
                        "shape": "List",
                        "values": [
                            {"value": {"originalValue": "{"}},
                            {"value": {"originalValue": "Member"}},
                        ],
                    },
                },
            },
        });
        let mut said = BTreeMap::new();
        assert!(mask_slot(&mut document, "Member", &mut said));
        let masked = masked_transcript("{ Member", &said);
        assert_eq!(
            masked, "{Member} {Member}",
            "each occurrence is replaced once and the replacement is not scanned again, \
             got {masked:?}"
        );
    }
}
