// SPDX-License-Identifier: CC0-1.0

//! The TAG SET an Amazon EMR resource carries: what a submitted tag has to be, what the
//! resource holds for it, and how a tag call changes the set.
//!
//! One concern of this service's state, split out of [`super`]: every tag operation of this
//! service — `AddTags`, `RemoveTags` and the `Tags` a create carries — judges and merges the
//! same pairs, so the bounds a tag is held to, the sentences a rejected one is refused with,
//! the merge and the removal live here and every reader reaches them through
//! `crate::state`. WHICH resource a tag call is about is the sibling reading
//! ([`super::tag_targets`]).

use super::*;

/// How many tags one Amazon EMR resource carries at the most.
///
/// Amazon EMR's tagging restrictions publish a maximum of 50 tags per resource (Amazon
/// EMR Management Guide, "Tag Clusters"), and that ceiling is also what keeps the tag
/// list this emulator persists — and clones into every later read of the resource —
/// bounded however many times a caller adds to it.
pub const MAX_TAGS_PER_RESOURCE: usize = 50;

/// The longest tag key, in Unicode characters: a tag is "a required key string with a
/// maximum of 128 characters" (`AddTags$Tags` doc, Smithy model). Characters, not bytes,
/// so a key of non-ASCII text is measured the way Amazon EMR measures it.
pub const MAX_TAG_KEY_CHARS: usize = 128;

/// The longest tag value, in Unicode characters: a tag carries "an optional value string
/// with a maximum of 256 characters" (`AddTags$Tags` doc, Smithy model).
pub const MAX_TAG_VALUE_CHARS: usize = 256;

/// The symbols a tag key or value may carry beside letters, digits and spaces.
///
/// The symbol set of the tag character class Amazon EMR states for a tag
/// ([`TAG_CHARACTER_PATTERN`]), so a tag carrying any other character — a symbol such as
/// an emoji, punctuation outside this list, a control character — is not a tag Amazon EMR
/// holds. Listed in the order the refusal enumerates them
/// ([`tag_charset_message`]), which is also the order the pattern states them in: the
/// class a caller is TOLD about and the class that is ENFORCED are this one list, so they
/// cannot come apart.
///
/// EVIDENCE for the list: Amazon EMR states this class in ONE place only — the sentence
/// it refuses an out-of-class tag with, which enumerates `_ . : / = + \ -` — and the
/// Smithy model constrains neither `Tag$Key` nor `Tag$Value` with a `@pattern`. So the
/// enumeration in that sentence is the whole of what is known about the class, and it is
/// what is enforced here: the backslash belongs to it, and `@`, which the sentence does
/// not name, does not. A symbol the service tells no caller about is not one it is known
/// to hold.
pub const TAG_PUNCTUATION: [char; 8] = ['_', '.', ':', '/', '=', '+', '\\', '-'];

/// The character class a tag key and value are drawn from, as Amazon EMR states it for a
/// tag: Unicode letters (`\p{L}`), separators (`\p{Z}`) and numbers (`\p{N}`), plus
/// [`TAG_PUNCTUATION`].
///
/// This is the one statement of the class, so a caller reading it and
/// [`is_tag_char`] applying it cannot come to disagree about what a tag may hold.
pub const TAG_CHARACTER_PATTERN: &str = r"^([\p{L}\p{Z}\p{N}_.:/=+\\\-]*)$";

/// How a tag key or value carrying a character outside the tag character class is
/// refused: Amazon EMR's own sentence for that class of request, which names the half of
/// the pair it rejected, quotes the text the request sent, and then states the class
/// itself — so the caller learns from the refusal what a tag may hold.
///
/// `member` is the singular member name (`key` or `value`); the sentence names it once as
/// the member it rejected and once in the plural the rule is stated over. The symbol half
/// of the class is rendered from [`TAG_PUNCTUATION`] rather than spelled out again, which
/// is what keeps the enumerated class the enforced one ([`is_tag_char`]).
fn tag_charset_message(member: &str, value: &str) -> String {
    // The enumeration, one symbol at a time with a space between: two characters per
    // symbol, so the string is built in one allocation.
    let mut symbols = String::with_capacity(TAG_PUNCTUATION.len() * 2);
    for symbol in TAG_PUNCTUATION {
        if !symbols.is_empty() {
            symbols.push(' ');
        }
        symbols.push(symbol);
    }
    format!(
        "Invalid tag {member}: '{value}'. Tag {member}s may only contain unicode letters, \
         digits, whitespace, or one of these symbols: '{symbols}'."
    )
}

/// How a tag key or value past its documented length bound is refused.
///
/// AWS publishes no wording for this class, so it is this service's own sentence for a
/// value it rejects ([`not_valid_message`]) with the half of the pair in front of it, the
/// way [`unknown_cluster_message`] is built: the member the caller has to fix and the
/// value it sent. What IS the contract is the refusal itself — HTTP 400 with the client
/// error the operation models — rather than a tag Amazon EMR would never have held.
fn tag_too_long_message(member: &str, value: &str) -> String {
    format!("Tag {member} {}", not_valid_message(value))
}

/// Whether `c` may appear in a tag key or value: a letter or number of any script, a
/// separator, or one of [`TAG_PUNCTUATION`] — the class [`TAG_CHARACTER_PATTERN`] states.
///
/// `char::is_alphanumeric` is what makes the rule "representable in UTF-8" rather than
/// ASCII: a Cyrillic or CJK letter is a letter, while an emoji is a symbol and is not. A
/// control character is not a separator, so a tab or a newline is outside the class even
/// though both are whitespace.
pub fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || (c.is_whitespace() && !c.is_control()) || TAG_PUNCTUATION.contains(&c)
}

/// Refuse a submitted tag list that holds something no Amazon EMR tag could be.
///
/// `Tag$Key` is "a user-defined key, which is the minimum required information for a
/// valid tag" (Smithy model), so an entry carrying none — absent or empty — names no tag;
/// a tag is "a required key string with a maximum of 128 characters, and an optional
/// value string with a maximum of 256 characters" (`AddTags$Tags` doc), which bounds each
/// half; and [`TAG_CHARACTER_PATTERN`] is the class both are drawn from. The model types
/// both members as plain strings and constrains neither, so none of this is refused at
/// the boundary.
///
/// Each class has the sentence Amazon EMR answers it with, and both name the member of
/// the request that was rejected and the text it carried: the character class states the
/// class a tag is drawn from ([`tag_charset_message`]), the length bound this service's
/// own sentence for a value it will not hold ([`tag_too_long_message`]).
pub fn validate_tags(tags: &[Tag]) -> Result<(), String> {
    for tag in tags {
        let Some(key) = tag.key.as_deref().filter(|key| !key.is_empty()) else {
            // There is no value to quote: an entry with no key, or an empty one, names
            // no tag at all.
            return Err("Tag key is not valid.".to_string());
        };
        let value = tag.value.as_deref().unwrap_or_default();
        for (member, text, max) in [
            ("key", key, MAX_TAG_KEY_CHARS),
            ("value", value, MAX_TAG_VALUE_CHARS),
        ] {
            if text.chars().count() > max {
                return Err(tag_too_long_message(member, text));
            }
            if text.chars().any(|c| !is_tag_char(c)) {
                return Err(tag_charset_message(member, text));
            }
        }
    }
    Ok(())
}

/// Merge `submitted` into the tag set `held` a resource already carries: a key the
/// resource does not carry is added, and a key it does carry keeps its place and takes
/// the submitted value.
///
/// A tag is "a key-value pair containing user-defined metadata" (`Tag` doc, Smithy
/// model), so one key names at most one tag of a resource and re-submitting a key
/// replaces its value rather than adding a second entry — which is what makes adding the
/// same tag twice leave the resource exactly as the first call did.
///
/// The SIZE the merge would leave behind is computed first, in one pass over the two
/// lists and without copying either of them: the set a merge leaves is what the resource
/// holds plus the DISTINCT submitted keys it does not, so a request that would take the
/// resource past [`MAX_TAGS_PER_RESOURCE`] is refused before anything is allocated for
/// it, and the resource's tags are left exactly as they were rather than half merged.
/// The count is the exact resulting one rather than the submitted length, because a list
/// that repeats one key adds one tag however long it is.
///
/// Both passes are keyed lookups, so the work is linear in the submitted list a caller
/// already sent rather than quadratic in it, and the list that IS built is bounded by
/// the ceiling checked above.
pub fn merge_tags(held: &mut Vec<Tag>, submitted: &[Tag]) -> Result<(), String> {
    let carried: HashSet<Option<&str>> = held.iter().map(|tag| tag.key.as_deref()).collect();
    let added: HashSet<Option<&str>> = submitted
        .iter()
        .map(|tag| tag.key.as_deref())
        .filter(|key| !carried.contains(key))
        .collect();
    let resulting = held.len() + added.len();
    if resulting > MAX_TAGS_PER_RESOURCE {
        return Err(format!(
            "These tags would leave the resource carrying {resulting} tags; a resource \
             carries at most {MAX_TAGS_PER_RESOURCE} tags"
        ));
    }

    let mut merged = held.clone();
    // Where each key sits in `merged`, so a re-submitted key is found by lookup rather
    // than by scanning the list again for every entry submitted.
    let mut position: HashMap<Option<String>, usize> = HashMap::new();
    for (at, tag) in merged.iter().enumerate() {
        position.entry(tag.key.clone()).or_insert(at);
    }
    for tag in submitted {
        match position.get(&tag.key) {
            Some(&at) => merged[at].value = tag.value.clone(),
            None => {
                position.insert(tag.key.clone(), merged.len());
                merged.push(tag.clone());
            }
        }
    }
    *held = merged;
    Ok(())
}

/// Take every tag whose key is one of `keys` off the tag set `held` a resource carries.
///
/// `TagKeys` is "a list of tag keys to remove from the resource" (`RemoveTags$TagKeys`
/// doc, Smithy model), so a key names the resource's tag of that key whatever value it
/// holds, the tags beside the named ones keep their place and their values, and a key the
/// resource carries no tag for takes nothing off — which is what makes removing the same
/// key twice leave the resource exactly as the first call did.
pub fn remove_tag_keys(held: &mut Vec<Tag>, keys: &[String]) {
    held.retain(|tag| {
        tag.key
            .as_deref()
            .is_none_or(|key| !keys.iter().any(|named| named == key))
    });
}

/// The `Tag$Value` a tag submitted without one is held with is the sibling reading
/// ([`held_tags`]), which every write through [`TagSetMut::store`] goes through.
///
/// The tag set of ONE Amazon EMR resource, for an operation that changes it.
///
/// A record holds its tags in one of two ways: a record the wire shapes are PROJECTED
/// from ([`ClusterRecord`]) always holds the list, while a record held AS its wire shape
/// (a Studio, a session) reports `Tags` only when the resource carries some. A tag
/// operation reads the set the resource holds and stores the set it computed through
/// here, so it never has to know which kind of record its request reached.
#[derive(Debug)]
pub enum TagSetMut<'a> {
    /// A record that always holds its tag list.
    List(&'a mut Vec<Tag>),
    /// A record that reports its tags only when it carries some.
    Optional(&'a mut Option<Vec<Tag>>),
}

impl TagSetMut<'_> {
    /// The tags the resource carries now.
    pub fn held(&self) -> Vec<Tag> {
        match self {
            Self::List(held) => held.to_vec(),
            Self::Optional(Some(held)) => held.to_vec(),
            Self::Optional(None) => Vec::new(),
        }
    }

    /// Store `tags` as the resource's WHOLE tag set, each entry as the resource holds it
    /// ([`held_tags`]). A resource left carrying none reports no tags at all, the way one
    /// created without any does.
    pub fn store(&mut self, tags: Vec<Tag>) {
        let tags = held_tags(tags);
        match self {
            Self::List(held) => **held = tags,
            Self::Optional(held) => **held = (!tags.is_empty()).then_some(tags),
        }
    }
}
