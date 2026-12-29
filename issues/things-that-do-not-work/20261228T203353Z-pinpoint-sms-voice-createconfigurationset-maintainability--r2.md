Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.pinpointsmsvoice#PinpointSMSVoice
Issue-Commit: 2b7cd93a5cb98adb67eb679ae328c3d798187d1f

# The "member this service needs a value for: absent or outside its shape's form is one Unreadable finding" rule is spelled inline in three handlers, although member_form is the single home of that reading

_Filed: 2026-12-28T20:33:53Z_
_Operation: CreateConfigurationSet | Class: maintainability_

> _Note: this issue was identified against the code base at commit `2b7cd93a5cb98adb67eb679ae328c3d798187d1f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ops::types::member_form` is declared as the one place this crate decides whether a value a request bound to a named string shape is usable, and it states that reading ONCE as a function for the member whose absence is SERVED (`unusable_optional_member`). The mirror case — a member the model leaves optional but this service needs a value for, so that an ABSENT value earns the same `Unusable::Unreadable` finding as a value outside the shape's form — has no such function, and is therefore spelled out inline in three handlers: `create_configuration_set.rs` for `ConfigurationSetName`, `create_configuration_set_event_destination.rs` for `EventDestinationName`, and `send_voice_message.rs` for `DestinationPhoneNumber`. Each copy is the same two-step composition (`Option::filter` over the shape predicate, then `is_none()` -> `Unusable::Unreadable`) written against a different member, so the three can drift: a change to which finding class a needed-but-absent member earns, or to how absence is told from an unusable value, has to be made in three places that nothing ties together, in a crate whose whole design is to state each such rule once (`member_form.rs:9` "this module is the single home of one predicate per shape, so two operations cannot admit different values for one shape"). The fix is a second reader beside `unusable_optional_member` — e.g. `unusable_needed_member(value, admits) -> Option<Unusable>` answering `Unreadable` for an absent value as well as for one the shape rejects — called from the three sites. Every status, code, sentence and stored value stays byte-identical; this is a consolidation only.

## Evidence

The stated home of the reading, with only the SERVED-absence case written as a function — `src/ops/types/member_form.rs:64-89`:
```
/// Why the value a request bound to one OPTIONAL member cannot be served, or `None` when
/// the member bound nothing at all or bound a value its shape (`admits`) accepts.
...
/// The two cases are kept apart here so no handler reads a value it cannot use as though
/// the request had named none.
pub fn unusable_optional_member(
    value: Option<&str>,
    admits: fn(&str) -> bool,
) -> Option<super::refusal_wording::Unusable> {
    value
        .filter(|bound| !admits(bound))
        .map(|_| super::refusal_wording::Unusable::Unreadable)
}
```
and `src/ops/types/member_form.rs:9-12`: "this module is the single home of one predicate per shape, so two operations cannot admit different values for one shape".

Copy 1 — `src/ops/create_configuration_set.rs:171-183`:
```
        let name = match input
            .configuration_set_name
            .filter(|name| super::types::member_form::is_word_characters_with_delimiters(name))
        {
            Some(name) => name,
...
            None => {
                let message = super::types::refusal_wording::unusable_parameters(&[(
                    "ConfigurationSetName",
                    super::types::refusal_wording::Unusable::Unreadable,
                )])
```

Copy 2 — `src/ops/create_configuration_set_event_destination.rs:175-184`:
```
        let named_destination = input
            .event_destination_name
            .filter(|name| super::types::member_form::is_non_empty_string(name));
...
            named_destination.is_none().then_some((
                "EventDestinationName",
                super::types::refusal_wording::Unusable::Unreadable,
            )),
```

Copy 3 — `src/ops/send_voice_message.rs:194-196` and `:236-239`:
```
        let destination = input
            .destination_phone_number
            .filter(|number| super::types::member_form::is_non_empty_string(number));
...
            destination.is_none().then_some((
                "DestinationPhoneNumber",
                super::types::refusal_wording::Unusable::Unreadable,
            )),
```

Existing coverage that must stay unchanged by the consolidation: `tests/all/configuration_set_names.rs`, `tests/all/parameter_refusal_wording.rs`, `tests/all/shared_refusal_decision.rs`, `tests/all/blank_value_is_decided_once.rs`, `tests/all/send_voice_message_member_forms.rs`, `tests/all/send_voice_message_refusal_contributions.rs`, `tests/all/unusable_parameter_pair_wording.rs`, and the in-module table test `member_form.rs:153 an_optional_member_is_unusable_only_when_it_bound_a_value_its_shape_rejects`.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/ops/types/member_form.rs:64-89` — the crate's one reader for a member judged against its shape's form, covering only the case where an absent member is SERVED.
2. Read `src/ops/create_configuration_set.rs:171-183`: the needed-member case (`Option::filter` over `is_word_characters_with_delimiters`, then `None` -> `Unusable::Unreadable`) written inline.
3. Read `src/ops/create_configuration_set_event_destination.rs:175-184`: the same composition written again, over `is_non_empty_string`.
4. Read `src/ops/send_voice_message.rs:194-196` and `:236-239`: the same composition a third time, over `is_non_empty_string`.
5. Observe that nothing ties the three copies together, so a change to the finding class a needed-but-absent member earns must be applied three times by hand, in a crate that states every other such rule once (`refusal_wording`, `resource_resolution`, `authorization`).
