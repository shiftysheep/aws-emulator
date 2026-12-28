Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: 95b0710a84d679846c6c7a1bfcf540afdb4b1551

# A NextToken is not bound to the ListMode it was issued under, so resuming a LATEST_PER_CHECK token under ALL_OPERATIONS silently skips records

_Filed: 2026-12-25T04:15:10Z_
_Operation: ListConfigurationCheckOperations | Class: pagination_

> _Note: this issue was identified against the code base at commit `95b0710a84d679846c6c7a1bfcf540afdb4b1551`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`Listing::ConfigurationCheckOperations` carries only the Region and the `ApplicationId` in the scope a continuation token is minted and verified against. `ListMode` is left out, even though it is exactly the member that decides WHICH records the listing reports: `LATEST_PER_CHECK` collapses the runs of each `ConfigurationCheckType` down to the most recently started one, while `ALL_OPERATIONS` reports every run.

Both modes order and page the records by their own `OperationId`, so a token minted on a LATEST_PER_CHECK page names a key K that is a position among the COLLAPSED set. Presented back with `ListMode: ALL_OPERATIONS`, `decode_page_token` accepts it (the prefix matches: same kind, same Region, same application) and the pager skips every record whose id sorts below K. The runs that LATEST_PER_CHECK had collapsed away, and which ALL_OPERATIONS is supposed to report, are silently dropped: the caller is answered 200 with a short walk instead of the `ValidationException` the module's own rule says a token "over another scope" must earn.

This is the same defect already fixed for `ListSubCheckResults` (a token carrying only the listing kind, not the scope it was issued for) — one narrowing value of this listing was simply never added to the scope.

## Evidence

The rule the crate states for itself, `services/service-com-amazonaws-ssmsap-ssmsap/src/state/page_token.rs:37-43`:

    /// A token is opaque to a client, but it still names a position in ONE listing taken over
    /// ONE scope: its key is an item key of that listing, and it locates an item only among
    /// the items that scope reports. A token handed out by another listing, whose keys mean
    /// something else, or by the same listing over another scope, where the same key names a
    /// position among other items, must therefore be refused rather than resumed from — so
    /// the listing AND the values that narrow it are both part of what the token marks
    /// ([`Listing::token_prefix`]).

The census of what counts as narrowing, same file, `page_token.rs:45-50` — it enumerates region + parent records and carves out ONLY `Filters`, with a justification that is about filters:

    /// What narrows a listing is the regional endpoint it was taken at, since every record of
    /// this service belongs to one Region, plus the parent record or records the request
    /// named. A `Filters` member is NOT part of it: filtering drops items from a listing
    /// without changing the key order of the ones it keeps, so a key still names the same
    /// position and a walk that keeps its filters still reports every matching item exactly
    /// once.

The scope actually emitted, `page_token.rs:148-155` — `ListMode` is absent:

            Self::Operations {
                region,
                application_id,
            }
            | Self::ConfigurationCheckOperations {
                region,
                application_id,
            } => ::std::vec![Some(region), Some(application_id)],

The handler reads `ListMode` to select the candidate set, `src/ops/list_configuration_check_operations.rs:186`:

            let latest_per_check = input.list_mode != LIST_MODE_ALL_OPERATIONS;

…and then builds the token scope without it, `src/ops/list_configuration_check_operations.rs:233-242`:

            let page = crate::state::page(
                matching,
                input.max_results,
                input.next_token.as_deref(),
                crate::state::Listing::ConfigurationCheckOperations {
                    region: &region,
                    application_id: &input.application_id,
                },
                state.page_token_key(),
            )

That the mode narrows the reported set is stated in this crate, `src/state.rs:3166-3170`:

    /// `latest_per_check` is the `LATEST_PER_CHECK` listing mode: only the most recently
    /// STARTED record of each `ConfigurationCheckType` survives, so the listing holds one
    /// row per check the application has ever had run rather than every run of it. Two
    /// records started in the same instant are ordered by their ids, so the choice is
    /// deterministic. `false` is `ALL_OPERATIONS`: every record, nothing collapsed.

and by the model itself (`smithy_query(query="doc", shape="ListConfigurationCheckOperationsInput", member="ListMode")`): "LATEST_PER_CHECK - Will list the latest configuration check operation per check type. ALL_OPERATIONS - Will list all configuration check operations performed on the application."

Test coverage, and what it does NOT cover: `tests/all/page_token_scope.rs:9-14` states the rule as "the regional endpoint the listing was taken at, and the parent record or records the request narrowed it to", and its `ListConfigurationCheckOperations over two applications` row (`page_token_scope.rs:410-426`) varies only the `ApplicationId` — no row varies `ListMode`. `tests/all/list_configuration_check_operations.rs:594-645` (`following_the_tokens_reports_every_record_exactly_once`) walks the pages with `"ListMode": ALL_OPERATIONS` fixed for every page, so it never exercises a token crossing the two modes. A grep for `ListMode` across `tests/all` finds no case that pairs it with a `NextToken`, so nothing pins the current behaviour.

## Steps to Reproduce

1. Register an application (`POST /register-application`) and poll `GetApplication` until it reports `Status: ACTIVATED`.
2. `POST /start-configuration-checks` with `{"ApplicationId": "<id>"}` to start the whole catalogue; wait for the runs to settle; `POST /start-configuration-checks` again so at least one `ConfigurationCheckType` now has TWO runs.
3. `POST /list-configuration-check-operations` with `{"ApplicationId": "<id>", "ListMode": "LATEST_PER_CHECK", "MaxResults": 1}` and keep the `NextToken` it hands out.
4. `POST /list-configuration-check-operations` with `{"ApplicationId": "<id>", "ListMode": "ALL_OPERATIONS", "NextToken": "<that token>"}`.
5. Observe HTTP 200: the page resumes after the key the LATEST_PER_CHECK walk stopped at, so every ALL_OPERATIONS record whose `Id` sorts below that key — including the older runs LATEST_PER_CHECK had collapsed away — is omitted. Compare with the whole ALL_OPERATIONS walk from no token to see the missing ids. Per `page_token.rs:37-43` the token names a position "among other items" here and must be refused with `NextToken <token> is not a valid pagination token` (the 400 `ValidationException` this operation models), as the same listing does for a token from another `ApplicationId`.
