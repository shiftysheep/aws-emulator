Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: e288df990d1574c73200732e154f333d81ffe8a0

# The status-mapping census in scaffolded.rs omits the modelled 409 (ConflictException), so the "nothing may flatten a class into a plain client fault" rule is stated and asserted over five of the six non-404 classes

_Filed: 2026-12-27T01:43:40Z_
_Operation: DeleteConnection | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e288df990d1574c73200732e154f333d81ffe8a0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate funnels EVERY modelled fault of every operation through one status-mapping function (`crate::scaffolded::wire_status`, reached from `impl OperationError for Scaffolded<E>`), and then states the no-flattening guarantee over an enumeration of the classes the model records. Both enumerations are short by one: they omit the CONFLICT class, which this service's model declares as a common error with `@httpError(409)`.

1. `wire_status`'s own doc enumerates the classes whose status is kept verbatim as "a quota refusal, a throttling refusal and a 5xx server fault" — three classes, i.e. 402, 429 and 500 — alongside the 400s. The model records a fourth non-400 client class the sentence names nothing for: `ConflictException`, `@httpError(409)`.

2. The unit test that exists specifically to pin that mapping iterates a literal list it documents as "The statuses this service's model records on its errors": `[400, 402, 403, 429, 500]`, plus 404 separately. 409 is in neither, so the one assertion that `wire_status` does not flatten a non-404 class is unasserted for the conflict class — and 409 is exactly the class whose retry semantics ("The request was denied due to a conflict") differ most sharply from the 400 that `wire_status` DOES rewrite 404 into.

No response changes today: `wire_status(409)` returns 409 because the function rewrites only `ABSENT_RESOURCE_MODELED_STATUS`, and no handler of this crate declares `ConflictException` in its `extra_errors` (grep finds the name only in the raw model), so the class is unreachable right now. The defect is that the crate's own census of the statuses its model records now disagrees with the model, so a future change to `wire_status` — or an operation that starts declaring `ConflictException`, which the service binds to every operation — can be reasoned about and reviewed against a five-class list while the model records six, and the test that was written to catch exactly that flattening passes vacuously for the missing one. Note the same test already covers 403 and 429 although `AccessDeniedException` and `ThrottlingException` are equally unreachable in this crate, so reachability is not the criterion the list is built on.

## Evidence

The census baked into code — `services/service-com-amazonaws-interconnect-interconnect/src/scaffolded.rs:350-358`:
```rust
    /// The status every modelled fault of this service is served at, from the status
    /// the model records for it: the shape that names an absent resource is answered
    /// with this service's own client-fault status, and every other class keeps the
    /// status the model gives it.
    #[test]
    fn an_absent_resource_is_served_at_the_client_fault_status() {
        // The statuses this service's model records on its errors
        // (`smithy_query(query="digest")` -> the service's common errors).
        for modeled in [400, 402, 403, 429, 500] {
```

The same undercount in the function's own doc — `src/scaffolded.rs:203-205`:
```rust
/// Every other status the model records is kept as it is: a quota refusal, a
/// throttling refusal and a 5xx server fault each carry retry semantics of their own
/// that nothing here may flatten into a plain client fault.
```

What the model records, which the two sentences above are stated over — `smithy_query(query="shape", shape="ConflictException")`:
```json
"ConflictException": {"shape_id": "com.amazonaws.interconnect#ConflictException", "type": "structure", "errorKind": "client", "httpError": 409, "members": {"message": {"target": "String"}}, "doc": "<p>The request was denied due to a conflict.</p>"}
```
...and `smithy_query(query="digest")` lists it among the errors that apply to EVERY operation:
```json
"common_errors": ["AccessDeniedException", "ConflictException", "InterconnectClientException", "InterconnectServerException", "InterconnectValidationException", "ResourceNotFoundException", "ServiceQuotaExceededException", "ThrottlingException"]
```
The full set of statuses the model records is therefore 400 (`InterconnectClientException`, `InterconnectValidationException`), 402 (`ServiceQuotaExceededException`), 403 (`AccessDeniedException`), 404 (`ResourceNotFoundException`), 409 (`ConflictException`), 429 (`ThrottlingException`) and 500 (`InterconnectServerException`) — seven values, of which the test's list carries five and the 404 assertion a sixth.

The function the census governs, which every operation of this crate reaches — `src/scaffolded.rs:210-216` and `:325-331`:
```rust
pub fn wire_status(modeled: u16) -> u16 {
    if modeled == ABSENT_RESOURCE_MODELED_STATUS {
        CLIENT_FAULT_STATUS
    } else {
        modeled
    }
}
```
```rust
    fn http_status(&self) -> u16 {
        match self {
            Self::NotImplemented(_) => 501,
            Self::Modeled(e) => wire_status(e.http_status()),
            Self::ValidationException(_) => CLIENT_FAULT_STATUS,
        }
    }
```
The operation named here is one whose handler returns a modelled fault through that channel — `src/ops/delete_connection.rs:159-170` builds `DeleteConnectionErrorModeled::ResourceNotFoundException(...)`, whose 404 is the one status `wire_status` rewrites, so this operation's refusal is served by the very function the stale census governs.

That 403 and 429 are in the list although no handler can produce them — `rg 'ConflictException|AccessDeniedException|ThrottlingException' services/service-com-amazonaws-interconnect-interconnect` matches only `smithy-model/com-amazonaws-interconnect-interconnect.json`, no `src/` file.

Test coverage that must stay unchanged: `src/scaffolded.rs::tests::an_absent_resource_is_served_at_the_client_fault_status`, plus the end-to-end status suites `tests/all/client_fault_status_and_validation_wording.rs` and `tests/all/client_refusals_carry_the_envelope.rs`.

## Steps to Reproduce

1. Run `smithy_query(query="digest")` for this service and read `common_errors`: it names `ConflictException` among the errors bound to every operation.
2. Run `smithy_query(query="shape", shape="ConflictException")`: `errorKind: client`, `httpError: 409`.
3. Open `services/service-com-amazonaws-interconnect-interconnect/src/scaffolded.rs` at lines 350-358 and read the test's own comment — "The statuses this service's model records on its errors" — over the literal `[400, 402, 403, 429, 500]`. 409 is absent, and the only other status the test names is the 404 it asserts is rewritten.
4. Open the same file at lines 203-205 and read `wire_status`'s doc: the classes it promises to keep verbatim are enumerated as "a quota refusal, a throttling refusal and a 5xx server fault" — no conflict class.
5. Confirm the list is not built on reachability: `rg 'ConflictException|AccessDeniedException|ThrottlingException' services/service-com-amazonaws-interconnect-interconnect` matches only the raw model, yet 403 and 429 are both in the test's list.
6. Run `cargo test -p service-com-amazonaws-interconnect-interconnect`: the mapping test passes, because the guarantee does hold for 409 today — only the census that states and asserts it is short.
