Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: ae3b43b5d3dbad18f85d821128de01f64b5284bf

# An A2A_SERVER application is created with no authentication type, although the model says one must be specified

_Filed: 2026-12-20T05:07:00Z_
_Operation: CreateApplication | Class: validation_

> _Note: this issue was identified against the code base at commit `ae3b43b5d3dbad18f85d821128de01f64b5284bf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`AuthConfig$AuthType`'s own documentation states a rule keyed to the APPLICATION TYPE: "You must specify an authentication type for `A2A_SERVER` applications." `CreateApplication` never applies it.

The crate already enforces every OTHER sentence of that same member-doc block through one shared helper, `crate::state::auth_config_problem`: `CredentialProviderIdentifier` forbidden with `CONNECT_JWT`, required with `API_KEY`, `AudienceOverride` only with `CONNECT_JWT`, and `AudienceOverride` not containing `connect.amazonaws.com`. The helper's signature is `fn auth_config_problem(config: &AuthConfig)` — it is handed only the `AuthConfig`, never the application's `ApplicationType`/`IsService`, so it structurally cannot see the one rule that is keyed to the type. Worse, the handler only calls it at all when `input.auth_config` is `Some`, so a `POST /applications` carrying `"ApplicationType": "A2A_SERVER"` and NO `AuthConfig` at all skips every check: it answers HTTP 200, mints an Id, and `GetApplication` reports an `A2A_SERVER` application with no `AuthConfig` — a resource the quoted sentence says cannot exist.

The same gap is on the sibling write path, `UpdateApplication` (src/ops/update_application.rs:198-209 calls the same helper the same conditional way, and src/ops/update_application.rs:305-317 stores `ApplicationType` and `AuthConfig` independently), so a `PATCH` can also move an existing application to `A2A_SERVER` while leaving it with no authentication type; the fix belongs in the one shared helper both paths call, which is why this is described on the create — the path that first persists such an application.

This crate is already AWARE of the rule and chose not to implement it: a test comment names it verbatim while explaining why a type-less `AuthConfig` is treated as legal.

## Evidence

Smithy, `smithy_query(query="shape", shape="AuthConfig")` — the `AuthType` member doc, verbatim:

    "The type of authentication that Connect Customer uses to call the external application endpoint. You must specify an authentication type for A2A_SERVER applications. Valid values: API_KEY ... CONNECT_JWT ..."

The shared helper that enforces the other three sentences of the same block but is never given the application type — `src/state.rs:903-905`:

    pub fn auth_config_problem(config: &AuthConfig) -> Option<String> {
        let auth_type = config.auth_type.as_deref();
        let credential = config.credential_provider_identifier.is_some();

and its doc, `src/state.rs:881-898`, which enumerates exactly the rules it does cover and then declares a type-less config legal:

    /// ONE rule, shared by the create and the update of an application so the two cannot
    /// disagree: `AuthType` ("the type of authentication that Connect Customer uses to call
    /// the external application endpoint") selects which of the other members an
    /// authentication setting may carry ...
    /// A configuration that names no `AuthType` at all is left to the caller: the model makes
    /// the member optional, and the two rules keyed to a type then name none

The handler, `src/ops/create_application.rs:228-239` — the check is reached only when an `AuthConfig` was sent, and nothing anywhere looks at `input.application_type` while judging it:

        if let Some(problem) = input
            .auth_config
            .as_ref()
            .and_then(crate::state::auth_config_problem)
        {
            return Err(CreateApplicationErrorModeled::InvalidRequestException(
                InvalidRequestException {
                    message: Some(problem),
                },
            )
            .into());
        }

and the write that persists it regardless, `src/ops/create_application.rs:326-329`:

            application_type: input
                .application_type
                .unwrap_or_else(|| crate::state::assigned_application_type(input.is_service).to_string()),
            auth_config: input.auth_config,

The crate's own acknowledgement of the unimplemented rule — `tests/all/application_auth_config.rs:197-203`:

        (
            // `AuthType` is optional in the model (it is required only for an
            // `A2A_SERVER` application), and the two rules keyed to a type name none
            // when the request names no type.
            "a credential provider with no authentication type",
            json!({ "CredentialProviderIdentifier": OTHER_SECRET_ARN }),
        ),

The sibling update path with the identical conditional call — `src/ops/update_application.rs:198-209`.

Test coverage: no test sends an `A2A_SERVER` body together with an `AuthConfig` rule check. `tests/all/applications.rs:400-422` (`every_modelled_application_type_round_trips`) walks `APPLICATION_TYPES = ["A2A_SERVER", "MCP_SERVER", "SERVICE", "STANDARD"]` sending a body with `"ApplicationType": application_type` and no `AuthConfig`, asserting `created.status, 200` — its stated purpose is that every modelled enum value round-trips, and it gives no reason for accepting an A2A_SERVER application without an authentication type. `tests/all/application_updates.rs:269-270` is the only other A2A_SERVER row and it happens to send `{"AuthType": "CONNECT_JWT", ...}`, so nothing pins the missing-auth case either way.

## Steps to Reproduce

1. POST /applications with {"Name":"a2a-no-auth","Namespace":"ns","ApplicationSourceConfig":{"ExternalUrlConfig":{"AccessUrl":"https://example.com/a"}},"ApplicationType":"A2A_SERVER"} — observe HTTP 200 and a minted Id. Expected per the AuthConfig$AuthType doc ("You must specify an authentication type for A2A_SERVER applications"): the modelled InvalidRequestException (HTTP 400) and nothing persisted, the way src/state.rs:903 reports every other sentence of that same doc block.
2. GET /applications/{Id} — the stored application reports "ApplicationType": "A2A_SERVER" with no AuthConfig member at all.
3. POST /applications with the same body plus "AuthConfig": {"CredentialProviderIdentifier":"arn:aws:secretsmanager:us-east-1:123456789012:secret:x"} (an AuthConfig carrying no AuthType) — observe HTTP 200 as well: src/ops/create_application.rs:228-239 calls auth_config_problem, which src/state.rs:895-898 documents as naming no problem when no AuthType is sent, and it is never told the application is A2A_SERVER.
4. PATCH /applications/{Arn} with {"ApplicationType":"A2A_SERVER"} on an application created as STANDARD with no AuthConfig — observe HTTP 200; GET /applications/{Arn} then reports an A2A_SERVER application with no authentication type, confirming both write paths share the gap (src/ops/update_application.rs:198-209, :305-317).
