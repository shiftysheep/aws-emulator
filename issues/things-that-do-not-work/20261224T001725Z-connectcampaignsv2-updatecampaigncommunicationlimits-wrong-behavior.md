Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: b0ff67d8ff1e42a44f2b913bd948879040baeec6

# The union-borne-check census claims "Every union-borne check this service makes" but omits two of the four classes state.rs's own union section names

_Filed: 2026-12-24T00:17:25Z_
_Operation: UpdateCampaignCommunicationLimits | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b0ff67d8ff1e42a44f2b913bd948879040baeec6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/union_borne_checks_are_one_rule.rs` is this crate's declared home for the rule "WHICH layer refuses a constrained leaf that arrives behind a union member", and it makes two explicit completeness claims: its module header says the rule is "driven end to end through one operation of every handler of this service that checks one", and the doc over its row table says the table is "Every union-borne check this service makes, one row per leaf CLASS of each".

Both claims are false against the crate's own statement of that rule. The union section of `src/state.rs` names FOUR cases, not three: a STRUCTURE behind a union member (a backstop), a bare-STRING union member, a map KEY, and "one whose own `@length` bounds a list (the reason `communication_limits_violation` above exists)" — and it groups the last three together as "the FIRST and only line of defence". The suite's `Class` enum declares only `Structure`, `BareString` and `MapKey`: there is no variant at all for the union-member-`@length` class, so that class cannot be expressed as a row, let alone driven.

As a result two union-borne checks the service really makes have no row in the table and no hand-off sentence naming the suite that owns them (unlike `tests/all/instance_mutation_audit.rs`, which names its neighbouring suites explicitly, and unlike `communication_time_window_constraints.rs:26-27`, which names the suite the `dailyHours` key belongs to):

1. `crate::state::communication_limits_violation` — the `CommunicationLimits` union member's own `@length` (max 2 on `communicationLimitsList`), whose own doc names three call sites: `CreateCampaign`, `UpdateCampaignCommunicationLimits` and `PutInstanceCommunicationLimits`. None of those three operations appears in the table.
2. `crate::state::communication_time_violation` — the `dailyHours` map KEY behind the `OpenHours` union, called from `CreateCampaign` and `UpdateCampaignCommunicationTime`. Neither appears in the table.

The table drives only `CreateCampaign`/`UpdateCampaignSource` (`source_violation`), `PutOutboundRequestBatch` (`channel_subtype_parameters_violation`), `PutConnectInstanceIntegration` (`integration_config_violation`) and `DeleteConnectInstanceIntegration` (`integration_identifier_violation`) — and its own doc enumerates exactly that proper subset in the same sentence in which it claims to be every check.

There is no wire divergence today, which is why this is LOW: `tests/all/communication_limits_refusal_wording.rs` drives the union-member-`@length` refusal through all three operations and even "puts a handler-caught refusal beside a boundary-caught one and asserts both read the same way", and `tests/all/campaign_communication_time_update.rs` owns the `dailyHours` key. The defect is that the one suite written so that no union-borne leaf can go uncensused announces that it covers every one of them while leaving a whole CLASS unrepresentable and five (operation, check) pairs undriven. The fix is to add the missing class and rows, or to qualify the claim and name the suites that own the omitted checks; no handler, response or existing assertion changes.

## Evidence

THE TWO COMPLETENESS CLAIMS — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/union_borne_checks_are_one_rule.rs:3-4 (module header):

```
//! WHICH layer refuses a constrained leaf that arrives behind a union member, driven end to
//! end through one operation of every handler of this service that checks one.
```

and union_borne_checks_are_one_rule.rs:158-161 (doc of `rows()`):

```
/// Every union-borne check this service makes, one row per leaf CLASS of each: the three
/// `Source` and `ChannelSubtypeParameters` call sites the rule is stated for, and the
/// `IntegrationConfig` / `IntegrationIdentifier` ones beside them.
fn rows(instance: &str, campaign: &str) -> Vec<Row> {
```

THE CLASS SET THE SUITE CAN EXPRESS — union_borne_checks_are_one_rule.rs:69-79, three variants only:

```
/// Which side of the one rule a union-borne check stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    /// The leaf sits inside a STRUCTURE behind the union member, so the boundary walk descends
    /// to it and the handler's check backstops that walk.
    Structure,
    /// The union member IS the string carrying the constraint, so no walk weighed it.
    BareString,
    /// A map's KEY, which no walk validates wherever it arrives.
    MapKey,
}
```

THE CRATE'S OWN STATEMENT OF THE RULE, WHICH NAMES A FOURTH CLASS — src/state.rs:663-671 (the union section):

```
// A constrained member reaches a handler already checked — unless the UNION MEMBER
// SCHEMA is the only thing that could have carried the constraint, because the
// generated member schemas of a union carry no constraint traits and so the
// centralized walk has nothing to enforce there. That is the case for a union member
// that is a bare STRING, and for one whose own `@length` bounds a list (the reason
// [`communication_limits_violation`] above exists). Where the union member is a
// STRUCTURE, a LIST of structures or a MAP of them, the walk descends and judges each
// structure against its own generated schema, whose member schemas DO carry the
// model's `@length`/`@pattern`, so those leaves arrive checked — a map KEY stays the
// exception, which is what [`communication_time_violation`] above weighs.
```

and src/state.rs:693-698, which puts the union-member-`@length` class on the FIRST-line-of-defence side — the very property this suite measures:

```
// a union member is a BACKSTOP, because the boundary validator reaches that structure's
// members and refuses such a value before `handle` runs, and it is what keeps a handler's
// own contract if that walk ever narrows; a check over a bare-STRING union member, over a
// union member's own `@length`, or over a map KEY is the FIRST and only line of defence,
// because nothing weighed that leaf before the handler did.
```

OMITTED CHECK 1 — src/state.rs:485-489, whose own doc names the three call sites none of which is in the table:

```
/// The one place this service checks a `CommunicationLimits` union against the
/// `@length` its list member carries, so every operation that accepts one
/// (`CreateCampaign`, `UpdateCampaignCommunicationLimits`,
/// `PutInstanceCommunicationLimits`) refuses an over-long list the same way.
```

called from src/ops/update_campaign_communication_limits.rs:176-182 with the first-line-of-defence reason stated at the call site:

```
        // The modelled `@length` of `communicationLimitsList` sits on a union member,
        // which the centralized constraint walk does not reach, so an over-long list
        // is refused here — as a bad request, before anything is looked up or stored.
        if let Some(message) = crate::state::communication_limits_violation(
            "communicationLimitsOverride.allChannelSubtypes.communicationLimitsList",
            input.communication_limits_override.all_channel_subtypes.as_ref(),
        ) {
```

and from src/ops/put_instance_communication_limits.rs:178-181 and src/ops/create_campaign.rs:241-247.

OMITTED CHECK 2 — src/ops/update_campaign_communication_time.rs:178-188, the `dailyHours` map KEY behind the `OpenHours` union:

```
        // A `dailyHours` key names a day of the week, the model's own `DayOfWeek`
        // catalog, and a map KEY is the one leaf the centralized constraint walk never
        // validates — it captures it as the path segment of that entry's value — so a
        // key naming no day is refused here as a bad request, before anything is
        // looked up or stored.
        if let Some(message) = crate::state::communication_time_violation(
            "communicationTimeConfig",
            &input.communication_time_config,
        ) {
```

and from src/ops/create_campaign.rs:259-264.

WHAT THE TABLE ACTUALLY DRIVES — union_borne_checks_are_one_rule.rs:177-401, eight rows over five operations: `CreateCampaign` (`Structure` :178-199, `BareString` :200-220), `UpdateCampaignSource` (:221-242, :243-263), `PutOutboundRequestBatch` (:264-297, :298-334), `PutConnectInstanceIntegration` (:335-356, :357-379), `DeleteConnectInstanceIntegration` (:380-400). No row names `UpdateCampaignCommunicationLimits`, `PutInstanceCommunicationLimits` or `UpdateCampaignCommunicationTime`, and no `Class` value corresponds to a union member's own `@length`.

NO HAND-OFF SENTENCE — the only reference the suite makes to other suites is union_borne_checks_are_one_rule.rs:491-493, which is about the ADMISSIBLE outcome and not about any omitted check:

```
        // And the same request with that leaf admissible is NOT a bad request: each row above
        // refuses the VALUE rather than the request it travelled in. What such a call then
        // answers — ... — is this crate's other suites' subject.
```

compare tests/all/communication_time_window_constraints.rs:25-27, which DOES hand its omitted leaf off by name:

```
//! these rules are enforced at the boundary, and the one leaf of a window the walk
//! leaves to the handlers is the `dailyHours` map KEY (its own suite,
//! `campaign_communication_time_update`).
```

TEST COVERAGE SURVEYED (why this is LOW and test-only): the behaviour of both omitted checks IS driven elsewhere — tests/all/communication_limits_refusal_wording.rs:3-23 drives the union-member-`@length` refusal across `CreateCampaign`, `UpdateCampaignCommunicationLimits` and `PutInstanceCommunicationLimits` ("The last case puts a handler-caught refusal beside a boundary-caught one and asserts both read the same way"), and tests/all/campaign_communication_time_update.rs owns the `dailyHours` key. So what is missing is the census class and rows, not the behaviour.

## Steps to Reproduce

1. Read services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/union_borne_checks_are_one_rule.rs:3-4 and :158-161: the suite claims to drive "one operation of every handler of this service that checks one" and to hold "Every union-borne check this service makes, one row per leaf CLASS of each".
2. Read src/state.rs:663-671 and :693-698: the crate's own union section names FOUR cases — a STRUCTURE behind a union member (a backstop), a bare STRING, a map KEY, and "one whose own `@length` bounds a list (the reason `communication_limits_violation` above exists)" — and puts the last three on the FIRST-line-of-defence side, which is exactly the property the suite measures.
3. Read union_borne_checks_are_one_rule.rs:69-79: the `Class` enum declares `Structure`, `BareString` and `MapKey` only. There is no variant for a union member's own `@length`, so that class cannot be expressed as a row.
4. Run `grep -n 'operation: "' services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/union_borne_checks_are_one_rule.rs`: the eight rows name `CreateCampaign`, `UpdateCampaignSource`, `PutOutboundRequestBatch`, `PutConnectInstanceIntegration` and `DeleteConnectInstanceIntegration` only.
5. Run `grep -rn 'communication_limits_violation\|communication_time_violation' services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops`: the two omitted union-borne checks are called from `create_campaign.rs:241,263`, `update_campaign_communication_limits.rs:179`, `put_instance_communication_limits.rs:178` and `update_campaign_communication_time.rs:185` — three handlers that appear in no row of the table.
6. Read union_borne_checks_are_one_rule.rs:491-493, the suite's only reference to other suites: it defers the ADMISSIBLE outcome, not any omitted check, so the two checks above are assigned to no suite by this census — unlike communication_time_window_constraints.rs:25-27, which names `campaign_communication_time_update` for the leaf it hands off.
