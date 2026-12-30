Issue-Severity: LOW
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.freetier#AWSFreeTierService
Issue-Commit: 43999cde755369b017dd94f6ad4a5e65e6d92fc3

# page_size defends against a non-positive maxResults on a premise the framework contradicts: an absent member arrives as the modelled 10, so the fallback branch is unreachable

_Filed: 2026-12-29T15:08:30Z_
_Operation: GetFreeTierUsage | Class: pagination_

> _Note: this issue was identified against the code base at commit `43999cde755369b017dd94f6ad4a5e65e6d92fc3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::page_size` is the one place both paginated operations resolve a request's page size, and its doc justifies its `max_results <= 0` branch with a premise that is false and self-contradictory.

The doc states two things: (a) "The model declares `@range(1..1000)`, which the framework refuses before a handler runs", and (b) "so a non-positive value here is only ever the absent member's zero". (a) is true — `maxResults` targets `MaxResults`, `@range(min 1, max 1000)`, and the generated serializer writes the non-`Option` field unconditionally, so an explicitly sent `0` is refused with a 400 before `handle`. (b) is false: `maxResults` carries `@default: 10` and no `@required`, and the codegen this crate is built by materialises the DECLARED default for an omitted member, not the type zero. An absent `maxResults` therefore reaches `handle` as `10`, never as `0`.

Given (a), the only candidate for a non-positive value was the absent member; given the framework's actual default filling, that candidate does not exist. The `max_results <= 0` arm is dead on every request either listing can be sent, and `DEFAULT_MAX_RESULTS` — declared solely to feed it — is never read on a reachable path (the one other use, `usize::try_from(..).unwrap_or(..)`, cannot fail for a value the `@range` walk already held to 1..=1000).

Nothing on the wire is wrong: when the branch did fire it would yield 10, which is the same page size the framework already filled in. The defect is that the crate's one statement of page-size resolution tells the next reader that an omitted `maxResults` arrives as 0 and must be defended against, which is the opposite of what the framework guarantees — so a later change made against this census (for instance resolving the default somewhere else, or adding a second caller) would be reasoned about from a false premise.

## Evidence

The claim and the branch it justifies, services/service-com-amazonaws-freetier-awsfreetierservice/src/state.rs:749-760:
```
/// The page size one request asks for: its `maxResults`, or the modelled
/// default when the request carried none. The model declares `@range(1..1000)`,
/// which the framework refuses before a handler runs, so a non-positive value
/// here is only ever the absent member's zero.
pub fn page_size(max_results: i32) -> usize {
    let requested = if max_results <= 0 {
        DEFAULT_MAX_RESULTS
    } else {
        max_results
    };
    usize::try_from(requested).unwrap_or(DEFAULT_MAX_RESULTS as usize)
}
```

The model member it is about — `smithy_query(query="operation",operation="GetFreeTierUsage")`:
```
"maxResults": {"target": "MaxResults", "default": 10, "range": {"min": 1, "max": 1000}, "type": "integer"}
```
(no `required: true`; the same member on `ListAccountActivities` is identical).

The framework that builds the input, which fills the DECLARED default rather than zero — vendor/smithy-macros/src/lib.rs:2798-2807:
```
            } else {
                // `@default` but not `@required`: clients may omit the member and
                // AWS fills the modeled default in server-side, so we do too.
                ...
                let fallback = default_member_fallback_expr(&kind, declared_default);
                field_ctor_entries.push(quote! {
                    #field_ident: #slot_ident.unwrap_or_else(|| #fallback)
                });
            }
```
with the integer arm that materialises it — vendor/smithy-macros/src/lib.rs:2189:
```
        codegen::ShapeKind::Integer => i32::try_from(whole(value)?).ok().map(|n| quote! { #n }),
```
and the reason spelled out at vendor/smithy-macros/src/lib.rs:2236-2244:
```
/// The expression filling a non-`Option` `@default` member the client omitted.
///
/// # Materialize the DECLARED value, not the type's zero
///
/// Returning the TYPE's zero here instead would make a member modeled `@default: 10`
/// arrive as **0**. That is a wire-visible lie on its own, and it becomes a false 400 as
/// soon as anything validates the member: every SDK paginator omits `maxResults`,
/// `@range(min: 1)` rejects the 0 ...
```

The crate's own doc of the same default, state.rs:108-110, agrees that 10 is what the model declares for the member:
```
/// The page size the model declares for `maxResults` on both paginated
/// operations (`@default: 10`).
pub const DEFAULT_MAX_RESULTS: i32 = 10;
```

Test coverage: every suite that exercises paging supplies `maxResults` explicitly (`tests/all/stored_position_selection.rs:42-43` sets `body["maxResults"]` on every call; `tests/all/activity_plane_refusals.rs:107-161` drives the ceiling), and no suite asserts anything about a `maxResults` of 0 — an explicit 0 is refused by the constraint walk the doc's first clause names, and an omitted one arrives as 10. Correcting the sentence (and, if desired, dropping the unreachable arm) changes no response and no assertion.

## Steps to Reproduce

1. Read services/service-com-amazonaws-freetier-awsfreetierservice/src/state.rs:749-752 — "so a non-positive value here is only ever the absent member's zero".
2. Ask the model for the member: `smithy_query(query="operation",operation="GetFreeTierUsage")` reports `maxResults` with `"default": 10` and `"range": {"min": 1, "max": 1000}` and NO `required`.
3. Read vendor/smithy-macros/src/lib.rs:2789-2807: a member with a usable `@default` and no `@required` is generated non-`Option` and filled with `default_member_fallback_expr`, not with the type zero; the integer arm at :2189 emits the literal `10`, and :2236-2244 states that returning the zero instead would be a bug.
4. Conclude that an omitted `maxResults` reaches `handle` as 10, and an explicitly sent 0 is refused by the `@range(1..1000)` walk the same doc cites — so no request of either listing can reach `page_size` with a non-positive value, and state.rs:754-758's branch is unreachable.
5. Call GetFreeTierUsage with `{}` (no `maxResults`): the page holds up to 10 records, from the framework-filled default rather than from this branch.
