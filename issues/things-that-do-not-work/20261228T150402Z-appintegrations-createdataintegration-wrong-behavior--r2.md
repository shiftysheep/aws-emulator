Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: d8acf4910d89e00e92e5de253e3339a1d7a41e08

# The request-before-state precedence suite's census names two of CreateDataIntegration's three request-grounded rules, and never exercises the third

_Filed: 2026-12-28T15:04:02Z_
_Operation: CreateDataIntegration | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d8acf4910d89e00e92e5de253e3339a1d7a41e08`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states the "a refusal grounded in the REQUEST'S OWN members is answered before a refusal grounded in the stored state" rule in two places, and the two enumerate DIFFERENT rule sets for the same handler.

`CreateDataIntegration`'s own module doc enumerates THREE request-grounded rules it applies before any stored-state refusal — the `SourceURI` source rule, the `ScheduleConfig` start-date rule and the `KmsKey` lookup — and says "ALL of them" are applied first. The handler matches that: the three checks sit back to back at lines 336, 354 and 375, before the lock and before `refusal_from_state` (the replay / duplicate-name / quota refusals) at line 393, and the schedule check carries the comment "It too depends on neither the store nor KMS, so it is answered with the other request-grounded members and nothing is written."

The suite that pins that precedence states a census of what it covers which names only TWO of the three: "`CreateDataIntegration`, whose `SourceURI` and `KmsKey` rules meet the duplicate-name refusal, the resource a replayed `ClientToken` would be answered with and the store's ceiling". The schedule rule is absent from the census and from the suite's rows: no `create_integration` body in that file carries a `ScheduleConfig` at all (the only `ScheduleConfiguration` values there belong to the association path's `ExecutionConfiguration`, `illegal_execution_configurations()` at line 271). Nothing else in the crate covers it either — `schedule_start_dates.rs` drives the schedule rule itself across its three write paths but contains no duplicate-name, ceiling or `ClientToken` row, so the precedence of the third request-grounded rule of this handler is asserted nowhere.

The effect is a census that understates the rule set it is the census of: a later edit that moved the schedule check below the lock (where the `KmsKey` check used to sit, per the fixed issue `20261219T181652Z-appintegrations-createdataintegration-error-response`) would leave every test in the suite green while contradicting the handler's own "ALL of them" claim.

## Evidence

The handler's doc enumerating THREE request-grounded rules (src/ops/create_data_integration.rs:9-20):
```
//! The members of the request this service judges on their own are accepted before
//! anything is written: the DATA SOURCE — a `SourceURI` under the Amazon S3 scheme names
//! the BUCKET and nothing beneath it ([`crate::state::data_integration_source_problem`]) —
//! the `ScheduleConfig` this integration would be pulled on, whose start date has to name
//! an instant in one of the forms it is documented to take
//! ([`crate::state::schedule_configuration_problem`], the rule every request carrying that
//! shape is judged by), and the `KmsKey`, which KMS has to resolve. A source, a schedule or
//! a key this service declines leaves no integration behind. Those rules judge the REQUEST,
//! so ALL of them are applied before any answer grounded in the state this request would
//! collide with (the resource a replayed `ClientToken` minted, the duplicate name, the
//! stored-integration quota)
```

The third rule in the code, in exactly that position (src/ops/create_data_integration.rs:347-353, check at :354-366, the stored-state judgement it precedes at :392-395):
```
        // The SCHEDULE this integration is to be pulled on is judged with it, under the
        // one rule every request carrying this shape is judged by
        // ([`crate::state::schedule_configuration_problem`]): ... It too depends on neither the
        // store nor KMS, so it is answered with the other request-grounded members and
        // nothing is written.
```
```
        let mut state = state.lock();
        if let Some(answer) = refusal_from_state(&state, &input) {
            return answer;
        }
```

The suite's census, naming only two of them (tests/all/request_judged_before_stored_state.rs:10-17):
```
//! The application write paths carry that rule for their `AuthConfig` and are covered in
//! `application_auth_config.rs`. This suite covers the other write paths of the crate
//! that have both kinds of check: `CreateDataIntegration`, whose `SourceURI` and `KmsKey`
//! rules meet the duplicate-name refusal, the resource a replayed `ClientToken` would be
//! answered with and the store's ceiling, and
//! `CreateDataIntegrationAssociation`, whose `ExecutionConfiguration` rule meets the
//! integration that has already been associated and the association a replayed
//! `ClientToken` would otherwise be answered with.
```

Test coverage of the omitted rule's precedence: none. `grep -n 'ScheduleConfig' tests/all/request_judged_before_stored_state.rs` hits only lines 289 and 303, both inside `illegal_execution_configurations()` (tests/all/request_judged_before_stored_state.rs:271-320), which is the ASSOCIATION path's `ExecutionConfiguration`; and `grep -n 'already exists|duplicate|taken|ceiling|ClientToken' tests/all/schedule_start_dates.rs` returns "No matches.", while that suite's own header (tests/all/schedule_start_dates.rs:12-16) says it drives "three write paths" for the rule itself: "`CreateDataIntegration` (as its `ScheduleConfig` member), `CreateDataIntegrationAssociation` and `UpdateDataIntegrationAssociation`".

## Steps to Reproduce

1. Read services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/ops/create_data_integration.rs:9-20 — the handler's doc names three request-grounded rules and says ALL of them precede every stored-state refusal.
2. Read src/ops/create_data_integration.rs:336, :354 and :375 — the three checks, all before `state.lock()` and `refusal_from_state` at :392-395.
3. Read tests/all/request_judged_before_stored_state.rs:10-17 — the census of the same rule names only `SourceURI` and `KmsKey` for this handler.
4. grep -n 'ScheduleConfig' tests/all/request_judged_before_stored_state.rs — the only hits (289, 303) are inside `illegal_execution_configurations()`, i.e. the association path, so no row drives a refused `ScheduleConfig` against a taken name, the ceiling or a replayed `ClientToken`.
5. grep -nE 'already exists|duplicate|taken|ceiling|ClientToken' tests/all/schedule_start_dates.rs — no matches, so the other suite that drives the schedule rule pins no precedence either.
