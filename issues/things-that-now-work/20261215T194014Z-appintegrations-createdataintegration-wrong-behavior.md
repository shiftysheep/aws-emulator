Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: 6805e52302c476b74f8ca5b5ddf763f07cd17618

# A ClientToken replay that names a DIFFERENT resource is answered with the resource it minted earlier instead of being refused

_Filed: 2026-12-15T19:40:14Z_
_Operation: CreateDataIntegration | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `6805e52302c476b74f8ca5b5ddf763f07cd17618`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The three `Create*` handlers that key idempotency on `ClientToken` resolve the token WITHOUT checking that the replay actually addresses the resource the token minted. `CreateDataIntegration` looks the token up in `data_integration_idempotency`, and if it finds a record it answers 200 with that record's `Arn`, `Id`, `Name`, `KmsKey`, `SourceURI`, `ScheduleConfiguration`, `FileConfiguration`, `ObjectConfiguration` and `Tags` — every value from the EARLIER request, none from the one being served. So `POST /dataIntegrations {"Name":"second","KmsKey":…,"ClientToken":"t"}`, after token `t` created `first`, answers HTTP 200 whose own body says `"Name": "first"`: a success report for a resource the caller did not ask for, with nothing named `second` ever created and `ListDataIntegrations` never reporting it. Because the replay short-circuits `refusal_from_state` before everything else, the same reply is given when the second request's `KmsKey` is unresolvable or its `SourceURI` names an S3 prefix — the two refusals this operation otherwise computes (`src/ops/create_data_integration.rs:337-364`) are never reached.

This crate already states the rule and enforces it one operation over: `CreateDataIntegrationAssociation` resolves the token only after the resource the request addresses and refuses a token that was minted against another parent, "rather than answered with a resource the caller did not ask about". `CreateDataIntegration`, `CreateApplication` and `CreateEventIntegration` skip that scoping check, so all three can answer with a resource the request did not name; the fix belongs in all three handlers, and it is described here on `CreateDataIntegration` because its response body is where the contradiction is directly visible on the wire.

## Evidence

The sibling that APPLIES the rule — `src/ops/create_data_integration_association.rs:196-224`:

        // A retry carrying the `ClientToken` of an association this service already
        // created answers with that association rather than making a second one
        // (`ClientToken` is an `@idempotencyToken`). The token is resolved only AFTER the
        // integration it is replayed against, and the replay is scoped to it: a token
        // that minted another integration's association is not a retry of this request,
        // so it is refused rather than answered with a resource the caller did not ask
        // about.
        ...
            if minted.data_integration_id != integration_id {
                return Err(
                    CreateDataIntegrationAssociationErrorModeled::InvalidRequestException(

The handler that SKIPS it — `src/ops/create_data_integration.rs:476-485`, which compares nothing from `input` against the stored record:

    fn idempotent_replay(
        state: &crate::state::ComAmazonawsAppintegrationsAmazonappintegrationserviceState,
        client_token: Option<&str>,
    ) -> Option<Result<CreateDataIntegrationOutput, CreateDataIntegrationError>> {
        let record = state
            .data_integration_idempotency
            .get(client_token?)
            .and_then(|id| state.data_integrations.get(id))?;
        Some(Ok(created_response(record)))
    }

and the response it hands back, `src/ops/create_data_integration.rs:413-420`, which reports the STORED name, not the requested one:

    fn created_response(record: &crate::state::DataIntegrationRecord) -> CreateDataIntegrationOutput {
        CreateDataIntegrationOutput {
            arn: Some(record.arn.clone()),
            id: Some(record.id.clone()),
            name: Some(record.name.clone()),

It is reached before every other check, `src/ops/create_data_integration.rs:439-441`:

        idempotent_replay(state, input.client_token.as_deref())
            .or_else(|| duplicate_name(state, &input.name).map(Err))
            .or_else(|| quota_exceeded(state).map(Err))

The same unscoped replay in the other two creates — `src/ops/create_event_integration.rs:174-184`:

        if let Some(token) = input.client_token.as_deref() {
            if let Some(existing) = state
                .idempotency
                .get(token)
                .and_then(|name| state.event_integrations.get(name))
            {
                return Ok(CreateEventIntegrationOutput {
                    event_integration_arn: Some(existing.arn.clone()),

and `src/ops/create_application.rs:216-226`:

        if let Some(token) = input.client_token.as_deref() {
            if let Some(existing) = state
                .application_idempotency
                .get(token)
                .and_then(|id| state.applications.get(id))
            {
                return Ok(CreateApplicationOutput {
                    arn: Some(existing.arn.clone()),
                    id: Some(existing.id.clone()),

Test coverage: every replay test re-sends the IDENTICAL body, so none of them pins the cross-resource case — `tests/all/data_integrations.rs:595-610` (`let body = json!({ "Name": format!("idempotent-{}", token.len()), … }); let first = create(&emulator, body.clone()).await; … let replay = create(&emulator, body).await;`), `tests/all/applications.rs:571-582` and `tests/all/event_integrations.rs:444-454`. The association's cross-parent refusal, by contrast, IS pinned: `tests/all/data_integration_associations.rs:835-859` ("The same token aimed at ANOTHER integration is not a retry of this request: it is refused rather than answered with an association of the integration the caller did not name." … `assert_eq!(crossed.status, 400, …)`).

## Steps to Reproduce

1. POST /dataIntegrations with {"Name":"first","KmsKey":"<a resolvable key>","ClientToken":"t"} — HTTP 200, body reports Name "first" and a minted Id.
2. POST /dataIntegrations with {"Name":"second","KmsKey":"<the same key>","ClientToken":"t"} — observe HTTP 200 whose body reports Name "first" and the Id/Arn of the FIRST resource. Expected (the rule CreateDataIntegrationAssociation applies): the token did not mint the resource this request addresses, so the request is refused rather than answered with a resource the caller did not name.
3. GET /dataIntegrations — only one integration exists and it is named "first"; nothing named "second" was ever created, although step 2 answered 200.
4. POST /dataIntegrations with {"Name":"third","KmsKey":"arn:aws:kms:us-east-1:123456789012:key/does-not-exist","SourceURI":"s3://bucket/prefix","ClientToken":"t"} — observe HTTP 200: the replay short-circuits before the KmsKey lookup (src/ops/create_data_integration.rs:349) and the SourceURI rule (src/ops/create_data_integration.rs:337), both of which would otherwise refuse this body with InvalidRequestException.
5. Repeat with POST /eventIntegrations (ClientToken "t", Name "a" then Name "b") and POST /applications (same token, a different Namespace/Name pair): both answer 200 with the ARN/Id of the resource minted for the first call.
