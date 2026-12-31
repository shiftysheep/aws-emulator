Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: 32ade1c6113f179dc47051cf783c38fe087c2e92

# The stated reason for taking `Catalog` off the boundary walk — "WIDER than the modelled `Catalog` `@pattern` (`^[a-zA-Z]+$`)" — is contradicted by the model, which declares that member with exactly CATALOG_PATTERN

_Filed: 2026-12-27T04:31:42Z_
_Operation: CancelChangeSet | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `32ade1c6113f179dc47051cf783c38fe087c2e92`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every one of this service's eleven input shapes that carries a `Catalog` member declares `skip_validation = ["Catalog"]`, and the crate states the REASON for that once, on `CancelChangeSetInput`, with the other ten pointing back to it (`describe_change_set_types.rs:14`, `describe_entity_types.rs:14`, ... each: "`skip_validation` names `Catalog` for the reason given on `CancelChangeSetInput`"). That reason is a factual claim about the Smithy model, and it is false in this same repository.

`cancel_change_set_types.rs:14-18` says the handler judges the member because "the syntax this service publishes for a catalog name is WIDER than the modelled `Catalog` `@pattern` (`^[a-zA-Z]+$`)", and `state.rs:3687-3696` repeats and extends it: `CATALOG_PATTERN` "is WIDER than the modelled `Catalog` `@pattern` (`^[a-zA-Z]+$`) — digits, dots and hyphens are admitted — and narrower in its length (47, not 64), so the model's pattern cannot be what a caller is told to satisfy."

The model declares `Catalog` with the pattern `^(?![.-])(?!.*[.-]{2})(?![0-9]+\.[0-9.]+$)[a-zA-Z0-9.-]{1,47}(?<![.-])$` — character for character the string `CATALOG_PATTERN` holds two lines below the claim, digits/dots/hyphens included. So the published syntax is not wider, it is the SAME syntax; and the 47-character cap is not a narrowing this service adds, it is that modelled pattern's own `{1,47}`. The one thing the model leaves wider, `@length(max: 64)`, is unreachable behind its own pattern. `is_catalog_name` (state.rs:3705-3727) is therefore a hand-spelled copy of the very constraint the boundary walk would apply, not of something wider.

Nothing about the responses is wrong: the division itself is right and is stated correctly elsewhere in the crate (`src/service.rs:134-150` — a handler-judged member is off the boundary so the refusal carries the modelled `ValidationException` and its 422 instead of the protocol's 400, which is what `tests/all/validation_refusal_class.rs` pins). The defect is that the reason recorded on the entry point of this decision, and repeated by ten shapes that cite it, tells a maintainer something the model contradicts: a reader checking whether `Catalog` still needs `skip_validation` is told to compare a wide published syntax against `^[a-zA-Z]+$`, finds that comparison does not hold, and has no way to learn that the real reason is the 422-vs-400 status the handler has to answer with. The fix is to the two prose claims (and the derived "the model's pattern cannot be what a caller is told to satisfy"), leaving every response, every refusal sentence and every existing test exactly as they are.

## Evidence

CLAIM 1 — services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/types/cancel_change_set_types.rs:14-18 (the one place the reason is stated; ten sibling shapes cite it):
```
// `skip_validation` names `Catalog`: the syntax this service publishes for a catalog
// name is WIDER than the modelled `Catalog` `@pattern` (`^[a-zA-Z]+$`) and is quoted
// back to the caller, so the HANDLER judges the member (`crate::state::check_catalog`)
// and answers the modelled `ValidationException` and its 422. Every other member keeps
// its modelled constraints and is refused at the boundary.
```

CLAIM 2 — src/state.rs:3687-3696:
```
/// The syntax the service documents for a catalog NAME, which it reports in the
/// fault for a `Catalog` outside it.
///
/// It is WIDER than the modelled `Catalog` `@pattern` (`^[a-zA-Z]+$`) — digits,
/// dots and hyphens are admitted — and narrower in its length (47, not 64), so
/// the model's pattern cannot be what a caller is told to satisfy. This is the
/// pattern the service's own recorded refusals quote, and
/// [`is_catalog_name`] is this string spelled out as a predicate.
pub const CATALOG_PATTERN: &str =
    r"^(?![.-])(?!.*[.-]{2})(?![0-9]+\.[0-9.]+$)[a-zA-Z0-9.-]{1,47}(?<![.-])$";
```

CONTRADICTION — the model declares that member with exactly that string. `smithy_query(query="shape", shape="Catalog")` on services/service-com-amazonaws-marketplacecatalog-awsmpseymour/smithy-model/com-amazonaws-marketplacecatalog-awsmpseymour.json answers:
```
"Catalog": {"type": "string", "length": {"min": 1, "max": 64},
 "pattern": "^(?![.-])(?!.*[.-]{2})(?![0-9]+\\.[0-9.]+$)[a-zA-Z0-9.-]{1,47}(?<![.-])$"}
```
and the crate's own regenerated model summary agrees — OPERATIONS.md:36 (CancelChangeSet): "`Catalog` (string, len 1..64, pattern ^(?![.-])(?!.*[.-]{2})(?![0-9]+\.[0-9.]+$)[a-zA-Z0-9.-]{1,47}(?<![.-])$, @httpQuery(catalog), required)". The `{1,47}` the claim calls "narrower in its length (47, not 64)" is inside the modelled pattern itself.

THE TEN SHAPES THAT CITE THE FALSE REASON — src/ops/types/describe_change_set_types.rs:14, describe_entity_types.rs:14 ("`skip_validation` names `Catalog` for the reason given on `CancelChangeSetInput`"), and the `Catalog` entries on list_change_sets_types.rs:22, list_entities_types.rs:23, list_assessments_types.rs:27, describe_assessment_types.rs:22, start_change_set_types.rs:21, start_assessment_types.rs:21, batch_describe_entities_types.rs:28.

THE SIDE OF THE CRATE THAT STATES IT CORRECTLY — src/service.rs:134-150:
```
// Every member this service judges against a rule of its OWN — a syntax, a set or a
// range it states in words — is off the boundary instead
// (`skip_validation` in `src/ops/types/`) and is checked by its handler,
// which answers the modelled `ValidationException` and its 422: a
// pre-dispatch refusal cannot carry that status, since it takes the
// protocol's own.
```

The handler the reason is attached to — src/ops/cancel_change_set.rs:163-170 — judges the member exactly as the model's pattern would: "`Catalog` is judged here, not at the boundary (`skip_validation` on `CancelChangeSetInput`): a value that is not a catalog NAME is refused for its syntax, quoting the syntax the service publishes" / `if let Err(fault) = crate::state::check_catalog(&input.catalog)`.

Test coverage for the behaviour that must stay unchanged: tests/all/validation_refusal_class.rs (a handler-judged member is refused with the modelled `ValidationException` and its 422, never the boundary's 400), tests/all/request_validation.rs and tests/all/single_line_refusal_messages.rs.

## Steps to Reproduce

1. Read services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/types/cancel_change_set_types.rs:14-18 and note the stated reason for `skip_validation = ["Catalog"]`: the published syntax is "WIDER than the modelled `Catalog` `@pattern` (`^[a-zA-Z]+$`)".
2. Read src/state.rs:3687-3696 and note the same claim plus "narrower in its length (47, not 64), so the model's pattern cannot be what a caller is told to satisfy", immediately above `CATALOG_PATTERN`.
3. Run smithy_query(query="shape", shape="Catalog", model_path="services/service-com-amazonaws-marketplacecatalog-awsmpseymour/smithy-model/com-amazonaws-marketplacecatalog-awsmpseymour.json") and compare the `pattern` it reports with the `CATALOG_PATTERN` literal on state.rs:3695-3696: they are the same string, and the 47-character cap is that pattern's own `{1,47}`.
4. Cross-check against the crate's regenerated model summary, OPERATIONS.md:36, which prints that pattern for CancelChangeSet's `Catalog` — not `^[a-zA-Z]+$`.
5. Run `grep -rn 'for the reason given on .CancelChangeSetInput' services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/types/` and note the sibling shapes that inherit the false reason.
6. Compare with src/service.rs:134-150, which gives the reason that does hold (a handler-judged member answers the modelled `ValidationException` and its 422, where a pre-dispatch refusal takes the protocol's 400) — the reason the `Catalog` entries should cite.
