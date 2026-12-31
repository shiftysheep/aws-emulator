Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: 546302cf1abe5810adb6dc734453c48348e1947b

# The update-clock suite's census claims "every update path of this service" while UpdateApplication has no row in it

_Filed: 2026-12-28T11:54:56Z_
_Operation: UpdateApplication | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `546302cf1abe5810adb6dc734453c48348e1947b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/update_clock.rs` is this crate's written statement of the rule every update path follows — a resource's `last_modified_time` moves only when the resource actually changed — and its header states that scope as "the rule every update path of this service follows". The suite's three tests drive only three of the crate's four `Update*` operations: `UpdateDataIntegrationAssociation` (`an_association_update_moves_the_record_clock_only_when_the_configuration_changed`, line 256), `UpdateDataIntegration` (line 340) and `UpdateEventIntegration` (line 535). `UpdateApplication` — which implements exactly this rule, and is the only update path that additionally moves `LastModifiedRegion` with the clock — appears nowhere in the file: grepping the suite for `Application` returns no match.

The suite's second paragraph even enumerates the operations it covers ("No output of `UpdateDataIntegrationAssociation`, `UpdateDataIntegration` or `UpdateEventIntegration` models a timestamp"), naming the same three and never mentioning the fourth, so the header's census and the table disagree about the surface the rule spans. The crate's two tag writes are deliberately held in their own suite and `tag_write_clock.rs` says so in its own header ("the rule the tag writes share with every other write path of this service"); nothing in `update_clock.rs` makes that acknowledgement for the application update. A reader who trusts the header believes the suite spans every update path, when the application rows in fact live in an unrelated file (`application_updates.rs`). Correcting the census (or adding the missing row) changes no response and no existing assertion.

## Evidence

The census the suite states (services/service-com-amazonaws-appintegrations-amazonappintegrationservice/tests/all/update_clock.rs:3-6):
```
//! End-to-end tests for the rule every update path of this service follows: a resource's
//! own `last_modified_time` moves only when the resource DID — a request that re-sends
//! what is already stored, or carries no updatable member at all, is accepted and leaves
//! the record, timestamp included, as it was.
```

The same header enumerating only three operations (tests/all/update_clock.rs:9-13):
```
//! the production emulator mounts (see `harness.rs`). No output of
//! `UpdateDataIntegrationAssociation`, `UpdateDataIntegration` or
//! `UpdateEventIntegration` models a timestamp, so the clock itself is read from the
//! store the router serves from — every value that IS on the wire (the stored
//! configuration a listing reports) is still read off the wire.
```

The suite's whole table: three tests, none of them an application — tests/all/update_clock.rs:256 `an_association_update_moves_the_record_clock_only_when_the_configuration_changed`, :340 `a_data_integration_update_moves_the_record_clock_only_when_a_member_changed`, :535 `an_event_integration_update_moves_the_record_clock_only_when_its_description_changed`. `grep -n 'applications|Application' tests/all/update_clock.rs` → "No matches."

The omitted update path implements the very rule the header states (src/ops/update_application.rs:380-390):
```
        // The resource's own clock moves only when the resource did: a request that
        // re-sends what is already stored, or carries no updatable member at all, is
        // accepted and leaves the record, timestamp included, as it was.
        if changed {
            record.last_modified_time = ::std::time::SystemTime::now();
            // The application was last modified HERE, so the region this call was made
            // in is the one a read reports from now on; an update that changed nothing
            // leaves the region it was last modified in alone, exactly as it leaves the
            // timestamp.
            record.last_modified_region = region;
        }
```

Where the omitted rows actually live (tests/all/application_updates.rs:678-683):
```
        assert_eq!(
            seconds(&fetched, "LastModifiedTime"),
            seconds(&fetched, "CreatedTime"),
            "case {label:?}: an update that changed nothing must leave LastModifiedTime \
             at CreatedTime, got body {}",
            fetched.body
        );
```

The sibling suite that DOES acknowledge its narrower scope (tests/all/tag_write_clock.rs:3-5): "//! End-to-end tests for the rule the tag writes share with every other write path of this //! service: a resource's tag set is a member of the resource's own record …".

## Steps to Reproduce

1. Open services/service-com-amazonaws-appintegrations-amazonappintegrationservice/tests/all/update_clock.rs and read the header at lines 3-6: the suite claims to cover "the rule every update path of this service follows".
2. List the suite's tests (lines 256, 340, 535): one per Update operation for the data-integration association, the data integration and the event integration.
3. Grep the file for `Application` — no match, so the fourth update path (`UpdateApplication`, src/ops/update_application.rs:183-402) has no row.
4. Read src/ops/update_application.rs:380-390: it implements the same clock rule, and additionally moves `LastModifiedRegion` with it, so it is in the scope the header claims.
5. Find the omitted rows in tests/all/application_updates.rs:678-683 and :709-710 — the rule is pinned, just not by the suite that states it as its own census.
