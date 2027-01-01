// SPDX-License-Identifier: CC0-1.0

//! Deciding WHICH published messages a subscription with a filter policy receives.
//!
//! "FilterPolicy – The simple JSON object that lets your subscriber receive only a
//! subset of messages, rather than receiving every message published to the topic"
//! (`SubscribeInput$Attributes` doc), applied to the part of the message the
//! subscription's scope names: "MessageAttributes (default) – The filter is applied on
//! the message attributes. MessageBody – The filter is applied on the message body"
//! (`GetSubscriptionAttributesResponse$Attributes` doc).
//!
//! A policy is an object of PROPERTIES; a message satisfies it when EVERY property the
//! policy names is satisfied, and a property is satisfied when ANY of the conditions
//! listed for it holds — the matching Amazon SNS documents for its filter policies. The
//! grammar is Amazon's own and no crate implements it, so it is read here: a condition
//! is a value to equal, or one of the documented operator objects (`prefix`, `suffix`,
//! `equals-ignore-case`, `wildcard`, `anything-but`, `numeric`, `cidr`, `exists`, `$or`).
//!
//! Nothing here reads the subscription's own records: the decision is a function of the
//! stored policy, the stored scope and the published message, so the same message is
//! admitted or withheld however the two attributes came to be stored — a scope written
//! before the policy it governs included.
//!
//! What READING a policy can cost, and what it can reach. A policy is caller-supplied
//! text, so both the reading below and the matching are bounded, and neither can reach
//! anything but the document in front of it:
//!
//! * the document is at most the per-record attribute ceiling
//!   ([`super::MAX_ATTRIBUTE_BYTES_PER_RECORD`]), checked before it is stored, and it is
//!   parsed by `serde_json` — whose own recursion limit is what bounds how deeply the
//!   walks below can nest;
//! * the matching walk is bounded a second time, by depth ([`MAX_FILTER_POLICY_DEPTH`])
//!   and by a per-request comparison budget ([`MAX_FILTER_MATCH_COMPARISONS`]), and a
//!   policy past the published key and combination limits is refused at the write rather
//!   than matched;
//! * the operators are a CLOSED list of the eight the service documents plus the one
//!   relationship it names ([`OPERATORS`], [`OR_OPERATOR`]): a condition is read by this
//!   walker alone, so no part of a policy names anything to call, load or evaluate, and
//!   nothing here opens a socket, a process, a file or an environment lookup.

use std::borrow::Cow;
use std::collections::HashMap;

use serde_json::Value;

use super::{
    reported_filter_policy_scope, structured_message_body, PublishedMessage, SubscriptionRecord,
    FILTER_POLICY_ATTRIBUTE, MESSAGE_BODY_FILTER_POLICY_SCOPE,
};
use crate::ops::types::MessageAttributeValue;

/// How deep a filter policy is matched: a policy scoped to the message body may name a
/// property inside a property, and this bounds how far such a path is followed.
///
/// A policy document is caller-supplied and may nest as deeply as its JSON does, so the
/// walk is bounded rather than recursive without limit. Amazon SNS publishes a limit of
/// five nesting levels for a policy scoped to the message body, which this leaves room
/// for.
const MAX_FILTER_POLICY_DEPTH: usize = 8;

/// How many VALUES of one property the matching reads.
///
/// A property may hold a list — a `String.Array` message attribute, a JSON array in the
/// body — whose length the publishing caller chooses, bounded otherwise only by the
/// topic's message-size ceiling. This is the emulator's own ceiling on how many of those
/// values one property contributes to the matching, so the values one message can make the
/// matcher walk (and copy) are bounded by a constant rather than by the message size
/// multiplied by the subscription count. It is far above the handful of values a filter
/// policy is written against.
const MAX_VALUES_PER_PROPERTY: usize = 256;

/// How many condition-versus-value comparisons ONE request may spend on filter matching,
/// across every message it publishes and every subscription of the topic.
///
/// The cost of matching is a PRODUCT — the conditions a stored policy lists, the values a
/// published message holds for that property, the OPTIONS or relations one condition's
/// operator argument lists, the subscriptions of the topic and the entries of a batch — and
/// each factor is caller-chosen, so bounding them one by one does not bound the work. This
/// is what bounds how MANY comparisons that product comes to; what each of them READS is
/// bounded by [`MAX_FILTER_MATCH_BYTES`] beside it, exactly as `crate::ops::publish` bounds
/// its fan-out by a delivery count and a byte count together. It is set far above what any
/// realistic policy against a realistic message costs (a handful of conditions against a
/// handful of values, per subscriber).
pub const MAX_FILTER_MATCH_COMPARISONS: usize = 20_000;

/// How many BYTES of policy and message ONE request may compare while matching, across
/// every message it publishes and every subscription of the topic.
///
/// A counted comparison is not a constant amount of work: a string operator reads its
/// argument and the value it judges, both of them caller-chosen and bounded only by the
/// topic's message-size ceiling and the subscription's attribute ceiling. A count alone
/// would therefore admit a comparison count's worth of MESSAGE-SIZED reads, so the bytes
/// those comparisons read are capped as well. It is set far above what a realistic fan-out
/// reads — a message at the largest size SNS accepts, judged by every subscriber of a topic
/// — so no legitimate publish is withheld for want of it.
pub const MAX_FILTER_MATCH_BYTES: usize = 8 * 1024 * 1024;

/// What one request has left to spend on filter matching.
///
/// ONE budget for the whole request, spent across every message and every subscription:
/// that is what caps the product above rather than each factor on its own. A subscription
/// the budget runs out on is left out of the delivery — a filter that was not applied must
/// never be read as a filter that matched — and the exhaustion is logged once.
#[derive(Debug, Default)]
pub struct MatchBudget {
    comparisons: usize,
    bytes: usize,
    exhausted: bool,
}

impl MatchBudget {
    /// A fresh budget: [`MAX_FILTER_MATCH_COMPARISONS`] comparisons reading at most
    /// [`MAX_FILTER_MATCH_BYTES`] bytes.
    pub fn new() -> Self {
        Self::default()
    }

    /// Charge `comparisons`: `false` once the budget is spent, in which case nothing more
    /// is matched.
    fn charge(&mut self, comparisons: usize) -> bool {
        let spent = self.comparisons.saturating_add(comparisons);
        if spent > MAX_FILTER_MATCH_COMPARISONS {
            return self.exhaust();
        }
        self.spend(|budget| budget.comparisons = spent)
    }

    /// Charge the `bytes` one comparison reads of the policy and of the message.
    fn charge_bytes(&mut self, bytes: usize) -> bool {
        let spent = self.bytes.saturating_add(bytes);
        if spent > MAX_FILTER_MATCH_BYTES {
            return self.exhaust();
        }
        self.spend(|budget| budget.bytes = spent)
    }

    /// Record what a charge spent, unless an earlier one already ran out.
    ///
    /// Spent is spent: once a charge has failed, every later one fails too, however small.
    /// Otherwise a request that ran out on a long comparison would go on answering the
    /// short ones, and a filter applied to part of a message would decide delivery.
    fn spend(&mut self, record: impl FnOnce(&mut Self)) -> bool {
        if self.exhausted {
            return false;
        }
        record(self);
        true
    }

    /// Note that the request has run out, once, and report the failed charge.
    fn exhaust(&mut self) -> bool {
        if !self.exhausted {
            self.exhausted = true;
            ::tracing::warn!(
                comparisons = MAX_FILTER_MATCH_COMPARISONS,
                bytes = MAX_FILTER_MATCH_BYTES,
                "this request reached the emulator's filter-matching budget; the \
                 remaining filtered subscriptions of the topic are not delivered to"
            );
        }
        false
    }

    /// Whether this request has run out of matching budget.
    ///
    /// A NEGATED condition needs this: `anything-but` holds when its argument does NOT
    /// match, and a match that stopped for want of budget is not evidence that it does not
    /// match — so the exhaustion has to withhold the message rather than invert into an
    /// admission.
    fn stopped(&self) -> bool {
        self.exhausted
    }
}

/// The operator that matches the beginning of a string value.
const PREFIX_OPERATOR: &str = "prefix";

/// The operator that matches the end of a string value.
const SUFFIX_OPERATOR: &str = "suffix";

/// The operator that matches a string value without regard to case.
const EQUALS_IGNORE_CASE_OPERATOR: &str = "equals-ignore-case";

/// The sentence the reader states for an `equals-ignore-case` whose argument is not a
/// string.
///
/// A case-folded equality compares TEXT, so its pattern is text: the service states that
/// rule for the match type alone, naming neither the property the condition sits under nor
/// the operand it rejected — exactly as it states the rule for the affix patterns
/// ([`AFFIX_NOT_A_STRING`]) and for a presence test's flag ([`EXISTS_NOT_BOOLEAN`]).
/// Recorded behaviour: a `FilterPolicy` whose `equals-ignore-case` carries a number is
/// refused `400` / `InvalidParameter` with this reason and the position the reader stopped
/// at.
const EQUALS_IGNORE_CASE_NOT_A_STRING: &str = "equals-ignore-case match pattern must be a string";

/// The operator that matches a string value against a PATTERN: "wildcard matching" (Amazon
/// SNS Developer Guide, "Amazon SNS subscription filter policy"), whose argument is the
/// pattern the value has to match, with `*` standing for any run of characters. The
/// comparison itself is [`::service_common::event_pattern::matches_wildcard`], the tree's one
/// reading of that pattern form, because the same wildcard grammar decides an EventBridge
/// event pattern.
const WILDCARD_OPERATOR: &str = "wildcard";

/// The operator that matches every value but the ones it names.
const ANYTHING_BUT_OPERATOR: &str = "anything-but";

/// The operator that compares a numeric value against a list of relations.
const NUMERIC_OPERATOR: &str = "numeric";

/// The operator that matches an IP ADDRESS against a network: "IP address matching" (Amazon
/// SNS Developer Guide, "Amazon SNS subscription filter policy"), whose argument is the CIDR
/// block the address has to lie in. The comparison itself is
/// [`super::message_filter::matches_cidr`], because an address in a network is not a string
/// comparison.
const CIDR_OPERATOR: &str = "cidr";

/// The operator that matches on a property being present, or being absent.
const EXISTS_OPERATOR: &str = "exists";

/// The operator that holds when ANY of the policies it lists holds.
///
/// `pub(super)` because WHERE a policy nests is decided over the same relationship: the
/// branches a `$or` lists are policies of their own, so a property inside one of them is as
/// nested as a property at the document's root ([`super::filter_policy_is_nested`]).
pub(super) const OR_OPERATOR: &str = "$or";

/// Every operator the grammar above defines, which is also the vocabulary a policy is
/// WRITTEN against: a condition naming anything else names a match SNS does not perform.
const OPERATORS: &[&str] = &[
    PREFIX_OPERATOR,
    SUFFIX_OPERATOR,
    EQUALS_IGNORE_CASE_OPERATOR,
    WILDCARD_OPERATOR,
    ANYTHING_BUT_OPERATOR,
    NUMERIC_OPERATOR,
    CIDR_OPERATOR,
    EXISTS_OPERATOR,
];

/// The relations a `numeric` condition compares with, each taking one operand after it.
const NUMERIC_RELATIONS: &[&str] = &["=", "<", "<=", ">", ">="];

/// How many property names ONE filter policy may name, nesting included: the published
/// filter policy constraint, which counts a nested property's leaf name as one whatever
/// level it sits at (Amazon SNS Developer Guide, "Amazon SNS subscription filter
/// policies", filter policy constraints).
pub const MAX_FILTER_POLICY_KEYS: usize = 5;

/// How many BYTES one filter policy document may hold: the published size of a subscription
/// filter policy (256 KiB, Amazon SNS Developer Guide, "Amazon SNS subscription filter
/// policies", filter policy constraints), measured in UTF-8 bytes of the document as the
/// caller sent it.
///
/// A document at the ceiling is stored and one byte past it is refused, with the policy the
/// subscription already holds left in place.
pub const MAX_FILTER_POLICY_BYTES: usize = 256 * 1024;

/// The WHOLE message a filter policy past [`MAX_FILTER_POLICY_BYTES`] is refused with, or
/// `None` when the document fits.
///
/// The size is a fact about the document rather than about what it says, so it is judged
/// before the document is parsed at all: a value past the ceiling is refused for its size
/// whether or not it reads as a policy. The sentence names the attribute whose value was
/// measured, the ceiling and the encoding the bytes are counted in, and nothing of the
/// document; it is reported under the member the write arrived in
/// ([`super::AttributeMember::refusal`]) exactly as every other refusal of an attribute's
/// value is — a document carried in the `Attributes` MAP of a `Subscribe` is told which
/// member of the request holds the value at fault, while one given the attribute BY NAME
/// needs no such frame.
///
/// Shared by every operation that writes a `FilterPolicy`, so a document one call accepts
/// cannot be one another refuses.
pub fn size_refusal(document: &str, member: super::AttributeMember) -> Option<String> {
    (document.len() > MAX_FILTER_POLICY_BYTES).then(|| {
        member.refusal(
            FILTER_POLICY_ATTRIBUTE,
            &format!(
                "must be at most {MAX_FILTER_POLICY_BYTES} bytes long in UTF-8 encoding"
            ),
        )
    })
}

/// How many combinations of values ONE filter policy may come to — the product of the
/// conditions its properties list, which is what the published constraint bounds (Amazon
/// SNS Developer Guide, "Amazon SNS subscription filter policies", filter policy
/// constraints).
pub const MAX_FILTER_POLICY_COMBINATIONS: usize = 150;

/// How many WILDCARDS one pattern of a filter policy may carry.
///
/// A `wildcard` pattern is matched by walking the value once per run the pattern splits it
/// into, so the wildcards of one pattern are a factor of what matching it costs, and SNS
/// caps that factor per pattern: a pattern at the cap is stored and filters, and one past
/// it is refused. Recorded behaviour: a `FilterPolicy` whose pattern carries four
/// wildcards is refused `400` / `InvalidParameter`, where the same policy with three keeps
/// filtering.
pub const MAX_WILDCARDS_PER_PATTERN: usize = 3;

/// How many wildcard-complexity POINTS one filter policy may come to
/// ([`wildcard_complexity`] says what a policy scores).
///
/// The cost of matching a property's patterns is their wildcards multiplied by how many
/// patterns there are, and a policy's cost is that score summed over its properties; SNS
/// caps the total, so a policy at the cap is stored and one past it is refused. Recorded
/// behaviour: eleven single-wildcard patterns on one property (121 points) and
/// seven-and-eight patterns over two properties (113 points) are refused, where ten on one
/// property (100 points) are accepted.
pub const MAX_WILDCARD_COMPLEXITY_POINTS: usize = 100;

/// The sentence SNS refuses a policy past [`MAX_WILDCARD_COMPLEXITY_POINTS`] with: the
/// condition alone, with neither the score nor the cap in it.
const WILDCARD_COMPLEXITY_TOO_HIGH_REASON: &str = "Wildcard complexity too high";

/// The sentence SNS refuses a single pattern past [`MAX_WILDCARDS_PER_PATTERN`] with: the
/// same condition, with the clause that says which of the two wildcard limits was crossed.
const WILDCARD_PATTERN_TOO_COMPLEX_REASON: &str =
    "Wildcard complexity too high: pattern exceeds maximum allowed wildcards";

/// Why a filter policy document is not one SNS would apply: the reason, and WHICH layer
/// of the service refused it.
///
/// A GRAMMAR fault is the policy reader's own — it names the condition it could not read
/// and where in the document that condition ends, bar a condition that reads but states a
/// match the service does not make of it, whose own rule stands alone
/// ([`mask_bits_reason`]) — and a LIMIT is the service's constraint on the policy as a
/// whole. Each one's sentence stands as that layer words it, and the member the document
/// arrived in frames it ([`super::AttributeMember`]), so which layer refused the document
/// is read off the sentence and never off the frame.
#[derive(Debug, Clone)]
pub enum DocumentFault {
    /// The reader would not make a policy of the document.
    Grammar(String),
    /// The policy is past one of the published filter-policy constraints.
    Limit(String),
    /// A constraint SNS states as a WHOLE SENTENCE of its own rather than about the value
    /// of the attribute that carried the document, so it takes no attribute frame — only
    /// the member it is reported under frames it
    /// ([`super::AttributeMember::whole_sentence_refusal`]).
    Sentence(String),
}

/// The fault a filter policy document carries, or `None` when SNS would apply it.
///
/// A stored policy decides, for the life of the subscription, which messages its
/// endpoint receives, so the document is judged against the GRAMMAR the matching reads
/// ([`matches_policy`]) and against the two published constraints on its size: a
/// condition naming an operator this grammar has no reading for would silently withhold
/// every message, and a policy past the key or combination limit is one the service does
/// not accept at all.
///
/// Shared by every operation that writes a `FilterPolicy`
/// ([`super::subscription_attribute_refusal`]), so a document `Subscribe` accepts cannot
/// be one `SetSubscriptionAttributes` refuses.
pub fn document_fault(document: &str) -> Option<DocumentFault> {
    let Ok(Value::Object(properties)) = serde_json::from_str::<Value>(document) else {
        // The two faults a document can have before its grammar is read — it does not
        // parse, or it is not an object — are reported by the caller, which states SNS's
        // own sentence for each.
        return None;
    };
    let policy = Value::Object(properties);
    // The diagnostic a grammar fault carries names the policy as the READER holds it —
    // the document re-serialized from the tree the parse produced — rather than the
    // caller's own spacing, so the position it names is a position in that text.
    let source = serde_json::to_string(&policy).unwrap_or_else(|_| document.to_string());
    let mut keys = 0;
    if let Some(reason) = policy_refusal(&policy, &source, &[], &mut keys) {
        return Some(DocumentFault::Grammar(reason));
    }
    if keys > MAX_FILTER_POLICY_KEYS {
        return Some(DocumentFault::Limit(format!(
            "Filter policy can not have more than {MAX_FILTER_POLICY_KEYS} keys"
        )));
    }
    (combinations(&policy, 1) > MAX_FILTER_POLICY_COMBINATIONS)
        .then(|| DocumentFault::Limit("Filter policy is too complex".to_string()))
        .or_else(|| wildcard_complexity_fault(&policy))
}

/// The fault the policy's WILDCARD patterns carry, or `None` when they are inside both
/// published wildcard limits.
///
/// The narrower limit first: one pattern carries at most [`MAX_WILDCARDS_PER_PATTERN`]
/// wildcards, and the policy as a whole scores at most
/// [`MAX_WILDCARD_COMPLEXITY_POINTS`] points. SNS states each as a sentence of its own,
/// so neither takes the attribute frame a reader diagnostic carries.
fn wildcard_complexity_fault(policy: &Value) -> Option<DocumentFault> {
    let scored = wildcard_complexity(policy);
    if scored.widest_pattern > MAX_WILDCARDS_PER_PATTERN {
        return Some(DocumentFault::Sentence(
            WILDCARD_PATTERN_TOO_COMPLEX_REASON.to_string(),
        ));
    }
    (scored.points > MAX_WILDCARD_COMPLEXITY_POINTS)
        .then(|| DocumentFault::Sentence(WILDCARD_COMPLEXITY_TOO_HIGH_REASON.to_string()))
}

/// What the wildcard patterns of one policy come to: the points they score together, and
/// the most wildcards any ONE of them carries.
#[derive(Debug, Default, Clone, Copy)]
struct WildcardComplexity {
    /// The policy's score, summed over its properties.
    points: usize,
    /// The widest single pattern, counted in wildcards.
    widest_pattern: usize,
}

impl WildcardComplexity {
    /// Two parts of one policy taken together: their points add up, and the widest pattern
    /// of the two is the widest pattern of both.
    fn joined(self, other: Self) -> Self {
        Self {
            points: self.points.saturating_add(other.points),
            widest_pattern: self.widest_pattern.max(other.widest_pattern),
        }
    }
}

/// How complex the wildcard patterns of `policy` are.
///
/// A property scores the wildcards its patterns carry MULTIPLIED by how many patterns it
/// lists — matching a property walks every one of its conditions, so its patterns and
/// their wildcards are both factors of what it costs — and a policy scores the sum over
/// its properties. A nested policy's properties are scored as the properties they are and
/// the alternatives of a `$or` as the policies they are, so where in the document a
/// pattern sits does not change what it scores. A condition carrying no wildcard pattern
/// scores nothing and is no pattern of the property either.
fn wildcard_complexity(policy: &Value) -> WildcardComplexity {
    let Value::Object(properties) = policy else {
        return WildcardComplexity::default();
    };
    properties
        .iter()
        .map(|(name, conditions)| match conditions {
            Value::Array(alternatives) if name == OR_OPERATOR => alternatives
                .iter()
                .map(wildcard_complexity)
                .fold(WildcardComplexity::default(), WildcardComplexity::joined),
            Value::Object(_) => wildcard_complexity(conditions),
            Value::Array(conditions) => property_wildcard_complexity(conditions),
            _ => WildcardComplexity::default(),
        })
        .fold(WildcardComplexity::default(), WildcardComplexity::joined)
}

/// What ONE property's condition list scores: the wildcards its patterns carry, multiplied
/// by how many of its conditions carry a pattern at all.
fn property_wildcard_complexity(conditions: &[Value]) -> WildcardComplexity {
    let patterns: Vec<usize> = conditions
        .iter()
        .map(condition_wildcards)
        .filter(|wildcards| *wildcards > 0)
        .collect();
    WildcardComplexity {
        points: patterns
            .iter()
            .fold(0usize, |total, pattern| total.saturating_add(*pattern))
            .saturating_mul(patterns.len()),
        widest_pattern: patterns.iter().copied().max().unwrap_or(0),
    }
}

/// How many wildcards ONE condition carries: those of its `wildcard` pattern, a NEGATED
/// pattern's included — `anything-but` is the one operator the grammar nests another
/// inside — and none for a condition that is no wildcard pattern.
fn condition_wildcards(condition: &Value) -> usize {
    let Value::Object(operator) = condition else {
        return 0;
    };
    operator
        .iter()
        .map(|(name, argument)| match name.as_str() {
            WILDCARD_OPERATOR => wildcards_of(argument),
            ANYTHING_BUT_OPERATOR => condition_wildcards(argument),
            _ => 0,
        })
        .fold(0usize, usize::saturating_add)
}

/// The wildcards a `wildcard` argument carries: those of the pattern, or of each pattern of
/// a list of them.
fn wildcards_of(argument: &Value) -> usize {
    match argument {
        Value::String(pattern) => pattern.matches(WILDCARD_CHARACTER).count(),
        Value::Array(patterns) => patterns
            .iter()
            .map(wildcards_of)
            .fold(0usize, usize::saturating_add),
        _ => 0,
    }
}

/// The character a `wildcard` pattern stands a run of characters with.
const WILDCARD_CHARACTER: char = '*';

/// The sentence the policy reader states for a condition value that is none of the
/// values a match takes.
const MATCH_VALUE_REASON: &str = "Match value must be String, number, true, false, or null";

/// The sentence the reader states for an object naming more than one match type, and for
/// one naming none.
const ONE_MATCH_TYPE_ONLY: &str = "Only one key allowed in match expression";
const EMPTY_OBJECT: &str = "Empty objects are not allowed";

/// The sentence the reader states for a list with nothing in it to match.
const EMPTY_ARRAY: &str = "Empty arrays are not allowed";

/// The sentence the reader states for an `exists` whose argument is not a flag.
const EXISTS_NOT_BOOLEAN: &str = "exists match pattern must be either true or false.";

/// The sentence the reader states for a `prefix` or a `suffix` whose argument is not a
/// string.
///
/// An affix is matched against the START or the END of a value's text, so the pattern is
/// text: the service states the rule for the two affix match types together, naming
/// neither the property the condition sits under nor the operand it rejected, exactly as
/// it states the rule for a presence test's flag ([`EXISTS_NOT_BOOLEAN`]). Recorded
/// behaviour: a `FilterPolicy` whose negated `suffix` carries a number is refused `400` /
/// `InvalidParameter` with this reason and the position the reader stopped at.
const AFFIX_NOT_A_STRING: &str = "prefix/suffix match pattern must be a string";

/// How much of the value a refusal names the reader had consumed when it refused — which
/// is what decides the position the diagnostic reports.
///
/// Reading the member NAME that introduces a value consumes the colon after the name and
/// the value's first character as well, so a refusal about the name stands one character
/// into the value; a refusal decided from the value's own TYPE had read its opening token
/// alone.
#[derive(Debug, Clone, Copy)]
enum Read {
    /// One character into the value, where reading its member name leaves the reader.
    Entered,
    /// Its opening token: a string's opening quote, an object's or a list's bracket, or
    /// the whole of any other scalar, which is one token.
    Opening,
    /// All of it, up to and past its closing token: what a refusal that had to read the
    /// node's CONTENT had read.
    Whole,
}

/// One step from the policy's root to one of its nodes, as the walk over the text the
/// reader holds follows it.
#[derive(Debug, Clone)]
enum Step {
    /// The value of the member with this name.
    Key(String),
    /// The member of a list at this position.
    Index(usize),
}

/// `path` with `step` after it: the path to a child of the node `path` names.
fn stepped(path: &[Step], step: Step) -> Vec<Step> {
    let mut steps = path.to_vec();
    steps.push(step);
    steps
}

/// The offset in `source` the reader stands at, having walked to the node `path` names
/// and consumed `read` of it.
///
/// The position a diagnostic reports is a fact about the TEXT rather than about the
/// parse tree, so the walk needs each node's own characters — which is what
/// `serde_json`'s `RawValue` is: a node read as a WINDOW onto the text it came from, so
/// where that window begins is where the node begins.
fn offset_of(source: &str, path: &[Step], read: Read) -> Option<usize> {
    let mut node: &serde_json::value::RawValue = serde_json::from_str(source).ok()?;
    for step in path {
        node = match step {
            Step::Index(index) => {
                serde_json::from_str::<Vec<&serde_json::value::RawValue>>(node.get())
                    .ok()?
                    .get(*index)
                    .copied()?
            }
            Step::Key(key) => serde_json::from_str::<
                std::collections::BTreeMap<String, &serde_json::value::RawValue>,
            >(node.get())
            .ok()?
            .remove(key.as_str())?,
        };
    }
    let text = node.get();
    let start = offset_in(source, text)?;
    Some(match read {
        Read::Entered => start + text.chars().next().map_or(0, char::len_utf8),
        // A string is read as far as its opening quote and an object or a list as far as
        // its bracket; every other value is a single token, so reading it at all reads
        // the whole of it.
        Read::Opening => match text.as_bytes().first() {
            Some(b'"' | b'{' | b'[') => start + 1,
            _ => start + text.len(),
        },
        Read::Whole => start + text.len(),
    })
}

/// The byte offset at which `window` sits inside `text`, or `None` when it is not a
/// slice of it: both are slices of the one string, so the offset is the distance between
/// where they start.
fn offset_in(text: &str, window: &str) -> Option<usize> {
    let offset = (window.as_ptr() as usize).checked_sub(text.as_ptr() as usize)?;
    offset
        .checked_add(window.len())
        .filter(|end| *end <= text.len())
        .map(|_| offset)
}

/// The location clause a diagnostic carries for the node `path` names in `source`, with
/// `read` of it consumed.
///
/// The position is a position in the TEXT the reader holds — `source`, the policy as the
/// parse re-serialized it — and the clause names that text, so a caller reading the
/// clause can find the character the reader stopped on. A node the walk cannot follow
/// leaves the position at the end of what was read, which is the honest answer rather
/// than an invented position.
fn location(source: &str, path: &[Step], read: Read) -> String {
    let offset = offset_of(source, path, read).unwrap_or(source.len());
    let before = source.get(..offset).unwrap_or(source);
    let line = 1 + before.matches('\n').count();
    let last = before.rsplit_once('\n').map_or(before, |(_, after)| after);
    let column = 1 + last.chars().count();
    format!(
        "\n at {}",
        ::service_common::json_parse_fault::location_clause(
            &format!("(String)\"{source}\""),
            line,
            column,
        )
    )
}

/// Why one level of a policy is not one SNS would apply, or `None` when it is — counting
/// the property names it carries into `keys` as it goes.
///
/// `source` is the text the reader holds, which a diagnostic names a position in, and
/// `path` names this level in it. The walk nests as deep as the policy does, which the
/// parse that produced it already bounds: `serde_json` refuses a document nested past
/// its own recursion limit, so no accepted document reaches this deeper than that.
fn policy_refusal(
    policy: &Value,
    source: &str,
    path: &[Step],
    keys: &mut usize,
) -> Option<String> {
    let Value::Object(properties) = policy else {
        return Some(format!(
            "{MATCH_VALUE_REASON}{}",
            location(source, path, Read::Opening)
        ));
    };
    for (name, conditions) in properties {
        let at = stepped(path, Step::Key(name.clone()));
        if name == OR_OPERATOR {
            // "$or" holds when any of the policies it lists holds, so its argument is a
            // list of policies, each judged as a policy of its own. It is the ONE
            // relationship the grammar names: every other member is a property, whose
            // list is read as conditions.
            let Value::Array(alternatives) = conditions else {
                return Some(format!(
                    "\"{name}\" must be an object or an array{}",
                    location(source, &at, Read::Opening)
                ));
            };
            // The relationship holds when one of SEVERAL policies does, so a list with
            // fewer than two names no alternative to choose between.
            if alternatives.len() < 2 {
                return Some(format!(
                    "There must have at least 2 Objects in {name} relationship.{}",
                    location(source, &at, Read::Whole)
                ));
            }
            for (index, alternative) in alternatives.iter().enumerate() {
                let branch = stepped(&at, Step::Index(index));
                if let Some(reason) = policy_refusal(alternative, source, &branch, keys) {
                    return Some(reason);
                }
            }
            continue;
        }
        match conditions {
            // A property whose value is an object is a NESTED policy, applied to the
            // object that property holds; its own leaf names are counted, not this one.
            Value::Object(nested) => {
                if nested.is_empty() {
                    return Some(format!(
                        "{EMPTY_OBJECT}{}",
                        location(source, &at, Read::Whole)
                    ));
                }
                if let Some(reason) = policy_refusal(conditions, source, &at, keys) {
                    return Some(reason);
                }
            }
            Value::Array(conditions) => {
                *keys += 1;
                if conditions.is_empty() {
                    return Some(format!(
                        "{EMPTY_ARRAY}{}",
                        location(source, &at, Read::Whole)
                    ));
                }
                for (index, condition) in conditions.iter().enumerate() {
                    let term = stepped(&at, Step::Index(index));
                    if let Some(reason) = condition_refusal(condition, source, &term, name) {
                        return Some(reason);
                    }
                }
            }
            // A property's value is the list of conditions to match it against, or the
            // nested policy its own properties are matched by: a value that is neither
            // names no match at all.
            _ => {
                return Some(format!(
                    "\"{name}\" must be an object or an array{}",
                    location(source, &at, Read::Opening)
                ))
            }
        }
    }
    None
}

/// Why one condition of the property `field` is not one SNS would apply, or `None` when
/// it is: a bare value to equal, or an operator object of the documented vocabulary
/// whose argument the operator can read. `path` names the condition itself.
fn condition_refusal(
    condition: &Value,
    source: &str,
    path: &[Step],
    field: &str,
) -> Option<String> {
    let operator = match condition {
        Value::String(_) | Value::Number(_) | Value::Bool(_) | Value::Null => return None,
        Value::Object(operator) => operator,
        _ => {
            return Some(format!(
                "{MATCH_VALUE_REASON}{}",
                location(source, path, Read::Opening)
            ))
        }
    };
    let Some((name, argument)) = operator.iter().next() else {
        return Some(format!(
            "{EMPTY_OBJECT}{}",
            location(source, path, Read::Whole)
        ));
    };
    if operator.len() != 1 {
        // The reader finds this out on the SECOND match type the object names, having
        // read that name and entered its argument.
        let second = operator.keys().nth(1).map_or(name.clone(), String::clone);
        let at = stepped(path, Step::Key(second));
        return Some(format!(
            "{ONE_MATCH_TYPE_ONLY}{}",
            location(source, &at, Read::Entered)
        ));
    }
    let at = stepped(path, Step::Key(name.clone()));
    if !OPERATORS.contains(&name.as_str()) {
        // SNS names the match type it does not implement and where the reader stood when
        // it found that out: it had entered the argument the name introduced.
        return Some(format!(
            "Unrecognized match type {name}{}",
            location(source, &at, Read::Opening)
        ));
    }
    argument_refusal(name, argument, source, &at, field)
}

/// The operators `anything-but` may negate: the STRING match types, which are the ones
/// the service negates — a negated condition excludes the values a string pattern picks
/// out, and the match types that are not string patterns (a network, a numeric range, a
/// property's presence, another negation) name nothing `anything-but` excludes. This is
/// the one place the grammar admits an operator inside an operator, so it is also the
/// one place a name of the vocabulary can still be unsupported.
///
/// The set is the tree's one reading of that grammar
/// ([`::service_common::event_pattern::NEGATABLE_FILTERS`]), which the same negation in an
/// EventBridge event pattern is read by, so the two cannot drift.
const NEGATABLE_OPERATORS: &[&str] = ::service_common::event_pattern::NEGATABLE_FILTERS;

/// A policy value as a refusal spells it back: a string as its own text, and anything
/// else as the JSON it is.
fn spelled_out(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_string)
}

/// Why `argument` is not an argument the operator `name` can read, or `None` when it is.
///
/// `path` names the argument in `source`, and `field` is the property the operator was
/// found under — the reader names both in what it states, so a caller can find the
/// condition to change.
fn argument_refusal(
    name: &str,
    argument: &Value,
    source: &str,
    path: &[Step],
    field: &str,
) -> Option<String> {
    // A type the operator does not take is decided from the argument's opening token
    // alone, which is as much of it as the reader had read.
    let bad = |what: &str| {
        Some(format!(
            "{field}: {name} takes {what}{}",
            location(source, path, Read::Opening)
        ))
    };
    match name {
        EXISTS_OPERATOR => (!argument.is_boolean()).then(|| {
            format!(
                "{EXISTS_NOT_BOOLEAN}{}",
                location(source, path, Read::Opening)
            )
        }),
        // An affix is a string, or the case-insensitive form of one. A pattern that is
        // neither is refused with the rule the service states for both affix match types
        // ([`AFFIX_NOT_A_STRING`]), wherever the condition sits — a negated affix included,
        // the one place the grammar nests an operator inside an operator.
        PREFIX_OPERATOR | SUFFIX_OPERATOR => {
            let not_a_string = || {
                Some(format!(
                    "{AFFIX_NOT_A_STRING}{}",
                    location(source, path, Read::Opening)
                ))
            };
            match argument {
                Value::String(_) => None,
                Value::Object(nested) if nested.len() == 1 => nested
                    .get(EQUALS_IGNORE_CASE_OPERATOR)
                    .filter(|folded| folded.is_string())
                    .map_or_else(not_a_string, |_| None),
                _ => not_a_string(),
            }
        }
        EQUALS_IGNORE_CASE_OPERATOR => (!argument.is_string()).then(|| {
            format!(
                "{EQUALS_IGNORE_CASE_NOT_A_STRING}{}",
                location(source, path, Read::Opening)
            )
        }),
        // A wildcard value is a string whose `*` stands for any run of characters, and
        // the language admits no two of them in a row.
        WILDCARD_OPERATOR => match argument.as_str() {
            Some(text) => text.find("**").map(|at| {
                format!(
                    "Consecutive wildcard characters at pos {at}{}",
                    location(source, path, Read::Whole)
                )
            }),
            None => bad("a string"),
        },
        CIDR_OPERATOR => match argument.as_str() {
            // The block is read by the tree's IP-network parser — the same one the
            // matching compares an address with — so a condition this emulator could
            // never match an address against is one it does not store. An operand that
            // is not an address with a mask at all is a fault in how the condition
            // READS, so it states the reader's own sentence and the position it stopped
            // at. An operand whose ADDRESS and mask both read is a well-formed block, so
            // a mask that does not leave the block wider than a single address is a fault
            // in what the condition MEANS — it names one address rather than a network, or
            // more bits than its address family has at all ([`names_a_network`],
            // [`mask_past_the_family_width`]) — and states that rule alone
            // ([`mask_bits_reason`]).
            Some(block) => match block.parse::<::ipnet::IpNet>() {
                Ok(network) if names_a_network(&network) => None,
                Ok(network) => Some(mask_bits_reason(family_of(&network), network.max_prefix_len())),
                Err(_) => match mask_past_the_family_width(block) {
                    Some((family, width)) => Some(mask_bits_reason(family, width)),
                    None => bad("an IPv4 or IPv6 CIDR block"),
                },
            },
            None => bad("an IPv4 or IPv6 CIDR block"),
        },
        // The negated form takes a value, a list of values, or one nested string
        // operator — the one place the grammar admits an operator inside an operator.
        ANYTHING_BUT_OPERATOR => match argument {
            Value::String(_) | Value::Number(_) => None,
            Value::Array(options) => anything_but_list_refusal(options, source, path),
            Value::Object(nested) if nested.len() == 1 => {
                let Some((operator, nested_argument)) = nested.iter().next() else {
                    return bad("a value, a list of values, or one nested string operator");
                };
                let at = stepped(path, Step::Key(operator.clone()));
                if !NEGATABLE_OPERATORS.contains(&operator.as_str()) {
                    return Some(format!(
                        "Unsupported {name} pattern: {operator}{}",
                        location(source, &at, Read::Opening)
                    ));
                }
                match nested_argument {
                    Value::Array(arguments) if !arguments.is_empty() => {
                        arguments.iter().enumerate().find_map(|(index, one)| {
                            let one_at = stepped(&at, Step::Index(index));
                            argument_refusal(operator, one, source, &one_at, field)
                        })
                    }
                    one => argument_refusal(operator, one, source, &at, field),
                }
            }
            _ => bad("a value, a list of values, or one nested string operator"),
        },
        // A flat list of relation/operand pairs, every one of which has to hold: one
        // comparison, or the two bounds of a range.
        NUMERIC_OPERATOR => {
            let Some(terms) = argument.as_array() else {
                return bad("an array of operator/value pairs");
            };
            if terms.is_empty() {
                return Some(format!("{EMPTY_ARRAY}{}", location(source, path, Read::Whole)));
            }
            numeric_range_refusal(terms, source, path)
        }
        _ => None,
    }
}

/// The relations that bound a value from BELOW, and those that bound it from above: a
/// range states one of each, the lower bound first, and a bare equality states neither.
const LOWER_BOUND_RELATIONS: &[&str] = &[">", AT_LEAST_RELATION];
const UPPER_BOUND_RELATIONS: &[&str] = &["<", AT_MOST_RELATION];

/// The two relations that INCLUDE their own operand, so a range stating both holds the one
/// value its bounds meet at.
const AT_LEAST_RELATION: &str = ">=";
const AT_MOST_RELATION: &str = "<=";

/// The sentence the reader states for a relation SNS DOES compare with but that cannot
/// stand where the list puts it — a second lower bound, an upper bound with no lower one
/// before it, a pair past the two a range is made of.
const BAD_RANGE_OPERATOR_REASON: &str = "Bad numeric range operator";

/// The sentence the reader states for a range whose lower bound is not below its upper one,
/// so that no value lies in it.
const INVERTED_RANGE_REASON: &str = "Bottom must be less than top";

/// Why the relation/operand list of a `numeric` condition is not one SNS compares a value
/// with, or `None` when it is.
///
/// The list states ONE comparison, or a RANGE: a lower bound followed by the upper bound
/// that closes it. So a relation where the list admits none — a second lower bound, an
/// upper bound with no lower one before it, a third pair — names no comparison the service
/// makes, and a range whose lower bound is not below its upper one holds no value at all;
/// each is refused at the write rather than stored to match nothing. `path` names the list
/// in `source`, and each sentence carries the position the reader stopped at: a relation
/// SNS does not compare with at all is read as part of its pair, a relation that cannot
/// stand where it does is refused on the operator itself, and a range is judged once the
/// whole list has been read.
fn numeric_range_refusal(terms: &[Value], source: &str, path: &[Step]) -> Option<String> {
    // The bounds the list has stated so far, in the order it states them.
    let mut stated: Vec<(&str, f64)> = Vec::new();
    for (pair_index, pair) in terms.chunks(2).enumerate() {
        let Some(spelled) = pair.first() else { continue };
        let relation_at = stepped(path, Step::Index(pair_index * 2));
        let operand_at = stepped(path, Step::Index(pair_index * 2 + 1));
        let Some(relation) = spelled
            .as_str()
            .filter(|relation| NUMERIC_RELATIONS.contains(relation))
        else {
            // A relation naming no comparison SNS makes is read PAIR by pair, so the reader
            // has taken in the whole pair by the time it can say so: the position is just
            // past the pair's last member. A pair the list stops short of an operand for
            // ends at the list itself.
            let at = if pair.len() > 1 { &operand_at } else { path };
            return Some(format!(
                "Unrecognized numeric range operator: {}{}",
                spelled_out(spelled),
                location(source, at, Read::Whole)
            ));
        };
        // Where the relation stands decides whether it states a comparison at all: the
        // opening pair may state any of them, and the only relation that may follow is the
        // UPPER bound closing a range a LOWER bound opened. This is decided on the operator
        // itself, before its operand is read, so the position is just past the operator.
        let opens_the_list = stated.is_empty();
        let closes_a_range = stated.len() == 1
            && stated
                .last()
                .is_some_and(|(opened, _)| LOWER_BOUND_RELATIONS.contains(opened))
            && UPPER_BOUND_RELATIONS.contains(&relation);
        if !opens_the_list && !closes_a_range {
            return Some(format!(
                "{BAD_RANGE_OPERATOR_REASON}: {relation}{}",
                location(source, &relation_at, Read::Whole)
            ));
        }
        let operand = match pair.get(1) {
            Some(operand) => match operand.as_f64() {
                Some(operand) => operand,
                None => {
                    return Some(format!(
                        "Value of {relation} must be numeric{}",
                        location(source, &operand_at, Read::Opening)
                    ))
                }
            },
            // The list stops short of the operand, so the reader has read the whole of it
            // before it can tell.
            None => {
                return Some(format!(
                    "Value of {relation} must be numeric{}",
                    location(source, path, Read::Whole)
                ))
            }
        };
        // A range whose bounds cross — or meet where one of them EXCLUDES the value they
        // meet at — holds no value at all. The reader has taken in the whole list by the
        // time the range is closed, so the position is just past the list's own end.
        let holds_no_value = stated.last().is_some_and(|(opened, bottom)| {
            let meeting_value_is_in = *opened == AT_LEAST_RELATION && relation == AT_MOST_RELATION;
            *bottom > operand || (*bottom == operand && !meeting_value_is_in)
        });
        if closes_a_range && holds_no_value {
            return Some(format!(
                "{INVERTED_RANGE_REASON}{}",
                location(source, path, Read::Whole)
            ));
        }
        stated.push((relation, operand));
    }
    None
}

/// The sentence the reader states for an `anything-but` LIST whose values are not all of
/// one type.
const ANYTHING_BUT_MIXED_TYPES: &str = "Inside anything but list, either all values are \
                                        number or string, mixed type is not supported";

/// Why the LIST an `anything-but` excludes is not one SNS reads, or `None` when it is.
///
/// A negation excludes a set of values of ONE type — all of them numbers, or all of them
/// strings — so a list mixing the two, holding a value of any other type, or naming no
/// value at all (which states no type either) is refused rather than stored to exclude
/// something no caller could predict. The reader takes in the WHOLE list before it can say
/// the values are not of one type, so the position is just past the list's own end.
fn anything_but_list_refusal(options: &[Value], source: &str, path: &[Step]) -> Option<String> {
    let of_one_type = match options.first() {
        // A list of no values states no type.
        None => false,
        Some(first) if first.is_number() => options.iter().all(Value::is_number),
        Some(first) if first.is_string() => options.iter().all(Value::is_string),
        // A list opening on a value that is neither a number nor a string is of neither
        // type, whatever follows it.
        Some(_) => false,
    };
    (!of_one_type).then(|| {
        format!(
            "{ANYTHING_BUT_MIXED_TYPES}{}",
            location(source, path, Read::Whole)
        )
    })
}

/// Whether the CIDR block `network` names a network of several addresses rather than one
/// address.
///
/// "IP address matching" matches an address against a BLOCK (Amazon SNS Developer Guide,
/// "Amazon SNS subscription filter policy"), so the prefix has to leave the block wider
/// than a single address: a prefix as long as the address width (`/32` for IPv4, `/128` for
/// IPv6) names one host, which is an equality rather than a network, and SNS takes no such
/// operand — it states the mask-bits rule for that family instead ([`mask_bits_reason`]).
/// The width comes from the parsed network's own address family, so the rule holds for
/// either IP version without naming either bound here.
fn names_a_network(network: &::ipnet::IpNet) -> bool {
    network.prefix_len() < network.max_prefix_len()
}

/// The rule the service states for a `cidr` operand whose ADDRESS reads but whose mask
/// does not leave the block wider than one address: the mask bits have to stay below the
/// width of the operand's own address family, which is the bound the sentence names.
///
/// This is a fault in what the condition MEANS rather than in how it reads, so the
/// sentence stands on its own: it carries neither the property name a reader diagnostic
/// prefixes nor a position in the document, there being no character the reader stopped
/// on. Recorded behaviour: a `FilterPolicy` whose `cidr` operand carries an IPv4 prefix
/// length of 32, and one carrying a prefix length past 32, are both refused `400` /
/// `InvalidParameter` with the reason `IPv4 mask bits must be < 32`. The family and the
/// bound come from the address the operand names, so an IPv6 operand states its own width
/// rather than an IPv4 one.
fn mask_bits_reason(family: &str, width: u8) -> String {
    format!("{family} mask bits must be < {width}")
}

/// The address family `network` belongs to, as the mask-bits rule names it.
fn family_of(network: &::ipnet::IpNet) -> &'static str {
    match network {
        ::ipnet::IpNet::V4(_) => "IPv4",
        ::ipnet::IpNet::V6(_) => "IPv6",
    }
}

/// The family and the width the mask-bits rule names for an operand the network parser
/// REFUSED because its mask asks for more bits than the address family has, or `None` when
/// the operand fails to read for any other reason.
///
/// A block is an address and a mask, and a mask of more bits than the address is wide is
/// the same fault as one exactly as wide as it: neither leaves the block wider than a
/// single address, so the service states the mask-bits rule for the operand's own family
/// rather than a sentence about how the operand reads. The family and its width come from
/// the ADDRESS the operand names — read off a block of that family rather than written here
/// — so an IPv6 operand states its own width rather than an IPv4 one, and an operand whose
/// address does not read at all names no family and keeps the reader's own sentence.
fn mask_past_the_family_width(block: &str) -> Option<(&'static str, u8)> {
    let (address, mask) = block.split_once('/')?;
    let of_the_family = ::ipnet::IpNet::new(address.parse().ok()?, 0).ok()?;
    let width = of_the_family.max_prefix_len();
    (mask.parse::<u32>().ok()? > u32::from(width))
        .then_some((family_of(&of_the_family), width))
}

/// How many COMBINATIONS of values this policy comes to — the product of what its
/// properties contribute, with the alternatives of a `$or` summed rather than multiplied,
/// a message satisfying one branch or another so the branches add up.
///
/// A property's own contribution is the conditions it lists multiplied by how deep it sits:
/// `level` is how many property names the walk has followed to reach this policy, counting
/// from 1 at the document's own properties, and a NESTED property's conditions are matched
/// at every level of the path that leads to them. A `$or` is a relationship between
/// policies rather than a property of its own, so its alternatives are counted at the level
/// the `$or` itself sits at.
fn combinations(policy: &Value, level: usize) -> usize {
    match policy {
        Value::Object(properties) => properties
            .iter()
            .map(|(name, conditions)| {
                if name == OR_OPERATOR {
                    return match conditions {
                        Value::Array(alternatives) => alternatives
                            .iter()
                            .map(|alternative| combinations(alternative, level))
                            .fold(0usize, |total, branch| total.saturating_add(branch)),
                        _ => 1,
                    };
                }
                match conditions {
                    Value::Object(_) => combinations(conditions, level.saturating_add(1)),
                    Value::Array(conditions) => conditions.len().saturating_mul(level),
                    _ => 1,
                }
            })
            .fold(1usize, |total, property| total.saturating_mul(property)),
        _ => 1,
    }
}

/// Whether `subscription` receives `published` and, when it does NOT, which filtered-out
/// sub-metric that withholding is reported under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filtering {
    /// The policy admits the message — or there is no policy to apply — so the subscription
    /// receives it.
    Admits,
    /// The policy did not admit the message: one notification is withheld, reported under
    /// the aggregate filtered-out counter and under this reason's sub-metric
    /// ([`crate::state::topic_metrics`]).
    Withholds(super::topic_metrics::FilteredOutUnder),
}

/// Whether `subscription` receives `published`: its filter policy, applied under the
/// scope it holds, admits the message — and a subscription that holds no filter policy
/// receives every message published to its topic.
///
/// A message the policy does not admit is withheld under the part of the message the policy
/// reads, which is what the topic's per-scope filtered-out sub-metric reports
/// ([`withheld_under`]).
///
/// `budget` is what the REQUEST has left to spend on matching ([`MatchBudget`]), shared
/// across every message and subscription of that request: a subscription the budget runs
/// out on receives nothing.
pub fn filtering(
    subscription: &SubscriptionRecord,
    published: &PublishedMessage,
    budget: &mut MatchBudget,
) -> Filtering {
    // The scope is in force only while there is a policy to apply, so the two are read
    // together through the one definition of that pairing: no policy, no filtering.
    let Some(scope) = reported_filter_policy_scope(&subscription.attributes) else {
        return Filtering::Admits;
    };
    let withheld = Filtering::Withholds(withheld_under(scope, published));
    let Some(policy) = subscription
        .attributes
        .get(FILTER_POLICY_ATTRIBUTE)
        .and_then(|document| serde_json::from_str::<Value>(document).ok())
    else {
        // A policy the parse cannot read matches nothing it could be applied to; the
        // write paths refuse such a document, so no stored policy reaches this.
        return withheld;
    };
    let source = match scope {
        MESSAGE_BODY_FILTER_POLICY_SCOPE => {
            // The body this subscriber receives is what its policy reads, which for a
            // message published with a per-protocol structure is the branch that
            // structure names for this subscription's protocol.
            let body = structured_message_body(
                &published.message,
                published.message_structure.as_deref(),
                &subscription.protocol,
            );
            match serde_json::from_str::<Value>(&body) {
                Ok(body) => Source::Body(body),
                // A policy applied on the message body has nothing to read in a body
                // that is not JSON, so no property of it is satisfied.
                Err(_) => Source::Body(Value::Null),
            }
        }
        // `MessageAttributes` is the documented default and the only other scope.
        _ => Source::Attributes(&published.message_attributes),
    };
    if matches_policy(&policy, &source, 0, budget) {
        return Filtering::Admits;
    }
    withheld
}

/// Which filtered-out sub-metric a notification a policy applied under `scope` withheld from
/// a subscription is reported under.
///
/// The reason is the part of the message the policy reads — the scope — except that a policy
/// applied on the message attributes of a message carrying NONE had no attributes to read,
/// which is reported as such rather than as a rejection of attributes the message never had.
fn withheld_under(
    scope: &str,
    published: &PublishedMessage,
) -> super::topic_metrics::FilteredOutUnder {
    use super::topic_metrics::FilteredOutUnder;

    if scope == MESSAGE_BODY_FILTER_POLICY_SCOPE {
        return FilteredOutUnder::MessageBody;
    }
    if published.message_attributes.is_empty() {
        return FilteredOutUnder::NoMessageAttributes;
    }
    FilteredOutUnder::MessageAttributes
}

/// The part of a published message a policy is applied on.
enum Source<'a> {
    /// The message's attributes, each a flat name and value.
    Attributes(&'a HashMap<String, MessageAttributeValue>),
    /// The message body, parsed as JSON — `Value::Null` for a body that is not JSON at
    /// all, which holds no property.
    Body(Value),
}

impl Source<'_> {
    /// The values the property `name` holds, and what `{"exists": …}` finds of that
    /// property ([`Presence`]).
    ///
    /// Both answers come from ONE reading of the property, because they are two sides of
    /// the same question: a property the source carries in a form this part of the message
    /// does not define holds nothing a condition can compare, and is nothing the presence
    /// test reads either. The values are `None` when the source does not carry the property
    /// at all, and when it carries it in such a form.
    ///
    /// A property may hold SEVERAL values (a `String.Array` message attribute, a JSON
    /// array in the body), and a condition matching any one of them matches the
    /// property.
    fn read(&self, name: &str) -> (Option<Vec<Value>>, Presence) {
        // At most [`MAX_VALUES_PER_PROPERTY`] values of the property are read, so the list
        // a caller publishes cannot grow the matching (or the copy it makes) without
        // limit.
        match self {
            Source::Attributes(attributes) => {
                if attributes.is_empty() {
                    // A message published with NO attributes at all carries nothing of the
                    // part this policy reads, so neither flag holds of any property of it.
                    return (None, Presence::Unreadable);
                }
                let Some(attribute) = attributes.get(name) else {
                    return (None, Presence::Absent);
                };
                match attribute_values(attribute) {
                    Some(values) => (Some(values), Presence::Present),
                    // An attribute carrying its value in a form its own declared type does
                    // not define holds nothing to compare, and nothing `exists` reads
                    // ([`attribute_values`]).
                    None => (None, Presence::Unreadable),
                }
            }
            Source::Body(Value::Object(members)) => {
                if members.is_empty() {
                    return (None, Presence::Unreadable);
                }
                let Some(held) = members.get(name) else {
                    return (None, Presence::Absent);
                };
                let values = match held {
                    Value::Array(items) => items
                        .iter()
                        .take(MAX_VALUES_PER_PROPERTY)
                        .map(written_value)
                        .collect(),
                    one => vec![written_value(one)],
                };
                // A key present with a LEAF value is what `exists` reads; one holding a
                // composite is an intermediate node, which the operator does not read
                // — and which is not absent either.
                let presence = if holds_a_leaf(held) {
                    Presence::Present
                } else {
                    Presence::Unreadable
                };
                (Some(values), presence)
            }
            // A body that is not a JSON object holds no property to read.
            Source::Body(_) => (None, Presence::Unreadable),
        }
    }

    /// The NODES a nested policy is applied to: the object the property `name` holds, or —
    /// where that property holds a LIST of objects — every object in that list, any of which
    /// satisfying the nested policy satisfies the property.
    ///
    /// "a policy path that traverses an array of objects matches when any element
    /// satisfies it": the canonical body filter names a key inside such an array (an event
    /// notification's `Records`), so a property holding a list of objects is as nested as
    /// one holding a single object. A property that is absent, or that holds neither, nests
    /// nothing and so satisfies no nested policy. At most [`MAX_VALUES_PER_PROPERTY`]
    /// elements are read, so a caller's list cannot grow the matching without limit, and the
    /// nodes are handed back BORROWED: the caller copies only the node it is about to match,
    /// so a long list costs one copy rather than one per element.
    ///
    /// Only a policy applied on the message body nests — a message attribute is a flat
    /// name and value, which is why a nested policy scoped to the attributes is refused
    /// when it is written.
    fn nested(&self, name: &str) -> Vec<&Value> {
        let Source::Body(Value::Object(members)) = self else {
            return Vec::new();
        };
        match members.get(name) {
            Some(held @ Value::Object(_)) => vec![held],
            Some(Value::Array(items)) => items
                .iter()
                .take(MAX_VALUES_PER_PROPERTY)
                .filter(|item| item.is_object())
                .collect(),
            _ => Vec::new(),
        }
    }
}

/// What the `exists` operator finds of ONE property in the part of the message a policy is
/// applied on.
///
/// The operator asks about the PROPERTY rather than about a value, and the question has
/// three answers rather than two: a message carrying nothing of the part the policy reads,
/// and a body key that is an intermediate node rather than a leaf, satisfy NEITHER flag —
/// `{"exists": false}` matches a message that carries the part and not the property, not
/// one that carries nothing at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Presence {
    /// The property is there with a value `exists` reads.
    Present,
    /// The part of the message carries properties, and this is not one of them.
    Absent,
    /// Neither flag holds: there is nothing of that part of the message to read, or the
    /// property is there as an intermediate node rather than as a leaf.
    Unreadable,
}

/// Whether `value` carries a LEAF — a scalar, or a list holding one.
///
/// `exists` reads leaf values: a key whose value is an object names a node on the way to
/// the leaves rather than one, and a list is read element by element, so a list holding a
/// scalar holds a leaf and one of objects alone does not. At most
/// [`MAX_VALUES_PER_PROPERTY`] elements are read, as everywhere a caller's list is walked.
fn holds_a_leaf(value: &Value) -> bool {
    match value {
        Value::Object(_) => false,
        Value::Array(items) => items
            .iter()
            .take(MAX_VALUES_PER_PROPERTY)
            .any(|item| !matches!(item, Value::Object(_) | Value::Array(_))),
        _ => true,
    }
}

/// One message attribute as the values a filter policy matches it against, or `None` when
/// the attribute takes part in no match at all — neither a comparison nor the presence test.
///
/// "String.Array – Strings, numbers, true, false and null" (`MessageAttributeValue`
/// doc): an array-typed attribute holds every element as a value of its own, so a
/// condition matching any element matches the attribute. A `Number` is the number it
/// names, and every other textual type is its text. A `Binary` attribute carries bytes,
/// which no filter condition names, so it holds no value to match.
///
/// What an attribute holds is decided by the type its publisher DECLARED, never by what its
/// text happens to look like: only `String.Array` holds a list of values, so a `String`
/// whose text reads as a JSON array carries one COMPOSITE rather than one value or several —
/// and no filter condition compares a composite, so such an attribute satisfies none of them,
/// a negated condition included. That is what tells a `String.Array` holding an unlisted
/// member (admitted by `anything-but`) from a `String` holding the text of the same array
/// (withheld), whose set would otherwise depend on whether the publisher's text happens to
/// parse as JSON.
///
/// A declared type is also a promise about the FORM of the value, and `String.Array` is the
/// one type whose form is a document: its value is the JSON of the list the type names — an
/// array of the scalars the doc above lists, or one such scalar, which is the list of that
/// one value. A value outside that grammar — text that is no JSON, an object, an array
/// holding a composite — is no list at all, so the attribute holds nothing a policy can read
/// and takes part in NO match, the `exists` test included: the publish is served and the
/// value is delivered as it was sent, but no condition is applied to a list that was never
/// written.
fn attribute_values(value: &MessageAttributeValue) -> Option<Vec<Value>> {
    let Some(text) = value.string_value.as_deref() else {
        return Some(Vec::new());
    };
    let as_text = || Some(vec![Value::String(text.to_string())]);
    // The custom label a publisher may append to a data type does not change what the
    // value MEANS, so the type is read without it.
    match super::attribute_data_type(value) {
        super::NUMBER_DATA_TYPE => match serde_json::from_str::<Value>(text) {
            Ok(number @ Value::Number(_)) => Some(vec![number]),
            // A `Number` whose value is not a number this service can read is matched as
            // the text the publisher sent, which is all there is of it.
            _ => as_text(),
        },
        super::STRING_DATA_TYPE if value.data_type == super::STRING_ARRAY_DATA_TYPE => {
            match serde_json::from_str::<Value>(text) {
                // The members are read as the document WRITES them ([`written`]), the way
                // every value a JSON document carries is read here.
                Ok(Value::Array(items)) if items.iter().all(is_a_scalar) => Some(
                    items
                        .iter()
                        .take(MAX_VALUES_PER_PROPERTY)
                        .map(written_value)
                        .collect(),
                ),
                // One scalar is the list of that one value.
                Ok(ref scalar) if is_a_scalar(scalar) => Some(vec![written_value(scalar)]),
                // Anything else is no list of values at all (see the doc above).
                _ => None,
            }
        }
        // A `String` is ONE value, so its text is never read as the list a `String.Array`
        // spells the same way: text that reads as a JSON array holds no value to compare
        // (see the doc above).
        super::STRING_DATA_TYPE => match serde_json::from_str::<Value>(text) {
            Ok(Value::Array(_)) => Some(Vec::new()),
            _ => as_text(),
        },
        super::BINARY_DATA_TYPE => Some(Vec::new()),
        _ => as_text(),
    }
}

/// Whether `value` is one of the SCALARS a list of values may hold: "Strings, numbers, true,
/// false and null" (`MessageAttributeValue$DataType` doc), which is every JSON value that is
/// not a document of its own.
fn is_a_scalar(value: &Value) -> bool {
    !matches!(value, Value::Object(_) | Value::Array(_))
}

/// Whether `source` satisfies the policy `policy`: EVERY property the policy names is
/// satisfied by the source.
fn matches_policy(
    policy: &Value,
    source: &Source<'_>,
    depth: usize,
    budget: &mut MatchBudget,
) -> bool {
    let Value::Object(properties) = policy else {
        // A policy that is not an object names no property to match; the write paths
        // refuse such a document.
        return false;
    };
    if depth > MAX_FILTER_POLICY_DEPTH {
        return false;
    }
    properties.iter().all(|(name, conditions)| {
        // Every property judged costs the request a comparison even before its conditions
        // are read, so a policy of many properties is bounded like one of many conditions.
        if !budget.charge(1) {
            return false;
        }
        if name == OR_OPERATOR {
            // "$or" holds when any of the policies it lists holds, each judged against
            // the same source.
            return match conditions {
                Value::Array(alternatives) => alternatives
                    .iter()
                    .any(|alternative| matches_policy(alternative, source, depth + 1, budget)),
                _ => false,
            };
        }
        match conditions {
            // A property whose value is an object is a NESTED policy, matched against the
            // object that property holds — or, where it holds a list of objects, against
            // any element of that list ([`Source::nested`]). Each element judged is a
            // comparison of its own, so each is charged, and only the element being
            // matched is copied.
            Value::Object(_) => source.nested(name).into_iter().any(|node| {
                budget.charge(1)
                    && matches_policy(
                        conditions,
                        &Source::Body(node.clone()),
                        depth + 1,
                        budget,
                    )
            }),
            Value::Array(conditions) => {
                let (held, presence) = source.read(name);
                conditions.iter().any(|condition| {
                    matches_condition(condition, held.as_deref(), presence, budget)
                })
            }
            // Anything else names no condition list, so nothing satisfies it.
            _ => false,
        }
    })
}

/// Whether one condition of a policy property holds for the values that property holds
/// (`None` when the source does not carry the property at all).
///
/// `presence` is what the source says about the property itself, which is the question
/// `exists` asks and no value answers ([`Presence`]).
fn matches_condition(
    condition: &Value,
    held: Option<&[Value]>,
    presence: Presence,
    budget: &mut MatchBudget,
) -> bool {
    // What VISITING this condition costs the request: one comparison per value it is
    // judged against. What each of those comparisons then READS — the options an
    // operator's argument lists, its relations, its bytes — is charged where it is read,
    // because that is the other half of the product the budget exists to cap.
    let cost = held.map_or(1, |values| values.len().max(1));
    if !budget.charge(cost) {
        return false;
    }
    if let Value::Object(operator) = condition {
        return matches_operator(operator, held, presence, budget);
    }
    // A bare value is an exact match of the property's value.
    held.is_some_and(|values| values.iter().any(|value| equals(value, condition)))
}

/// Whether an operator condition holds.
///
/// `budget` is charged for what each operator READS beyond the one comparison per value
/// [`matches_condition`] already charged: the options or relations its argument lists, and
/// the bytes a string operator compares. Every factor of the matching cost is caller-chosen,
/// so each is charged where it is spent and the whole product stays under
/// [`MAX_FILTER_MATCH_COMPARISONS`] comparisons reading [`MAX_FILTER_MATCH_BYTES`] bytes.
fn matches_operator(
    operator: &serde_json::Map<String, Value>,
    held: Option<&[Value]>,
    presence: Presence,
    budget: &mut MatchBudget,
) -> bool {
    let Some((name, argument)) = operator.iter().next() else {
        return false;
    };
    if operator.len() != 1 {
        // An operator object carries exactly one operator.
        return false;
    }
    if name == EXISTS_OPERATOR {
        // "exists" asks about the PROPERTY, not about its value, and what the source says
        // about it is what decides the flag: a property the message carries with a value
        // the operator reads satisfies `true`, and a property the message does not carry —
        // of a part of the message it DOES carry — satisfies `false` ([`Presence`]).
        return match argument {
            Value::Bool(true) => presence == Presence::Present,
            Value::Bool(false) => presence == Presence::Absent,
            _ => false,
        };
    }
    let Some(values) = held else {
        // Every other operator judges a value, and a property the message does not
        // carry has none.
        return false;
    };
    matches_value_operator(name, argument, values, budget)
}

/// Whether the operator `name`, reading `argument`, holds for any of the values `values`
/// the judged property holds.
///
/// This is every operator that judges a VALUE — each of the vocabulary but the presence
/// test, which asks about the property itself and so is answered by [`matches_operator`]
/// alone. It is reached twice: for a condition of a policy property, and for the one
/// operator a negation nests ([`matches_any`]), which judges the same value by the same
/// reading.
fn matches_value_operator(
    name: &str,
    argument: &Value,
    values: &[Value],
    budget: &mut MatchBudget,
) -> bool {
    match name {
        PREFIX_OPERATOR => values.iter().any(|value| {
            matches_affix(value, argument, budget, |held, affix| held.starts_with(affix))
        }),
        SUFFIX_OPERATOR => values.iter().any(|value| {
            matches_affix(value, argument, budget, |held, affix| held.ends_with(affix))
        }),
        EQUALS_IGNORE_CASE_OPERATOR => {
            let Some(wanted) = argument.as_str() else {
                return false;
            };
            // The pattern is compared in the form the policy document writes it
            // ([`written`]), read ONCE for the whole condition rather than once per value
            // the property holds.
            let wanted = written(wanted);
            values.iter().any(|value| {
                let Some(held) = value.as_str() else {
                    return false;
                };
                // Only the pattern's own length is ever read.
                budget.charge_bytes(wanted.len()) && held.eq_ignore_ascii_case(&wanted)
            })
        }
        WILDCARD_OPERATOR => {
            let Some(pattern) = argument.as_str() else {
                return false;
            };
            let pattern = written(pattern);
            values.iter().any(|value| {
                let Some(held) = value.as_str() else {
                    return false;
                };
                // The match walks the pattern and the value once each, so both lengths are
                // what it reads.
                budget.charge_bytes(pattern.len().saturating_add(held.len()))
                    && ::service_common::event_pattern::matches_wildcard(&pattern, held)
            })
        }
        // A NEGATED condition: the message is withheld when the argument matches, and
        // also when the budget ran out before the argument could be judged.
        ANYTHING_BUT_OPERATOR => values
            .iter()
            .any(|value| !matches_any(argument, value, budget) && !budget.stopped()),
        NUMERIC_OPERATOR => match argument {
            Value::Array(relations) => values
                .iter()
                .any(|value| matches_numeric(relations, value, budget)),
            _ => false,
        },
        CIDR_OPERATOR => values.iter().any(|value| {
            budget.charge(1) && super::message_filter::matches_cidr(value, argument)
        }),
        // An operator this service does not read matches nothing: a message is withheld
        // rather than delivered to a subscriber whose condition was not applied.
        _ => false,
    }
}

/// Whether `value` is one of the values `wanted` names: one value, any of a list of
/// them, or the one the operator it nests picks out — the argument forms `anything-but`
/// takes.
///
/// The nested operator is handed ONE pattern, or a LIST of them, and the negation then
/// excludes what ANY of those patterns picks out: that is the form the grammar admits
/// wherever an operator nests inside the negation, which is why a policy listing several
/// case-folded values under one `anything-but` is read as the values it names rather than
/// as a condition nothing satisfies. Each option and each pattern is a comparison of its
/// own, so each is charged.
fn matches_any(wanted: &Value, value: &Value, budget: &mut MatchBudget) -> bool {
    match wanted {
        Value::Array(options) => options
            .iter()
            .any(|option| budget.charge(1) && equals(value, option)),
        Value::Object(operator) => {
            let one_operator = operator.iter().next().filter(|_| operator.len() == 1);
            let Some((name, nested)) = one_operator else {
                // An operator object carries exactly one operator; a negation of anything
                // else excludes no value, so the condition it sits in is not applied and
                // the message is withheld.
                return true;
            };
            if !NEGATABLE_OPERATORS.contains(&name.as_str()) {
                // An operator the negation cannot read names nothing it excludes, so the
                // condition is not applied: a subscriber whose negation was not judged is
                // withheld the message rather than handed it. The write paths refuse such
                // a condition, so no stored policy reaches this.
                return true;
            }
            // The one value being judged is the property's own, which is there: a nested
            // operator reads a VALUE, and `exists` is not one the grammar admits inside a
            // negation ([`NEGATABLE_OPERATORS`]).
            let held = std::slice::from_ref(value);
            match nested {
                Value::Array(patterns) => {
                    // Each pattern the operator is handed is a comparison of its own, so
                    // each is charged — exactly as each option of the flat list above is —
                    // and a budget that runs out ENDS the walk rather than reading the
                    // patterns it has nothing left to judge.
                    for pattern in patterns {
                        if !budget.charge(1) {
                            return false;
                        }
                        if matches_value_operator(name, pattern, held, budget) {
                            return true;
                        }
                    }
                    false
                }
                one => matches_value_operator(name, one, held, budget),
            }
        }
        option => budget.charge(1) && equals(value, option),
    }
}

/// Whether the string `value` begins or ends with what `argument` names, by `test`.
///
/// The argument is a string, or `{"equals-ignore-case": "…"}` — the case-insensitive
/// form of the same affix match — and either is compared in the form the policy document
/// writes it ([`written`]). The bytes the comparison reads are charged to `budget`.
fn matches_affix(
    value: &Value,
    argument: &Value,
    budget: &mut MatchBudget,
    test: impl Fn(&str, &str) -> bool,
) -> bool {
    let Some(held) = value.as_str() else {
        return false;
    };
    match argument {
        // Only the affix's own length is read, whichever end it is at.
        Value::String(affix) => {
            let affix = written(affix);
            budget.charge_bytes(affix.len()) && test(held, &affix)
        }
        Value::Object(operator) if operator.len() == 1 => {
            match operator.get(EQUALS_IGNORE_CASE_OPERATOR).and_then(Value::as_str) {
                // The case-folded form reads both sides whole.
                Some(affix) => {
                    let affix = written(affix);
                    budget.charge_bytes(affix.len().saturating_add(held.len()))
                        && test(&held.to_ascii_lowercase(), &affix.to_ascii_lowercase())
                }
                None => false,
            }
        }
        _ => false,
    }
}

/// Whether a numeric value satisfies every relation in a `numeric` condition.
///
/// The condition is a flat list of operator/operand pairs — `["=", 2]`, `[">", 0, "<=",
/// 5]` — and ALL of its relations have to hold, which is what makes the two-pair form a
/// range. Each relation judged is a comparison of its own, so each is charged.
fn matches_numeric(relations: &[Value], value: &Value, budget: &mut MatchBudget) -> bool {
    let Some(held) = value.as_f64() else {
        return false;
    };
    let mut pairs = relations.chunks(2);
    let mut judged = false;
    for pair in &mut pairs {
        if !budget.charge(1) {
            return false;
        }
        let [relation, operand] = pair else {
            // A trailing operator with no operand names no relation.
            return false;
        };
        let (Some(relation), Some(operand)) = (relation.as_str(), operand.as_f64()) else {
            return false;
        };
        let holds = match relation {
            "=" => held == operand,
            "<" => held < operand,
            "<=" => held <= operand,
            ">" => held > operand,
            ">=" => held >= operand,
            _ => return false,
        };
        if !holds {
            return false;
        }
        judged = true;
    }
    judged
}

/// Whether a value held by the message equals a value the policy names.
///
/// A number equals a number of the same VALUE however either was spelled (`1` and `1.0`
/// are one number), a string equals the text the policy document WRITES ([`written`]), and
/// every other value is compared as JSON: a boolean to a boolean, null to null.
fn equals(held: &Value, wanted: &Value) -> bool {
    match (held, wanted) {
        (Value::Number(held), Value::Number(wanted)) => held.as_f64() == wanted.as_f64(),
        (Value::String(held), Value::String(wanted)) => {
            let wanted = written(wanted);
            held.as_str() == &*wanted
        }
        _ => held == wanted,
    }
}

/// A string as the JSON document that carried it WRITES it: its characters with the escape
/// sequences a JSON document spells them with, and without the quotes around it.
///
/// A filter policy is a JSON document, and the two things it is matched against are not: a
/// message attribute carries the characters its publisher sent, as text. So the policy's own
/// value is not what the document holds — the parse that read the document decoded it — and
/// matching compares the two in the form the document WRITES rather than in the form the
/// parse left. A policy listing a value whose quotes are escaped matches the attribute value
/// that carries those escapes, and a policy escaping them a second time matches neither that
/// value nor the unescaped one, because each names a different text.
///
/// Where the value being judged came from a JSON document of its own — a message body, the
/// members of a `String.Array` attribute — it is written back the same way ([`written_value`]),
/// so the two sides are compared in one form: such a value matches a policy value exactly when
/// the two decode to the same string, whichever escapes either document spelled it with.
///
/// This reading belongs to Amazon SNS's subscription filter policies alone: the shared matcher
/// an EventBridge event pattern is read by
/// ([`::service_common::event_pattern`]) compares a pattern as the parse left it, and the two
/// answer alike for every pattern holding nothing a document spells differently — so a pattern
/// carrying a quote or a backslash is where they part, and this is not a difference to settle
/// by pushing either reading into the other.
fn written(text: &str) -> Cow<'_, str> {
    // Nothing a JSON document spells differently from the text itself: the form IS the text,
    // and no copy of it is made.
    if !text
        .bytes()
        .any(|byte| byte == b'"' || byte == b'\\' || byte < 0x20)
    {
        return Cow::Borrowed(text);
    }
    match serde_json::to_string(text) {
        // What the writer produces is the string with the quotes around it.
        Ok(quoted) => Cow::Owned(
            quoted
                .get(1..quoted.len().saturating_sub(1))
                .unwrap_or(text)
                .to_string(),
        ),
        Err(_) => Cow::Borrowed(text),
    }
}

/// One value a JSON document carries, in the form that document writes it: a string spelled
/// as [`written`] spells it, and every other value as it stands, since a number, a boolean
/// and null are written as they are read.
fn written_value(value: &Value) -> Value {
    match value.as_str() {
        Some(text) => Value::String(written(text).into_owned()),
        None => value.clone(),
    }
}
