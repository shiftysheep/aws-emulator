// SPDX-License-Identifier: CC0-1.0

//! WHICH expression a `@pattern` requirement of this service QUOTES, where the expression the
//! service publishes for a shape is not the one the model snapshot writes for it.
//!
//! # The rule
//!
//! A constraint clause quotes the regular expression the SERVICE publishes for the refused
//! member's shape — "Member must satisfy regular expression pattern: <expression>" — and that
//! is normally the model's own text with the whole-value `^`/`$` pair dropped
//! (`service_common::validation::unanchored`, the rendering this service states everywhere
//! else).
//!
//! The layer-name member every layer operation takes is the one member of this model whose
//! constraints are not one reading. The model declares TWO shapes for a layer's name
//! (`smithy_query(query="shape", shape="LayerName,LayerNameOrArn")`): `LayerName`, a name of
//! at most 140 characters whose alternation writes each branch's run unbounded (`+`) with the
//! group around the ARN branch alone, and `LayerNameOrArn`, a name OR a layer ARN of at most
//! 2048 characters whose alternation splices the 140-character bound into both branches
//! (`{1,140}`) and groups the whole alternation. The two describe one language within 140
//! characters, written two ways, and the operations' input members target the second — while
//! WHICH of the two an operation's own validator holds the member to is the operation's, and
//! the recorded answers are what say so:
//!
//! * the LISTING of a layer's versions answers the FIRST reading: the grammar clause quotes the
//!   unbounded spelling, and a name past 140 characters is refused for that bound rather than
//!   for the grammar — corpus `simparity-wire-aws-v1`, fixture
//!   `lambda-lls-malformed-layer-name-vs-absent-name`, steps `task#1` (a name carrying
//!   characters the grammar admits in no position, answered with the grammar clause over the
//!   unbounded spelling) and `task#3` (a name of more characters than the bound allows,
//!   answered with the bound clause);
//! * every other operation — the READ of one layer version among them — answers the reading its
//!   input member TARGETS, so its clause quotes the model's own text and a name past 140
//!   characters breaks that text's bounded runs: the grammar clause again, with no bound to
//!   restate.
//!
//! So [`quoted_pattern_for`] answers WHICH expression a layer-name clause quotes and
//! [`as_published_constraint_for`] WHICH requirement the value broke, each from the reading the
//! called operation holds the member to ([`LAYER_NAME_READINGS`], one entry per carrier of the
//! member) and, for the requirement, from the VALUE the request submitted; the CHECK stays the
//! model's pattern as written for every operation, which admits exactly the values the first
//! reading's two constraints together admit.
//!
//! # What is this service's and what is not
//!
//! Only WHICH expression is quoted, and which requirement a value broke where an operation
//! reads the member on the bounded shape. The envelope, the member path, the value echo and
//! every requirement sentence are `service-common`'s and the framework's, and the drop of the
//! whole-value pair for every other pattern of this model is delegated to rather than
//! restated, so a caller cannot be told one broken constraint two ways: these are the ONE
//! rendering both of this service's refusal paths hand to the shared renderer
//! ([`super::stated_violations`]).

use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use ::service_common::validation::unanchored;

/// The `@pattern` the model declares for the shape every layer operation's name member
/// TARGETS (`smithy_query(query="shape", shape="LayerNameOrArn")`), as written.
///
/// Held as the KEY of the rendering below rather than as a check: nothing is judged against
/// this text here — the framework's own constraint walk judges a value against the member's
/// schema, which carries the model's pattern.
pub const DECLARED_LAYER_NAME_PATTERN: &str = r"^(arn:(aws[a-zA-Z-]*)?:lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\d{1}:\d{12}:layer:[a-zA-Z0-9-_]{1,140}|[a-zA-Z0-9-_]{1,140})$";

/// The expression of the OTHER reading the model declares for a layer's name
/// (`smithy_query(query="shape", shape="LayerName")`, the 140-character shape), without the
/// whole-value pair: the same alternation of a layer version's ARN and a bare layer name, with
/// each branch's run written unbounded and the group around the ARN branch.
pub const PUBLISHED_LAYER_NAME_PATTERN: &str = r"(arn:(aws[a-zA-Z-]*)?:lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\d{1}:\d{12}:layer:[a-zA-Z0-9-_]+)|[a-zA-Z0-9-_]+";

/// WHICH of the two readings an operation's own validator holds a layer name to.
///
/// The distinction is the operation's and not the member's: the snapshot gives every carrier of
/// a layer name the SAME member — `LayerNameOrArn`, `@required`, `@httpLabel`, `@length 1..2048`
/// and the one `@pattern` (`smithy_query(query="operation",
/// operation="GetLayerVersion,ListLayerVersions,DeleteLayerVersion,GetLayerVersionPolicy,AddLayerVersionPermission,PublishLayerVersion,RemoveLayerVersionPermission")`
/// answers that member identically for all seven) — so there is no fact of the request or of the
/// model to derive the reading from, and the recorded answers are what state it per operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LayerNameReading {
    /// The 140-character shape: a grammar clause of this operation quotes
    /// [`PUBLISHED_LAYER_NAME_PATTERN`] and a name past that bound is refused for the bound
    /// ([`PUBLISHED_LAYER_NAME_LENGTH`]) rather than for the grammar.
    Bounded,
    /// The shape the member TARGETS: a clause quotes the model's own text and a name past 140
    /// characters breaks that text's bounded runs, which is the grammar clause with no bound to
    /// restate.
    Targeted,
}

/// Every operation of this service that carries a layer name, with the reading its validator
/// holds the member to — the WHOLE surface, so the question below is a total function of the
/// operation rather than a list of exceptions that grows by one each time a fixture is read.
/// The surface is the model's (`smithy_query(query="digest")`: the
/// `/2018-10-31/layers/{LayerName}/…` bindings).
///
/// The recordings behind each side, in the corpora this emulator is replayed against:
///
/// * the listing marked [`LayerNameReading::Bounded`] is recorded quoting the unbounded
///   expression for a name the grammar admits nowhere (wire fixture
///   `lambda-lls-malformed-layer-name-vs-absent-name`, step `task#1`) and refusing a name past
///   140 characters for that BOUND (same fixture, step `task#3`);
/// * the operations marked [`LayerNameReading::Targeted`] are recorded quoting the model's own
///   text: a layer name carrying a dot refused by `AddLayerVersionPermission` (wire fixture
///   `lambda-layer-permission-layer-name-with-dot-refused-plain-name-granted`, step `task#2`)
///   and by `DeleteLayerVersion`, where a name PAST 140 characters is recorded earning that
///   same grammar clause rather than a bound clause, which is the bounded runs of that text
///   failing — and so is the read of one layer version's POLICY (wire fixture
///   `lambda-get-layer-version-policy-name-length-edge`, step `task#5`).
///
/// The READ of one layer version is recorded answering the reading its member TARGETS: a bare
/// name past 140 characters — inside the member's own 2048-character bound and outside the
/// bounded runs of its pattern — is answered with the grammar clause over the model's own text
/// (wire fixture `lambda-get-layer-version-name-length-edge`, steps `task#3` and `task#4`, two
/// probes of that one input class). An earlier reading of that operation, taken from
/// `lambda-lls-malformed-layer-name-vs-absent-name`, is DECLINED for it: one operation cannot
/// answer one input class two ways, and the reading kept is the one the member's own shape
/// states, which this table needs no entry of its own for.
///
/// An operation this model adds later is not in this table and therefore takes the reading its
/// member targets, which is the model's own and needs no recording to state.
const LAYER_NAME_READINGS: [(&str, LayerNameReading); 7] = [
    ("GetLayerVersion", LayerNameReading::Targeted),
    ("ListLayerVersions", LayerNameReading::Bounded),
    ("PublishLayerVersion", LayerNameReading::Targeted),
    ("DeleteLayerVersion", LayerNameReading::Targeted),
    ("GetLayerVersionPolicy", LayerNameReading::Targeted),
    ("AddLayerVersionPermission", LayerNameReading::Targeted),
    ("RemoveLayerVersionPermission", LayerNameReading::Targeted),
];

/// The reading `operation` holds a layer name to. `None` — the refusal path that is handed the
/// violations with no operation named — and an operation the table does not name take
/// [`LayerNameReading::Targeted`], which is what the member they refused targets.
fn layer_name_reading(operation: Option<&str>) -> LayerNameReading {
    operation
        .and_then(|name| {
            LAYER_NAME_READINGS
                .iter()
                .find(|(carrier, _)| *carrier == name)
        })
        .map_or(LayerNameReading::Targeted, |(_, reading)| *reading)
}

/// Whether `operation` holds a layer name to the 140-character reading.
fn reads_the_bounded_layer_name(operation: Option<&str>) -> bool {
    layer_name_reading(operation) == LayerNameReading::Bounded
}

/// How this service quotes the expression of a `@pattern` requirement `operation` refused a
/// value for: the 140-character reading's expression for a layer name where that operation
/// reads it so, the published alternation for the tag operations' `Resource` label, whose
/// predicate admits one resource type more than that alternation names
/// ([`PUBLISHED_TAGGABLE_RESOURCE_PATTERN`]), and the model's own text without the whole-value
/// pair for everything else — including a clause [`as_published_constraint_for`] has already
/// restated onto the unbounded spelling, which carries no whole-value pair to drop and so is
/// quoted as written.
#[must_use]
pub fn quoted_pattern_for(operation: Option<&str>, pattern: &str) -> String {
    if pattern == DECLARED_LAYER_NAME_PATTERN && reads_the_bounded_layer_name(operation) {
        return PUBLISHED_LAYER_NAME_PATTERN.to_string();
    }
    if pattern == DECLARED_TAGGABLE_RESOURCE_PATTERN {
        return PUBLISHED_TAGGABLE_RESOURCE_PATTERN.to_string();
    }
    unanchored(pattern)
}

/// The number of characters the 140-character reading bounds a layer name at, published as
/// that shape's `@length` maximum beside the grammar above.
pub const PUBLISHED_LAYER_NAME_LENGTH: i64 = 140;

/// The `@pattern` the `Resource` label of the three tag operations is DECLARED with — the
/// acceptance predicate for that label, as this crate's overlay model states it
/// (`smithy-model/local-additions.json`, see `smithy-model/LOCAL-ADDITIONS.md`).
///
/// Held as the KEY of the rendering below rather than as a check: the framework's own
/// constraint walk judges a value against the member's schema, which carries this text.
pub const DECLARED_TAGGABLE_RESOURCE_PATTERN: &str = r"^arn:(aws[a-zA-Z-]*):lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\d{1}:\d{12}:(function:[a-zA-Z0-9-_]+(:(\$LATEST|[a-zA-Z0-9-_]+))?|layer:([a-zA-Z0-9-_]+)|code-signing-config:csc-[a-z0-9]{17}|event-source-mapping:[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}|(capacity-provider|network-connector):[a-zA-Z0-9-_]{1,64}|runtime/[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9])$";

/// The expression a `Resource` constraint clause QUOTES, which is the alternation AWS's own
/// refusals state: the same resource types, WITHOUT the runtime one and without the
/// whole-value pair.
///
/// The predicate is wider than the published expression for this member, exactly as the
/// compatibility filter's admitted set is wider than its published value set
/// ([`super::accepted_runtimes`]): a RUNTIME is a taggable Lambda resource — its tags are
/// written and read back — while the expression the service publishes for the label names the
/// resource types it always did. A value outside the predicate is therefore refused quoting
/// the published alternation, which is the requirement AWS states for it.
pub const PUBLISHED_TAGGABLE_RESOURCE_PATTERN: &str = r"arn:(aws[a-zA-Z-]*):lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\d{1}:\d{12}:(function:[a-zA-Z0-9-_]+(:(\$LATEST|[a-zA-Z0-9-_]+))?|layer:([a-zA-Z0-9-_]+)|code-signing-config:csc-[a-z0-9]{17}|event-source-mapping:[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}|(capacity-provider|network-connector):[a-zA-Z0-9-_]{1,64})";

/// [`PUBLISHED_LAYER_NAME_PATTERN`] as the expression a WHOLE value has to match, compiled
/// once.
///
/// A Smithy `@pattern` is a FIND rather than a total match, so the published grammar — which
/// carries no anchor of its own — is anchored as a group here, exactly as the snapshot anchors
/// the same alternation. An expression that fails to compile leaves every value judged as the
/// snapshot's pattern judged it, which is the policy the framework's own constraint walk
/// applies: nothing is restated because an expression could not be read.
static PUBLISHED_LAYER_NAME: ::std::sync::LazyLock<Option<::regex::Regex>> =
    ::std::sync::LazyLock::new(|| {
        ::regex::Regex::new(&format!("^(?:{PUBLISHED_LAYER_NAME_PATTERN})$")).ok()
    });

/// Whether the published grammar admits `value` END TO END: a layer version's ARN, or a bare
/// layer name, of any length.
fn grammatical_layer_name(value: &str) -> bool {
    PUBLISHED_LAYER_NAME
        .as_ref()
        .is_some_and(|expression| expression.is_match(value))
}

/// `violation` restated as the constraint the operation that refused it publishes for the
/// member, where that operation reads a layer name on the 140-character shape and the model's
/// text folds that shape's two constraints into one.
///
/// That reading publishes its grammar and its length bound separately, and the model's text
/// writes the bound INSIDE the grammar ([`DECLARED_LAYER_NAME_PATTERN`]), so one pattern
/// failure stands for either: a value the unbounded grammar admits broke the BOUND and nothing
/// else, and is stated as the bound ([`PUBLISHED_LAYER_NAME_LENGTH`] characters, which is how
/// `@length` counts a string). A value the grammar does not admit broke the grammar and keeps
/// the pattern clause.
///
/// An operation that reads the member on the 140-character shape states the requirement the
/// value actually broke; every other violation — and every violation of an operation that reads
/// the member on the shape it targets — is handed back as it came: this decides which
/// requirement is stated, never whether a value is refused.
#[must_use]
pub fn as_published_constraint_for(operation: Option<&str>, violation: Violation) -> Violation {
    let ViolationKind::Pattern(pattern) = &violation.kind else {
        return violation;
    };
    if pattern != DECLARED_LAYER_NAME_PATTERN || !reads_the_bounded_layer_name(operation) {
        return violation;
    }
    // The echo is the value as submitted (`service_common::validation::quoted_echo_up_to`); a
    // refusal that carries none — the path that is handed the violations alone — states nothing
    // about which constraint was broken, so its clause stays the grammar's.
    let Some(value) = violation.value.as_deref() else {
        return violation;
    };
    let too_long = i64::try_from(value.chars().count()).unwrap_or(i64::MAX)
        > PUBLISHED_LAYER_NAME_LENGTH;
    if !too_long || !grammatical_layer_name(value) {
        return violation;
    }
    Violation {
        kind: ViolationKind::MaxLength(PUBLISHED_LAYER_NAME_LENGTH),
        ..violation
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the reading is a TOTAL function of the operation — every carrier of a layer name has
    /// exactly one entry, and anything the table does not name takes the reading its member
    /// targets.
    #[test]
    fn every_carrier_of_a_layer_name_has_one_reading() {
        // The carriers are the model's own (`smithy_query(query="digest")`: the
        // `/2018-10-31/layers/{LayerName}/…` bindings), written out so a carrier the table forgets
        // shows up here rather than silently taking the default.
        let carriers = [
            "GetLayerVersion",
            "ListLayerVersions",
            "PublishLayerVersion",
            "DeleteLayerVersion",
            "GetLayerVersionPolicy",
            "AddLayerVersionPermission",
            "RemoveLayerVersionPermission",
        ];
        for carrier in carriers {
            let named = LAYER_NAME_READINGS
                .iter()
                .filter(|(operation, _)| *operation == carrier)
                .count();
            assert_eq!(
                named, 1,
                "case {carrier:?}: expected exactly one reading in the table, got {named}"
            );
        }
        assert_eq!(
            LAYER_NAME_READINGS.len(),
            carriers.len(),
            "the table names a carrier the model does not: {LAYER_NAME_READINGS:?}"
        );
        for (case, operation) in [
            ("an operation outside the table", Some("GetFunction")),
            ("a refusal with no operation named", None),
        ] {
            assert_eq!(
                layer_name_reading(operation),
                LayerNameReading::Targeted,
                "case {case:?}: expected the reading the member targets"
            );
        }
    }

    /// The operation the recordings show reading a layer name on the 140-character shape, and
    /// one that reads it on the shape its member targets, so every row below is asked of both.
    const BOUNDED: Option<&str> = Some("ListLayerVersions");
    const TARGETED: Option<&str> = Some("AddLayerVersionPermission");

    /// The READ of one layer version, which the recordings show reading the member on the shape
    /// it targets, like every operation but the listing.
    const TARGETED_READ: Option<&str> = Some("GetLayerVersion");

    /// RULE: the layer-name expression a clause quotes is the one the CALLED operation reads
    /// the member on, and every other pattern of this model is quoted exactly as the shared
    /// rendering quotes it, whichever operation refused.
    #[test]
    fn the_layer_name_expression_quoted_is_the_one_the_operation_reads() {
        // (case, the operation, the pattern as a member schema carries it, the expression a
        // clause quotes)
        let rows: &[(&str, Option<&str>, &str, &str)] = &[
            (
                "the layer-name alternation, refused by the operation reading the bounded shape",
                BOUNDED,
                DECLARED_LAYER_NAME_PATTERN,
                PUBLISHED_LAYER_NAME_PATTERN,
            ),
            (
                "the same alternation, refused by the READ of one layer version",
                TARGETED_READ,
                DECLARED_LAYER_NAME_PATTERN,
                &unanchored_declared(),
            ),
            (
                "the same alternation, refused by an operation reading the shape it targets",
                TARGETED,
                DECLARED_LAYER_NAME_PATTERN,
                &unanchored_declared(),
            ),
            (
                "the same alternation, refused with no operation named",
                None,
                DECLARED_LAYER_NAME_PATTERN,
                &unanchored_declared(),
            ),
            (
                "a whole-value pattern of another member, which loses its pair",
                BOUNDED,
                r"^[a-zA-Z0-9-_]+$",
                "[a-zA-Z0-9-_]+",
            ),
            (
                "a pattern the model writes without the pair, quoted as written",
                TARGETED,
                r"subnet-[0-9a-z]*",
                "subnet-[0-9a-z]*",
            ),
            (
                "the unbounded layer-name expression itself, which is no model text",
                BOUNDED,
                PUBLISHED_LAYER_NAME_PATTERN,
                PUBLISHED_LAYER_NAME_PATTERN,
            ),
        ];
        for (case, operation, pattern, expected) in rows {
            let stated = quoted_pattern_for(*operation, pattern);
            assert_eq!(
                stated, *expected,
                "case {case:?}: expected the clause to quote {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: the `Resource` label of the tag operations is checked against the predicate the
    /// overlay declares and refused quoting the expression the service publishes — which names
    /// the same resource types bar the runtime one, so a value outside the predicate is told
    /// the requirement AWS states for it.
    #[test]
    fn the_resource_predicate_admits_a_runtime_and_the_clause_quotes_the_published_set() {
        let declared = ::regex::Regex::new(DECLARED_TAGGABLE_RESOURCE_PATTERN)
            .expect("the declared expression compiles");
        let published = ::regex::Regex::new(&format!("^(?:{PUBLISHED_TAGGABLE_RESOURCE_PATTERN})$"))
            .expect("the published expression compiles");
        // (case, the value, whether the predicate admits it, whether the published expression
        // names it). The rows span the resource types the label addresses: one the published
        // expression names too, the RUNTIME the predicate adds, the two runtime values outside
        // the runtime name's own grammar, and a value no alternative admits.
        let rows: &[(&str, &str, bool, bool)] = &[
            (
                "a function",
                "arn:aws:lambda:us-west-2:000000000000:function:orders",
                true,
                true,
            ),
            (
                "a layer",
                "arn:aws:lambda:us-west-2:000000000000:layer:shared",
                true,
                true,
            ),
            (
                "a runtime",
                "arn:aws:lambda:us-west-2:000000000000:runtime/custom-base",
                true,
                false,
            ),
            (
                "a runtime name carrying a character its grammar admits nowhere",
                "arn:aws:lambda:us-west-2:000000000000:runtime/Custom-Base",
                false,
                false,
            ),
            (
                "a runtime VERSION, which is not the runtime resource",
                "arn:aws:lambda:us-west-2:000000000000:runtime/custom-base/version/1",
                false,
                false,
            ),
            (
                "a resource type no alternative names",
                "arn:aws:lambda:us-west-2:000000000000:alias:blue",
                false,
                false,
            ),
        ];
        for (case, value, admitted, names) in rows {
            assert_eq!(
                declared.is_match(value),
                *admitted,
                "case {case:?}: expected the predicate to admit {value:?} = {admitted}, got {}",
                declared.is_match(value)
            );
            assert_eq!(
                published.is_match(value),
                *names,
                "case {case:?}: expected the published expression to name {value:?} = {names}, \
                 got {}",
                published.is_match(value)
            );
        }

        // Whichever operation refused it, the clause quotes the published alternation — the
        // predicate's own text, anchors and runtime branch included, is never stated.
        for operation in [None, BOUNDED, TARGETED] {
            let stated = quoted_pattern_for(operation, DECLARED_TAGGABLE_RESOURCE_PATTERN);
            assert_eq!(
                stated, PUBLISHED_TAGGABLE_RESOURCE_PATTERN,
                "case {operation:?}: expected the published alternation to be quoted, got \
                 {stated:?}"
            );
        }
    }

    /// The model's own layer-name text as every clause that states that reading quotes it.
    fn unanchored_declared() -> String {
        unanchored(DECLARED_LAYER_NAME_PATTERN)
    }

    /// RULE: the two spellings describe one grammar within the published bound — every value one
    /// admits end to end the other admits too — so quoting the published expression does not
    /// state a different language than the member is checked against.
    #[test]
    fn both_spellings_admit_the_same_layer_names() {
        let declared = ::regex::Regex::new(&format!(
            "^(?:{})$",
            unanchored(DECLARED_LAYER_NAME_PATTERN)
        ))
        .expect("the snapshot's expression compiles");
        let published = ::regex::Regex::new(&format!("^(?:{PUBLISHED_LAYER_NAME_PATTERN})$"))
            .expect("the published expression compiles");
        // The rows span what the alternation generalises over: a bare name, each form of the
        // ARN branch, and the values neither branch admits.
        let rows: &[(&str, &str, bool)] = &[
            ("a bare layer name", "shared-helpers", true),
            ("a bare name of one character", "a", true),
            (
                "a layer ARN of the public partition",
                "arn:aws:lambda:us-west-2:000000000000:layer:shared",
                true,
            ),
            (
                "a layer ARN of another partition",
                "arn:aws-us-gov:lambda:us-gov-west-1:000000000000:layer:shared",
                true,
            ),
            ("a name carrying a space", "bad layer!", false),
            ("a name carrying a dot", "shared.helpers", false),
            ("nothing at all", "", false),
            (
                "an ARN of another service",
                "arn:aws:s3:::layer:shared",
                false,
            ),
        ];
        for (case, value, admitted) in rows {
            assert_eq!(
                declared.is_match(value),
                *admitted,
                "case {case:?}: expected the snapshot's expression to admit {value:?} = \
                 {admitted}, got {}",
                declared.is_match(value)
            );
            assert_eq!(
                published.is_match(value),
                *admitted,
                "case {case:?}: expected the published expression to admit {value:?} = \
                 {admitted}, got {}",
                published.is_match(value)
            );
        }

        // Past the 140-character BOUND the two part company by design: the model's runs stop
        // at the bound, the unbounded grammar does not, and that bound is the other reading's
        // own `@length` ([`as_published_constraint_for`]).
        let past_the_bound = "a".repeat(
            usize::try_from(PUBLISHED_LAYER_NAME_LENGTH).expect("the bound fits a usize") + 1,
        );
        assert!(
            !declared.is_match(&past_the_bound) && published.is_match(&past_the_bound),
            "case {:?}: expected only the published expression to admit a name past the \
             bound, got declared={} published={}",
            "a name of one character more than the bound",
            declared.is_match(&past_the_bound),
            published.is_match(&past_the_bound)
        );
    }

    /// RULE: a pattern failure on a layer name refused by an operation that reads the
    /// 140-character shape is restated as the constraint that value broke — the length bound
    /// where the unbounded grammar admits it, and the grammar otherwise — while the same
    /// failure refused by an operation reading the shape it targets keeps the model's own
    /// clause, quoted as that operation publishes it, and no other violation is touched.
    #[test]
    fn a_layer_name_the_grammar_admits_is_refused_for_the_published_bound() {
        let long_name = "a".repeat(141);
        let long_arn = format!(
            "arn:aws:lambda:us-west-2:000000000000:layer:{}",
            "b".repeat(200)
        );
        let bound = format!(
            "Member must have length less than or equal to {PUBLISHED_LAYER_NAME_LENGTH}"
        );
        let grammar = format!(
            "Member must satisfy regular expression pattern: {PUBLISHED_LAYER_NAME_PATTERN}"
        );
        let model_grammar = format!(
            "Member must satisfy regular expression pattern: {}",
            unanchored_declared()
        );
        // (case, the operation, the violation as the framework's walk reports it, the
        // requirement it states)
        let rows: Vec<(&str, Option<&str>, Violation, String)> = vec![
            (
                "a bare name of more characters than the bound allows",
                BOUNDED,
                pattern_violation(DECLARED_LAYER_NAME_PATTERN, Some(long_name.clone())),
                bound.clone(),
            ),
            (
                "a layer ARN whose name segment passes the bound",
                BOUNDED,
                pattern_violation(DECLARED_LAYER_NAME_PATTERN, Some(long_arn)),
                bound.clone(),
            ),
            (
                "a name the grammar admits nowhere",
                BOUNDED,
                pattern_violation(DECLARED_LAYER_NAME_PATTERN, Some("bad layer!".to_string())),
                grammar.clone(),
            ),
            (
                "a name the grammar admits nowhere, refused by the READ of one version",
                TARGETED_READ,
                pattern_violation(DECLARED_LAYER_NAME_PATTERN, Some("bad layer!".to_string())),
                model_grammar.clone(),
            ),
            (
                "a name past the bound, refused by the READ of one version",
                TARGETED_READ,
                pattern_violation(DECLARED_LAYER_NAME_PATTERN, Some(long_name.clone())),
                model_grammar.clone(),
            ),
            (
                "a name far past the bound, refused by that same read",
                TARGETED_READ,
                pattern_violation(DECLARED_LAYER_NAME_PATTERN, Some("z".repeat(2_000))),
                model_grammar.clone(),
            ),
            (
                "a long name the grammar admits nowhere, which broke the grammar too",
                BOUNDED,
                pattern_violation(DECLARED_LAYER_NAME_PATTERN, Some(format!("{long_name} !"))),
                grammar.clone(),
            ),
            (
                "a refusal carrying no echo of the value",
                BOUNDED,
                pattern_violation(DECLARED_LAYER_NAME_PATTERN, None),
                grammar,
            ),
            (
                "a name past the bound, refused by an operation reading the shape it targets",
                TARGETED,
                pattern_violation(DECLARED_LAYER_NAME_PATTERN, Some(long_name.clone())),
                model_grammar.clone(),
            ),
            (
                "a name the grammar admits nowhere, refused by that same operation",
                TARGETED,
                pattern_violation(DECLARED_LAYER_NAME_PATTERN, Some("bad layer!".to_string())),
                model_grammar,
            ),
            (
                "a pattern failure on another member of this model",
                BOUNDED,
                pattern_violation(r"^[a-zA-Z0-9-_]+$", Some(long_name)),
                "Member must satisfy regular expression pattern: [a-zA-Z0-9-_]+".to_string(),
            ),
        ];
        for (case, operation, violation, expected) in rows {
            let stated = as_published_constraint_for(operation, violation);
            let requirement = requirement_of(operation, &stated);
            assert_eq!(
                requirement, expected,
                "case {case:?}: expected the clause to state {expected:?}, got {requirement:?}"
            );
        }
    }

    /// One pattern violation of a layer-name member, as the framework's own walk reports it.
    fn pattern_violation(pattern: &str, value: Option<String>) -> Violation {
        Violation {
            path: "layerName".to_string(),
            kind: ViolationKind::Pattern(pattern.to_string()),
            value,
            sensitive: false,
        }
    }

    /// The requirement `violation` states, rendered through this service's own quoting for the
    /// operation that refused it.
    fn requirement_of(operation: Option<&str>, violation: &Violation) -> String {
        match &violation.kind {
            ViolationKind::Pattern(pattern) => format!(
                "Member must satisfy regular expression pattern: {}",
                quoted_pattern_for(operation, pattern)
            ),
            ViolationKind::MaxLength(max) => {
                format!("Member must have length less than or equal to {max}")
            }
            other => panic!("unexpected violation kind {other:?}"),
        }
    }
}
