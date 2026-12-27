Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: c8db51a0ec02484261a959454da29b37e28e0a56

# Two namespace handlers justify the 403 with "this operation models no ResourceNotFoundException", which this crate's own extra_errors note and the service's common_errors contradict

_Filed: 2026-12-26T23:07:37Z_
_Operation: ListDataLakeNamespaces | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c8db51a0ec02484261a959454da29b37e28e0a56`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListDataLakeNamespaces` and `CreateDataLakeNamespace` each answer an unknown `instanceId` with `AccessDeniedException`, and each rests that choice on a stated FACT about the model: "which is why this operation models `AccessDeniedException` and no `ResourceNotFoundException`". That fact is false, and this crate already says so in another file.

`src/ops/delete_data_integration_flow.rs` is the one place in the crate that reasons about this service's SERVICE-level error list, and it states the rule correctly: this service models `ValidationException` "for every operation of it (`smithy_query(query=\"service_info\")`: `common_errors`), while this operation's own `errors` list omits the shape". The service's `common_errors` are all seven shapes — `AccessDeniedException`, `ConflictException`, `InternalServerException`, `ResourceNotFoundException`, `ServiceQuotaExceededException`, `ThrottlingException`, `ValidationException` — so by exactly the reasoning that file applies to `ValidationException`, `ResourceNotFoundException` IS modelled for `ListDataLakeNamespaces` and for `CreateDataLakeNamespace`. The model confirms it: `smithy_query(query="operation", operation="ListDataLakeNamespaces")` lists `ResourceNotFoundException (HTTP 404)` among that operation's errors.

The divergence is not cosmetic: because `#[smithy_macros::operation_error(...)]` reads only an operation's OWN `errors` list, the generated `ListDataLakeNamespacesErrorModeled` / `CreateDataLakeNamespaceErrorModeled` enums have no `ResourceNotFoundException` variant at all, so neither operation can ever answer the 404 the service models for it. The crate's one widening mechanism for exactly this situation (`extra_errors`) is applied to a single operation out of thirty, and the two comments above are what keeps the omission looking deliberate. A later reader who goes to either handler to learn which errors its operation may answer is told the opposite of what the model and of what `delete_data_integration_flow.rs` say.

The ANSWER (403 for an unknown instance) is correct and is pinned by tests; what is wrong is the premise the two comments state, and the resulting unwidened error enums.

## Evidence

The false premise, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/list_data_lake_namespaces.rs:170-173:
```
        // Same gateway rule as every instance-scoped call, asked through the module that
        // states it: an `instanceId` naming no instance of this account is refused by the
        // authorization step, before this instance's data lake is read at all — which is why
        // this operation models `AccessDeniedException` and no `ResourceNotFoundException`.
```

The same sentence on the sibling write, src/ops/create_data_lake_namespace.rs:173-177:
```
        // The gateway authorizes an instance-scoped call against the instance BEFORE it
        // looks the addressed resource up, asked through the module that states the rule:
        // an `instanceId` naming no instance of this account is an authorization failure
        // rather than a not-found - which is why this operation models
        // `AccessDeniedException` and no `ResourceNotFoundException`.
```

The crate's own, correct, statement of how this service's error list works, src/ops/delete_data_integration_flow.rs:89-96:
```
// `ValidationException` is widened in through `extra_errors`: this SERVICE models it for
// every operation of it (`smithy_query(query="service_info")`: `common_errors`), while this
// operation's own `errors` list omits the shape — so a refused input is answered with the
// service's own 400 rather than as some other status.
#[smithy_macros::operation_error(
    "com.amazonaws.supplychain#DeleteDataIntegrationFlow",
    extra_errors = ["ValidationException"]
)]
```

The model, `smithy_query(query="service_info")`:
```
"common_errors": ["AccessDeniedException", "ConflictException", "InternalServerException", "ResourceNotFoundException", "ServiceQuotaExceededException", "ThrottlingException", "ValidationException"]
```
and `smithy_query(query="operation", operation="ListDataLakeNamespaces")`, whose merged `errors` include:
```
{"shape": "ResourceNotFoundException", "errorKind": "client", "httpError": 404}
```
(the same merge for `CreateDataLakeNamespace`).

The generated enum that the premise leaves unwidened, src/ops/list_data_lake_namespaces.rs (the `#[smithy_macros::operation_error("com.amazonaws.supplychain#ListDataLakeNamespaces")]` enum) carries only `AccessDeniedException`, `InternalServerException`, `ThrottlingException`, `ValidationException` — no `extra_errors` clause, unlike delete_data_integration_flow.rs:93-96.

Test coverage: the 403-for-an-unknown-instance answer of both operations is pinned by `tests/all/listing_refusal_order.rs` and `tests/all/data_lake_namespaces.rs`, which assert the `AccessDeniedException` body — so correcting the premise (and widening the enums the way `DeleteDataIntegrationFlow` already does) changes no response those tests read.

## Steps to Reproduce

1. Open services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/list_data_lake_namespaces.rs and read the comment at lines 170-173: it asserts that this operation "models `AccessDeniedException` and no `ResourceNotFoundException`".
2. Read the same assertion on the sibling write at src/ops/create_data_lake_namespace.rs:173-177.
3. Read src/ops/delete_data_integration_flow.rs:89-96, where the crate states that this SERVICE models an error "for every operation of it" through `common_errors`, even when the operation's own `errors` list omits the shape, and widens the enum with `extra_errors`.
4. Run smithy_query(query="service_info") on this service's model: `common_errors` contains `ResourceNotFoundException`.
5. Run smithy_query(query="operation", operation="ListDataLakeNamespaces,CreateDataLakeNamespace"): both operations' merged `errors` list `ResourceNotFoundException (HTTP 404)`.
6. Compare the two generated `#[smithy_macros::operation_error(...)]` enums with delete_data_integration_flow.rs:93-96: neither carries an `extra_errors` clause, so neither operation can construct the 404 the service models for it.
