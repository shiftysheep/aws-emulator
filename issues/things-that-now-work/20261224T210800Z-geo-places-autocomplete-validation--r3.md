Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 9fcd9cbf746fcdc67ea042f0938d3499112265c9

# check_query_text re-applies only the ceiling of the modelled QueryText length, not its floor

_Filed: 2026-12-24T21:08:00Z_
_Operation: Autocomplete | Class: validation_

> _Note: this issue was identified against the code base at commit `9fcd9cbf746fcdc67ea042f0938d3499112265c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every handler of this crate re-applies the modelled input constraints itself, under the stated rule that "an in-process caller is held to the same contract as a client on the wire". The shared re-checks honour BOTH ends of each modelled bound — `check_language` refuses a `Language` below `len 2` and above `len 35`, `LimitMemberRule`/`RangeMemberRule` refuse below the floor and above the ceiling, `check_position`/`check_bounding_box` refuse a list of the wrong length — with one exception: `crate::state::check_query_text`, which refuses only a query LONGER than 200 characters and never one shorter than the modelled minimum of 1.

The model gives every free-form query member `length { min: 1, max: 200 }` (`AutocompleteRequest$QueryText`, `SuggestRequest$QueryText`, `GeocodeRequest$QueryText`, `SearchTextRequest$QueryText`). So an in-process caller that hands a handler an EMPTY `QueryText` is not held to the contract the comment above the check claims: Autocomplete and Suggest answer `Ok` with an empty `ResultItems`, and Geocode treats `Some("")` as a supplied query (so it passes the QueryText/QueryComponents group check too) and answers `Ok` with no items — where the very same request on the wire is refused with the modelled `ValidationException`. The in-process leg is a real, exercised path: `tests/all/heading_degrees_rule.rs` drives `ReverseGeocode::handle(...)` directly and asserts the handler re-checks that operation's bounds "whether the request arrives over the wire or from an in-process caller that reaches the handler directly".

The same helper's doc also justifies the ceiling from a premise the model and this crate's own test contradict: it states that Geocode's `QueryText` carries no length trait, while the model declares `length 1..200` on it and `tests/all/wordless_query_text.rs` says so as well. Both halves point at the one fix: read the floor from the model the way the ceiling is read, in the one function every operation calls.

## Evidence

Only the ceiling is re-checked — services/service-com-amazonaws-geoplaces-placesservice/src/state.rs:3309-3322:
```
/// Refuse a free-form query longer than [`QUERY_TEXT_MAX`] characters, naming the
/// member it was supplied under.
pub fn check_query_text(
    query_text: Option<&str>,
    member: &str,
) -> Result<(), ValidationException> {
    match query_text {
        Some(text) if text.chars().count() > QUERY_TEXT_MAX => Err(validation_exception(
            REASON_FIELD_VALIDATION_FAILED,
            member,
            must_be_at_most_long(member, QUERY_TEXT_MAX as i64),
        )),
        _ => Ok(()),
    }
}
```
The sibling re-check in the SAME module honours both ends — state.rs:3334-3343:
```
    let broken = if length < *LANGUAGE_TAG_LENGTH.start() {
        Some(must_be_at_least_long(
            "Language",
            *LANGUAGE_TAG_LENGTH.start() as i64,
        ))
    } else if length > *LANGUAGE_TAG_LENGTH.end() {
```
The rule the checks are run under — src/ops/autocomplete.rs:211-219:
```
        // Modeled input constraints, enforced here too so an in-process caller is
        // held to the same contract as a client on the wire. ...
        for invalid in [
            crate::state::AUTOCOMPLETE_MAX_RESULTS.check(input.max_results),
            crate::state::check_language(input.language.as_deref()),
            crate::state::check_political_view(input.political_view.as_deref()),
            crate::state::check_query_text(Some(input.query_text.as_str()), "QueryText"),
```
and src/ops/search_text.rs:294-303: "// Modeled input constraints, enforced here too so an in-process caller is / // held to the same contract as a client on the wire. ... // `SearchTextRequest$QueryText` is modeled `len 1..200`; enforced here / // too, so an in-process caller is held to the same ceiling as a client / // on the wire."

The model: `smithy_query(query="operation",operation="Autocomplete")` gives `"QueryText": {"target": "SensitiveString", "length": {"min": 1, "max": 200}, "required": true}`; `operation="Geocode"` gives `"QueryText": {"target": "SensitiveString", "length": {"min": 1, "max": 200}}`.

The helper's premise, contradicted by that model text — state.rs:3299-3306:
```
/// `SearchTextRequest$QueryText` is modeled `@length 1..200`; Geocode's
/// `QueryText` is a `SensitiveString` with no length trait, so the service applies
/// its sibling's published ceiling to it
```
against this crate's own test, tests/all/wordless_query_text.rs:33-36:
```
/// Values that satisfy the modelled `@length` of a query member (`1..200` on
/// Geocode, SearchText, Autocomplete and Suggest alike) while spelling no word at
/// all: ...
```
In-process handler calls are covered by tests/all/heading_degrees_rule.rs:161-215 (`the_handler_holds_a_heading_to_the_same_degrees_as_the_wire`, which calls `ReverseGeocode::new(..).handle(..)` directly); the wire leg of the query-text rules is covered by tests/all/wordless_query_text.rs and tests/all/bounded_numeric_member_rule.rs — none of them sends an empty `QueryText` to a handler.

## Steps to Reproduce

1. Build an `AutocompleteInput { query_text: String::new(), ..Default::default() }` and call `Autocomplete::new(engine).handle(input, &ctx)` the way tests/all/heading_degrees_rule.rs calls `ReverseGeocode::handle` in process.
2. Observe `Ok(AutocompleteOutput { result_items: Some([]), .. })`: `check_query_text` only tests `text.chars().count() > 200`, so the empty value passes and `completion_candidates("")` matches nothing.
3. POST the same body (`{"QueryText": ""}`) to `/v2/autocomplete`: the boundary refuses it with the modelled `ValidationException` (HTTP 400) for breaking `length 1..200` — the two legs disagree, which is what the comment above the check says they must not.
4. Repeat with `GeocodeInput { query_text: Some(String::new()), .. }`: the empty value also satisfies the `QueryText`/`QueryComponents` group check (`query_text.is_none()` is false at src/ops/geocode.rs:282), so the call answers 200 with no items instead of the refusal the wire gives.
5. Compare with `GeocodeInput { language: Some("e".to_string()), .. }`: `check_language` refuses the under-length value in process, showing the floor is re-checked for every other bounded member.
