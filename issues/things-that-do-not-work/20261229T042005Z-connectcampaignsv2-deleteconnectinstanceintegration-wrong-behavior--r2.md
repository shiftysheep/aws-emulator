Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 0aee5a7b07009638c149520207aa613356157df3

# The instance-scoped 404 sentence census is stated twice with disagreeing arithmetic: INSTANCE_NOT_FOUND_MESSAGE lists the integration sentence as one of "the other FIVE", while that sentence's own doc calls itself "the sixth … beside the five INSTANCE_NOT_FOUND_MESSAGE enumerates"

_Filed: 2026-12-29T04:20:05Z_
_Operation: DeleteConnectInstanceIntegration | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0aee5a7b07009638c149520207aa613356157df3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate words an instance-scoped `ResourceNotFoundException` in six sentences, and it states the size and membership of that set in two places inside `src/state.rs`. The two statements cannot both be read as true.

`INSTANCE_NOT_FOUND_MESSAGE`'s doc enumerates the OTHER sentences as five, and its fifth item IS the integration sentence (`instance_integration_not_found_message`) — so, by that statement, the integration sentence is one of the five that doc enumerates and the class holds six sentences in total.

`instance_integration_not_found_message`'s own doc, 240 lines further down, instead introduces itself as "the sixth instance-scoped `ResourceNotFoundException` sentence **beside** the five [`INSTANCE_NOT_FOUND_MESSAGE`] enumerates" — i.e. as a sentence that stands outside the enumerated five. It cannot be both one of the five that doc enumerates and a sixth beside them.

The wording is the residue of the count this class carried BEFORE the integration sentence was given a home in `crate::state`: at that point `INSTANCE_NOT_FOUND_MESSAGE` enumerated four others (five classes in all), and "the sixth beside the five" was arithmetic that worked. The enumerating doc and the test census were both raised to six classes; this one clause was not, so a reader who follows it looks for a five-member enumeration that `INSTANCE_NOT_FOUND_MESSAGE` does not contain, and the two homes of one census now disagree about whether the integration sentence is inside or outside the enumerated set — which is exactly the drift the crate's own census docs exist to prevent ("The three live here together so an operation picks one rather than spelling its own, and so the set of them is one thing to read", `src/state.rs:2691-2693`).

## Evidence

The enumerating home, `src/state.rs:3211-3225` (the doc on `INSTANCE_NOT_FOUND_MESSAGE`, whose constant is at `:3231`):
```
/// kind reads the same and the response is deterministic. The one text shared by the
/// operations whose wire states the instance's usability (creating a campaign, listing
/// an instance's integrations, and the two on the instance's communication limits), so
/// two of them cannot disagree about a request they both refuse.
///
/// Each of the other FIVE instance-scoped sentences is stated by its own operations: the
/// ones whose wire states the instance's CONFIGURATION answer
/// [`instance_config_not_found_message`], the onboarding START reports the instance id
/// itself as unresolved ([`instance_id_not_found_message`]), the two whose own resource
/// IS the instance's onboarding JOB report that record as not existing
/// ([`onboarding_job_not_found_message`]), the campaign listing and the removal of an
/// instance's configuration report the instance as not onboarded
/// ([`INSTANCE_NOT_ONBOARDED_MESSAGE`]), and the removal of one INTEGRATION of an
/// instance this service can serve reports that the instance holds none under the
/// identity the request named ([`instance_integration_not_found_message`]).
```
The contradicting home, `src/state.rs:3454-3457` (the doc on `instance_integration_not_found_message`, whose function is at `:3458`):
```
/// The one text the integration plane states about a record it does not hold — the sixth
/// instance-scoped `ResourceNotFoundException` sentence beside the five
/// [`INSTANCE_NOT_FOUND_MESSAGE`] enumerates — so two operations of that plane cannot
/// disagree about an identity they both resolve to nothing.
```
The crate's third statement of the same class size, `tests/all/instance_refusal_messages.rs:37` and `:103-110`, agrees with the FIRST reading (six classes in all, the integration sentence among them):
```
//! instance-scoped one, across all six classes the `Refusal` enum below declares),
```
```
const ALL_REFUSALS: [Refusal; 6] = [
    Refusal::Config,
    Refusal::Instance,
    Refusal::NotOnboarded,
    Refusal::Job,
    Refusal::InstanceId,
    Refusal::Integration,
];
```
The handler that answers the sentence, `src/ops/delete_connect_instance_integration.rs:325-336`, takes it from that one home:
```
                        message: crate::state::instance_integration_not_found_message(
                            &input.connect_instance_id,
                            kind,
                        ),
```
Test coverage: `tests/all/instance_refusal_messages.rs` pins every one of the six sentences' TEXT (`:606-632`) and `:504` asserts the census has `ALL_REFUSALS.len()` distinct sentences, so the six-class membership is asserted; no test reads the prose counts in the two `src/state.rs` item docs, which is why the stale clause survived. `tests/all/counted_rule_censuses_state_their_bullets.rs` — the suite that holds counted censuses to their lists — reads only BULLETED counts in module headers (`:3-11`, `:64-97` name six documents, none of them these item docs), so neither statement is in its scope.

## Steps to Reproduce

1. Read `src/state.rs:3216-3225`: `INSTANCE_NOT_FOUND_MESSAGE`'s doc states "Each of the other FIVE instance-scoped sentences" and its fifth enumerated item is `instance_integration_not_found_message`.
2. Read `src/state.rs:3454-3457`: `instance_integration_not_found_message` introduces itself as "the sixth instance-scoped `ResourceNotFoundException` sentence beside the five [`INSTANCE_NOT_FOUND_MESSAGE`] enumerates".
3. Observe that the five enumerated in step 1 already include the sentence of step 2, so it cannot be a sixth sentence beside them.
4. Read `tests/all/instance_refusal_messages.rs:37` and `:103-110`: the crate's third statement of the class says six classes in all, with `Refusal::Integration` among them — agreeing with step 1 and not with step 2.
5. Follow the clause in step 2 as written and look for a five-member enumeration in `INSTANCE_NOT_FOUND_MESSAGE` that excludes the integration sentence: there is none.
