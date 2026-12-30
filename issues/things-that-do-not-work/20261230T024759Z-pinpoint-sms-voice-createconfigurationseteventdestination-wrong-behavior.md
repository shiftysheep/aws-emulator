Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pinpointsmsvoice#PinpointSMSVoice
Issue-Commit: e3f52598bf55cf2a6630396d226afe851ebc9e20

# The shared-refusal suite attributes the `{ConfigurationSetName}` URI label's form to NonEmptyString, a shape that label does not target

_Filed: 2026-12-30T02:47:59Z_
_Operation: CreateConfigurationSetEventDestination | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e3f52598bf55cf2a6630396d226afe851ebc9e20`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/shared_refusal_decision.rs` is the suite that pins the ONE layer decision this service words a refused parameter with, and it states where each row's expectation comes from: for the body member it names the member's real shape (`WordCharactersWithDelimiters`), and for the URI label it names `NonEmptyString`, citing the model for it. The `{ConfigurationSetName}` path label of `CreateConfigurationSetEventDestination` (and of every other label-bearing operation here) does NOT target `NonEmptyString`: it targets `com.amazonaws.pinpointsmsvoice#__string`, a plain string shape with no constraint trait, which — by this very crate's own words for the same situation — "states no FORM at all".

Nothing on the wire is wrong: the service does hold a label to blankness, because `refusal_wording::unusable_label` reuses `member_form::is_non_empty_string`, and the implementation's own doc words that correctly as reusing the *form named* NonEmptyString rather than as the label's shape. The defect is that the suite's stated SOURCE for its blank-label rows is a modelled constraint that does not exist, so a reader cannot tell whether those rows are pinned by the model (they are not) or by this service's own choice (they are). That matters for exactly the maintenance this file exists for: the next person who "corrects" the suite by deferring to the model would find `__string` admits every value, and would conclude the blank-label rows should be served rather than refused.

This is the same defect class that was already filed and fixed one file over, for `voice_events::named`, whose doc likewise justified a blank filter with a `NonEmptyString` target the members did not have (issue 20261226T050145Z). The fix there was to name the real shape (`String`) and say that it states no form; the same correction applies here. No status, code, sentence or stored value changes.

## Evidence

The claim, services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/tests/all/shared_refusal_decision.rs:322-328:

    /// Every form a `{ConfigurationSetName}` URI label can arrive in on an operation whose path
    /// continues past it, so the label can bind nothing at all.
    ///
    /// A label's own form is `NonEmptyString`'s
    /// (`smithy_query(query="shape",shape="NonEmptyString",model_path="...")`):
    /// a value carrying content. An EMPTY segment bound nothing, so the request-binding layer
    /// reports it; a BLANK one did bind and reached this service's validation.

What the model actually says — `smithy_query(query="operation",operation="CreateConfigurationSetEventDestination")`:

    "input": {"ConfigurationSetName": {"target": "__string", "httpLabel": true, "required": true},
              "EventDestination": "EventDestinationDefinition",
              "EventDestinationName": "NonEmptyString"}

so the body member `EventDestinationName` targets `NonEmptyString` and the LABEL targets `__string`. `smithy_query(query="shape",shape="__string")` reports it carrying no traits:

    "__string": {"shape_id": "com.amazonaws.pinpointsmsvoice#__string", "type": "string"}

The crate's own statement of what such a shape means — src/state/voice_events.rs:674-680:

    /// IT IS THE WHOLE DECISION ABOUT THE VALUE'S FORM, not a second reading of one the request
    /// already failed. All five
    /// ARN-bearing members of the three destination shapes target `String`
    /// (..., which reports that shape as a plain `string` carrying no constraint trait),
    /// a shape that states no FORM at all, so no blankness, length or pattern predicate is applied
    /// to a value bound to one of them on the way in:

and the rule that a form belongs to a SHAPE, src/ops/types/member_form.rs:5-12:

    //! Two of this model's string shapes are named for the FORM their value takes rather than
    //! for the thing it names — `WordCharactersWithDelimiters` and `NonEmptyString`
    //! ... The form a shape admits belongs to THE SHAPE, so it is the same for every member
    //! targeting it

The implementation words the same reuse correctly, src/ops/types/refusal_wording.rs:193-197:

    /// An EMPTY value bound nothing at all, so the request never named a target and the
    /// request-binding layer reports it; a value that is present but BLANK did bind, so it
    /// reached this service's own validation, which cannot use it (blankness itself is the
    /// `NonEmptyString` form, stated in [`super::member_form`]).

The same test file attributes the BODY member's form correctly, shared_refusal_decision.rs:261-268, which is the contrast:

    /// The usable and unusable values are the forms the member's shape
    /// (`WordCharactersWithDelimiters`) admits and rejects —
    /// `smithy_query(query="shape",shape="WordCharactersWithDelimiters",...)`,

Test coverage: `LABEL_FORMS` (shared_refusal_decision.rs:329-350) drives `one_decision_words_the_refusal_of_every_operation_that_reaches_it` (:392-451) against `POST /v1/sms-voice/configuration-sets/{segment}/event-destinations`; every row passes today and no assertion depends on the misattributed shape, which is why the inaccuracy is invisible at test time.

## Steps to Reproduce

1. Open services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/tests/all/shared_refusal_decision.rs and read lines 322-328: "A label's own form is `NonEmptyString`'s (`smithy_query(query=\"shape\",shape=\"NonEmptyString\",...)`)".
2. Ask the model what that label targets: smithy_query(query="operation", operation="CreateConfigurationSetEventDestination") -> ConfigurationSetName {"target": "__string", "httpLabel": true, "required": true}; the sibling body member EventDestinationName is the one targeting NonEmptyString.
3. Ask what `__string` constrains: smithy_query(query="shape", shape="__string") -> a plain `string` with no traits.
4. Compare with src/state/voice_events.rs:674-680, which says of exactly such a plain string shape that it "states no FORM at all, so no blankness, length or pattern predicate is applied to a value bound to one of them on the way in", and with src/ops/types/member_form.rs:5-12, which names only `WordCharactersWithDelimiters` and `NonEmptyString` as this model's form-bearing shapes.
5. Note that src/ops/types/refusal_wording.rs:193-197 — the code the suite exercises — words the same thing correctly as reusing the form NAMED NonEmptyString, not as the label's shape, so only the suite's attribution is wrong.
6. Run `cargo test -p service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice`: every LABEL_FORMS row still passes, because no assertion reads the model for the label's shape — the stated source of the expectation is simply wrong.
