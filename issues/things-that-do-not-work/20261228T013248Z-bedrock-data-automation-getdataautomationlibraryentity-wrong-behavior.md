Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Commit: 34a4f6e01248a4e41efb39b7c598763ebddd15ca

# The library-ARN admission suite's census excludes the two entity operations as "still scaffolded", which this crate contradicts — both implement the rule and neither is exercised

_Filed: 2026-12-28T01:32:48Z_
_Operation: GetDataAutomationLibraryEntity | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `34a4f6e01248a4e41efb39b7c598763ebddd15ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/library_arn.rs` states that the cross-Region `libraryArn` admission check "covers the `libraryArn` of EVERY operation that resolves one", and the end-to-end suite `tests/all/library_arn_region_admission.rs` is written as the coverage of that rule "over every operation that resolves one", table-driven along "the OPERATION handed the ARN".

Its table (`addressed_operations`) lists seven operations and explicitly excludes `GetDataAutomationLibraryEntity` and `ListDataAutomationLibraryEntities`, on the stated ground that "The two entity-reading operations of that URI space are still scaffolded, so they are not listed; they take the same admission check through the same module when they are implemented."

That reason is false for this crate as it stands: both operations are fully implemented and BOTH already take the admission check — `get_data_automation_library_entity.rs:161` and `list_data_automation_library_entities.rs:166` each call `crate::state::library_arn::region_refusal(ctx, &input.library_arn)` and lift the refusal into their own error channel. The census is therefore stale: the suite that claims to span every operation resolving a `libraryArn` spans 7 of the 9 this crate has, and the two it omits are omitted for a condition that no longer holds — so a regression that dropped `region_refusal` from either entity handler (turning the input refusal back into the 404 the module says it must never be) would pass the suite that exists to prevent exactly that.

## Evidence

The claim the rule is universal — `src/state/library_arn.rs:21-25`:

  "It covers the `libraryArn` of every operation that resolves one — the library's own read, update and delete, the ingestion-job surface underneath it (`/data-automation-libraries/{libraryArn}/…`), and the one bound in a request BODY, the project listing's `libraryFilter` — so one input member has one admission rule wherever it is bound"

The suite's own scope — `tests/all/library_arn_region_admission.rs:3-19`:

  "//! Which `DataAutomationLibraryArn` this endpoint ADMITS, over every operation that resolves one."
  "//! The suites are TABLE-driven along what the rule generalises over: the OPERATION handed the ARN …"

The stale exclusion — `tests/all/library_arn_region_admission.rs:125-134`:

  "/// Every operation that resolves a `libraryArn`, addressed at `arn`."
  "/// The two entity-reading operations of that URI space are still"
  "/// scaffolded, so they are not listed; they take the same admission check through the same"
  "/// module when they are implemented."

What the crate actually holds — `src/ops/get_data_automation_library_entity.rs:158-165`:

  "// The `libraryArn` this entity is addressed through has to be one this endpoint"
  "// admits: refused on the INPUT, before any lookup, with the rule and the sentence"
  "// single-homed in `crate::state::library_arn`."
  "if let Some(refusal) = crate::state::library_arn::region_refusal(ctx, &input.library_arn) {"

and `src/ops/list_data_automation_library_entities.rs:163-170`:

  "// The `libraryArn` this listing is OF has to be one this endpoint admits: refused on"
  "// the INPUT, before any lookup, …"
  "if let Some(refusal) = crate::state::library_arn::region_refusal(ctx, &input.library_arn) {"

Neither file carries the `//! SCAFFOLDED, NOT IMPLEMENTED:` header, and neither returns `crate::scaffolded::Scaffolded::not_implemented(..)`.

Test coverage: `a_library_arn_of_another_region_is_refused_on_the_input`, `the_refusal_precedes_the_lookup` and `an_arn_of_the_endpoints_own_region_is_admitted` all iterate `addressed_operations(&arn)`, so none of the three reaches either entity operation.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-bedrockdataautomation-amazonbedrockkeystonebuildtimeservice/tests/all/library_arn_region_admission.rs` and read the header (lines 3-19) and `addressed_operations` (lines 125-185): the suite declares it covers "every operation that resolves one" and lists seven calls.
2. Read the comment at lines 132-134: the two entity-reading operations are excluded because they are "still scaffolded".
3. Open `src/ops/get_data_automation_library_entity.rs` and `src/ops/list_data_automation_library_entities.rs`: neither carries the `//! SCAFFOLDED, NOT IMPLEMENTED:` header, both have full `handle` bodies, and both call `crate::state::library_arn::region_refusal` at lines 161 and 166 respectively.
4. Confirm the stated reason is false and the two implemented operations that apply the rule are never driven by the suite that asserts it.
