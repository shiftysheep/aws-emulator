Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: license-manager-user-subscriptions.list-license-server-endpoints-unissued-next-token-rejected license-manager-user-subscriptions.tag-resource-never-created-identity-provider-rejected
Issue-Shape-Id: com.amazonaws.licensemanagerusersubscriptions#LicenseManagerUserSubscriptions
Issue-Key: license-manager-user-subscriptions.list-license-server-endpoints-unissued-next-token-rejected|run#8|AssertionError|assert message == f"Invalid value for NextToken: {forged}.", (
Issue-Key: license-manager-user-subscriptions.tag-resource-never-created-identity-provider-rejected|_listed_arns#7|AssertionError|raise AssertionError("ListIdentityProviders was still paging when the check's time ran out")
Issue-Finder-Service: com.amazonaws.licensemanagerusersubscriptions#LicenseManagerUserSubscriptions
Issue-Trace-Services: com.amazonaws.licensemanagerusersubscriptions#LicenseManagerUserSubscriptions
Issue-Commit: f28dc83d6c11279cc8810255e5bd7e6c2946c9b7

# License Manager User Subscriptions pagination: NextToken refusal is reworded, and an untokened ListIdentityProviders read never reaches a last page

> _Note: this issue was identified against the code base at commit `f28dc83d6c11279cc8810255e5bd7e6c2946c9b7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListLicenseServerEndpoints

## Description
Two net-new root causes in this service's shared pagination surface (`crate::state::paginate` / `decode_page_token`, used by every list operation of the service). Both must be closed before submitting.

Cause 1 of 2: the refusal of a NextToken the service never issued carries the wrong message. (Failing check: license-manager-user-subscriptions.list-license-server-endpoints-unissued-next-token-rejected)

AWS: ListLicenseServerEndpoints is `@paginated(inputToken: NextToken, outputToken: NextToken, pageSize: MaxResults, items: LicenseServerEndpoints)` and models ValidationException ("A parameter is not valid.", httpError 400 defaulted) among its errors (Smithy: ListLicenseServerEndpoints, POST /license-server/ListLicenseServerEndpoints; input NextToken targets String with no pattern/length, so the model states nothing about which token values are honoured). Recorded behavior for a token the service never minted: HTTP 400, error code `ValidationException`, message `Invalid value for NextToken: <token>.` — the fixed text is `Invalid value for NextToken: ` followed by the rejected token exactly as the request spelled it and a terminating `.`; the only variable part is that token value, taken from the request (it is NOT a literal from any one recording).

Emulator: the status and the `ValidationException` code are right, but the message is the emulator's own sentence `NextToken is not a valid pagination token` — a fixed string that quotes nothing from the request. It is minted once in `decode_page_token` and reused for every rejection reason (not hex, not UTF-8, no `:` separator, wrong list identity, unparseable offset, non-canonical spelling), so every unissued-token class answers the same non-AWS sentence. Because the helper is shared, the same wrong wording is served by ListIdentityProviders, ListInstances, ListProductSubscriptions, ListUserAssociations and the other list operations, not just the one the check exercised.

Why: a client (or an operator reading the log) that parses or displays the refusal message to tell "your cursor is stale/forged" from another ValidationException gets a sentence AWS never emits and cannot echo the offending token back to the caller; message assertions and error-classification tables written against AWS do not match, and the token that was rejected is not recoverable from the response at all.

Fix: the wording of the pagination-cursor refusal in this service's state layer — `decode_page_token`'s single `invalid` closure, which must state AWS's sentence and interpolate the rejected token from the request. The sibling refusal in `paginate` (`NextToken does not refer to a position in this list`) is the same class and the same non-AWS wording.

Traces: license-manager-user-subscriptions.list-license-server-endpoints-unissued-next-token-rejected. Code under the checkout: services/service-com-amazonaws-licensemanagerusersubscriptions-licensemanagerusersubscriptions/src/state.rs lines 3113-3126 (`decode_page_token`, the `invalid` closure at 3114) and lines 3062-3070 (`paginate`'s offset-out-of-range refusal); call sites at src/ops/list_license_server_endpoints.rs lines 194-201 and src/ops/list_identity_providers.rs lines 170-181.

Cause 2 of 2: an untokened ListIdentityProviders read is never handed a page without a NextToken, so following the cursor to exhaustion does not terminate. (Failing check: license-manager-user-subscriptions.tag-resource-never-created-identity-provider-rejected)

AWS: ListIdentityProviders is `@paginated(inputToken: NextToken, outputToken: NextToken, pageSize: MaxResults, items: IdentityProviderSummaries)` (Smithy: POST /identity-provider/ListIdentityProviders; output IdentityProviderSummaries required, NextToken optional). The model documents NextToken as "The next token used for paginated responses. When this field isn't empty, there are additional elements that the service hasn't included in this request" — i.e. the token is absent on the LAST page, which is what makes a paginator over a finite list finite. A request that omits MaxResults is served at the service's own page size and still reaches a page carrying no NextToken.

Emulator: a client that pages ListIdentityProviders with no MaxResults, feeding each response's NextToken back as the next request's NextToken, keeps being handed a non-empty NextToken and never reaches a page without one. The check drains the account's provider ARNs that way and gives up after its paging budget with "ListIdentityProviders was still paging when the check's time ran out" — every individual call answers 200 with a well-formed IdentityProviderSummaries list, so this is not a refusal: it is a cursor that never reports the end of the list. Hypothesis: the cursor minted for the next page is not recognised as past the end of the selection on the follow-up request (the list identity / offset the cursor encodes is re-resolved against a selection whose length no longer bounds it), so the terminating `end < items.len()` test never goes false; the model and the recording only establish that the last page must carry no NextToken.

Why: every AWS paginator (botocore's `get_paginator('list_identity_providers')`, the CLI, the SDK page iterators) loops until the output token is absent. Against this emulator that loop never exits: a client that enumerates the account's identity providers hangs or spins forever instead of returning a finite set, and any code that builds a complete inventory before acting (a tag reconciler, a "does this ARN exist" check) never gets to act. This is strictly worse than a wrong answer — the call never completes.

Fix: ListIdentityProviders' paging — the cursor contract shared in the service state layer (`paginate`'s last-page decision and the offset `decode_page_token` resolves for this list identity), reached from the ListIdentityProviders handler. The last page of a selection must come back with no NextToken, including for a request that omits MaxResults.

Traces: license-manager-user-subscriptions.tag-resource-never-created-identity-provider-rejected (the check's TagResource refusal assertions themselves pass; it fails on the ListIdentityProviders drain it does next). Code under the checkout: services/service-com-amazonaws-licensemanagerusersubscriptions-licensemanagerusersubscriptions/src/ops/list_identity_providers.rs lines 155-189 and src/state.rs lines 3056-3088 (`paginate`, the token mint at 3082-3086).

Neither cause is covered by an open issue: 20261229T223324Z-license-manager-user-subscriptions-tagresource-words-a-foreign-vendor-resourcearn-as-bad is about TagResource's foreign-vendor ARN wording, and 20261225T155814Z-license-manager-linux-subscriptions-listregisteredsubscriptionproviders-pagination--r2 is a different service (license-manager-linux-subscriptions).

## Evidence
Cause 1 — check license-manager-user-subscriptions.list-license-server-endpoints-unissued-next-token-rejected:
  The check takes a first page with `list_license_server_endpoints(MaxResults=5)` (succeeds, 200, endpoint list present), then calls `list_license_server_endpoints(MaxResults=5, NextToken=<a token the service never issued>)`.
  Expected (AWS): HTTP 400, Error.Code = "ValidationException", Error.Message = "Invalid value for NextToken: <the token from the request>."
  Actual (emulator): HTTP 400, Error.Code = "ValidationException" (matches), Error.Message = "NextToken is not a valid pagination token".
  Assertion: `AssertionError: an unissued NextToken was refused with 'NextToken is not a valid pagination token'` at check line 64 (`assert message == f"Invalid value for NextToken: {forged}."`).
  Fixed vs variable: "Invalid value for NextToken: " is fixed text, the token is the request's own value, the trailing "." is fixed. The emulator substitutes an unrelated fixed sentence and echoes nothing.

Cause 2 — check license-manager-user-subscriptions.tag-resource-never-created-identity-provider-rejected:
  The check drains ListIdentityProviders with `list_identity_providers()` (no MaxResults) and then `list_identity_providers(NextToken=<token from the previous response>)` repeatedly, stopping when a response carries no NextToken.
  Expected (AWS): the drain reaches a page whose NextToken is absent, in a bounded number of calls, and returns the set of IdentityProviderArn values.
  Actual (emulator): every response carries a NextToken; the loop never reaches a last page and the check aborts with `AssertionError: ListIdentityProviders was still paging when the check's time ran out` at check line 57.
  The earlier TagResource assertions in the same check (bad-ARN-syntax refusal) passed, so the failure is isolated to the ListIdentityProviders cursor, not to TagResource.

## Steps to Reproduce
Cause 1:
1. Boot the emulator from this checkout and point a botocore client at it for service license-manager-user-subscriptions.
2. Call ListLicenseServerEndpoints(MaxResults=5) — it answers 200 with a LicenseServerEndpoints list.
3. Call ListLicenseServerEndpoints(MaxResults=5, NextToken="<any value the service never minted>").
4. Inspect Error.Message: the emulator answers "NextToken is not a valid pagination token"; AWS answers "Invalid value for NextToken: <that value>." with the same 400 / ValidationException.
5. Re-replay check license-manager-user-subscriptions.list-license-server-endpoints-unissued-next-token-rejected to confirm.

Cause 2:
1. Against the same emulator, call ListIdentityProviders() with no MaxResults and no NextToken.
2. Take the response's NextToken and call ListIdentityProviders(NextToken=<it>); repeat, always feeding back the latest NextToken (equivalently: `client.get_paginator('list_identity_providers').paginate()`).
3. The responses never stop carrying a NextToken, so the loop does not terminate; AWS reaches a page with no NextToken and the paginator stops.
4. Re-replay check license-manager-user-subscriptions.tag-resource-never-created-identity-provider-rejected to confirm.
