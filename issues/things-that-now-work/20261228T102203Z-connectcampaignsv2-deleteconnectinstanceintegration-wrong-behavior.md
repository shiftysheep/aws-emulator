Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: def61fb5080a8d85df7bed64fb27e3b8d11882a0

# DeleteConnectInstanceIntegration composes a sixth instance-scoped 404 sentence inline in the handler, outside the crate's one home for refusal text and outside the census that claims to span all of them

_Filed: 2026-12-28T10:22:03Z_
_Operation: DeleteConnectInstanceIntegration | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `def61fb5080a8d85df7bed64fb27e3b8d11882a0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every refusal sentence of this crate is a named item in `crate::state`, and the instance-scoped `ResourceNotFoundException` sentences are enumerated there as a closed set of five classes, with a test census that exists specifically so that set can be "checked for COMPLETENESS".

`DeleteConnectInstanceIntegration` answers a SIXTH instance-scoped `ResourceNotFoundException` sentence — `"Connect instance {connectInstanceId} has no {kind} integration under the integrationIdentifier provided"` — and composes it with `format!` inside the handler rather than from `crate::state`. It is the one 404 sentence of this service that has no home in `crate::state`, is named by neither statement of the instance-refusal census, and is pinned by no test: `grep` for the text finds exactly one occurrence in the whole crate, the handler line that builds it.

That is the same census-versus-handlers drift that was already filed and fixed for this crate's other sentence sets (`state.rs`'s refusal-text docs naming the wrong operations; the census that "tables four classes and omits StartInstanceOnboardingJob"; the instance-mutation audit census that "omits three pairs the handlers do emit"). Here the omission also costs the sentence its single home and its wording coverage, so the one 404 of the integration plane is the only one two future callers of that plane could word differently.

## Evidence

The rule, `src/state.rs:3144-3163` (the doc on `INSTANCE_NOT_FOUND_MESSAGE`):
```
/// What this service answers when a request whose own resource is NOT the instance's
/// configuration names a Connect instance that is not usable by Campaigns: ...
/// Each of the other FOUR instance-scoped sentences is stated by its own operations: the
/// ones whose wire states the instance's CONFIGURATION answer
/// [`instance_config_not_found_message`], the onboarding START reports the instance id
/// itself as unresolved ([`instance_id_not_found_message`]), the two whose own resource
/// IS the instance's onboarding JOB report that record as not existing
/// ([`onboarding_job_not_found_message`]), and the campaign listing and the removal of an
/// instance's configuration report the instance as not onboarded
/// ([`INSTANCE_NOT_ONBOARDED_MESSAGE`]).
```
The second home, `tests/all/instance_refusal_messages.rs:32-33` and `:78-89`:
```
//! The rows differ along what the rule generalises over: the operation (every
//! instance-scoped one, across all five classes the `Refusal` enum below declares),
...
/// Every sentence class this service's instance-scoped 404s are drawn from, so the
/// census can be checked for COMPLETENESS and not only for wording: a class the crate
/// holds and no operation here answers, or two classes that say the same thing, is the
/// drift `every_sentence_class_the_crate_holds_is_stated_by_operations_of_its_own`
/// fails on.
const ALL_REFUSALS: [Refusal; 5] = [
    Refusal::Config,
    Refusal::Instance,
    Refusal::NotOnboarded,
    Refusal::Job,
    Refusal::InstanceId,
];
```
The code that breaks it, `src/ops/delete_connect_instance_integration.rs:325-338`:
```
            return Err(
                DeleteConnectInstanceIntegrationErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        message: format!(
                            "Connect instance {} has no {} integration under the \
                             integrationIdentifier provided",
                            input.connect_instance_id,
                            kind.member_name()
                        ),
                        x_amz_error_type: None,
                    },
                )
                .into(),
            );
```
Contrast the same handler's other two 404 exits, which do take their text from `crate::state` (`src/ops/delete_connect_instance_integration.rs:253` and `:296`: `message: crate::state::instance_config_not_found_message(`), and the convention those helpers state, e.g. `src/state.rs:2654-2656`: "The one text that plane shares, so two of its operations cannot disagree about a request they both refuse."

Test coverage: `grep` for `has no .* integration under the|integrationIdentifier provided` across the crate returns only `src/ops/delete_connect_instance_integration.rs:329-330` — no test asserts this wording. `tests/all/connect_instance_integration_deletion.rs:14-17` drives the 404 ("an identity the instance holds no integration under names no resource, so the delete is HTTP 404 `ResourceNotFoundException` and removes nothing") but checks the error CODE only, and `tests/all/instance_refusal_messages.rs` — the suite that pins instance-scoped 404 wording — never reaches this exit.

## Steps to Reproduce

1. Read `src/state.rs:3144-3163`: the instance-scoped 404 sentences are enumerated as five classes, each with a named home in `crate::state`.
2. Read `tests/all/instance_refusal_messages.rs:32-33` and `:78-89`: `ALL_REFUSALS` is declared to be "Every sentence class this service's instance-scoped 404s are drawn from", over "every instance-scoped one, across all five classes".
3. Read `src/ops/delete_connect_instance_integration.rs:325-338`: a sixth instance-scoped `ResourceNotFoundException` sentence is composed with `format!` in the handler, naming the instance and the integration kind.
4. Compare with the same handler's lines 253 and 296, which take their 404 text from `crate::state::instance_config_not_found_message`.
5. `grep` the crate for `integrationIdentifier provided`: the only hit is the handler line, so no test pins the wording and `crate::state` holds no copy of it.
