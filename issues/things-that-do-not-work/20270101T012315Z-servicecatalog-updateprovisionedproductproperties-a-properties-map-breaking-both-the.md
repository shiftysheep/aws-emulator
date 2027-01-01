Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: servicecatalog.update-provisioned-product-properties-over-100-entries-rejected
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog.update-provisioned-product-properties-over-100-entries-rejected|run#18|AssertionError|assert (code, message) == (
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: ab8ebbaf7e5899c0bdb0ec43ff13181d54f90a37

# servicecatalog UpdateProvisionedProductProperties: a properties map breaking BOTH the map @length and the key rule is refused with only one of the two clauses

> _Note: this issue was identified against the code base at commit `ab8ebbaf7e5899c0bdb0ec43ff13181d54f90a37`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProvisionedProductProperties

## Description
Cause 1 of 1: UpdateProvisionedProductProperties aggregates only one constraint violation of `ProvisionedProductProperties` when a request breaks two of them, so the refusal of an over-long map of non-enum keys carries the length clause alone and drops the map-key clause.

AWS: Smithy (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/...): `UpdateProvisionedProductProperties.ProvisionedProductProperties` targets map `ProvisionedProductProperties` with `@length` min 1 / max 100; its KEY targets enum `PropertyKey` with `@length` 1..128 and values [OWNER, LAUNCH_ROLE]. AWS's front-door validation reports EVERY violated constraint of a request in ONE `ValidationException` (HTTP 400) whose message opens with the count. For a map of 101 entries whose keys are outside `PropertyKey`, both rules fail and AWS answers a single refusal listing both clauses, joined by `'; '`:
  code `ValidationException`
  message `2 validation errors detected: Value '<map>' at 'provisionedProductProperties' failed to satisfy constraint: Member must have length less than or equal to 100; Value '<map>' at 'provisionedProductProperties' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy enum value set: [LAUNCH_ROLE, OWNER]]`
Fixed text of that message: the leading `<N> validation errors detected: `, each clause's `Value '` / `' at '` / `' failed to satisfy constraint: `, the requirement sentences `Member must have length less than or equal to 100`, `Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy enum value set: [LAUNCH_ROLE, OWNER]]`, and the `; ` that joins clauses. Variable parts: the count `N` (how many constraints the request actually broke), the member path `provisionedProductProperties` (the member the value arrived on) and `<map>` (the submitted map rendered in key order, `{K=V, K=V, ...}`) — never a literal from one run. The bounds 100/128/1 and the value set come from the model, not from a recording.

Emulator: replaying the 101-entry request the emulator answers `ValidationException` with a message that ENDS at `...=v, P100=v}' at 'provisionedProductProperties' failed to satisfy constraint: Member must have length less than or equal to 100` — the map-key clause is absent and the count is the single-error envelope, not `2 validation errors detected`. Adjacent cases in the same check pass, which localises the defect to aggregation, not to either clause's wording: the 0-entry map is refused correctly with the min-length clause, and the 100-entry map of non-enum keys is refused correctly with `1 validation error detected: ... Map keys must satisfy constraint: [...]`.

Why: the map `@length` is enforced by the centralized validating walk ahead of the handler, which short-circuits; the key rule is a separate, standalone envelope produced inside the handler, which is never reached once the walk has refused. A client that parses the refusal to learn what to correct is told only that the map is too big; after trimming to 100 entries it is refused a SECOND time for keys it was never told about, and a client asserting on the error count or on the presence of the key clause sees a different refusal than AWS's for the same request.

Fix: belongs in this operation's input validation — the interaction between the pre-handler constraint walk for `ProvisionedProductProperties` and the service's own key clause, so both violated clauses of one member are collected into one envelope with the correct leading count and `; ` joining, in the order AWS lists them (the map's own length rule first, the key rule second). Note the open issue `20261229T171832Z-servicecatalog-updateprovisionedproductproperties-stub.md` claims this operation is an unimplemented 501 scaffold; it does NOT cover this finding — the handler is implemented in the current checkout and answers a real validation refusal.

Traces: servicecatalog.update-provisioned-product-properties-over-100-entries-rejected (assertion: "101 entries answered 'ValidationException' ... expected the length and key rules"). Code citations: handler services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/src/ops/update_provisioned_product_properties.rs lines 152-175 (the key/value refusals run only after the walk has passed); clause builder services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/src/service/property_map.rs lines 80-123 (always a standalone one-error envelope).

## Evidence
Check servicecatalog.update-provisioned-product-properties-over-100-entries-rejected, verdict mismatch.

Expected (AWS), for ProvisionedProductProperties = {P000..P100: "v"} (101 entries, no key in [OWNER, LAUNCH_ROLE]):
  HTTP 400, Code=ValidationException
  Message="2 validation errors detected: Value '<map>' at 'provisionedProductProperties' failed to satisfy constraint: Member must have length less than or equal to 100; Value '<map>' at 'provisionedProductProperties' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy enum value set: [LAUNCH_ROLE, OWNER]]"

Actual (emulator):
  Code=ValidationException
  Message="...1 validation error detected: Value '{...P099=v, P100=v}' at 'provisionedProductProperties' failed to satisfy constraint: Member must have length less than or equal to 100"  (no second clause; AssertionError: "101 entries answered 'ValidationException' \"65=v, P066=v, ... P100=v}' at 'provisionedProductProperties' failed to satisfy constraint: Member must have length less than or equal to 100\", expected the length and key rules")

Controls in the same check that PASS, isolating the cause to aggregation:
  - {} -> "1 validation error detected: Value '{}' at 'provisionedProductProperties' failed to satisfy constraint: Member must have length greater than or equal to 1"  (matches AWS)
  - 100 non-enum keys -> "1 validation error detected: Value '<map>' at 'provisionedProductProperties' failed to satisfy constraint: Map keys must satisfy constraint: [...]"  (matches AWS)

Model basis: ProvisionedProductProperties map @length 1..100; key PropertyKey enum @length 1..128, values [OWNER, LAUNCH_ROLE].

## Steps to Reproduce
1. Boot the emulator and create a provisioned product in servicecatalog (ProvisionProduct) so a valid ProvisionedProductId exists.
2. Call UpdateProvisionedProductProperties with that ProvisionedProductId, a fresh IdempotencyToken, and ProvisionedProductProperties = {f"P{i:03d}": "v" for i in range(101)} (101 entries, none of which is OWNER or LAUNCH_ROLE).
3. Observe the refusal: ValidationException whose message carries ONLY the `Member must have length less than or equal to 100` clause under a single-error envelope.
4. Expected: one ValidationException whose message opens with `2 validation errors detected: ` and carries the length clause and the `Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy enum value set: [LAUNCH_ROLE, OWNER]]` clause, joined by `; `.
5. Re-replay servicecatalog.update-provisioned-product-properties-over-100-entries-rejected to confirm.
