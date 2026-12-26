Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.ssmguiconnect#SSMGuiConnect
Issue-Commit: 974c5d361e148828ea097159876ae1a0bd5c4f15

# Replace the hand-rolled violation-value elision with the shared `service_common::validation::quoted_echo_up_to`

_Filed: 2026-12-22T02:02:32Z_
_Operation: UpdateConnectionRecordingPreferences | Class: maintainability_

> _Note: this issue was identified against the code base at commit `974c5d361e148828ea097159876ae1a0bd5c4f15`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::echoed` hand-rolls the character-boundary-safe value elision (`<prefix>... [<n> bytes]`, capped at 256 bytes) that the `service-common` crate — ALREADY a declared dependency of this crate — exposes as `service_common::validation::quoted_echo_up_to(value, max_echo)`. The two are the same computation, byte for byte: a value at or under the cap returned as-is, otherwise the longest prefix of `max_echo` bytes that ends on a character boundary plus the `... [<len> bytes]` marker.

The local copy is reached from exactly one place: `refuse_preferences` builds the `Violation` record for a bucket name outside the modelled `@pattern`, which `UpdateConnectionRecordingPreferences` consults before it writes. Nothing about any response changes if the call is swapped for the shared helper, because this service's renderer withholds the echoed value entirely (`violation_sentence` words a `@pattern` violation from the member path alone and never reads `violation.value`), so the only effect of the duplication is that the two copies of the elision rule can drift — one of them inside a service crate, the other the tree's one shared rendering of the same marker.

The crate's own stated reason for hand-rolling its other helpers is dependency hygiene (`mint_client_token`: "adding any dependency to this crate puts an entry in the workspace `Cargo.lock`"), and that reason does not apply here: `service-common` is already in `[dependencies]` and already imported from two files of this crate, so using its existing function adds nothing to the lockfile. `echoed` itself states no justification for being hand-rolled.

## Evidence

Hand-rolled copy — `services/service-com-amazonaws-ssmguiconnect-ssmguiconnect/src/state.rs:705` and `:717-726`:
```
const MAX_ECHOED_VALUE: usize = 256;
...
fn echoed(value: &str) -> String {
    if value.len() <= MAX_ECHOED_VALUE {
        return value.to_string();
    }
    let mut end = MAX_ECHOED_VALUE;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}... [{} bytes]", &value[..end], value.len())
}
```

The shared function that already does this — `services/common/src/validation.rs:2447-2456`:
```
pub fn quoted_echo_up_to(value: &str, max_echo: usize) -> ::std::borrow::Cow<'_, str> {
    if value.len() <= max_echo {
        return ::std::borrow::Cow::Borrowed(value);
    }
    ::std::borrow::Cow::Owned(format!(
        "{}... [{} bytes]",
        char_prefix(value, max_echo),
        value.len()
    ))
}
```
with `services/common/src/validation.rs:2575-2586`:
```
/// The longest prefix of `value` no longer than `max` bytes that ends on a character
/// boundary, so a rendering never splits a UTF-8 character.
fn char_prefix(value: &str, max: usize) -> &str {
    if value.len() <= max {
        return value;
    }
    let mut end = max;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    &value[..end]
}
```

The crate is ALREADY on that crate — `services/service-com-amazonaws-ssmguiconnect-ssmguiconnect/Cargo.toml:28`:
```
service-common = { path = "../common" }
```
and already imports from it: `src/service.rs:93` (`use service_common::query_error_envelope::{...}`) and `src/state/authorization.rs:97` (`use ::service_common::iam_authorization::{self as iam, Decision};`).

The single call site, reached from the Update handler — `src/state.rs:782`:
```
            value: Some(echoed(&bucket.bucket_name)),
```
inside `pub fn refuse_preferences(...)` (`src/state.rs:763`), called at `src/ops/update_connection_recording_preferences.rs:212`:
```
        if let Some(message) = crate::state::refuse_preferences(&input.connection_recording_preferences) {
```

Why no response or test changes: the echoed value never reaches a message — `src/state.rs:552-560`:
```
fn violation_sentence(violation: &Violation) -> Option<String> {
    match &violation.kind {
        ViolationKind::Pattern(_) => {
            Some(invalid_value_sentence(&model_member_path(&violation.path)))
        }
```

Existing tests covering this path (all must keep passing unchanged): `src/state/pattern_refusal_wording.rs:128` `a_pattern_refusal_names_the_member_and_withholds_the_requirement` (drives `refuse_preferences` over the wire and asserts the sentence withholds the submitted bucket name), `src/state/pattern_refusal_wording.rs:225` `the_sentence_drops_the_pattern_the_violation_record_carries`, `tests/all/pattern_validation_message.rs:59`, and `tests/all/connection_recording_preferences.rs:1294` `an_input_outside_a_modeled_constraint_is_refused`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-ssmguiconnect-ssmguiconnect/src/state.rs:705-726` and read `MAX_ECHOED_VALUE` / `fn echoed`.
2. Open `services/common/src/validation.rs:2447-2456` and `:2577-2586` and read `quoted_echo_up_to` / `char_prefix` — the same cap-then-char-boundary-prefix-then-`... [<n> bytes]` rendering.
3. Confirm `service-common` is already a dependency of this crate (`Cargo.toml:28`) and already imported (`src/service.rs:93`, `src/state/authorization.rs:97`), so no lockfile entry is added by using it.
4. Confirm the value is never rendered into a response: `src/state.rs:552-560` words a `@pattern` violation from the member path only, so swapping `echoed(&bucket.bucket_name)` at `src/state.rs:782` for `service_common::validation::quoted_echo_up_to(&bucket.bucket_name, MAX_ECHOED_VALUE).into_owned()` leaves every status, code, message and body identical.
5. Run the crate's test suite (`pattern_refusal_wording`, `pattern_validation_message`, `connection_recording_preferences`) and observe it passes unchanged.
