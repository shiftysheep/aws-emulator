Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: context.agent-context-lifecycle-over-glue-database context.agentic-retrieve-rejects-one-iteration context.agentic-retrieve-stream-ends-with-result context.cancel-completed-task-rejected context.cancel-task-before-it-runs-ends-cancelled context.change-set-operations-page-back-what-was-written context.connection-delete-refused-while-agent-context-maps-it context.connection-update-moves-scope-and-renames context.create-connection-client-token-reuse-with-other-name-refused context.execute-sql-returns-typed-rows-from-own-glue-table context.glue-catalog-connection-create-read-list-delete context.held-change-set-drops-operation-on-update context.published-change-set-refuses-update context.resource-policy-put-get-delete-round-trip context.resource-policy-stale-revision-rejected context.traverse-glue-table-returns-its-ingested-columns context.update-agent-context-renames-and-redescribes context.verified-queries-task-completes-with-published-change-set
Issue-Shape-Id: com.amazonaws.context#Context
Issue-Key: glue|GetCatalogDiscovery|NotImplemented
Issue-Finder-Service: com.amazonaws.context#Context
Issue-Trace-Services: com.amazonaws.context#Context
Issue-Commit: 6d9cd491ef696bd80b894065bb74e33231c3130d

# Implement glue GetCatalogDiscovery: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `6d9cd491ef696bd80b894065bb74e33231c3130d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCatalogDiscovery

## Description
`GetCatalogDiscovery` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-glue-awsglue/src/ops/get_catalog_discovery.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

18 recorded unit(s) fail on their `GetCatalogDiscovery` call, so each one unblocks only when `GetCatalogDiscovery` works: `context.agent-context-lifecycle-over-glue-database`, `context.agentic-retrieve-rejects-one-iteration`, `context.agentic-retrieve-stream-ends-with-result`, `context.cancel-completed-task-rejected`, `context.cancel-task-before-it-runs-ends-cancelled`, `context.change-set-operations-page-back-what-was-written`, `context.connection-delete-refused-while-agent-context-maps-it`, `context.connection-update-moves-scope-and-renames`, `context.create-connection-client-token-reuse-with-other-name-refused`, `context.execute-sql-returns-typed-rows-from-own-glue-table`, `context.glue-catalog-connection-create-read-list-delete`, `context.held-change-set-drops-operation-on-update`, `context.published-change-set-refuses-update`, `context.resource-policy-put-get-delete-round-trip`, `context.resource-policy-stale-revision-rejected`, `context.traverse-glue-table-returns-its-ingested-columns`, `context.update-agent-context-renames-and-redescribes`, `context.verified-queries-task-completes-with-published-change-set`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-glue-awsglue/src/ops/get_catalog_discovery.rs`. Replaying the corpus, the emulator refused the `GetCatalogDiscovery` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the GetCatalogDiscovery operation: operation GetCatalogDiscovery is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the glue emulator
Call GetCatalogDiscovery and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
