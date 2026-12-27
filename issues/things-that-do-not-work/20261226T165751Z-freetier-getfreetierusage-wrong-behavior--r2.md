Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.freetier#AWSFreeTierService
Issue-Commit: 41d1f6ef2e855f293e35386e1bfe9bc18aa291a4

# The filter depth bound is documented as a stack guard but is consulted only in `handle`, after the nested Expression tree has already been built (twice)

_Filed: 2026-12-26T16:57:51Z_
_Operation: GetFreeTierUsage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `41d1f6ef2e855f293e35386e1bfe9bc18aa291a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`MAX_FILTER_DEPTH` in `src/ops/get_free_tier_usage.rs` is documented as "A guard against an expression deep enough to exhaust the stack". The check that enforces it (`if depth > MAX_FILTER_DEPTH`) lives inside `check_expression`, which is called only from `GetFreeTierUsage::handle`.

The same file documents that `handle` is the LAST step of the request walk: "drives it through the centralized request walk: deserialize -> validate -> `handle` -> serialize. You write ONLY the `handle` body." And `src/service.rs` documents that for this service the request body is in fact materialised TWICE before the handler is reached, because `StatedPerOperation` re-reads it to word a constraint refusal.

So by the time the bound is consulted, the whole nested `Expression` tree a request carried has already been deserialized and walked by the constraint validator — twice. `Expression$Not` targets `Expression` and `Expression$Or`/`$And` target `Expressions` (a list of `Expression`), so the model places no bound at all on nesting depth; a request nesting thousands of `Not` levels is model-allowed input. The bound cannot prevent the exhaustion its own comment says it prevents: the only thing it actually does is refuse an expression deeper than 16 *after* that work has already been done. Either the comment overstates what the code does, or the guard is at the wrong layer — the two sides of the crate contradict each other.

This is not a request to change the number 16, nor to add a new bound: the defect is that the stated protection does not exist where the code claims it does.

## Evidence

Claim — `services/service-com-amazonaws-freetier-awsfreetierservice/src/ops/get_free_tier_usage.rs:220-224`:
```
/// How deeply a `filter` may nest `And`/`Or`/`Not` before the emulator refuses
/// it. A guard against an expression deep enough to exhaust the stack; AWS
/// publishes no limit, so this is a chosen bound well above any filter a client
/// writes.
const MAX_FILTER_DEPTH: usize = 16;
```

Where it is enforced — same file, `check_expression`, `get_free_tier_usage.rs:445-447`:
```
    if depth > MAX_FILTER_DEPTH {
        return Err(validation(deeper_than_the_depth_bound()));
    }
```
reached only from `handle` (`get_free_tier_usage.rs:176-179`):
```
        let filter = match input.filter.as_ref() {
            None => None,
            Some(filter) => Some(check_expression(filter, FILTER_MEMBER, 0)?),
        };
```

Contradicting side 1 — the same file states the handler runs LAST, `get_free_tier_usage.rs:13-15`:
```
//! The framework constructs one per service via
//! `GetFreeTierUsage::new(engine)` and drives it through the centralized request walk:
//! deserialize -> validate -> `handle` -> serialize. You write ONLY the `handle` body.
```

Contradicting side 2 — `services/service-com-amazonaws-freetier-awsfreetierservice/src/service.rs:244-247` states the body is read a second time before the handler:
```
/// framework's own walk would accept, nor accept one it would refuse. The cost is that a
/// request this wrapper does not refuse is read twice, once here and once in the
/// operation's own sequence, because the framework hands no already-built input to an
/// operation.
```
and `service.rs:322`:
```
            let refused = stated_refusal::<O>(svc.definition().protocol(), req);
```

Model side — the shape is unboundedly recursive and declares no depth limit (`smithy_query(query="shape",shape="Expression")`): `"Not": {"target": "Expression"}`, `"Or": {"target": "Expressions", "type": "list"}`, `"And": {"target": "Expressions", "type": "list"}` — no `@length`, no depth trait.

Test coverage: `tests/all/free_tier.rs` and `tests/all/validation_message_rules.rs` exercise the filter arity, the empty-operator and the per-dimension rules, but no suite in `tests/all.rs` drives a filter deeper than a few levels, so nothing pins what the bound claims to protect.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-freetier-awsfreetierservice/src/ops/get_free_tier_usage.rs` and read the doc comment on `MAX_FILTER_DEPTH` (lines 220-224): it states the bound is "A guard against an expression deep enough to exhaust the stack".
2. Follow the only use of `MAX_FILTER_DEPTH` (line 445, inside `check_expression`) back to its only caller: `handle` at lines 176-179.
3. Read lines 13-15 of the same file: `handle` is the last step of the walk, after `deserialize` and `validate`.
4. Read `src/service.rs:244-247` and `:322`: for this service the request body is deserialized a second time by `StatedPerOperation` before the operation's own sequence runs.
5. Conclude that a `GetFreeTierUsage` request carrying `{"filter": {"Not": {"Not": {"Not": ... }}}}` nested far past 16 has had its whole tree built and constraint-walked twice before the depth bound is ever consulted — the guard is consulted only after the work it documents itself as preventing.
