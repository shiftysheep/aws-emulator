Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot.list-provisioning-templates-item-agrees-with-describe iot.list-provisioning-templates-pages-and-reflects-enabled-state iot.list-provisioning-templates-single-item-pages-match-unpaged-listing iot.list-provisioning-templates-unissued-next-token-rejected
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot|ListProvisioningTemplates|NotImplemented
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: 8d6f761c2c5f4ef419d0f48181a9990a8c596336

# Implement iot ListProvisioningTemplates: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `8d6f761c2c5f4ef419d0f48181a9990a8c596336`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListProvisioningTemplates

## Description
`ListProvisioningTemplates` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-iot-awsiotservice/src/ops/list_provisioning_templates.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

4 recorded unit(s) fail on their `ListProvisioningTemplates` call, so each one unblocks only when `ListProvisioningTemplates` works: `iot.list-provisioning-templates-item-agrees-with-describe`, `iot.list-provisioning-templates-pages-and-reflects-enabled-state`, `iot.list-provisioning-templates-single-item-pages-match-unpaged-listing`, `iot.list-provisioning-templates-unissued-next-token-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-iot-awsiotservice/src/ops/list_provisioning_templates.rs`. Replaying the corpus, the emulator refused the `ListProvisioningTemplates` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListProvisioningTemplates operation: operation ListProvisioningTemplates is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the iot emulator
Call ListProvisioningTemplates and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
