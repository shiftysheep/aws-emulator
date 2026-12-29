Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.partnercentralbenefits#PartnerCentralBenefitsService
Issue-Commit: 452ed5b8bc069b30e988d9ba21cb36f626aa12d2

# The canonical-rendering sort comment states a rule the code does not follow, on a justification that is false for caller-chosen document keys

_Filed: 2026-12-29T06:18:13Z_
_Operation: CreateBenefitApplication | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `452ed5b8bc069b30e988d9ba21cb36f626aa12d2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`render_document` is the single rendering the whole `ClientToken` identity of this service rests on: `document_canonical` -> `request_fingerprint` is what tells a retry of a write from a different request carrying the same token (every one of the five token-carrying write handlers reaches it). Its object branch carries a comment that states HOW the members are ordered and WHY that ordering is stable, and both halves of that statement are wrong about the code under it.

The comment says the members are "Sorted by member name". The code does not sort by member name: it builds the rendered `"name":` text for each member FIRST and sorts by that text (`entries.sort_by(|(left, _), (right, _)| left.cmp(right))` over `format!("{}:", serde_json::Value::String(name))`).

The comment then claims the two orderings coincide, "since no escaped member name is a prefix of another". That premise is false for this service: the member names rendered here include the keys of a caller-supplied `BenefitApplicationDetails` document (an unconstrained `Document`, whose keys an amendment's `FieldPath` segments also create through `set_document_member`) and caller-supplied tag keys, so two keys where one is a prefix of the other are perfectly admissible. And where the premise fails the two orderings genuinely differ: for the member names `a` and `a b`, sorting by member name gives `a` < `a b`, while sorting the rendered texts gives `"a b":` < `"a":`, because the space (0x20) that follows `a` inside the quotes sorts below the closing quote (0x22) that ends `"a"`.

The rendering the code actually produces is still canonical (the sort key is injective on distinct names, so one document renders as one text), so no response changes today. The defect is that the comment is load-bearing — it is the stated reason the rendering is stable — and it licenses an edit that would silently change every fingerprint this service has ever computed: a maintainer who believes the two sort keys are interchangeable may replace `entries.sort_by(...)` over the rendered text with a sort over `name`, which changes the canonical text (and therefore the digest) of any document holding prefix-related keys, turning a true `ClientToken` retry into the `ConflictException` of `IDEMPOTENT_PARAMETER_MISMATCH`.

## Evidence

The comment and the code it heads, `services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/state.rs:2503-2517`:
```rust
            Document::Object(members) => {
                // Sorted by member name — which orders the members exactly as sorting the
                // rendered `"name":value` texts does, since no escaped member name is a
                // prefix of another — so the rendering of one object is stable between
                // reads however the map holds it.
                let mut entries: Vec<(String, &Document)> = members
                    .iter()
                    .map(|(name, member)| {
                        (
                            format!("{}:", ::serde_json::Value::String(name.clone())),
                            member,
                        )
                    })
                    .collect();
                entries.sort_by(|(left, _), (right, _)| left.cmp(right));
```
The sort key is the rendered `"name":` text, not the member name the comment names.

Why the "no escaped member name is a prefix of another" premise does not hold — the names rendered here are caller-chosen. `src/state.rs:580-586`: "The member is modelled as an unconstrained `Document`, so its nesting is entirely caller-controlled"; and the amendment creates document members from caller-supplied path segments, `src/ops/amend_benefit_application.rs:555-566`:
```rust
fn set_document_member(document: &mut Document, path: &[&str], value: &str) -> Result<(), usize> {
...
    let child = members
        .entry((*head).to_string())
        .or_insert_with(|| Document::Object(HashMap::new()));
```
with `src/ops/amend_benefit_application.rs:312-313` stating "a key of the details document is a name the CALLER chose and is addressed verbatim, brackets included".

Why the rendering matters, `src/state.rs:2408-2417`:
```
/// `value` as the CANONICAL text one value renders as and no other does — the text a
/// request's identity is taken over ([`request_fingerprint`]).
...
fn document_canonical(value: &Document) -> String {
    render_document(value, canonical_number)
}
```
and the caller that makes it the identity of a create request, `src/ops/create_benefit_application.rs:313` (`let fingerprint = crate::state::request_fingerprint(vec![...])`) feeding `src/ops/create_benefit_application.rs:381` (`store.replayed_create(&input.client_token, &fingerprint)`), whose mismatch answer is `crate::state::idempotency_conflict()` / `IDEMPOTENT_PARAMETER_MISMATCH` (`src/state.rs:2715-2719`).

Test coverage of the fingerprint rule the comment underwrites: `tests/all/client_token_idempotency.rs`, `tests/all/client_token_request_identity.rs`, `tests/all/idempotent_parameter_mismatch.rs` and `tests/all/cancel_client_token_idempotency.rs` — none of them exercises two details-document keys where one is a prefix of the other, which is exactly the case the comment's premise excludes.

## Steps to Reproduce

1. Read `src/state.rs:2504-2507`: the comment states the object's members are "Sorted by member name" and that this "orders the members exactly as sorting the rendered `\"name\":value` texts does, since no escaped member name is a prefix of another".
2. Read `src/state.rs:2508-2517` directly under it: the code maps each member to `format!("{}:", serde_json::Value::String(name))` and sorts by THAT string, not by `name`.
3. Take the two member names `a` and `a b`, both admissible as keys of the caller-supplied `BenefitApplicationDetails` document (`src/state.rs:580-586`; `src/ops/amend_benefit_application.rs:312-313`, `:555-566`). Sorting by member name yields `a`, `a b`; sorting the rendered texts yields `"a b":` before `"a":`, because 0x20 (space) < 0x22 (quote). The two orderings differ, so the comment's premise and its equivalence claim are both false.
4. Confirm the premise is unavoidable for this service: a repo search for a constraint forbidding one details key from being a prefix of another finds none — the guards on the member are only depth, member count and text length (`src/state.rs:2764-2777`).
5. Observe the consequence the comment invites: swap `entries.sort_by(...)` for a sort over the member name (the order the comment says is in force) and the canonical text — hence every `request_fingerprint` digest — changes for any document holding prefix-related keys, so a genuine retry is answered `ConflictException` / `IDEMPOTENT_PARAMETER_MISMATCH` instead of replaying the first call.
