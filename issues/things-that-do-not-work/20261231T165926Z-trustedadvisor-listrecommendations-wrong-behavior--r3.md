Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: 382869f9498259ac6942682151d5c4f771c18708

# The crate's one home for the 404 claims "every operation" answers it, while five of the twelve — ListRecommendations among them — model no ResourceNotFoundException at all

_Filed: 2026-12-31T16:59:26Z_
_Operation: ListRecommendations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `382869f9498259ac6942682151d5c4f771c18708`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::missing_resource` is documented twice as the refusal *every* operation of this service answers for an identifier that resolves to no stored entry. Five of the twelve operations declare no `ResourceNotFoundException` in their model at all, so they cannot answer it and their generated error enums do not even carry the variant: `ListChecks`, `ListRecommendations`, `ListOrganizationRecommendations`, `ListRecommendationsForResource` and `BatchUpdateRecommendationResourceExclusion`. `ListRecommendations` is one of them — a request whose filters match nothing answers 200 with an empty list, never a 404, and `ListRecommendationsErrorModeled` has no `ResourceNotFoundException` variant to construct.

The correctly-scoped statement already exists one function above: `missing_resource_message`'s own doc names the single caller that uses the sentence without the exception shape. The "every operation" wording overstates the scope of the one-home rule and contradicts both the model and the error enums the same crate generates.

## Evidence

The claim, stated twice in the crate's one home for the refusal:

`services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:97-99`
```
//! here for that same reason, beside the noun [`NamedResource`] declares once
//! per kind of stored entry: [`missing_resource`] is the 404 every operation
//! answers for an identifier the store holds no entry under, and
```

`services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:795-798`
```
/// The refusal every operation of this service answers for an identifier that
/// resolves to no stored entry: a `ResourceNotFoundException` (HTTP 404,
/// "Exception that the requested resource has not been found"), worded by
/// [`missing_resource_message`].
```

The model says otherwise for `ListRecommendations` — `smithy_query(query="operation", operation="ListRecommendations")` returns exactly:
`errors: AccessDeniedException (403), InternalServerException (500), ThrottlingException (429), ValidationException (400)` — no `ResourceNotFoundException`. The crate's own denormalisation agrees:

`services/service-com-amazonaws-trustedadvisor-trustedadvisor/OPERATIONS.md:95`
```
- **Errors:** `AccessDeniedException (HTTP 403)`, `InternalServerException (HTTP 500)`, `ThrottlingException (HTTP 429)`, `ValidationException (HTTP 400)`
```

And so does the generated error channel the handler must answer through:

`services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/ops/list_recommendations.rs:152-159`
```
#[smithy_macros::operation_error("com.amazonaws.trustedadvisor#ListRecommendations")]
#[derive(Debug)]
pub enum ListRecommendationsErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}
```

The same holds for `ListChecks` (OPERATIONS.md:55), `ListOrganizationRecommendations` (OPERATIONS.md:79), `ListRecommendationsForResource` (OPERATIONS.md:103) and `BatchUpdateRecommendationResourceExclusion` (OPERATIONS.md:31). The correctly-scoped sibling sentence is `src/state.rs:784-787`, which names the one batch caller that uses `missing_resource_message` instead of the exception.

## Steps to Reproduce

1. Read `src/state.rs:97-99` and `src/state.rs:795-798`: `missing_resource` is "the 404 every operation answers".
2. Run `smithy_query(query="operation", operation="ListRecommendations")` (or read `OPERATIONS.md:95`): the operation declares AccessDeniedException, InternalServerException, ThrottlingException and ValidationException only.
3. Read `src/ops/list_recommendations.rs:152-159`: `ListRecommendationsErrorModeled` has no `ResourceNotFoundException` variant, so this handler cannot answer the refusal the doc says every operation answers.
4. Repeat for ListChecks, ListOrganizationRecommendations, ListRecommendationsForResource and BatchUpdateRecommendationResourceExclusion — five of twelve operations contradict the "every operation" scope.
