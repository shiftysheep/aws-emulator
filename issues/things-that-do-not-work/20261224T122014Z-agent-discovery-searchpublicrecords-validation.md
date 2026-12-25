Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.agentdiscovery#BelfryGlobalDP
Issue-Commit: 5d7f582f2316ec22c979dcbdfc8835f866c0566f

# A filters expression carrying a $and/$or key alongside another key is accepted, though the grammar admits only ONE such key

_Filed: 2026-12-24T12:20:14Z_
_Operation: SearchPublicRecords | Class: validation_

> _Note: this issue was identified against the code base at commit `5d7f582f2316ec22c979dcbdfc8835f866c0566f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SearchPublicRecords` validates the `filters` document against the documented grammar in one walk (`validate_filter` -> `Filter::expression`), and that walk is otherwise exhaustive: it refuses a non-object expression, an unknown field, an unknown operator, `$prefix` on a non-identifier field, an empty condition object, a non-string or out-of-length value, an out-of-bound `$in` array, an out-of-bound `$and`/`$or` branch array, a nested `$and`/`$or`, a multi-condition branch, an empty `{}`, and an expression past 10 conditions. One form of the grammar is NOT checked: how many `$and`/`$or` keys the top-level expression carries and whether a logical key may sit beside a field condition.

The Smithy model states the expression grammar as a choice of exactly two forms: `SearchFilterExpression` is documented as "an object of field -> `{operator: value}`, or one `$and`/`$or` key holding an array of such objects." The second form is explicitly ONE `$and`/`$or` key holding the whole expression. The handler instead iterates every key of the top-level object and folds the results together with `holds &= ...`, which silently admits expressions the grammar names neither form of:

* `{"$and": [...], "$or": [...]}` - two logical keys in one expression;
* `{"recordType": {"$eq": "AGENT"}, "$or": [...]}` - a logical key beside a field condition.

Both answer HTTP 200 with a record set computed by an implicit conjunction the model does not define, instead of the `ValidationException` every other out-of-grammar expression on this surface gets. Because the top-level object arrives as a `Document::Object` (an unordered map) and the walk returns on the first refusal, the mixed form also makes WHICH rule a malformed mixed expression is refused by depend on hash order.

Note the adjacent behaviour that is NOT part of this finding: a top-level object naming SEVERAL FIELD conditions is pinned as intentional by `tests/all/public_record_search.rs:661-665` ("two fields in one object, which are conjunctive"), and a field condition naming several operators is relied on by `tests/all/public_record_search.rs:723-729` + `:845-849`. The gap is only the logical-operator key, which the quoted model sentence restricts to one per expression and which no test or comment in the crate exercises in combination with another key.

## Evidence

The model sentence that states the grammar - smithy_query(query="doc", shape="SearchFilterExpression"):

> "SearchPublicRecords' `filters`: an object of field -> `{operator: value}`, or one `$and`/`$or` key holding an array of such objects. A document because a value is a string or an array depending on the operator."

and smithy_query(query="doc", shape="SearchPublicRecordsRequest", member="filters"):

> "...`$eq`, `$ne` and `$in` on a field, with `$and` or `$or` over single-condition objects, never nested. ... A `document` can't carry `@length`, so the service enforces these and answers a filter past them with a ValidationException, as Agent Registry does."

The code that does the opposite - services/service-com-amazonaws-agentdiscovery-belfryglobaldp/src/ops/search_public_records.rs:446-482:
```
    /// Walk one expression: an object whose keys are fields or logical operators, read
    /// conjunctively — several keys in one object all have to hold.
    fn expression(&mut self, document: &Document, position: Position) -> Result<bool, String> {
        let Document::Object(entries) = document else {
            return Err("a filter must be an object naming conditions.".to_string());
        };
        if position == Position::Branch && entries.len() != 1 {
            return Err(format!(
                "{OPERATOR_AND} and {OPERATOR_OR} take single-condition objects, got one naming {} fields.",
                entries.len()
            ));
        }
        let mut holds = true;
        for (key, value) in entries {
            holds &= match key.as_str() {
                OPERATOR_AND | OPERATOR_OR if position == Position::Branch => {
                    return Err(format!(
                        "{key} cannot be nested inside {OPERATOR_AND} or {OPERATOR_OR}."
                    ))
                }
                operator @ (OPERATOR_AND | OPERATOR_OR) => {
                    ...
                }
                field => self.condition(field, value, position)?,
            };
        }
        Ok(holds)
    }
```
The only cardinality check (`entries.len() != 1`) is guarded by `position == Position::Branch`; at `Position::Expression` any number of logical keys, and any mix of logical and field keys, falls through to the `operator @ (OPERATOR_AND | OPERATOR_OR)` arm and is folded in with `holds &=`.

That the walk is meant to be the one gate for the grammar - search_public_records.rs:431-436:
```
/// One walk of a filter expression: it refuses what the documented grammar does not
/// admit, and — when a record is given — answers whether that record satisfies it.
///
/// Validating and evaluating in ONE walk is what keeps the grammar stated once: a term
/// the walk cannot evaluate is a term it refuses, so no filter can be accepted by the
/// check and then read differently by the match.
```
and search_public_records.rs:648-650:
```
/// Refuse a filter expression the documented grammar does not admit, reading no record:
/// whether a request is well formed never depends on what the index holds.
```

Test coverage: the grammar-refusal table `a_malformed_filter_is_refused_as_an_invalid_argument` (tests/all/public_record_search.rs:738-850) has rows for every other grammar rule — "$and nested inside $or" (:816-819), "a branch naming more than one condition" (:821-824), "$or over no branch" (:831-834), "$and that is not a list" (:836-839) — but NO row where a `$and`/`$or` key sits beside another key, and the admitted-filter table `a_filter_selects_the_records_the_grammar_names` (:564-698) has no such row either. Nothing in the crate pins the current acceptance as intentional; the only pinned multi-key case is the all-field one at :661-665 ("two fields in one object, which are conjunctive"), which this finding leaves untouched.

## Steps to Reproduce

1. Boot the emulator from this checkout (the index stands itself up: src/service.rs:70-73 calls `stand_up_index()`).
2. POST /records/search with body {"filters": {"$and": [{"recordType": {"$eq": "AGENT"}}], "$or": [{"recordType": {"$eq": "TOOL"}}]}, "maxResults": 100}. Observe HTTP 200 and a record list, although smithy_query(query="doc", shape="SearchFilterExpression") says the logical form of an expression is "one `$and`/`$or` key holding an array of such objects" — a ValidationException is due, as for every other out-of-grammar expression.
3. POST /records/search with body {"filters": {"recordType": {"$eq": "AGENT"}, "$or": [{"domain": {"$eq": "crawler.example.com"}}]}, "maxResults": 100}. Observe HTTP 200: a logical key mixed with a field condition is served by an implicit conjunction the model defines for neither form.
4. Compare with the forms the walk DOES refuse: POST {"filters": {"$or": [{"$and": [{"recordType": {"$eq": "AGENT"}}]}]}} returns 400 "$and cannot be nested inside $and or $or." (pinned at tests/all/public_record_search.rs:816-819), and POST {"filters": {"$or": [{"recordType": {"$eq": "AGENT"}, "domain": {"$eq": "a.example"}}]}} returns 400 "$and and $or take single-condition objects, got one naming 2 fields." (:821-824).
5. Read src/ops/search_public_records.rs:452 — the only key-cardinality check is `if position == Position::Branch && entries.len() != 1`, so nothing bounds the keys of the TOP-LEVEL expression.
