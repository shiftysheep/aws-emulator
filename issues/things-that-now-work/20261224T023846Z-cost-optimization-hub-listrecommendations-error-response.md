Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.costoptimizationhub#CostOptimizationHubService
Issue-Commit: f4abd2af84b95ce169d4bf02704957bea0a0fe2d

# The organization-view 403 tells a refused recommendation read it "Cannot get enrollment statuses", although the crate claims the sentence is data-independent

_Filed: 2026-12-24T02:38:46Z_
_Operation: ListRecommendations | Class: error-response_

> _Note: this issue was identified against the code base at commit `f4abd2af84b95ce169d4bf02704957bea0a0fe2d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

All three organization-scoped readers of this crate answer a scope that reaches past the caller's own account with the modelled `AccessDeniedException` (403) whose `message` is built by the single helper `crate::service::organization_view_denied()`. That helper's doc states the sentence is written once precisely because it is independent of the data asked for ("The sentence is the same for every read that refuses, whichever data was asked for, so it takes no parameter"), and the two recommendation handlers repeat the claim ("The sentence is the service's one wording of this refusal class ..., not an operation-specific one").

The sentence itself is NOT data-independent: it names one operation's data — "Cannot get enrollment statuses for member accounts of the organization." So a client that called `ListRecommendations` with `filter.accountIds` naming another account, or `ListRecommendationSummaries` with the same filter, is told in the body that it cannot get *enrollment statuses* — data it never asked for and which a different operation of this service serves. The reason clause ("your account is not the management account of the organization") is correct for all three; only the half naming the data is wrong for two of the three callers, and that is exactly the half the helper's own doc says does not exist.

This is one defect in one shared helper with two affected readers (`ListRecommendations`, `ListRecommendationSummaries`); `ListEnrollmentStatuses`, for which the sentence was evidently worded, is the only caller it fits.

## Evidence

The one sentence, and the claim that it names no particular data — `services/service-com-amazonaws-costoptimizationhub-costoptimizationhubservice/src/service.rs:406-419`:
```
/// How this service words the refusal of a request for Cost Optimization Hub
/// data about accounts other than the caller's: one fixed sentence naming the
/// member accounts of the organization and the reason the caller cannot have
/// their data — it is not the organization's management account.
///
/// The sentence is the same for every read that refuses, whichever data was
/// asked for, so it takes no parameter: the refusal class is one class, and the
/// message of the modelled `AccessDeniedException` every organization-scoped
/// reader answers with is built here once.
pub(crate) fn organization_view_denied() -> String {
    "Cannot get enrollment statuses for member accounts of the organization. This is because \
     your account is not the management account of the organization."
        .to_string()
}
```
The sentence names `enrollment statuses`, so it is not "the same ... whichever data was asked for".

A recommendation read is answered with it — `src/ops/list_recommendations.rs:406-417`:
```
/// Refuse a caller that is not the organization's management account the
/// recommendations of the organization's member accounts: the modelled
/// `AccessDeniedException` (403) ... The sentence is the service's one wording of this refusal class
/// (`crate::service::organization_view_denied`), not an operation-specific one.
fn not_an_organization_view() -> ListRecommendationsError {
    ListRecommendationsErrorModeled::AccessDeniedException(AccessDeniedException {
        message: crate::service::organization_view_denied(),
    })
    .into()
}
```
reached from `src/ops/list_recommendations.rs:217-220`:
```
        let view = state
            .lock()
            .recommendation_view(crate::state::caller_account_id(), input.filter.as_ref())
            .map_err(|_| not_an_organization_view())?;
```
The summaries reader is identical — `src/ops/list_recommendation_summaries.rs:543-554` (`fn not_an_organization_view()` with the same "not an operation-specific one" doc) reached from `src/ops/list_recommendation_summaries.rs:274-277`.

The only caller the sentence fits — `src/ops/list_enrollment_statuses.rs:260-271` (`not_an_organization_view()` for `ListEnrollmentStatuses`).

Test coverage that pins the current wording for the recommendation readers (and which a fix must update): `tests/all/cost_optimization_hub.rs:248-255` declares `ORGANIZATION_VIEW_DENIAL` with the justification the string refutes — "Entirely fixed text, the same for whichever data was asked for, so it is named once here and asserted verbatim by every suite that drives the refusal" — and `tests/all/recommendation_read_scope_gate.rs:192-207` asserts `payload["message"] == Some(ORGANIZATION_VIEW_DENIAL)` for the refused `ListRecommendations` / `ListRecommendationSummaries` calls.

## Steps to Reproduce

1. Open `src/service.rs:406-419` and read the doc of `organization_view_denied()`: it states the sentence "is the same for every read that refuses, whichever data was asked for, so it takes no parameter".
2. Read the sentence it returns: "Cannot get enrollment statuses for member accounts of the organization. ..." — it names one operation's data.
3. Open `src/ops/list_recommendations.rs:412-417` and `src/ops/list_recommendation_summaries.rs:549-554`: both build their modelled `AccessDeniedException` `message` from that helper, each under a doc saying the sentence is "not an operation-specific one".
4. Drive a refused recommendation read (a caller that is not the organization's management account, `ListRecommendations` with `filter.accountIds` naming another account — `src/ops/list_recommendations.rs:217-220`): the 403 body reports that enrollment statuses cannot be read, for a request that asked for recommendations.
5. Compare `tests/all/recommendation_read_scope_gate.rs:202-207`, which asserts that body verbatim for both recommendation readers.
