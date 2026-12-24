Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: e8b535b6b5334b7e1f16c9a4851aae2f88ab69e9

# UpdateApplication changes IsService without re-deriving ApplicationType, leaving the two members that name one fact contradicting each other

_Filed: 2026-12-18T19:24:19Z_
_Operation: UpdateApplication | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e8b535b6b5334b7e1f16c9a4851aae2f88ab69e9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states that `IsService` and `ApplicationType` name ONE fact about an application and keeps a shared helper, `crate::state::assigned_application_type(is_service)`, that derives the second from the first. `CreateApplication` calls that helper, so a create carrying `IsService: true` and no `ApplicationType` is stored as `SERVICE` and a create carrying `IsService: false` is stored as `STANDARD`.

`UpdateApplication` binds BOTH members and writes `IsService` straight onto the record without ever consulting the helper, so a `PATCH` that carries only `IsService` moves one half of that single fact and leaves the other half pointing the other way. After `PATCH /applications/{Arn} {"IsService": true}` on an application created with the default `IsService: false`, `GetApplication` reports `"IsService": true` together with `"ApplicationType": "STANDARD"` — a combination the create's own code path cannot produce unless the caller explicitly asks for it.

The divergence is observable beyond the read: `ListApplications` uses the stored `application_type` as its filter (`src/ops/list_applications.rs:177-184`), so an application a caller just marked as a service is still reported under `?applicationType=STANDARD` and is missing from `?applicationType=SERVICE`. Both members are also reported on `ApplicationSummary`, so the listing hands back the contradiction too.

## Evidence

The crate's own statement that the two members name ONE fact, and the helper that keeps them in step — `src/state.rs:264-277`:

    /// The `ApplicationType` of an application whose create named none, which is a value
    /// the SERVICE assigns rather than one the caller supplies: `STANDARD` for an ordinary
    /// application, and `SERVICE` for one the deprecated `IsService` flag marks as a
    /// service — the model deprecates `IsService` "in favor of ApplicationType", so the two
    /// members name one fact about the application. ...
    pub fn assigned_application_type(is_service: bool) -> &'static str {
        if is_service {
            APPLICATION_TYPE_SERVICE
        } else {
            APPLICATION_TYPE_STANDARD
        }
    }

The path that CALLS it — `src/ops/create_application.rs:312-319`:

            // The members this service fills in when the request names none: ...
            // and the application
            // type as the one the service assigns an application of this kind — so
            // every one of them is a stored value a read reports, not an absence.
            application_type: input
                .application_type
                .unwrap_or_else(|| crate::state::assigned_application_type(input.is_service).to_string()),

The sibling write path that SKIPS it — `src/ops/update_application.rs:282-286`, which stores `is_service` and leaves `application_type` untouched unless the caller separately sent it (`:305-309`):

        if let Some(is_service) = input.is_service {
            applied += 1;
            changed |= record.is_service != is_service;
            record.is_service = is_service;
        }

The filter that then reports the stale type — `src/ops/list_applications.rs:175-184`:

        // `ApplicationType` is a FILTER on the listing ("the type of application"), so an
        // application of another type is not a result at all and does not fill the page.
        let wanted_type = input.application_type.as_deref();
        ...
            .filter(|(_, record)| {
                wanted_type.is_none_or(|wanted| record.application_type == wanted)
            });

The model member that the helper's doc quotes, `smithy_query(query="shape", shape="ApplicationSummary")` — `IsService`: `"deprecated": {"since": "2025-12-01", "message": "IsService has been deprecated in favor of ApplicationType"}`.

Test coverage: the create side IS pinned — `tests/all/applications.rs:210-213` asserts `("ApplicationType", json!(if sent_is_service { "SERVICE" } else { "STANDARD" }))` for a create that sent no `ApplicationType`. The update side is NOT: every `UpdateApplication` row that touches `IsService` also sends `ApplicationType` in the same body — `tests/all/application_updates.rs:243-250` (`"ApplicationType": "MCP_SERVER", "IsService": false`) and `:252-272` (`"IsService": false, ... "ApplicationType": "A2A_SERVER"`) — so no test sends `IsService` alone, and nothing pins the contradictory outcome.

## Steps to Reproduce

1. POST /applications with {"Name":"svc-flip","Namespace":"ns","ApplicationSourceConfig":{"ExternalUrlConfig":{"AccessUrl":"https://example.com/a"}}} — HTTP 200; note the minted Id.
2. GET /applications/{Id} — reports "IsService": false (the model default) and "ApplicationType": "STANDARD", the type src/state.rs:271 assigned.
3. PATCH /applications/{Id} with {"IsService": true} — HTTP 200.
4. GET /applications/{Id} — observe "IsService": true together with "ApplicationType": "STANDARD". Expected, per the rule src/state.rs:264-277 states and src/ops/create_application.rs:317-319 applies: the two members still name one fact about the application.
5. GET /applications?applicationType=SERVICE — the application is absent; GET /applications?applicationType=STANDARD still reports it, because src/ops/list_applications.rs:183 filters on the stale stored application_type.
