// SPDX-License-Identifier: CC0-1.0

//! What a space's memory strategies extract from the conversation events it ingests.
//!
//! `CreateEvent`'s own doc states the chain: "SearchMemories returns memories extracted
//! from it only after a strategy's extraction trigger fires and the memories are indexed."
//! So storing an event accumulates the conversation turns it carries for every strategy the
//! space declares; each strategy's own trigger decides WHEN the accumulated batch is
//! extracted (`extractEveryNMessages`, `extractEveryNTokens` and `idleTimeoutSeconds` —
//! "Messages accumulate until the first of ... is reached. The service then extracts them
//! together in one pass"); and the memories one pass yields become readable once indexing is
//! due, the same move every other memory of the space makes.
//!
//! Nothing here sleeps and nothing here calls a model: a batch carries the instant its idle
//! trigger comes due and [`Space::settle_extractions`] materialises the pass once the clock
//! has passed it, and the memory text a pass yields is derived from the stored conversation
//! itself.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use crate::ops::types::{
    ConversationalPayload, EventPayload, MemoryStrategy, MemoryStrategyConfiguration,
    UnifiedConversationalSource,
};

use super::memories::{
    memory_expiry_millis, StoredMemory, MAX_MEMORIES_PER_SPACE, MAX_METADATA_ENTRIES,
};
use super::search::tokenize;
use super::{epoch_millis_of, Space, StoredEvent, TRANSITION_SPAN};

/// The role a turn the end user spoke carries, as `MessageRole` spells it.
const USER_ROLE: &str = "USER";

/// How many messages accumulate before a strategy that names no `extractEveryNMessages`
/// extracts: that member's own doc, "Extract once this many messages have accumulated, from
/// 1 to 1000 ... The default is 12."
pub const DEFAULT_EXTRACT_EVERY_N_MESSAGES: usize = 12;

/// How long a conversation stays idle before a strategy that names no `idleTimeoutSeconds`
/// extracts what accumulated: that member's own doc, "Extract what has accumulated once the
/// conversation has been idle for this many seconds, from 1 to 86,400. The default is 60."
pub const DEFAULT_IDLE_TIMEOUT_SECONDS: u64 = 60;

/// The most messages one batch holds before it is extracted whatever its triggers ask for:
/// the `extractEveryNTokens` doc names the bound, "and the service's maximum batch size".
/// AWS publishes no number for it, so this one is `TriggerEveryNMessages`'s own modelled
/// maximum — the largest batch any trigger can ask for.
pub const MAX_BATCH_MESSAGES: usize = 1_000;

/// The most batches ONE space keeps waiting at once, across its strategies, actors and
/// sessions. The emulator's own ceiling, so a caller opening sessions in a loop cannot grow
/// the shared store without bound: past it the longest-idle batch is EXTRACTED rather than
/// dropped, so nothing a caller wrote is lost.
pub const MAX_PENDING_BATCHES: usize = 200;

/// The most source events one extracted memory names: `SourceEventIdList`'s modelled
/// `length {max: 100}`.
pub const MAX_SOURCE_EVENT_IDS: usize = 100;

/// The longest memory text a pass writes: `SensitiveContent`'s modelled
/// `length {max: 40000}`, the shape a memory's `content` targets.
pub const MAX_MEMORY_CONTENT_LEN: usize = 40_000;

/// The most sentences one extraction pass reads across the whole batch.
///
/// `MessageText` allows up to 5 MiB of text in ONE turn and a batch holds up to
/// [`MAX_BATCH_MESSAGES`] turns, so a pass needs a ceiling of its own. AWS publishes none, so
/// this one is the EMULATOR's: it is what keeps the work one call asks of the store
/// proportional to this bound rather than to the text a caller sent.
pub const MAX_SENTENCES_SCANNED: usize = 2_000;

/// The most memories one extraction pass writes, for the same reason: each candidate is
/// compared with what the pass and the space already hold.
pub const MAX_MEMORIES_PER_PASS: usize = 100;

/// How many sentences of a turn a summary reads to find the opening it attributes to the
/// speaker.
const MAX_OPENING_SENTENCES: usize = 20;

/// The fewest words a sentence carries to count as something the speaker stated.
///
/// `SEMANTIC`'s own doc is "Facts extracted from conversations", and a greeting or an
/// acknowledgement states no fact. AWS publishes no threshold, so this one is the
/// EMULATOR's: it is what keeps "Hi." and "Sure." out of a space's memories.
const MIN_STATEMENT_WORDS: usize = 3;

/// What identifies one accumulating batch: the strategy it will be extracted for, and the
/// actor and session whose conversation it holds.
///
/// A batch is per session because the triggers count one conversation's messages and its
/// idle span — "Send every event of one conversation with the same session ID".
pub type BatchKey = (String, String, String);

/// One conversation turn a strategy has accumulated but not extracted from yet.
#[derive(Debug, Clone)]
pub struct PendingTurn {
    /// The turn's role, as `MessageRole` spells it.
    pub role: String,
    /// The turn's text.
    pub text: String,
    /// The event the turn was submitted in, which a memory derived from it names as its
    /// source.
    pub event_id: String,
}

/// What one strategy has accumulated for one actor and session, and when the clock owes the
/// extraction of it.
#[derive(Debug, Clone)]
pub struct ExtractionBatch {
    pub actor_id: String,
    pub session_id: String,
    /// The turns accumulated so far, in the order they were submitted.
    pub turns: Vec<PendingTurn>,
    /// The tags of the events in the batch: `CreateEvent`'s `metadata` doc, "Memories
    /// derived from the event carry the same tags."
    pub metadata: BTreeMap<String, String>,
    /// When the idle trigger comes due. Nothing waits for it:
    /// [`Space::settle_extractions`] materialises the pass once the clock has passed it.
    pub idle_due: SystemTime,
}

impl ExtractionBatch {
    /// A batch that has accumulated nothing yet, idle from `now`.
    fn new(
        actor_id: &str,
        session_id: &str,
        now: SystemTime,
        configuration: &MemoryStrategyConfiguration,
    ) -> Self {
        Self {
            actor_id: actor_id.to_string(),
            session_id: session_id.to_string(),
            turns: Vec::new(),
            metadata: BTreeMap::new(),
            idle_due: idle_due_from(now, configuration),
        }
    }

    /// Add one event's turns and tags, and restart the idle span: "Extract what has
    /// accumulated once the conversation has been idle for this many seconds" counts from
    /// the last turn of the conversation.
    fn accumulate(
        &mut self,
        turns: &[PendingTurn],
        metadata: &BTreeMap<String, String>,
        now: SystemTime,
        configuration: &MemoryStrategyConfiguration,
    ) {
        for turn in turns {
            if self.turns.len() >= MAX_BATCH_MESSAGES {
                break;
            }
            self.turns.push(turn.clone());
        }
        for (key, value) in metadata {
            if self.metadata.len() >= MAX_METADATA_ENTRIES && !self.metadata.contains_key(key) {
                continue;
            }
            self.metadata.insert(key.clone(), value.clone());
        }
        self.idle_due = idle_due_from(now, configuration);
    }

    /// How many tokens of conversation the batch holds, which is what
    /// `extractEveryNTokens` counts.
    fn token_count(&self) -> usize {
        self.turns
            .iter()
            .map(|turn| turn.text.split_whitespace().count())
            .sum()
    }

    /// Whether a size trigger has fired: "Messages accumulate until the first of
    /// `extractEveryNMessages`, `extractEveryNTokens`, and `idleTimeoutSeconds` is
    /// reached" — the idle one is the due instant this batch carries, and the batch is also
    /// extracted once it reaches the service's maximum batch size.
    fn trigger_reached(&self, configuration: &MemoryStrategyConfiguration) -> bool {
        self.turns.len() >= every_n_messages(configuration)
            || self.turns.len() >= MAX_BATCH_MESSAGES
            || every_n_tokens(configuration).is_some_and(|tokens| self.token_count() >= tokens)
    }
}

/// One memory an extraction pass yields: its text, and the events it was derived from.
#[derive(Debug, Clone)]
pub struct ExtractedMemory {
    pub content: String,
    pub source_event_ids: Vec<String>,
}

impl Space {
    /// Accumulate a freshly stored event's conversation for every strategy this space
    /// declares, and run the pass for each strategy whose size trigger that event reaches.
    ///
    /// `infer` decides whether this event is extracted from at all: its own doc,
    /// "Specifies whether to extract memories from this event. The default is true. Set it
    /// to false to store the event without extraction: the service skips strategies that
    /// infer memories, and still indexes the event's turns for SearchEvents."
    pub fn accumulate_event(&mut self, event_id: &str, infer: Option<bool>, now: SystemTime) {
        if !infer.unwrap_or(true) {
            return;
        }
        let Some(event) = self.events.get(event_id) else {
            return;
        };
        let turns = conversation_turns(event);
        if turns.is_empty() {
            return;
        }
        let actor_id = event.actor_id.clone();
        let session_id = event.session_id.clone();
        let metadata = event.metadata.clone();

        for strategy in self.memory_strategies.clone() {
            let Some(name) = strategy.name.clone() else {
                continue;
            };
            let configuration = strategy.configuration.clone().unwrap_or_default();
            let key: BatchKey = (name, actor_id.clone(), session_id.clone());
            let batch = self.extraction_batches.entry(key.clone()).or_insert_with(|| {
                ExtractionBatch::new(&actor_id, &session_id, now, &configuration)
            });
            batch.accumulate(&turns, &metadata, now, &configuration);
            if !batch.trigger_reached(&configuration) {
                continue;
            }
            if let Some(batch) = self.extraction_batches.remove(&key) {
                self.extract_batch(&strategy, batch, now);
            }
        }
        self.bound_pending_batches(now);
    }

    /// Materialise every extraction pass the clock has ALREADY made due — a conversation
    /// that has been idle past its strategy's `idleTimeoutSeconds`. Each was owed at this
    /// instant whether or not anybody called.
    pub fn settle_extractions(&mut self, now: SystemTime) {
        let due: Vec<BatchKey> = self
            .extraction_batches
            .iter()
            .filter(|(_, batch)| now >= batch.idle_due)
            .map(|(key, _)| key.clone())
            .collect();
        for key in due {
            let Some(batch) = self.extraction_batches.remove(&key) else {
                continue;
            };
            // A strategy the space no longer declares extracts nothing: a strategy's name
            // is what its memories are stored under, and "a strategy added under a new name
            // starts with no memories".
            let Some(strategy) = self.declared_strategy(&key.0).cloned() else {
                continue;
            };
            let due_at = batch.idle_due;
            self.extract_batch(&strategy, batch, due_at);
        }
    }

    /// Keep the batches this space holds waiting inside [`MAX_PENDING_BATCHES`]: while there
    /// are more, the longest-idle one is extracted now.
    fn bound_pending_batches(&mut self, now: SystemTime) {
        while self.extraction_batches.len() > MAX_PENDING_BATCHES {
            let Some(key) = self
                .extraction_batches
                .iter()
                .min_by_key(|(key, batch)| (batch.idle_due, (*key).clone()))
                .map(|(key, _)| key.clone())
            else {
                return;
            };
            let Some(batch) = self.extraction_batches.remove(&key) else {
                return;
            };
            if let Some(strategy) = self.declared_strategy(&key.0).cloned() {
                self.extract_batch(&strategy, batch, now);
            }
        }
    }

    /// Run one extraction pass: write the memories `batch` yields for `strategy` as records
    /// of this space, each becoming readable once its indexing is due.
    ///
    /// Consolidation is applied where the strategy has it: "each new memory is compared with
    /// similar stored memories, and the service adds it, updates a stored memory, or skips
    /// it, so duplicate or contradicting facts don't accumulate."
    fn extract_batch(&mut self, strategy: &MemoryStrategy, batch: ExtractionBatch, at: SystemTime) {
        let Some(strategy_name) = strategy.name.clone() else {
            return;
        };
        let at_millis = epoch_millis_of(at);
        let consolidate = consolidates(strategy);
        for extracted in extract_memories(strategy, &batch) {
            if consolidate {
                if let Some(stored) = self.memories.values_mut().find(|memory| {
                    memory.strategy_name == strategy_name
                        && memory.actor_id == batch.actor_id
                        && same_statement(&memory.content, &extracted.content)
                }) {
                    stored.updated_at_millis = at_millis;
                    merge_source_event_ids(
                        &mut stored.source_event_ids,
                        &extracted.source_event_ids,
                    );
                    continue;
                }
            }
            if self.memories.len() >= MAX_MEMORIES_PER_SPACE {
                return;
            }
            let (memory_id, seq) = self.mint_memory_id();
            let record = StoredMemory {
                memory_id: memory_id.clone(),
                space_id: self.space_id.clone(),
                actor_id: batch.actor_id.clone(),
                session_id: batch.session_id.clone(),
                strategy_name: strategy_name.clone(),
                // "The type of memory the strategy extracts."
                memory_type: strategy.r#type.clone(),
                content: extracted.content,
                metadata: batch.metadata.clone(),
                created_at_millis: at_millis,
                updated_at_millis: at_millis,
                // "the memories are indexed" after the pass, which is the same move a
                // memory a caller writes makes before it can be read.
                pending_index: Some(at.checked_add(TRANSITION_SPAN).unwrap_or(at)),
                expires_at_millis: memory_expiry_millis(self.memory_expiry_days, at_millis),
                source_event_ids: extracted.source_event_ids,
                seq,
            };
            self.memories.insert(memory_id, record);
        }
    }
}

/// The conversation turns one stored event carries, in the order its payload lays them out.
///
/// Only a conversational payload carries turns: the triggers count "messages" and "tokens of
/// conversation" and the idle span of a conversation, so a `structuredData` event
/// accumulates none, and a `blob` event's bytes live in the caller's own S3 object, which
/// this service never reads.
pub fn conversation_turns(event: &StoredEvent) -> Vec<PendingTurn> {
    let EventPayload::Conversational(ConversationalPayload::Unified(unified)) = &event.payload
    else {
        return Vec::new();
    };
    let UnifiedConversationalSource::Object(object) = &unified.source;
    object
        .messages
        .iter()
        .map(|message| PendingTurn {
            role: message.role.clone(),
            text: message.content.text.clone(),
            event_id: event.event_id.clone(),
        })
        .collect()
}

/// The memories one extraction pass over `batch` yields for `strategy`.
///
/// What a pass yields is the strategy type's own doc: `SEMANTIC` is "Facts extracted from
/// conversations", `SUMMARY` is "Summaries of conversations", and `CUSTOM` is "Memories
/// extracted with the instructions in the strategy's `extractionPrompt`". A type the model
/// does not declare extracts nothing.
pub fn extract_memories(
    strategy: &MemoryStrategy,
    batch: &ExtractionBatch,
) -> Vec<ExtractedMemory> {
    match strategy.r#type.as_str() {
        "SEMANTIC" => semantic_memories(batch),
        "SUMMARY" => summary_memories(batch),
        "CUSTOM" => custom_memories(batch),
        _ => Vec::new(),
    }
}

/// What a `SEMANTIC` pass yields: one memory per fact the end user stated in the batched
/// conversation.
///
/// The type's doc is "Facts extracted from conversations", and what a conversation states as
/// fact is what its user turns assert — an assistant's reply is the service's own side of the
/// conversation, not something the actor told it. So each statement of each `USER` turn
/// becomes one memory of that turn's event, and two turns stating the same thing yield one.
fn semantic_memories(batch: &ExtractionBatch) -> Vec<ExtractedMemory> {
    statement_memories(batch, |turn| turn.role == USER_ROLE)
}

/// One memory per distinct statement of the turns `keep` admits, each naming the events it
/// was stated in.
///
/// Both ceilings of a pass apply here: at most [`MAX_SENTENCES_SCANNED`] sentences of the
/// batch are read, and at most [`MAX_MEMORIES_PER_PASS`] memories come out of it, so the work
/// one call asks of the store does not grow with the text a caller sent.
fn statement_memories(
    batch: &ExtractionBatch,
    keep: impl Fn(&PendingTurn) -> bool,
) -> Vec<ExtractedMemory> {
    let mut extracted: Vec<ExtractedMemory> = Vec::new();
    let mut scanned = 0_usize;
    for turn in batch.turns.iter().filter(|turn| keep(turn)) {
        if scanned >= MAX_SENTENCES_SCANNED || extracted.len() >= MAX_MEMORIES_PER_PASS {
            break;
        }
        let read = sentences_upto(&turn.text, MAX_SENTENCES_SCANNED - scanned);
        scanned += read.len();
        for statement in read.into_iter().filter(|sentence| is_statement(sentence)) {
            if extracted.len() >= MAX_MEMORIES_PER_PASS {
                break;
            }
            match extracted
                .iter_mut()
                .find(|memory| same_statement(&memory.content, &statement))
            {
                Some(memory) => {
                    merge_source_event_ids(
                        &mut memory.source_event_ids,
                        std::slice::from_ref(&turn.event_id),
                    );
                }
                None => extracted.push(ExtractedMemory {
                    content: capped(statement),
                    source_event_ids: vec![turn.event_id.clone()],
                }),
            }
        }
    }
    extracted
}

/// What a `SUMMARY` pass yields: ONE memory summarising the batched conversation.
///
/// The type's doc is "Summaries of conversations", and the batch is what the trigger
/// gathered as one conversation, so the pass yields a single memory rather than one per
/// turn: each turn reduced to the first thing it says, in order, attributed to the speaker,
/// and naming every event the conversation came in.
fn summary_memories(batch: &ExtractionBatch) -> Vec<ExtractedMemory> {
    let mut lines: Vec<String> = Vec::new();
    let mut source_event_ids: Vec<String> = Vec::new();
    for turn in &batch.turns {
        // Only the opening of each turn goes in, so a pass reads a bounded prefix of it.
        let Some(opening) = sentences_upto(&turn.text, MAX_OPENING_SENTENCES)
            .into_iter()
            .find(|sentence| is_statement(sentence))
        else {
            continue;
        };
        lines.push(format!("{}: {opening}", turn.role));
        merge_source_event_ids(&mut source_event_ids, std::slice::from_ref(&turn.event_id));
    }
    if lines.is_empty() {
        return Vec::new();
    }
    vec![ExtractedMemory {
        content: capped(lines.join(" ")),
        source_event_ids,
    }]
}

/// What a `CUSTOM` pass yields: one memory per statement of the batched conversation,
/// whichever speaker made it.
///
/// The type's doc is "Memories extracted with the instructions in the strategy's
/// `extractionPrompt`", so what this type keeps is decided by instructions rather than by a
/// built-in rule, and those instructions are written for a model — the member it belongs to
/// is a prompt the strategy stores, which this emulator stores and reports but cannot carry
/// out. What a pass can compute without one is the conversation's own statements, from both
/// sides of it, which is the set those instructions select from; a strategy that asks for
/// less keeps its memories under its own name, so nothing a `SEMANTIC` or `SUMMARY` pass
/// writes is affected by it.
fn custom_memories(batch: &ExtractionBatch) -> Vec<ExtractedMemory> {
    statement_memories(batch, |_| true)
}

/// The things one turn's text states: the text cut into sentences, keeping the ones the
/// speaker asserts, and reading at most [`MAX_SENTENCES_SCANNED`] of them.
pub fn statements(text: &str) -> Vec<String> {
    sentences_upto(text, MAX_SENTENCES_SCANNED)
        .into_iter()
        .filter(|sentence| is_statement(sentence))
        .collect()
}

/// Whether a sentence states something the speaker asserted.
///
/// A question asks rather than states, and a fragment of fewer than [`MIN_STATEMENT_WORDS`]
/// words is a greeting or an acknowledgement, so neither is something a conversation stated.
fn is_statement(sentence: &str) -> bool {
    !sentence.ends_with('?') && sentence.split_whitespace().count() >= MIN_STATEMENT_WORDS
}

/// One turn's text cut into sentences: split after each `.`, `!` or `?`, each piece trimmed,
/// its terminator kept, and the empty pieces dropped — at most [`MAX_SENTENCES_SCANNED`] of
/// them, which is what a pass reads.
pub fn sentences(text: &str) -> Vec<String> {
    sentences_upto(text, MAX_SENTENCES_SCANNED)
}

/// The first `limit` sentences of `text`, after which the walk stops: `MessageText` allows up
/// to 5 MiB in ONE turn, so every reader of a turn carries a ceiling.
fn sentences_upto(text: &str, limit: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    for character in text.chars() {
        if out.len() >= limit {
            return out;
        }
        current.push(character);
        if matches!(character, '.' | '!' | '?') {
            let sentence = current.trim().to_string();
            if !sentence.is_empty() {
                out.push(sentence);
            }
            current.clear();
        }
    }
    let tail = current.trim().to_string();
    if !tail.is_empty() && out.len() < limit {
        out.push(tail);
    }
    out
}

/// Whether two memory texts state the same thing, which is what consolidation compares:
/// the analysed terms of each, so case and punctuation alone do not make a second fact.
pub fn same_statement(left: &str, right: &str) -> bool {
    tokenize(left) == tokenize(right)
}

/// Add the events `incoming` names to `stored`, "without duplicates" and inside
/// [`MAX_SOURCE_EVENT_IDS`].
fn merge_source_event_ids(stored: &mut Vec<String>, incoming: &[String]) {
    for event_id in incoming {
        if stored.len() >= MAX_SOURCE_EVENT_IDS {
            return;
        }
        if !stored.iter().any(|held| held == event_id) {
            stored.push(event_id.clone());
        }
    }
}

/// A memory text held to [`MAX_MEMORY_CONTENT_LEN`], cut on a character boundary.
fn capped(text: String) -> String {
    if text.chars().count() <= MAX_MEMORY_CONTENT_LEN {
        return text;
    }
    text.chars().take(MAX_MEMORY_CONTENT_LEN).collect()
}

/// How many messages this strategy accumulates before it extracts.
fn every_n_messages(configuration: &MemoryStrategyConfiguration) -> usize {
    configuration
        .extract_every_n_messages
        .and_then(|messages| usize::try_from(messages).ok())
        .filter(|&messages| messages > 0)
        .unwrap_or(DEFAULT_EXTRACT_EVERY_N_MESSAGES)
        .min(MAX_BATCH_MESSAGES)
}

/// How many tokens of conversation this strategy accumulates before it extracts, when it
/// bounds a batch by tokens at all: "Omit it to bound a batch only by
/// `extractEveryNMessages`, `idleTimeoutSeconds`, and the service's maximum batch size."
fn every_n_tokens(configuration: &MemoryStrategyConfiguration) -> Option<usize> {
    configuration
        .extract_every_n_tokens
        .and_then(|tokens| usize::try_from(tokens).ok())
        .filter(|&tokens| tokens > 0)
}

/// The longest idle span a strategy can ask for: `IdleTimeoutSeconds`'s modelled
/// `range {min: 1, max: 86400}`, restated in the member's doc as "from 1 to 86,400". A
/// configuration carrying more than the model allows is held to it here rather than letting
/// an out-of-range span reach the clock.
pub const MAX_IDLE_TIMEOUT_SECONDS: u64 = 86_400;

/// How long this strategy lets a conversation stay idle before it extracts what
/// accumulated.
fn idle_timeout(configuration: &MemoryStrategyConfiguration) -> Duration {
    let seconds = configuration
        .idle_timeout_seconds
        .and_then(|seconds| u64::try_from(seconds).ok())
        .filter(|&seconds| seconds > 0)
        .unwrap_or(DEFAULT_IDLE_TIMEOUT_SECONDS)
        .min(MAX_IDLE_TIMEOUT_SECONDS);
    Duration::from_secs(seconds)
}

/// When a conversation that goes quiet now is due to be extracted.
///
/// Saturating: a clock already so far ahead that the span does not fit leaves the batch due
/// at that instant rather than overflowing.
fn idle_due_from(now: SystemTime, configuration: &MemoryStrategyConfiguration) -> SystemTime {
    now.checked_add(idle_timeout(configuration)).unwrap_or(now)
}

/// Whether this strategy consolidates its memories: the `consolidationEnabled` doc, "When
/// omitted, the default depends on the strategy's type: on for `SEMANTIC` and `SUMMARY`, off
/// for `CUSTOM`."
fn consolidates(strategy: &MemoryStrategy) -> bool {
    strategy
        .configuration
        .as_ref()
        .and_then(|configuration| configuration.consolidation_enabled)
        .unwrap_or(matches!(strategy.r#type.as_str(), "SEMANTIC" | "SUMMARY"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A turn of `role` carrying `text`, submitted in `event_id`.
    fn turn(role: &str, text: &str, event_id: &str) -> PendingTurn {
        PendingTurn {
            role: role.to_string(),
            text: text.to_string(),
            event_id: event_id.to_string(),
        }
    }

    fn batch(turns: Vec<PendingTurn>) -> ExtractionBatch {
        ExtractionBatch {
            actor_id: "actor".to_string(),
            session_id: "session".to_string(),
            turns,
            metadata: BTreeMap::new(),
            idle_due: SystemTime::UNIX_EPOCH,
        }
    }

    fn strategy(memory_type: &str, prompt: Option<&str>) -> MemoryStrategy {
        MemoryStrategy {
            r#type: memory_type.to_string(),
            name: Some("strategy".to_string()),
            description: None,
            configuration: prompt.map(|prompt| MemoryStrategyConfiguration {
                extraction_prompt: Some(prompt.to_string()),
                ..MemoryStrategyConfiguration::default()
            }),
        }
    }

    /// Each row is one text the sentence cut covers; the rows differ along how the text
    /// terminates its sentences and how many it holds.
    #[test]
    fn sentences_are_cut_at_their_terminators() {
        let rows: [(&str, &str, &[&str]); 5] = [
            ("one sentence", "A cat sleeps.", &["A cat sleeps."]),
            (
                "two sentences",
                "A cat sleeps. A dog barks.",
                &["A cat sleeps.", "A dog barks."],
            ),
            ("no terminator", "A cat sleeps", &["A cat sleeps"]),
            (
                "mixed terminators",
                "Really?! It is true!",
                &["Really?", "!", "It is true!"],
            ),
            ("blank", "   ", &[]),
        ];
        for (case, text, expected) in rows {
            let cut = sentences(text);
            assert_eq!(
                cut,
                expected.iter().map(|part| part.to_string()).collect::<Vec<_>>(),
                "case {case:?}: expected {expected:?}, got {cut:?}"
            );
        }
    }

    /// A statement is something the speaker asserted: not a question, and not a fragment.
    #[test]
    fn only_asserted_sentences_are_statements() {
        let rows: [(&str, &str, &[&str]); 4] = [
            (
                "a stated fact",
                "My cat is named Biscuit.",
                &["My cat is named Biscuit."],
            ),
            ("a question", "What is my cat named?", &[]),
            ("an acknowledgement", "Sure.", &[]),
            (
                "a fact beside a question",
                "Who knows? My cat is four years old.",
                &["My cat is four years old."],
            ),
        ];
        for (case, text, expected) in rows {
            let kept = statements(text);
            assert_eq!(
                kept,
                expected.iter().map(|part| part.to_string()).collect::<Vec<_>>(),
                "case {case:?}: expected {expected:?}, got {kept:?}"
            );
        }
    }

    /// What each strategy type extracts from one conversation, and what it names as source.
    #[test]
    fn each_strategy_type_extracts_its_own_memories() {
        let turns = vec![
            turn(USER_ROLE, "My cat is named Biscuit.", "ev-1"),
            turn("ASSISTANT", "Biscuit sounds lovely.", "ev-2"),
        ];
        let semantic = extract_memories(&strategy("SEMANTIC", None), &batch(turns.clone()));
        assert_eq!(
            semantic.len(),
            1,
            "case SEMANTIC: expected the one stated fact, got {semantic:?}"
        );
        assert_eq!(
            semantic[0].content, "My cat is named Biscuit.",
            "case SEMANTIC: expected the user's statement, got {:?}",
            semantic[0].content
        );
        assert_eq!(
            semantic[0].source_event_ids,
            vec!["ev-1".to_string()],
            "case SEMANTIC: expected the user turn's event, got {:?}",
            semantic[0].source_event_ids
        );

        let summary = extract_memories(&strategy("SUMMARY", None), &batch(turns.clone()));
        assert_eq!(
            summary.len(),
            1,
            "case SUMMARY: expected one summary of the batch, got {summary:?}"
        );
        assert_eq!(
            summary[0].source_event_ids,
            vec!["ev-1".to_string(), "ev-2".to_string()],
            "case SUMMARY: expected both events, got {:?}",
            summary[0].source_event_ids
        );

        let custom = extract_memories(&strategy("CUSTOM", Some("Record the pets")), &batch(turns.clone()));
        assert_eq!(
            custom
                .iter()
                .map(|memory| memory.content.clone())
                .collect::<Vec<_>>(),
            vec![
                "My cat is named Biscuit.".to_string(),
                "Biscuit sounds lovely.".to_string(),
            ],
            "case CUSTOM: expected the conversation's statements, got {custom:?}"
        );

        let unmodelled = extract_memories(&strategy("OTHER", None), &batch(turns));
        assert!(
            unmodelled.is_empty(),
            "case unmodelled type: expected nothing extracted, got {unmodelled:?}"
        );
    }

    /// The idle span a strategy asks for is held to the range its own member publishes, so no
    /// configuration can put a batch's due instant out of the clock's reach.
    ///
    /// The rows are the member's published bounds (`IdleTimeoutSeconds`, "from 1 to 86,400"),
    /// one past the top of the range, the largest value the wire shape carries, a value the
    /// range excludes below, and an omitted member.
    #[test]
    fn the_idle_span_stays_inside_its_published_range() {
        let rows: [(&str, Option<i32>, u64); 6] = [
            ("omitted", None, DEFAULT_IDLE_TIMEOUT_SECONDS),
            ("the published minimum", Some(1), 1),
            (
                "the published maximum",
                Some(86_400),
                MAX_IDLE_TIMEOUT_SECONDS,
            ),
            (
                "one past the maximum",
                Some(86_401),
                MAX_IDLE_TIMEOUT_SECONDS,
            ),
            (
                "the largest value the shape carries",
                Some(i32::MAX),
                MAX_IDLE_TIMEOUT_SECONDS,
            ),
            ("below the range", Some(-1), DEFAULT_IDLE_TIMEOUT_SECONDS),
        ];
        for (case, seconds, expected) in rows {
            let configuration = MemoryStrategyConfiguration {
                idle_timeout_seconds: seconds,
                ..MemoryStrategyConfiguration::default()
            };
            assert_eq!(
                idle_timeout(&configuration).as_secs(),
                expected,
                "case {case:?}: expected an idle span of {expected} seconds, got {}",
                idle_timeout(&configuration).as_secs()
            );
            let due = idle_due_from(SystemTime::UNIX_EPOCH, &configuration);
            assert!(
                due > SystemTime::UNIX_EPOCH,
                "case {case:?}: expected a due instant ahead of the call, got {due:?}"
            );
        }
    }

    /// A pass over more text than any one memory plane should absorb stays inside the    /// ceilings it carries, so one call's extraction work is bounded by them.
    #[test]
    fn one_pass_stays_inside_its_ceilings() {
        let text: String = (0..MAX_MEMORIES_PER_PASS * 4)
            .map(|index| format!("Fact number {index} is recorded. "))
            .collect();
        let extracted = extract_memories(
            &strategy("SEMANTIC", None),
            &batch(vec![turn(USER_ROLE, &text, "ev-1")]),
        );
        assert_eq!(
            extracted.len(),
            MAX_MEMORIES_PER_PASS,
            "case one pass: expected at most {MAX_MEMORIES_PER_PASS} memories, got {}",
            extracted.len()
        );
        assert!(
            sentences(&text).len() <= MAX_SENTENCES_SCANNED,
            "case one pass: expected at most {MAX_SENTENCES_SCANNED} sentences read, got {}",
            sentences(&text).len()
        );
    }

    /// A strategy's own configuration decides when a batch is extracted, and an omitted
    /// member takes the member's documented default.
    #[test]
    fn triggers_come_from_the_strategy_configuration() {
        let rows: [(&str, MemoryStrategyConfiguration, usize, bool); 4] = [
            (
                "the documented default of 12 messages",
                MemoryStrategyConfiguration::default(),
                11,
                false,
            ),
            (
                "the documented default reached",
                MemoryStrategyConfiguration::default(),
                12,
                true,
            ),
            (
                "an explicit message trigger",
                MemoryStrategyConfiguration {
                    extract_every_n_messages: Some(2),
                    ..MemoryStrategyConfiguration::default()
                },
                2,
                true,
            ),
            (
                "a token trigger",
                MemoryStrategyConfiguration {
                    extract_every_n_tokens: Some(4),
                    ..MemoryStrategyConfiguration::default()
                },
                2,
                true,
            ),
        ];
        for (case, configuration, turn_count, expected) in rows {
            let accumulated = batch(
                (0..turn_count)
                    .map(|index| turn(USER_ROLE, "A cat sleeps here.", &format!("ev-{index}")))
                    .collect(),
            );
            assert_eq!(
                accumulated.trigger_reached(&configuration),
                expected,
                "case {case:?}: expected trigger_reached {expected} for {turn_count} turns, got {}",
                accumulated.trigger_reached(&configuration)
            );
        }
    }
}
