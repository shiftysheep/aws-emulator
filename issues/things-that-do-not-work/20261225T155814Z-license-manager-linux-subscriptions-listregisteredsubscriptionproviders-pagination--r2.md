Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.licensemanagerlinuxsubscriptions#LicenseManagerLinuxSubscriptions
Issue-Commit: 92f8b6cb262a1f5c92c297e86590f47d59d1f0c1

# The provider listing's cursor is bound to the request's spelling of SubscriptionProviderSources, not to the selection it means, so an empty selection and ["RedHat"] mint mutually unacceptable cursors

_Filed: 2026-12-25T15:58:14Z_
_Operation: ListRegisteredSubscriptionProviders | Class: pagination_

> _Note: this issue was identified against the code base at commit `92f8b6cb262a1f5c92c297e86590f47d59d1f0c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListRegisteredSubscriptionProviders` binds its pagination cursor to a signature of the `SubscriptionProviderSources` the request literally carried. The handler itself states that an absent or empty list selects EVERY source, and the selection predicate implements that with an `is_empty() ||` short-circuit. Because `SubscriptionProviderSource` has exactly one admissible value (`RedHat`), every stored registration's source is `RedHat`, so `SubscriptionProviderSources: []` (or the member absent) and `SubscriptionProviderSources: ["RedHat"]` select the IDENTICAL list of registrations.

`source_filter_signature` nevertheless renders those two spellings differently — `""` versus `"6.RedHat"` — so the list identity bound into the cursor differs, and `decode_page_token` refuses a cursor minted under one spelling when the continuation request uses the other, answering the modelled `ValidationException` with "NextToken is not a valid pagination token". A walk the service itself started and handed a cursor for is therefore refused mid-walk even though the follow-up request selects exactly the list the cursor names.

That contradicts the rule `source_filter_signature` is documented to implement: it is supposed to render the SELECTION rather than the request's spelling of it, which is why the sources are canonicalised as a set in the first place (so order and repeats do not matter). The "empty means all" case is the one spelling of that selection the canonicalisation does not fold in, and nothing in the crate states an exception for it.

## Evidence

The handler states that empty/absent means "every source" and implements it with a short-circuit:

`src/ops/list_registered_subscription_providers.rs:157-160`
```
        // An absent or empty `SubscriptionProviderSources` selects every source; each
        // listed value is one of the modelled `SubscriptionProviderSource` values, which
        // the boundary already refused anything else for.
        let sources = input.subscription_provider_sources.clone().unwrap_or_default();
```
`src/ops/list_registered_subscription_providers.rs:171`
```
            .filter(|record| sources.is_empty() || sources.contains(&record.source))
```

The cursor identity is then built from that same raw `sources` vector:

`src/ops/list_registered_subscription_providers.rs:179-184`
```
            // The cursor belongs to THIS list: the operation plus the source selection, so
            // a cursor minted for another selection is not accepted here.
            &format!(
                "registered-subscription-providers/{}",
                crate::state::source_filter_signature(&sources)
            ),
```

The signature function documents the rule it is meant to enforce — the selection, not the spelling:

`src/state.rs:1372-1381`
```
/// What names the list is the SELECTION, not the request's spelling of it. The sources are
/// applied as a SET — a registration is selected when its source is one of those named —
/// so two requests naming the same sources in another order, or naming one of them twice,
/// select exactly the same list and must render alike: hence the canonical set below.
///
/// Every component is LENGTH-PREFIXED, so no two different selections can render to the
/// same signature.
pub fn source_filter_signature(sources: &[String]) -> String {
    length_prefixed(canonical_set(sources.iter().cloned()))
}
```
and the sibling signature for the `Filters`-driven lists states the same principle even more explicitly: "Each filter is rendered as the selection it MEANS rather than as the request spelled it" (`src/state.rs:1386-1388`).

`length_prefixed` over an empty set yields the empty string, and over `["RedHat"]` yields `6.RedHat`:

`src/state.rs:1428-1434`
```
fn length_prefixed(components: impl IntoIterator<Item = String>) -> String {
    let mut rendered = String::new();
    for component in components {
        rendered.push_str(&format!("{}.{component}", component.len()));
    }
    rendered
}
```

The mismatch is what refuses the cursor:

`src/state.rs:1320` and `src/state.rs:1328-1330`
```
    let invalid = || StateError::Validation("NextToken is not a valid pagination token".to_string());
...
    if token_identity != list_identity(token_key, kind) {
        return Err(invalid());
    }
```

That the two spellings select the same list is fixed by the model: `smithy_query(query="shape",shape="SubscriptionProviderSource")` reports `"values": ["RedHat"]`, and `SubscriptionProviderSourceList` carries no `@length`, so an empty list is admissible too. The crate restates the one-value domain at `src/ops/types/shared_types.rs:70`:
```
pub const SUBSCRIPTION_PROVIDER_SOURCE_VALUES: &[&str] = &["RedHat"];
```

Test coverage: `tests/all/page_cursors_are_only_what_the_listing_minted.rs` and `tests/all/page_cursor_spelling.rs` pin that a cursor minted for one selection is refused for ANOTHER selection; no suite pins that two spellings of the SAME selection accept each other's cursor on this list (`tests/all/page_token_length_bound.rs` only pins that a cursor's LENGTH does not depend on the request).

## Steps to Reproduce

1. Register a subscription provider so the account holds at least two registrations (call RegisterSubscriptionProvider, then make the store hold more than one provider record, e.g. via the crate's harness seeding used by tests/all/subscription_providers.rs).
2. POST /subscription/ListRegisteredSubscriptionProviders with body {"SubscriptionProviderSources": ["RedHat"], "MaxResults": 1} and keep the returned NextToken.
3. POST /subscription/ListRegisteredSubscriptionProviders again with body {"NextToken": "<that token>"} (or {"SubscriptionProviderSources": [], "NextToken": "<that token>"}) — a request that selects exactly the same list of registrations.
4. Observe HTTP 400 ValidationException "NextToken is not a valid pagination token" instead of the next page: source_filter_signature(["RedHat"]) renders "6.RedHat" while source_filter_signature([]) renders "", so list_identity differs and decode_page_token rejects the service's own cursor.
