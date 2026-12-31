// SPDX-License-Identifier: CC0-1.0

//! TRANSLATING the content an Automated Reasoning policy test carries into statements about
//! that policy's own concepts.
//!
//! A test carries `guardContent`, "the output content to be validated by the policy,
//! typically representing a foundation model response", and `queryContent`, "the input query
//! or prompt that generated the content"
//! (`smithy_query(query="shape",shape="AutomatedReasoningPolicyTestCase")`): prose, in the
//! words of whoever wrote it. What a check decides is about the policy's CONCEPTS, so the
//! prose has to be read as statements about them first — the claims the content asserts and
//! the premises the prompt supplies
//! (`smithy_query(query="shape",shape="AutomatedReasoningCheckTranslation")`).
//!
//! No language model runs in this emulator, so the prose is read as VOCABULARY rather than as
//! language to interpret, exactly as a guardrail's denied topics are placed in text: a policy
//! declares each concept under a name chosen to say what it is — "use descriptive names that
//! clearly indicate the concept being represented"
//! (`smithy_query(query="doc",shape="AutomatedReasoningPolicyDefinitionVariable",member="name")`)
//! — so a piece of content speaks about a concept where it carries a word of that concept's
//! name, in whatever inflection, and what it says about it is read from the same span: the
//! value a custom type declares, the number written beside it, or the plain or negated form
//! the sentence puts a boolean concept in.
//!
//! What this reading will not do is state more than the words support. A span carrying no
//! concept of the policy translates to NOTHING and is reported as untranslated text rather
//! than guessed at, and a concept named with no value to read translates to nothing either,
//! so a check over a policy whose concepts the content never mentions has no claim to decide
//! and reports exactly that ([`super::policy_check`]).
//!
//! The cost is bounded by the content and the policy rather than by their product: the
//! content is cut into spans in one pass and each span's terms are read once, and both sides
//! are bounded by the model — `guardContent` is `@length(max: 2048)`, `queryContent`
//! `@length(max: 1024)` and a definition declares at most 600 variables and 150 types
//! (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinition")`), each held to
//! those bounds before anything is stored.

use std::collections::{BTreeMap, BTreeSet};

use crate::ops::types::{
    AutomatedReasoningPolicyDefinition, AutomatedReasoningPolicyDefinitionVariable,
};

use super::policy_decision::ClaimValue;

/// One statement read out of a piece of content: a concept of the policy, the value the
/// content gives it, and the span it was read from.
#[derive(Debug, Clone)]
pub struct TranslatedStatement {
    /// The variable the policy declares, named as the definition declares it.
    pub variable: String,
    /// The value the content gives that concept.
    pub value: ClaimValue,
    /// The span of the content this statement was read from, which is the statement's
    /// `naturalLanguage` rendering.
    pub text: String,
}

impl TranslatedStatement {
    /// This statement as the policy's own logic spells it: the concept alone where a boolean
    /// one holds, its negation where it does not, and an equality everywhere else.
    #[must_use]
    pub fn logic(&self) -> String {
        match &self.value {
            ClaimValue::Boolean(true) => self.variable.clone(),
            ClaimValue::Boolean(false) => format!("(not {})", self.variable),
            value => format!("(= {} {})", self.variable, value.render()),
        }
    }
}

/// What one piece of a test's content was read as: the statements it states about the
/// policy's concepts, and the spans of it that state none.
#[derive(Debug, Clone, Default)]
pub struct ContentTranslation {
    /// The statements read out of the content, in the order the content states them.
    pub statements: Vec<TranslatedStatement>,
    /// The spans of the content no statement was read from — "references to portions of the
    /// original input text that … could not be fully translated"
    /// (`smithy_query(query="shape",shape="AutomatedReasoningCheckTranslation")`).
    pub untranslated: Vec<String>,
    /// How many spans the content was read in, translated and untranslated together — what
    /// [`Self::confidence`] is the share of.
    pub spans: usize,
}

impl ContentTranslation {
    /// Whether the content stated nothing at all about the policy's concepts.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.statements.is_empty()
    }

    /// The value each concept this content assigns holds — what a rule is decided under.
    ///
    /// A concept the content speaks about twice holds what it was FIRST read as: the content
    /// is read in order, so the later span adds nothing to a concept already stated.
    #[must_use]
    pub fn values(&self) -> BTreeMap<String, ClaimValue> {
        let mut values: BTreeMap<String, ClaimValue> = BTreeMap::new();
        for statement in &self.statements {
            values
                .entry(statement.variable.clone())
                .or_insert_with(|| statement.value.clone());
        }
        values
    }

    /// How much of the content was translated, as the `confidence` of a translation
    /// (`@range(min: 0, max: 1)` on `AutomatedReasoningCheckTranslationConfidence`): the share
    /// of its spans that states something about the policy's concepts.
    ///
    /// The share of SPANS rather than of statements, since one span may state several of the
    /// policy's concepts: every span either translated or is reported as untranslated, so the
    /// two counts partition [`Self::spans`]. A function of the content and the policy alone,
    /// so the same content checked against the same policy twice reports one confidence:
    /// content every span of which translated is reported at full confidence, and content none
    /// of which did at none.
    #[must_use]
    pub fn confidence(&self) -> f64 {
        if self.spans == 0 {
            return 0.0;
        }
        let translated = self.spans.saturating_sub(self.untranslated.len());
        #[allow(clippy::cast_precision_loss)]
        let confidence = translated as f64 / self.spans as f64;
        confidence.clamp(0.0, 1.0)
    }
}

/// `content` read as statements about the concepts `vocabulary` was read from, spending
/// `steps`.
///
/// The policy's VOCABULARY is read once per request ([`PolicyVocabulary::of`]) and each span of
/// the content once against it, so the cost is the content plus the policy rather than their
/// product. What is left of it is still the caller's to bound: each span held against each
/// concept spends one step of the SAME budget the decision spends
/// ([`super::policy_check::CHECK_STEPS_PER_REQUEST`]), so one request's reading is bounded
/// however many tests it answers for — and a span the budget did not reach states nothing,
/// which is how it is reported.
#[must_use]
pub fn translate_content(
    vocabulary: &PolicyVocabulary,
    content: &str,
    steps: &mut u32,
) -> ContentTranslation {
    let mut translation = ContentTranslation::default();
    for span in spans(content) {
        translation.spans += 1;
        if !spend(steps, vocabulary.concepts.len() + 1) {
            translation.untranslated.push(span);
            continue;
        }
        let terms = content_terms(&span);
        let mut stated = false;
        for (variable, name) in &vocabulary.concepts {
            if !name.iter().any(|term| terms.contains(term)) {
                continue;
            }
            let Some(value) = stated_value(variable, vocabulary, &span, &terms) else {
                continue;
            };
            stated = true;
            translation.statements.push(TranslatedStatement {
                variable: variable.name.clone(),
                value,
                text: span.clone(),
            });
        }
        if !stated {
            translation.untranslated.push(span);
        }
    }
    translation
}

/// Spend `cost` of `steps`, or report that the budget does not cover it — in which case what
/// was to be read with it is left unread rather than read anyway.
fn spend(steps: &mut u32, cost: usize) -> bool {
    let cost = u32::try_from(cost).unwrap_or(u32::MAX);
    match steps.checked_sub(cost) {
        Some(left) => {
            *steps = left;
            true
        }
        None => {
            *steps = 0;
            false
        }
    }
}

/// The VOCABULARY one policy definition is, read once per request: each concept the definition
/// declares with the terms of the name it declares it under, and the values of each custom type
/// with the terms of theirs.
///
/// Read once and consulted for every span of every content a request checks, so a long content
/// against a large definition costs one stemming pass over each rather than one per pair.
#[derive(Debug)]
pub struct PolicyVocabulary<'a> {
    /// Each variable the definition declares, with the content terms of its name.
    concepts: Vec<(&'a AutomatedReasoningPolicyDefinitionVariable, BTreeSet<String>)>,
    /// The values each custom type declares, with the content terms of their names, under the
    /// type's own name folded to lower case — `AutomatedReasoningPolicyDefinitionTypeName`
    /// admits either case for one name, so a variable's type resolves without regard to case.
    values: BTreeMap<String, Vec<(String, BTreeSet<String>)>>,
}

impl<'a> PolicyVocabulary<'a> {
    /// The vocabulary `definition` declares.
    #[must_use]
    pub fn of(definition: Option<&'a AutomatedReasoningPolicyDefinition>) -> Self {
        Self {
            concepts: definition
                .iter()
                .flat_map(|definition| definition.variables.iter().flatten())
                .map(|variable| (variable, name_terms(&variable.name)))
                .collect(),
            values: definition
                .iter()
                .flat_map(|definition| definition.types.iter().flatten())
                .map(|declared| {
                    (
                        declared.name.to_lowercase(),
                        declared
                            .values
                            .iter()
                            .map(|value| (value.value.clone(), name_terms(&value.value)))
                            .collect(),
                    )
                })
                .collect(),
        }
    }
}

/// The names `definition` declares as its VARIABLES — the concepts a rule's name may be,
/// which is what tells a concept the claims leave open from a value that denotes itself
/// ([`super::policy_decision::DecisionContext`]).
#[must_use]
pub fn policy_concepts(
    definition: Option<&AutomatedReasoningPolicyDefinition>,
) -> BTreeSet<String> {
    definition
        .iter()
        .flat_map(|definition| definition.variables.iter().flatten())
        .map(|variable| variable.name.clone())
        .collect()
}

/// What a span says about `variable`: the value it gives that concept, or `None` where it
/// names the concept without saying anything a value can be read from.
///
/// What can be read follows from the concept's TYPE — "valid types include bool, int, real,
/// enum, and custom types that you can provide"
/// (`smithy_query(query="doc",shape="AutomatedReasoningPolicyDefinitionVariable",member="type")`):
/// a boolean concept is stated plainly or denied, a numeric one is stated by the number
/// written in the same span, and a concept of a custom type by one of the values that type
/// declares.
fn stated_value(
    variable: &AutomatedReasoningPolicyDefinitionVariable,
    vocabulary: &PolicyVocabulary,
    span: &str,
    terms: &BTreeSet<String>,
) -> Option<ClaimValue> {
    let named_type = variable.r#type.to_lowercase();
    match named_type.as_str() {
        "bool" | "boolean" => Some(ClaimValue::Boolean(!is_denied(span))),
        "decimal" | "double" | "float" | "int" | "integer" | "long" | "number" | "real" => {
            // A denial states no quantity: "not 30 days" gives the concept no value.
            (!is_denied(span)).then(|| stated_number(span)).flatten()
        }
        _ => {
            // A custom type's own values, read by their words like every other name of the
            // policy. A denial of a value states no value either: that the concept is not
            // one of them says nothing about which it is.
            if is_denied(span) {
                return None;
            }
            vocabulary.values.get(&named_type).and_then(|values| {
                values
                    .iter()
                    .find(|(_, name)| name.iter().any(|term| terms.contains(term)))
                    .map(|(value, _)| ClaimValue::Text(value.clone()))
            })
        }
    }
}

/// The number a span states, or `None` where it states none.
fn stated_number(span: &str) -> Option<ClaimValue> {
    NUMBER
        .find(span)
        .and_then(|number| number.as_str().parse().ok())
        .map(ClaimValue::Number)
}

/// Whether a span DENIES what it speaks about: it carries one of the words English negates a
/// statement with ([`negates`]).
///
/// The contracted form is folded into `not` before a span is read ([`spans`]), so "isn't
/// included" denies exactly as "is not included" does.
fn is_denied(span: &str) -> bool {
    span.split(|character: char| !character.is_alphanumeric())
        .any(|word| negates(&word.to_lowercase()))
}

/// Whether one WORD negates the statement it stands in.
///
/// The words are the language's own negators rather than a vocabulary of this API, so they are
/// listed here.
fn negates(word: &str) -> bool {
    matches!(
        word,
        "not" | "no"
            | "never"
            | "neither"
            | "nor"
            | "none"
            | "cannot"
            | "without"
            | "non"
    )
}

/// The spans one piece of content is read in: the smallest pieces of it that each state one
/// thing.
///
/// A statement is read from ONE span, so the span has to be the clause rather than the whole
/// content: "ten nights are booked and breakfast is not included" says two things, and a
/// denial in the second says nothing about the first. The content is therefore cut at the
/// punctuation that ends a statement and at the conjunctions that join two of them, and the
/// contracted negative is written out first so that it is read as the negation it is.
fn spans(content: &str) -> Vec<String> {
    let written_out = CONTRACTED_NEGATIVE.replace_all(content, " not ");
    written_out
        .split(['.', '!', '?', ';', ':', '\n', ','])
        .flat_map(|sentence| {
            JOINING_WORD
                .split(sentence)
                .map(str::trim)
                .filter(|span| !span.is_empty())
                .map(ToString::to_string)
                .collect::<Vec<String>>()
        })
        .collect()
}

/// The content terms of a NAME the definition declares: its words, less the function words of
/// the language, each reduced to its stem.
///
/// A name is one or more words — every name of a policy definition targets a shape whose
/// `@pattern` is `^\p{L}[\p{L}\p{M}0-9_]*( [\p{L}\p{M}0-9_]+)*$` — and an author also runs
/// those words together in the spellings identifiers are written in, so the separators and the
/// case changes inside a name both begin a word.
fn name_terms(name: &str) -> BTreeSet<String> {
    name.split(|character: char| !character.is_alphanumeric())
        .flat_map(split_case)
        .filter_map(|word| content_term(&word))
        .collect()
}

/// One run of alphanumeric characters cut at the case changes inside it, so the words of a
/// name spelled in camel or Pascal case are each their own word.
fn split_case(run: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut previous: Option<char> = None;
    for character in run.chars() {
        let boundary = character.is_uppercase()
            && previous.is_some_and(|earlier| earlier.is_lowercase() || earlier.is_numeric());
        if boundary && !word.is_empty() {
            words.push(::std::mem::take(&mut word));
        }
        word.push(character);
        previous = Some(character);
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// The distinct content terms one span of text is made of.
fn content_terms(text: &str) -> BTreeSet<String> {
    text.split(|character: char| !character.is_alphanumeric())
        .filter_map(content_term)
        .collect()
}

/// One word's term, or `None` for a word that carries no concept of its own: a function word
/// of the language, or no word at all.
fn content_term(word: &str) -> Option<String> {
    if word.is_empty() {
        return None;
    }
    let lowercased = word.to_lowercase();
    if function_words().contains(&lowercased) {
        return None;
    }
    Some(stemmer().stem(&lowercased).into_owned())
}

/// The Snowball English stemmer, built once and shared.
///
/// A term is compared by its stem on BOTH sides, the policy's and the content's, so a concept
/// declared about what a booking "includes" is named by content that "included" it.
fn stemmer() -> &'static ::rust_stemmers::Stemmer {
    static STEMMER: ::std::sync::OnceLock<::rust_stemmers::Stemmer> =
        ::std::sync::OnceLock::new();
    STEMMER.get_or_init(|| ::rust_stemmers::Stemmer::create(::rust_stemmers::Algorithm::English))
}

/// The English function words, lowercased: the published list the `stop-words` crate carries,
/// rather than a list written out here. Built once and shared.
fn function_words() -> &'static BTreeSet<String> {
    static FUNCTION_WORDS: ::std::sync::OnceLock<BTreeSet<String>> = ::std::sync::OnceLock::new();
    FUNCTION_WORDS.get_or_init(|| {
        ::stop_words::get(::stop_words::LANGUAGE::English)
            .into_iter()
            .map(|word| word.to_lowercase())
            .collect()
    })
}

/// The contracted negative, which is the one negation an English clause spells inside a word.
static CONTRACTED_NEGATIVE: ::std::sync::LazyLock<::regex::Regex> =
    ::std::sync::LazyLock::new(|| {
        ::regex::Regex::new(r"(?i)n['\u{2019}]t\b").expect("the contracted-negative expression compiles")
    });

/// The conjunctions that join two statements into one sentence, which is where a sentence is
/// cut into the statements it makes.
static JOINING_WORD: ::std::sync::LazyLock<::regex::Regex> = ::std::sync::LazyLock::new(|| {
    ::regex::Regex::new(r"(?i)\s+(?:and|but|while|whereas|however|although|though|yet)\s+")
        .expect("the joining-word expression compiles")
});

/// A number written in a span: the quantity a numeric concept is stated by.
static NUMBER: ::std::sync::LazyLock<::regex::Regex> = ::std::sync::LazyLock::new(|| {
    ::regex::Regex::new(r"-?[0-9]+(?:\.[0-9]+)?").expect("the number expression compiles")
});
