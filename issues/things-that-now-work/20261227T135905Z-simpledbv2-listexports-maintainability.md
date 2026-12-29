Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: 909913ee6d1829d38014554d1c6c735aa4f7949d

# The served-action catalogue of the 2009-04-15 surface is spelled twice — once as the dispatch match, once as SERVED_ACTIONS

_Filed: 2026-12-27T13:59:05Z_
_Operation: ListExports | Class: maintainability_

> _Note: this issue was identified against the code base at commit `909913ee6d1829d38014554d1c6c735aa4f7949d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Filed under `ListExports` because the duplication is in this crate's SECOND surface — the Amazon SimpleDB 2009-04-15 query API the same `sdb` service serves beside the modelled `/v2/*` operations (`src/service.rs:198-203` routes it through `override_operation`) — whose actions are not modelled operations, so no operation of this service names it exactly; the (GetExport, maintainability) and (StartDomainExport, maintainability) pairs are already occupied by earlier issues on other paths of this same crate.

The set "actions this surface serves" is implemented TWICE in one file:

* `SimpleDbQueryApi::answer`'s dispatch `match action { ... }` (src/service/sdb_query_api.rs:288-300), whose seven string arms ARE the set in one spelling;
* the constant `SERVED_ACTIONS` (src/service/sdb_query_api.rs:425-433), the same seven strings in another.

The constant is not decoration: `published_action` (sdb_query_api.rs:200-206) is the membership test `addresses_query_api` uses to CLAIM a request that names no service (sdb_query_api.rs:169) and the vocabulary `audit` reports an action by (sdb_query_api.rs:405-410). So the two copies decide different things about one action name, and they can drift in the direction nothing guards: an action added to the dispatch but not to the constant is SERVED, yet `addresses_query_api` will not claim a request that names only that action (the Signature-Version-2 shape of this API, which names no service in any routing tier — see the module note at sdb_query_api.rs:25-32), and `audit` records it as `<unknown>`. That is a behavioural coupling maintained by hand, in a file whose own doc claims one membership test precisely so the answer "cannot be read two ways".

The fix is confined to this file and is response-neutral: dispatch from one table (or derive the served catalogue from the dispatch) so the seven names are written once. No response body, status, audit line or existing test changes.

## Evidence

Copy 1 — the dispatch, services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api.rs:288-300:
```
        match action {
            "CreateDomain" => self.create_domain(parameters, request_id),
            "DeleteDomain" => self.delete_domain(parameters, request_id),
            "ListDomains" => self.list_domains(parameters, request_id),
            "DomainMetadata" => self.domain_metadata(parameters, request_id),
            "PutAttributes" => self.put_attributes(parameters, now, request_id),
            "GetAttributes" => self.get_attributes(parameters, request_id),
            "DeleteAttributes" => self.delete_attributes(parameters, now, request_id),
            unserved if UNSERVED_ACTIONS.contains(&unserved) => {
                Err(envelope::not_implemented(unserved))
            }
            unknown => Err(envelope::invalid_action(unknown)),
        }
```

Copy 2 — the constant, same file, sdb_query_api.rs:421-433:
```
/// The actions this surface serves, in the spelling its own handlers are named for.
///
/// It is the vocabulary [`audit`] reports an action by, so a caller-supplied `Action` is
/// never written to a log line verbatim.
pub const SERVED_ACTIONS: &[&str] = &[
    "CreateDomain",
    "DeleteAttributes",
    "DeleteDomain",
    "DomainMetadata",
    "GetAttributes",
    "ListDomains",
    "PutAttributes",
];
```
Its own doc admits the mirroring ("in the spelling its own handlers are named for").

The rule the second copy is supposed to be the single source of — sdb_query_api.rs:194-206:
```
/// The action of THIS API that `action` names, in this crate's own spelling, or `None`
/// when this API publishes no such action.
///
/// The one membership test over the two lists this API publishes — the actions it serves
/// and the actions it answers `501` for — so what counts as "an action of this API" cannot
/// be read two ways by the claim and by the audit record.
pub fn published_action(action: &str) -> Option<&'static str> {
    SERVED_ACTIONS
        .iter()
        .chain(UNSERVED_ACTIONS)
        .find(|known| **known == action)
        .copied()
}
```
and the claim that depends on it, sdb_query_api.rs:169:
```
    named_action(&parameters).is_some_and(|action| published_action(action).is_some())
```

Test coverage: tests/all/simpledb_query_api.rs:297-304 pins the suite's rows against the constant —
```
    assert_eq!(
        sorted, SERVED_ACTIONS,
        "case the served catalogue: every action this surface serves needs a row here, \
         got {exercised:?}"
    );
```
— and each row is really served, so `SERVED_ACTIONS` ⊆ dispatch IS covered; tests/all/sdb_unauthenticated_query_request.rs:235 iterates `SERVED_ACTIONS.iter().chain(UNSERVED_ACTIONS)`. Nothing covers the other direction (a dispatch arm absent from the constant), which is the drift this duplication permits.

## Steps to Reproduce

1. Open services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api.rs and read the dispatch at lines 288-300 and the constant at lines 425-433: the same seven action names, written twice in one file.
2. Read sdb_query_api.rs:194-206 — `published_action` is documented as "The one membership test over the two lists this API publishes" — and sdb_query_api.rs:169, where `addresses_query_api` claims a no-service request only when `published_action` resolves its `Action`.
3. Simulate the unguarded drift: add an eighth arm to the dispatch (serving it) without adding its name to `SERVED_ACTIONS`. The action is served when a request names this endpoint, but a request that names no service and carries only that `Action` (the Signature-Version-2 presentation this API publishes) is not claimed at all, and `audit` (sdb_query_api.rs:405-410) logs it as `<unknown>`.
4. Confirm no test catches that direction: tests/all/simpledb_query_api.rs:297-304 only asserts that the suite's rows equal `SERVED_ACTIONS`, and tests/all/sdb_unauthenticated_query_request.rs:235 only iterates the constants.
