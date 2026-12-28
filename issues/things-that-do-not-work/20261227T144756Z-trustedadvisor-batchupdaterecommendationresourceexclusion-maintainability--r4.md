Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: 8db76b37e5cbd54f7299cfca28583083a207b7de

# The collection-rendering walk is hand-rolled in this crate although service_common::validation already declares it (and the same two byte caps)

_Filed: 2026-12-27T14:47:56Z_
_Operation: BatchUpdateRecommendationResourceExclusion | Class: maintainability_

> _Note: this issue was identified against the code base at commit `8db76b37e5cbd54f7299cfca28583083a207b7de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service/validation.rs` carries a private `ShapeSerializer` implementation (`Frame`, `Rendering`, `rendered_collections`, and a `write_*` arm for every leaf type — roughly lines 186-860) whose whole job is to re-walk a built input and render each collection member the way a `ValidationException` clause states it: a list as `[<element>, <element>, …]` and a structure element as `<Shape>(<member>=<value>, …)`, keyed by the dotted path the validating walk reports a violation at.

`services/common/src/validation.rs` — a crate this service crate already depends on, and which this very file already calls for the SIBLING half of the job (`with_submitted_values`) — already declares that exact walk and those exact renderings: `submitted_renderings` / `submitted_renderings_over`, `rendered_list`, `rendered_record`, and two ready-made collecting entry points (`refusing_violations_with_rendered_collections_over`, `refusing_violations_with_rendered_collections_and_echoes_up_to`). Both copies even choose the SAME two byte ceilings (16 KiB for one collection rendering, 64 KiB for one request's renderings), which is what makes them one rule written twice rather than two different rules.

The crate's own NOTE justifies keeping the copy on a premise that is no longer true: it says the collection rendering is "this service's own … which no other service has recorded answers for yet", while the shared module's header states the same rule and names itself the staged home for it. Two copies of one rendering rule can drift (one gains a leaf type, a bound, or a declining rule the other does not), and the drift is invisible until a 400 body differs.

The fix is a deletion: route the collection rendering through `service_common::validation` and delete `Frame`/`Rendering`/the local caps. Every response and every existing test must stay byte-identical — the two renderings are already written as the same `format!` strings, and the two divergences the local walk adds (all-or-nothing declining, and declining a `@sensitive` value reached inside a collection) are unreachable in this model: `recommendationResourceExclusions` is the ONLY collection input member the service binds and `updateReason`, the only `@sensitive` input member, is not inside it.

## Evidence

The crate's stated reason for the copy, now false:
- services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/service/validation.rs:108-110 — "What would stay here either way is this service's own: [`SENSITIVE_MEMBERS`], [`REPORTED_ENUM_ORDERS`] and the collection rendering, which no other service has recorded answers for yet."
- services/common/src/validation.rs:41-42 (module header) — "AWS echoes the member's VALUE there too, rendering the list the way a list renders: `[<element>, <element>, …]`."
- services/common/src/validation.rs:2700-2703 — "`pub` for the same reason [`rendered_map`] is: … the HANDLER that applies that cap words its own clause and has to quote the list the same way a clause restored from the walk does".

The same rendering, written twice, as the same format strings:
- hand-rolled list: src/service/validation.rs:739 — `let rendered = format!("[{}]", elements.join(", "));`
- shared list: services/common/src/validation.rs:2706 — `format!("[{}]", elements.join(", "))` (`pub fn rendered_list`, :2705)
- hand-rolled struct: src/service/validation.rs:715 — `self.emit(schema, &format!("{name}({})", fields.join(", ")));`
- shared struct: services/common/src/validation.rs:4108 — `format!("{name}({})", rendered.join(", "))` (`pub fn rendered_record`, :4103)
- shared walk, same keying: services/common/src/validation.rs:3835-3846 — "Every member position of `input` this walk reaches, in walk order, paired with the rendering a clause states the value held there with … A composite renders from its children: a list as `[<element>, …]`, a structure as `<ShapeName>(<member>=<value>, …)` over the members that were present"; hand-rolled keying: src/service/validation.rs:747-748 — `self.collections.insert(constraints::path::join(&self.path), …)`.

The same two bounds, chosen twice:
- src/service/validation.rs:187 — `const MAX_RENDERED_TOTAL: usize = 64 * 1024;`
- src/service/validation.rs:190 — `const MAX_RENDERED_COLLECTION: usize = 16 * 1024;`
- services/common/src/validation.rs:64 — "[`MAX_RESTORED_ECHO`] (16 KiB) — the largest single value restored into a clause by default"
- services/common/src/validation.rs:85 — "[`MAX_RESTORED_TOTAL`] (64 KiB) — the restored bytes ALL clauses of one message may carry together"

The dependency and the half already migrated:
- services/service-com-amazonaws-trustedadvisor-trustedadvisor/Cargo.toml:13 — `service-common = { path = "../common" }`
- src/service/validation.rs:515 — `let mut restored = service_common::validation::with_submitted_values(violations, input, schema);`
- ready-made collecting entry points: services/common/src/validation.rs:476 `pub fn refusing_violations_with_rendered_collections_over<O: Operation>` and :520 `pub fn refusing_violations_with_rendered_collections_and_echoes_up_to<O: Operation>`.

Why a swap changes no response here: src/service/validation.rs:42-47 — "A MAP is not rendered: no input member of this service's model is a map … every input member is a scalar, an enum, or the one list `RecommendationResourceExclusionList`" — and src/service/validation.rs:132 — `const SENSITIVE_MEMBERS: &[&str] = &["updateReason"];`, a member of the two `Update…Lifecycle` inputs, neither of which binds a collection.

Test coverage that must stay green and unchanged: tests/all/validation_message_rendering.rs:612 (the exclusion-list rendering table — "a clause about it states the list the caller sent rather than a count of its elements"), :684 (the 16 KiB rendering ceiling — "a batch whose rendering is larger than this service's stated ceiling keeps the framework's own `<n> items` summary"), :717 (absent `@required` list), :818 (the per-operation exhaustiveness table), tests/all/rejected_value_echo.rs, plus the unit tests in src/service/validation.rs:866, :893, :944, :992.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/service/validation.rs` and read lines 186-860: `MAX_RENDERED_TOTAL`, `MAX_RENDERED_COLLECTION`, `RenderedCollection`, `rendered_collections`, `Frame` and the full `impl ShapeSerializer for Rendering`.
2. Open `services/common/src/validation.rs` and read lines 33-53 (the header's "A clause on the collection itself" rule), 2697-2707 (`rendered_list`), 4091-4109 (`rendered_record`), 3835-3891 (`submitted_renderings` / `submitted_renderings_over`) and 476-542 (the two `refusing_violations_with_rendered_collections_*` entry points).
3. Compare the two renderings: both build a list as `format!("[{}]", elements.join(", "))` and a structure as `format!("{name}({})", … .join(", "))`, and both bound one collection rendering at 16 KiB and one request's renderings at 64 KiB.
4. Confirm the dependency already exists (`Cargo.toml:13`) and that the same file already calls the shared crate for the value-restoring half (`src/service/validation.rs:515`).
5. Note that `src/service/validation.rs:108-110` justifies the local copy on the premise that no shared home for the collection rendering exists, which the quoted shared module contradicts.
