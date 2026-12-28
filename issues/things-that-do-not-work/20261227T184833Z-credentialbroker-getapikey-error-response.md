Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Commit: d37f9ca1166d6739bf30be428c885b399646ac6b

# GetApiKey reports an unreadable or key-less provider secret as InternalServerException instead of the modelled ValidationException/INVALID_SECRET_REFERENCE

_Filed: 2026-12-27T18:48:33Z_
_Operation: GetApiKey | Class: error-response_

> _Note: this issue was identified against the code base at commit `d37f9ca1166d6739bf30be428c885b399646ac6b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

When the Secrets Manager secret a provider was configured with cannot be read, holds no string value, is not a JSON document, or states nothing under the JSON key the provider records, `GetApiKey` answers HTTP 500 `InternalServerException` ("An internal server error occurred. Retry the request."), which the model documents as "an unexpected error in the service" and as "Retryable: the same request may succeed later". The model, however, classifies exactly that situation itself: the `ValidationExceptionReason` member `INVALID_SECRET_REFERENCE` is documented as "The referenced AWS Secrets Manager secret could not be found or read, the JSON key named in the reference is absent from the secret, or the secret's value is not valid JSON", and `GetApiKey` declares `ValidationException` (HTTP 400) among its errors. The crate even distinguishes the two cases internally (`ApiKeyUnreadable::SecretUnreadable` vs `ApiKeyUnreadable::NoValueHeld`, the latter documented as "The secret exists but states no key under the JSON key the provider records") and then collapses both into the 500 path, so the distinction the type draws never reaches the caller. A client is told to retry a condition that will never resolve by retrying, instead of being told its provider's secret reference is the problem.

## Evidence

Smithy model (smithy_query query="doc" shape="ValidationExceptionReason" member="INVALID_SECRET_REFERENCE"): "The referenced AWS Secrets Manager secret could not be found or read, the JSON key named\nin the reference is absent from the secret, or the secret's value is not valid JSON." — and `GetApiKey` declares that error: OPERATIONS.md:39 "**Errors:** `AccessDeniedException (HTTP 403)`, `InternalServerException (HTTP 500)`, `ResourceNotFoundException (HTTP 404)`, `ThrottlingException (HTTP 429)`, `ValidationException (HTTP 400)`".

Handler, src/ops/get_api_key.rs:182-190:
```
        let api_key =
            match crate::state::provider_registry::api_key_held_in(ctx, &region, &secret).await {
                Ok(api_key) => api_key,
                Err(problem) => {
                    return Err(internal_server_error(&format!(
                        "the API key of a credential provider could not be read: {problem:?}"
                    )));
                }
            };
```
and src/ops/get_api_key.rs:238-241 shows what that answers: `InternalServerException { message: "An internal server error occurred. Retry the request." ... }`, under the doc copied at src/ops/get_api_key.rs:66-68 "InternalServerException (HTTP 500) — The request failed because of an unexpected error in the service ... Retryable: the same request may succeed later."

The two distinct causes the crate itself names, src/state/provider_registry.rs:132-139:
```
pub enum ApiKeyUnreadable {
    /// Secrets Manager did not answer, or answered that it holds no such secret. ...
    SecretUnreadable(String),
    /// The secret exists but states no key under the JSON key the provider records.
    NoValueHeld(String),
}
```
produced at src/state/provider_registry.rs:163-167 and :186-197.

Test coverage: tests/all/api_key.rs:200-213 only asserts `status != 200` and that no `apiKey` is carried, so no test pins the 500 — the status is free to become the modelled 400:
```
        assert_ne!(
            answered.status, 200,
            "case {case:?}: no key may be answered when none is held, got {answered:?}"
        );
```

## Steps to Reproduce

1. Create a credential-provider pool and an API_KEY credential provider on the control plane whose apiKeyConfiguration references a Secrets Manager secret ARN this emulator holds no secret for (or a secret whose JSON document states nothing under the provider's apiKeySecretJsonKey); wait for READY.
2. POST /GetApiKey with that provider's ARN.
3. Observe HTTP 500 with `InternalServerException` and message "An internal server error occurred. Retry the request."
4. Compare with the model: `ValidationExceptionReason$INVALID_SECRET_REFERENCE` documents precisely this condition and `GetApiKey` declares `ValidationException` (HTTP 400).
