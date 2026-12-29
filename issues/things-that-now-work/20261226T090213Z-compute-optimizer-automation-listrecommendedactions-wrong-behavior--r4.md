Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Commit: 631466990f7595ba487bf9a4dcf0b7a2427be07a

# ListRecommendedActions' page-size comment attributes a 1,000 ceiling to a maxResults member whose prose names only the default 100

_Filed: 2026-12-26T09:02:13Z_
_Operation: ListRecommendedActions | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `631466990f7595ba487bf9a4dcf0b7a2427be07a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The page-size block in the `ListRecommendedActions` handler explains the request walk's ceiling by calling 1000 "the ceiling the member's prose names". That member's prose names no ceiling at all: it names only the default (100), which the SAME comment quotes two lines above it. 1,000 belongs to the three OTHER listings of this crate — `ListAccounts` (`@range(min: 1, max: 1000)`, prose naming no default) and the two organization listings (prose naming the 1,000 default) — and this crate already states that split in `state.rs` and pins it in its own test table, where `ListRecommendedActions` is the row whose `modelled_ceiling` is 100.

Nothing behaves wrongly: `page_size(input.max_results, DEFAULT_MAX_RESULTS)` defaults to 100 and the generated walk refuses anything above 100, which is exactly what the model declares. The defect is that the comment asserts a model fact that is false, in the one place a maintainer reads to learn which bound this listing's member carries — the same misreading that produced two already-fixed pagination issues in this crate (`...-listorganizationalunits-pagination.md`, `...-listorganizationenrollmentconfigurations-pagination.md`, both about which listing documents which default). The fix is to delete or correct the parenthetical; no response and no existing test changes.

## Evidence

Handler comment — services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/ops/list_recommended_actions.rs:234-243:
```
// `maxResults` documents the default this service's listings share ("If
// you don't specify a value, the default is 100") and carries a member
// `@range` of min 1 / max 100
// (`smithy_query(query="shape",shape="ListRecommendedActionsRequest")`),
// which the generated request walk enforces BEFORE this handler runs — a
// request for 1000 (the ceiling the member's prose names) is refused with
// "Member must have value less than or equal to 100" and never arrives
// here.
```

The member's actual prose — smithy_query(query="doc", shape="ListRecommendedActionsRequest", member="maxResults"):
"The maximum number of recommended actions to return in a single response. If you don't specify a value, the default is 100." — the string "1000"/"1,000" does not occur, and the member is `"range": {"min": 1, "max": 100}`.

The crate's own statement of which member carries 1,000 — state.rs:200-205 (`DEFAULT_MAX_RESULTS`):
"The CEILING is a separate matter, enforced by the generated request walk before a handler runs: most of those members are bounded at `range(min: 1, max: 100)`, so for them the largest page a caller may ask for is also the default, while `ListAccounts` is bounded at `range(min: 1, max: 1000)`, so there a caller may ask for a larger page than the default."

The crate's own test table — tests/all/documented_default_page_size.rs:112-118:
```
        Listing {
            operation: "ListRecommendedActions",
            request: json!({}),
            items: "recommendedActions",
            documented_default: DEFAULT_MAX_RESULTS,
            modelled_ceiling: 100,
        },
```
while the rows above it (lines 89-111) are the three carrying `modelled_ceiling: 1_000`. Test coverage for the behaviour itself: `documented_default_page_size.rs` ("the-modelled-ceiling" case, line 360) and `page_size_rule.rs:384-390, 480-502`, which name 1,000 only for `ListAccounts`.

## Steps to Reproduce

1. Read the page-size comment at services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/ops/list_recommended_actions.rs:234-243 and note the clause "a request for 1000 (the ceiling the member's prose names)".
2. Ask the model for that member's documentation: smithy_query(query="doc", shape="ListRecommendedActionsRequest", member="maxResults") — the prose names the default 100 and no ceiling, and the member's `@range` is min 1 / max 100.
3. Compare with state.rs:200-205, which names `ListAccounts` as the member bounded at `range(min: 1, max: 1000)`, and with tests/all/documented_default_page_size.rs:112-118, whose `ListRecommendedActions` row records `modelled_ceiling: 100` beside three rows recording `1_000`.
4. Conclude that the parenthetical attributes another operation's bound to this member; correct or drop it, leaving `page_size(input.max_results, DEFAULT_MAX_RESULTS)` and every response unchanged.
