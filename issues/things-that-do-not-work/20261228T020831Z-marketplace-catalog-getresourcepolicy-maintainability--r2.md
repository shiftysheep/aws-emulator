Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: de5039c7ece2a3f967e441e27f1804fa21abc902

# Read the `\w` of the ResourceARN pattern through `pattern_classes::is_word` instead of re-spelling it in `is_resource_arn`

_Filed: 2026-12-28T02:08:31Z_
_Operation: GetResourcePolicy | Class: maintainability_

> _Note: this issue was identified against the code base at commit `de5039c7ece2a3f967e441e27f1804fa21abc902`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate declares ONE place where the shorthand character classes of a published `@pattern` are read — the `src/state/pattern_classes.rs` module — precisely so that one value is never judged by two readings of the same class. `crate::state::is_change_set_name` honours that: it spells `^[\w\s+=.:@-]+$` out by calling `is_word` and `is_space`.

`crate::state::is_resource_arn` — the predicate behind `check_resource_arn`, which every operation addressed by a `ResourceArn` goes through (`GetResourcePolicy`, `PutResourcePolicy`, `DeleteResourcePolicy`, `TagResource`, `UntagResource`, `ListTagsForResource`) — spells the `\w` of `ResourceARN`'s `^arn:[\w+=/,.@-]+:aws-marketplace:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*$` out INLINE instead, twice, as `c.is_ascii_alphanumeric() || matches!(c, '_' | …)`. That is the same rule — "a `\w` is an ASCII letter, an ASCII digit or an underscore" — implemented a second and a third time, in copies that can drift from the one the rest of the crate reads a `\w` by. The two inline closures are today exactly `is_word(c) || matches!(c, '+' | '=' | '/' | ',' | '.' | '@' | '-')` and `is_word(c) || matches!(c, '+' | '=' | ',' | '.' | '@' | '-')`, so routing the `\w` half through `is_word` changes no response and no existing test; it only removes the second and third reading of the class.

## Evidence

The declared single place, and why it exists — `src/state/pattern_classes.rs:3-22`:

    //! How this crate reads the CHARACTER CLASSES of a `@pattern` it spells out as a
    //! predicate.
    …
    //! shorthand classes are the ASCII ones … so every predicate here
    //! reads them the same narrow way … That keeps one value from being judged by two readings of
    //! the same pattern
    …
    /// Whether `c` is a `\w`: an ASCII letter, an ASCII digit or an underscore.
    pub(crate) fn is_word(c: char) -> bool {
        c.is_ascii_alphanumeric() || c == '_'
    }

The sibling predicate that goes through it — `src/state.rs:4223-4233`:

    /// BOTH shorthand classes are read the one way this crate reads a shorthand
    /// class (the `pattern_classes` module): the pattern is the one the service
    /// publishes …
    pub fn is_change_set_name(value: &str) -> bool {
        (1..=CHANGE_SET_NAME_MAX).contains(&value.chars().count())
            && value
                .chars()
                .all(|c| is_word(c) || is_space(c) || matches!(c, '+' | '=' | '.' | ':' | '@' | '-'))
    }

The two copies that do not — `src/state/arns.rs:319-324`, inside `is_resource_arn`, which `src/state/arns.rs:304-305` documents as "[`RESOURCE_ARN_PATTERN`] spelled out as a predicate" for the pattern quoted at `src/state/arns.rs:297-298` (`^arn:[\w+=/,.@-]+:aws-marketplace:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*$`):

    let field = |c: char| {
        c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '=' | '/' | ',' | '.' | '@' | '-')
    };
    let segment = |c: char| {
        c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '=' | ',' | '.' | '@' | '-')
    };

The rule the duplication risks breaking is the one the suite already states — `tests/all/pattern_shorthand_classes.rs:5-9`:

    //! One rule is under test: a pattern this service publishes writes its Unicode classes out
    //! in full … so its shorthand classes are
    //! the ASCII ones — `\w` is an ASCII letter, digit or underscore … and
    //! every member this service judges against such a pattern is judged by that one reading.

Test coverage that must stay unchanged: `tests/all/pattern_shorthand_classes.rs` (the shorthand-class reading, incl. the unit cases in `src/state/pattern_classes.rs:84` `shorthand_classes_are_read_as_ascii`), `tests/all/resource_arn_shared_check.rs` and `tests/all/one_arn_parse_for_every_surface.rs` (the shared `ResourceArn` check across all six operations addressed by one), and `tests/all/shared_service_arn_fields.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state/pattern_classes.rs` and read lines 3-22: the module states it is where this crate reads a `\w`, so that "one value [is not] judged by two readings of the same pattern", and defines `is_word`.
2. Open `src/state.rs:4229-4233` (`is_change_set_name`) and observe the sibling predicate spelling its published `^[\w\s+=.:@-]+$` out via `is_word`/`is_space`.
3. Open `src/state/arns.rs:315-324` (`is_resource_arn`, the predicate for `RESOURCE_ARN_PATTERN` at lines 297-298) and observe the `\w` of `[\w+=/,.@-]` re-spelled inline as `c.is_ascii_alphanumeric() || matches!(c, '_' | …)` in BOTH the `field` and the `segment` closure — three readings of one class in the crate.
4. Confirm the reach: `grep -n 'check_resource_arn' src/ops/*.rs` shows `get_resource_policy.rs:156`, `put_resource_policy.rs:155`, `delete_resource_policy.rs:151`, `tag_resource.rs:157`, `untag_resource.rs:158`, `list_tags_for_resource.rs:161` all judge their `ResourceArn` through this one predicate.
5. Replace the two inline `c.is_ascii_alphanumeric() || matches!(c, '_' | …)` spellings with `is_word(c) || matches!(c, …)` (dropping `'_'` from the literal set); every response and every existing test is unchanged because the two forms are already the same set.
