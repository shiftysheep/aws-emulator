Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: 41df47014d9425c728e642403db1ba2d00596ecc

# An Expected.N.Exists that is PRESENT but EMPTY is read as an explicit `false`, against the API's own "unspecified" refusal and against the crate's own "an empty field states nothing" readers

_Filed: 2026-12-29T14:08:28Z_
_Operation: ListExports | Class: validation_

> _Note: this issue was identified against the code base at commit `41df47014d9425c728e642403db1ba2d00596ecc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The conditional-write reader of the 2009-04-15 surface this crate serves (`submitted_condition`, used by `PutAttributes` and `DeleteAttributes`) reads `Expected.N.Exists` straight out of the decoded group and classifies the condition with `is_true`, so a parameter the request carries with NO characters (`Expected.0.Exists=`, or a bare `Expected.0.Exists`) is read as an explicit `Exists=false`.

Two wrong answers follow, each contradicting the sentence this very module publishes for the refusal it states:

1. `Expected.0.Name=colour&Expected.0.Exists=` with no `Expected.0.Value` is SERVED, and the write is silently held to "the item must not hold `colour`" — a condition the caller never stated. The surface's own refusal for the unspecified case says the opposite: "If Expected.Exists=true or unspecified, then Expected.Value has to be specified". The match arm that states it (`(None, _)`) is unreachable for this request because the empty value matched the arm above it.
2. `Expected.0.Name=colour&Expected.0.Value=blue&Expected.0.Exists=` is REFUSED 400 `ExistsAndExpectedValue` with the sentence "Expected.Exists=false and Expected.Value cannot be specified together" — an assertion about what the caller sent that is false: the request specified no `Exists=false`, it specified nothing at all under that name.

The same raw read applies to `Expected.N.Value`: `Expected.0.Value=` is read as an expected value of the empty string, so the write is judged against a value the caller never gave and refused `ConditionalCheckFailed` naming it.

This crate already has the reading that resolves this. Two sibling readers on this same wire normalise a parameter carrying no characters to "not supplied" — `signature_version_2::named` ("an empty credential field presents nothing") and `sdb_query_api::named_action` (an empty `Action` is `MissingAction`, not an action named ""). `submitted_condition` is the one reader of this wire that skips it, and the crate's two statements about this parameter's default contradict each other: `is_true`'s doc says anything that is not `true` "is the parameter's own default for every boolean of this API (`Replace`, `Expected.Exists`, `ConsistentRead`)" — i.e. false — while the published `IncompleteExpectedExpression` sentence says an unspecified `Expected.Exists` behaves as `true` and demands a `Value`. The code follows the first for an EMPTY field and the second for an ABSENT one, a distinction neither statement draws.

## Evidence

The reader, services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api/items.rs:300-314:

            let value = optional_member(&group, EXPECTED_GROUP, index, VALUE_MEMBER)?;
            let exists = group.get(EXISTS_MEMBER).copied();
            submitted = Some(match (value, exists) {
                (Some(_), Some(exists)) if !is_true(exists) => {
                    return Err(envelope::exists_and_expected_value())
                }
                (None, Some(exists)) if !is_true(exists) => Condition::Absent {
                    name: name.to_string(),
                },
                (None, _) => return Err(envelope::incomplete_expected_expression()),
                (Some(value), _) => Condition::HoldsValue { ... },
            });

The sentence the surface publishes for the unspecified case, services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api/envelope.rs:369-379:

    /// The refusal for a condition that expects an attribute to exist without saying what
    /// value it should hold.
    pub fn incomplete_expected_expression() -> QueryApiError {
        QueryApiError {
            status: CLIENT_ERROR_STATUS,
            code: "IncompleteExpectedExpression",
            message: "If Expected.Exists=true or unspecified, then Expected.Value has to be \
                      specified"

and the one it states for the combination, envelope.rs:346-355:

    /// The refusal for a condition that both expects a value and expects the attribute not to
    /// exist.
    pub fn exists_and_expected_value() -> QueryApiError {
        ... code: "ExistsAndExpectedValue",
            message: "Expected.Exists=false and Expected.Value cannot be specified together"

That an empty field really reaches the reader as `Some("")`, vendor/smithy-schema-server/src/query.rs:98-107 (cited, not to be changed):

    /// Parse a form-urlencoded body into decoded `(key, value)` pairs, preserving
    /// order. A pair with no `=` is treated as a key with an empty value.
    ...
            Some((k, v)) => (form_decode(k), form_decode(v)),
            None => (form_decode(seg), String::new()),

The two statements of this crate about the default, which disagree — services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api/parameters.rs:146-154:

    /// Whether `value` is the Query API's spelling of true.
    ///
    /// The API documents a boolean parameter as `true` or `false`; the comparison is
    /// case-insensitive so a client that sends `True` is not read as having sent false.
    /// Anything else is not true, which is the parameter's own default for every boolean of
    /// this API (`Replace`, `Expected.Exists`, `ConsistentRead`).
    pub fn is_true(value: &str) -> bool {
        value.trim().eq_ignore_ascii_case("true")
    }

The sibling readers of this same wire that DO normalise an empty parameter to "not supplied" — services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api/signature_version_2.rs:264-271:

    /// The value of `name`, trimmed, or `None` when the request carries no such parameter or
    /// carries it empty — an empty credential field presents nothing.
    fn named<'p>(parameters: &'p QueryParameters, name: &str) -> Option<&'p str> {
        parameters.value(name).map(str::trim).filter(|value| !value.is_empty())
    }

and services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api.rs:186-192:

    /// The `Action` the request names, trimmed, or `None` when it names none.
    fn named_action(parameters: &QueryParameters) -> Option<&str> {
        parameters.value(ACTION_PARAMETER).map(str::trim).filter(|action| !action.is_empty())
    }

Test coverage: none. The suite that pins the condition rules only ever sends the literal value — services/service-com-amazonaws-simpledbv2-simpledbv2/tests/all/one_expected_condition_per_write.rs:58-63:

    fn is_absent(index: u32, name: &str) -> Vec<(String, String)> {
        vec![
            (format!("Expected.{index}.Name"), name.to_string()),
            (format!("Expected.{index}.Exists"), "false".to_string()),
        ]
    }

`rg 'Exists' services/service-com-amazonaws-simpledbv2-simpledbv2/tests` returns that line and nothing else, so no row of the crate drives an empty `Exists` or an empty `Value`, and neither answer above fails anything.

## Steps to Reproduce

1. Stand up the emulator and create a domain and an item on the 2009-04-15 wire: POST / with `Action=CreateDomain&Version=2009-04-15&DomainName=cond-domain`, then `Action=PutAttributes&Version=2009-04-15&DomainName=cond-domain&ItemName=item-1&Attribute.0.Name=colour&Attribute.0.Value=blue`.
2. Send a conditional write whose `Exists` is present but empty and which names no value: POST / with `Action=PutAttributes&Version=2009-04-15&DomainName=cond-domain&ItemName=item-1&Attribute.0.Name=weight&Attribute.0.Value=heavy&Expected.0.Name=colour&Expected.0.Exists=`. Expected per the sentence the surface publishes (`envelope.rs:371-378`, "If Expected.Exists=true or unspecified, then Expected.Value has to be specified"): 400 `IncompleteExpectedExpression`. Actual: 409 `ConditionalCheckFailed` "Attribute (colour) value exists." — the call was judged under an absence condition the request never stated (and on an item that does not hold `colour`, it is served, writing under that unstated condition).
3. Send the same with a value as well: `...&Expected.0.Name=colour&Expected.0.Value=blue&Expected.0.Exists=`. Actual: 400 `ExistsAndExpectedValue`, "Expected.Exists=false and Expected.Value cannot be specified together" — a sentence asserting the request specified `Exists=false`, which it did not; per the published rule above the request specified a value for an unspecified `Exists` and is a well-formed value condition.
4. Send `...&Expected.0.Name=colour&Expected.0.Value=` : the empty value is read as an expected value of the empty string and the call is refused `ConditionalCheckFailed` naming `()` as the value expected.
5. Compare with the same wire's other readers of a parameter carrying no characters: `signature_version_2.rs:264-271` and `sdb_query_api.rs:186-192` both resolve an empty field to `None`, i.e. "the request did not carry it".
