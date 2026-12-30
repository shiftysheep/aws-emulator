Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iotwireless.event-configuration-listing-holds-gateway-with-topic-set-until-deleted
Issue-Shape-Id: com.amazonaws.iotwireless#iotwireless
Issue-Key: iot-wireless|ListEventConfigurations|NotImplemented
Issue-Finder-Service: com.amazonaws.iotwireless#iotwireless
Issue-Trace-Services: com.amazonaws.iotwireless#iotwireless
Issue-Commit: 03b89051b473acdb63989835c81631ee2340cf30

# Implement iotwireless ListEventConfigurations: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `03b89051b473acdb63989835c81631ee2340cf30`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListEventConfigurations

## Description
`ListEventConfigurations` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-iotwireless-iotwireless/src/ops/list_event_configurations.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `ListEventConfigurations` call, so each one unblocks only when `ListEventConfigurations` works: `iotwireless.event-configuration-listing-holds-gateway-with-topic-set-until-deleted`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-iotwireless-iotwireless/src/ops/list_event_configurations.rs`. Replaying the corpus, the emulator refused the `ListEventConfigurations` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListEventConfigurations operation: operation ListEventConfigurations is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the iotwireless emulator
Call ListEventConfigurations and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
