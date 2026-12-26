Issue-Severity: LOW
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: cd2d27df983c94d849a5a6e0638767def310fbe6

# RegisterClient drops `entitledApplicationArn`: the member is deserialized and never stored

_Filed: 2026-12-24T11:14:38Z_
_Operation: RegisterClient | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `cd2d27df983c94d849a5a6e0638767def310fbe6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`entitledApplicationArn` is a documented input member of `RegisterClient` — it names the application resource that restricts "the scopes, grants, and redirect URI available to this client" at authorization. The handler reads every other piece of client metadata out of the input and persists it on `OidcClient` (`clientName`, `clientType`, `scopes`, `redirectUris`, `grantTypes`, `issuerUrl`), and states that it "RECORDS the rest of the client metadata as it is given" so that "a redirect URI and a scope are kept verbatim for the authorization endpoint that will read them". `entitledApplicationArn` is the one member of that same class that is dropped: `OidcClient` has no field for it, nothing in the crate mentions it outside the generated input struct, and a registration that passed it is therefore indistinguishable from one that did not. Any later rule that has to resolve the entitled application (the restriction the sentence describes) has nothing stored to resolve it from.

## Evidence

Model, `smithy_query(query="doc", shape="com.amazonaws.ssooidc#RegisterClientRequest", member="entitledApplicationArn")`:
```
This IAM Identity Center application ARN is used to define administrator-managed configuration for public client access to resources. At authorization, the scopes, grants, and redirect URI available to this client will be restricted by this application resource.
```
The member is deserialized — services/service-com-amazonaws-ssooidc-awsssooidcservice/src/ops/types/register_client_types.rs:23:
```
    pub entitled_application_arn: Option<String>,
```
The handler's own statement about what it does with metadata — src/ops/register_client.rs:260-268:
```
        // Registration RECORDS the rest of the client metadata as it is given. The
        // service refuses only what it states a rule for — the client type, and
        // what the authorization-code grant needs below — and not the FORM of a
        // value it merely stores and hands back: a redirect URI and a scope are
        // kept verbatim for the authorization endpoint that will read them, so a
        // registration is not refused for a URI or a scope the service itself
        // never has to resolve.
        let redirect_uris = input.redirect_uris.clone().unwrap_or_default();
        let scopes = input.scopes.clone().unwrap_or_default();
```
but the record it builds has no place for this one — src/ops/register_client.rs:371-382:
```
        let client = st::OidcClient {
            client_id: credentials.client_id,
            client_secret: credentials.client_secret,
            client_name: input.client_name.clone(),
            client_type: input.client_type.clone(),
            scopes,
            redirect_uris,
            grant_types,
            issuer_url: input.issuer_url.clone(),
            client_id_issued_at,
            client_secret_expires_at,
        };
```
and neither does the stored shape — src/state.rs:356-369 (`pub struct OidcClient { client_id, client_secret, client_name, client_type, scopes, redirect_uris, grant_types, issuer_url, client_id_issued_at, client_secret_expires_at }`).

`grep -r entitled services/service-com-amazonaws-ssooidc-awsssooidcservice/src` matches only register_client.rs:56 (the generated doc line) and register_client_types.rs:23 (the input field) — no handler, state field or test reads it.

## Steps to Reproduce

1. POST /client/register with `{clientName: "x", clientType: "public", entitledApplicationArn: "arn:aws:sso::111122223333:application/ssoins-1111/apl-2222"}`.
2. Observe HTTP 200 with a credential pair.
3. Inspect `state.clients[<clientId>]`: the record carries `client_name`, `client_type`, `scopes`, `redirect_uris`, `grant_types` and `issuer_url`, and nothing at all of the entitled application ARN — the registration is byte-identical to one that never sent the member.
