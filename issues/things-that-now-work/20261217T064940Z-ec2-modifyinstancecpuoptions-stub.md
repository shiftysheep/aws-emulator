Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-modify-instance-cpu-options-unknown-instance-answered-before-nested-virtualization-value
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-modify-instance-cpu-options-unknown-instance-answered-before-nested-virtualization-value
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|stub:ModifyInstanceCpuOptions
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# Implement ec2 ModifyInstanceCpuOptions: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyInstanceCpuOptions

## Description
`ModifyInstanceCpuOptions` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-ec2-amazonec2/src/ops/modify_instance_cpu_options.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `ModifyInstanceCpuOptions` call, so each one unblocks only when `ModifyInstanceCpuOptions` works: `ec2-modify-instance-cpu-options-unknown-instance-answered-before-nested-virtualization-value#task#2`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-ec2-amazonec2/src/ops/modify_instance_cpu_options.rs`. Replaying the corpus, the emulator refused the `ModifyInstanceCpuOptions` call: status: expected 400, got 501
$.Response.Errors.Error.Code: value_mismatch (expected 'InvalidInstanceID.NotFound', got 'NotImplemented')
$.Response.Errors.Error.Message: value_mismatch (expected "The instance ID 'i-0f3c9a2b7d61e4058' does not exist", got 'operation ModifyInstanceCpuOptions is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the ec2 emulator
Call ModifyInstanceCpuOptions and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
