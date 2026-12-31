Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: license-manager-user-subscriptions.tag-resource-never-created-identity-provider-rejected
Issue-Shape-Id: com.amazonaws.licensemanagerusersubscriptions#LicenseManagerUserSubscriptions
Issue-Key: license-manager-user-subscriptions.tag-resource-never-created-identity-provider-rejected|_listed_arns#7|AssertionError|raise AssertionError("ListIdentityProviders was still paging when the check's time ran out")
Issue-Finder-Service: com.amazonaws.licensemanagerusersubscriptions#LicenseManagerUserSubscriptions
Issue-Trace-Services: com.amazonaws.licensemanagerusersubscriptions#LicenseManagerUserSubscriptions
Issue-Commit: ff02a8a59dbd202e36a4e98ec8bf3223dd047b1d

# ListIdentityProviders page walk never terminates: the identity-provider list read does not converge within a bounded client walk

> _Note: this issue was identified against the code base at commit `ff02a8a59dbd202e36a4e98ec8bf3223dd047b1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListIdentityProviders

## Description
Cause 1 of 1: a client that walks ListIdentityProviders to the end of the list — issuing the first page with no NextToken and then re-issuing with each returned NextToken until none comes back — never reaches the end against this emulator. The behavioral check license-manager-user-subscriptions.tag-resource-never-created-identity-provider-rejected walks the account's identity providers twice (once before and once after a refused TagResource) with a bounded clock, and the walk was still paging when that clock ran out; the check therefore never got to compare the list before and after the refusal. Failing check id: license-manager-user-subscriptions.tag-resource-never-created-identity-provider-rejected.

AWS: ListIdentityProviders is @paginated (Smithy: ListIdentityProviders inputToken=NextToken, outputToken=NextToken, pageSize=MaxResults, items=IdentityProviderSummaries; POST /identity-provider/ListIdentityProviders, 200). The model documents NextToken as "The next token used for paginated responses. When this field isn't empty, there are additional elements that the service hasn't included in this request" — i.e. AWS stops handing a token back on the last page, so a walk over a finite (here: empty or small) identity-provider list terminates after a bounded number of calls, and a request that carries no MaxResults returns the whole list in one page with no NextToken at all. A client (or any SDK paginator) is entitled to loop until NextToken is absent and to assume that loop ends.

Emulator: the walk does not end inside the budget the check allots it. The check's helper loops `page = list_identity_providers(**({"NextToken": token} if token else {}))`, unions `IdentityProviderSummaries`, and continues while `page.get("NextToken")` is truthy; it exits the loop only on the timer and raises AssertionError: "ListIdentityProviders was still paging when the check's time ran out". So, from the emulator's answers alone, either (a) the read keeps minting a NextToken past the end of the list, so the client is told forever that more elements exist, or (b) each ListIdentityProviders call is so slow that a walk of a list holding at most a handful of registrations cannot finish in the allotted window. Hypothesis: the page-size/termination arithmetic is the first place to look — crate::state::paginate ends the walk only when `end >= items.len()` and derives page_size from `max_results` or the whole list length, so any path that re-derives a smaller page size, fails to advance the decoded offset, or re-mints a cursor on an exhausted list produces exactly the observed non-termination; if that arithmetic is confirmed correct, the remaining explanation is per-call latency on this read path (the pre-handler authorization gate plus state::materialise_due and identity_providers_in_order on each call), not the token.

Why: every SDK paginator for this operation (and any hand-written walk following the documented NextToken rule) hangs or spins against the emulator instead of returning the account's identity providers. Code that merely needs to know whether a given identity-provider ARN is registered — which is the common pre-flight before tagging, deregistering or subscribing a user — never gets an answer, and a test or deployment script that pages this list blocks indefinitely rather than failing fast. A caller cannot distinguish "there is another page" from "the service will keep saying that".

Fix: the ListIdentityProviders read path — its page/cursor handling (the handler's paginate call and the shared cursor helper it uses), and, if termination is proven correct there, the cost of the read itself on the same path. The termination condition must be that no token is returned once the last element of the filtered list has been served, and a request naming no MaxResults must return the whole list with no NextToken.

Traces: behavioral check license-manager-user-subscriptions.tag-resource-never-created-identity-provider-rejected (verdict mismatch). Code under the checkout: services/service-com-amazonaws-licensemanagerusersubscriptions-licensemanagerusersubscriptions/src/ops/list_identity_providers.rs lines 147-189 (filters, then crate::state::paginate with the per-list cursor kind) and src/state.rs lines 3059-3096 (paginate), 3118-3147 (encode_page_token/decode_page_token). Note: the only open issue for this service, 20261229T223324Z-license-manager-user-subscriptions-tagresource-words-a-foreign-vendor-resourcearn-as-bad.md, is about the TagResource foreign-vendor ARN message and does not cover this read; the TagResource bad-syntax refusal this same check asserts first did pass.

## Evidence
Failing behavioral check: license-manager-user-subscriptions.tag-resource-never-created-identity-provider-rejected (verdict: mismatch; suite license-manager-user-subscriptions 20/21).

Expected (AWS, per the @paginated trait and the NextToken doc on ListIdentityProvidersResponse): walking the list — first call with no NextToken, then one call per returned token — terminates, with the last page carrying no NextToken; with no MaxResults in the request, the first call already returns the whole list and no NextToken. The check then compares the set of IdentityProviderArn values before and after a refused TagResource.

Actual (emulator): the walk never terminated inside the check's bounded clock. Replay detail, from the end of the traceback:
  File "check_license_manager_user_subscriptions_tag_resource_never_created_identity_provider_rejected.py", line 79, in run
    before = _listed_arns(ctx, lmus)
  File "check_license_manager_user_subscriptions_tag_resource_never_created_identity_provider_rejected.py", line 57, in _listed_arns
    raise AssertionError("ListIdentityProviders was still paging when the check's time ran out")
  AssertionError: ListIdentityProviders was still paging when the check's time ran out

The loop that raised it is `while (ctx.time_left() or 900.0) > 60: page = lmus.list_identity_providers(**({"NextToken": token} if token else {})); ...; token = page.get("NextToken"); if not token: return arns` — it returns as soon as a page comes back without a NextToken, so reaching the raise means no page in the window ended the walk. The earlier steps of the same check (CreateServiceLinkedRole readiness, and TagResource on a value that is not an ARN answering BadRequestException / "Invalid input resource arn: bad syntax") were accepted, so the service was answering this operation at the time.

No per-run value is asserted here: the check compares only presence/absence of a NextToken and the ARN set, never a token's spelling, a timestamp or a request id.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite (or the single check license-manager-user-subscriptions.tag-resource-never-created-identity-provider-rejected).
2. Against the license-manager-user-subscriptions endpoint, with the account holding no (or a small, finite number of) identity-provider registrations, call ListIdentityProviders with no NextToken and no MaxResults.
3. If the response carries a NextToken, re-issue ListIdentityProviders with exactly that NextToken, and keep re-issuing with each token returned — i.e. run the botocore/SDK paginator for list_identity_providers to exhaustion.
4. Observe that the walk does not end: a NextToken keeps coming back (or the calls take long enough that a bounded walk cannot finish), so the client never sees a final page and never learns the full set of IdentityProviderArn values. AWS ends the walk on the first call when no MaxResults is given.
