Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: devicefarm.list-devices-in-operator-on-single-value-attribute-rejected devicefarm.list-devices-model-contains-filter-matches-substring devicefarm.list-devices-os-version-operators-compare-versions-numerically
Issue-Shape-Id: com.amazonaws.devicefarm#DeviceFarm_20150623
Issue-Key: device-farm|ListDevices|NotImplemented
Issue-Finder-Service: com.amazonaws.devicefarm#DeviceFarm_20150623
Issue-Trace-Services: com.amazonaws.devicefarm#DeviceFarm_20150623
Issue-Commit: af3730b7865cf87c64d904a300cd28f769a04101

# Implement devicefarm ListDevices: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `af3730b7865cf87c64d904a300cd28f769a04101`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDevices

## Description
`ListDevices` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-devicefarm-devicefarm-20150623/src/ops/list_devices.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

3 recorded unit(s) fail on their `ListDevices` call, so each one unblocks only when `ListDevices` works: `devicefarm.list-devices-in-operator-on-single-value-attribute-rejected`, `devicefarm.list-devices-model-contains-filter-matches-substring`, `devicefarm.list-devices-os-version-operators-compare-versions-numerically`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-devicefarm-devicefarm-20150623/src/ops/list_devices.rs`. Replaying the corpus, the emulator refused the `ListDevices` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListDevices operation: operation ListDevices is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the devicefarm emulator
Call ListDevices and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
