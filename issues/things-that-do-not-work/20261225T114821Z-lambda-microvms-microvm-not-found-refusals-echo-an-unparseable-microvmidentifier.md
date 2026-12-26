Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-microvms-microvm-identifier-length-bound
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-microvms-microvm-identifier-length-bound lambda-microvms-suspend-identifier-length-edge lambdamicrovms-resume-microvm-identifier-length-edge lambdamicrovms-terminate-microvm-identifier-length-edge
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms|GetMicrovm|4xx->4xx|$.message
Issue-Key: lambda-microvms|SuspendMicrovm|4xx->4xx|$.message
Issue-Key: lambda-microvms|ResumeMicrovm|4xx->4xx|$.message
Issue-Key: lambda-microvms|TerminateMicrovm|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: 0c7885523fa126d97358f2abcb2cad7d75707c17

# MicroVM not-found refusals echo an unparseable microvmIdentifier instead of AWS's fixed <invalid-microvm-id> token

> _Note: this issue was identified against the code base at commit `0c7885523fa126d97358f2abcb2cad7d75707c17`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMicrovm

## Description
All four operations addressed by a `microvmIdentifier` path label (GetMicrovm, SuspendMicrovm, ResumeMicrovm, TerminateMicrovm) build their 404 ResourceNotFoundException message through ONE shared helper that treats the sentence as a template with the identifier as its variable part, unconditionally: `crate::state::microvm_not_found_message` (services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/state.rs:1099-1101) is `format!("MicroVM not found: {identifier}")` and is fed `input.microvm_identifier` verbatim. The recordings show AWS does that only for an identifier it can PARSE as a MicroVM identifier: for a label that satisfies the modelled constraints but is not a well-formed MicroVM identifier, AWS's sentence ends in the fixed literal token `<invalid-microvm-id>` and names no caller value at all. So on exactly those labels every one of the four operations answers the right status and error class with the wrong sentence. Four causes, one shared root cause: the not-found sentence has a second, CONSTANT form for an unparseable identifier, and the emulator has only the template form.

Cause 1 of 4: GetMicrovm — the 404 for an unparseable, modelled-length-satisfying `microvmIdentifier` interpolates the label instead of the `<invalid-microvm-id>` token.
  AWS: Smithy GetMicrovm (GET /2025-09-09/microvms/{microvmIdentifier}) models `microvmIdentifier` -> MicrovmIdentifier, @httpLabel @required, @length {min:1, max:256}; the operation binds ResourceNotFoundException (@error client, @httpError 404) and ValidationException (@error client, @httpError 400). A label at or under the 256-character maximum therefore passes validation and reaches the lookup; a label past it is the 400 (that refusal is a separate, already-resolved concern). Recorded for a label that is within the maximum but is not a well-formed MicroVM identifier: HTTP 404 with `$.message` = `MicroVM not found: <invalid-microvm-id>`. Message template (recorded behavior only — the model documents ResourceNotFoundException merely as "The specified resource does not exist."): the fixed text is `MicroVM not found: `, and for an identifier the service cannot parse the remainder is the FIXED literal token `<invalid-microvm-id>`, angle brackets included — it is not a redaction and not a variable, which is why all four recordings carry byte-identical text although each step sent a different label. The variable form (`MicroVM not found: ` + the identifier exactly as the request spelled it) is what AWS answers for a WELL-FORMED but absent identifier, and the emulator already gets those steps right — they replay as passes.
  Emulator: HTTP 404, ResourceNotFoundException, `$.message` = `MicroVM not found: ` + the raw 256-character label from the request path (this run's filler: the probe's `sim2real-probe-mvm-` name padded with `x` and closed by a 64-hex digest — that string is this run's value for the label, not part of any template).
  Why: a client that matches on, logs or surfaces the service's refusal text sees a sentence AWS never sends for this condition, and loses the one signal AWS gives here — that the address it sent was not even a parseable MicroVM identifier, as opposed to an identifier naming a MicroVM that is gone. The refusal vocabulary also becomes self-inconsistent: the emulator answers the same sentence for a parseable-but-absent id and for an unparseable one, so the two conditions are indistinguishable. It additionally reflects up to 256 bytes of unvalidated caller input back into the response body where AWS reflects none.
  Fix: the shared not-found message builder in the microvm state module — `crate::state::microvm_not_found_message` (src/state.rs:1099-1101) and its four call sites. The builder must decide between the two recorded forms: emit `MicroVM not found: <invalid-microvm-id>` when the addressed identifier is not a well-formed MicroVM identifier, and keep interpolating the identifier exactly as sent only where the recordings show it echoed. The decision belongs in that one helper so the four handlers cannot drift apart.
  Traces: lambda-microvms-microvm-identifier-length-bound#task#2 (expected 404, got 404; only $.message diverges).

Cause 2 of 4: SuspendMicrovm — same wrong sentence on the suspend path.
  AWS: Smithy SuspendMicrovm (POST /2025-09-09/microvms/{microvmIdentifier}/suspend) models the identical `microvmIdentifier` -> MicrovmIdentifier @httpLabel @required @length {min:1, max:256} and binds ResourceNotFoundException @httpError 404 and ValidationException @httpError 400. Recorded for an in-length but unparseable label: HTTP 404 with `$.message` = `MicroVM not found: <invalid-microvm-id>`, the same constant form as Cause 1 (recorded behavior only).
  Emulator: HTTP 404 with `$.message` = `MicroVM not found: ` + the raw label (this run's filler is a `microvm-` prefix followed by a long run of `0`), i.e. the template form again, through the same helper.
  Why/Fix: as Cause 1 — one shared builder, so this path is fixed by the same change and must be re-replayed to prove it.
  Traces: lambda-microvms-suspend-identifier-length-edge#task#2 (expected 404, got 404; only $.message diverges).

Cause 3 of 4: ResumeMicrovm — same wrong sentence on the resume path.
  AWS: Smithy ResumeMicrovm (POST /2025-09-09/microvms/{microvmIdentifier}/resume), identical `microvmIdentifier` label and the same bound errors. Recorded: HTTP 404, `$.message` = `MicroVM not found: <invalid-microvm-id>` (recorded behavior only).
  Emulator: HTTP 404, `$.message` = `MicroVM not found: ` + the raw label (this run's filler: the probe's `sim2real-probe-mvm-` name plus a hex handle padded with `x`).
  Why/Fix: as Cause 1.
  Traces: lambdamicrovms-resume-microvm-identifier-length-edge#task#2 (expected 404, got 404; only $.message diverges).

Cause 4 of 4: TerminateMicrovm — same wrong sentence on the terminate path.
  AWS: Smithy TerminateMicrovm (DELETE /2025-09-09/microvms/{microvmIdentifier}), identical `microvmIdentifier` label and the same bound errors. Recorded: HTTP 404, `$.message` = `MicroVM not found: <invalid-microvm-id>` (recorded behavior only).
  Emulator: HTTP 404, `$.message` = `MicroVM not found: ` + the raw label (this run's filler as in Cause 3).
  Why/Fix: as Cause 1.
  Traces: lambdamicrovms-terminate-microvm-identifier-length-edge#task#2 (expected 404, got 404; only $.message diverges).

Relation to already-filed issues: 20261217T023028Z-lambda-microvms-microvm-and-build-operations-truncate-the-rejected-identifier.md (FIXED/resolved) covered task#1 of these very fixtures — the 400 ValidationException whose echoed value was truncated with a `... [N bytes]` marker. That is the OVER-length label and a different response entirely; those steps now pass, and a resolved issue cannot own these task#2 clusters in any case. 20261223T002441Z-lambda-microvms-imageversion-path-label-refusals-diverge-a-well-formed.md (open) is about the `imageVersion` label of the version-addressed image reads, not the `microvmIdentifier` label of the instance operations. The replay reports all four clusters here unowned and unblocked.

All four causes must be closed before this is submitted: they share one helper, but each operation's step must replay clean.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 41 fixtures, 232 steps, 220 passed, 12 mismatched, 11 divergence clusters (score 94.8%). Four of those clusters are these, each reported with an empty `owned_by` and an empty `stub_path`.

Cause 1 — GetMicrovm, lambda-microvms-microvm-identifier-length-bound#task#2 (1 affected step):
  status: expected 404, got 404 — correct. Error type not reported diverging — correct.
  $.message: value_mismatch. Expected `MicroVM not found: <invalid-microvm-id>`; got `MicroVM not found: sim2real-probe-mvm-xxxx…x72ca627949391a2948f203499bf2fc094ffdf933db4f1c6437fc2ae87757d2cf`.
  divergence_key: service=lambda-microvms|GetMicrovm|status=404->404|keys=$.message
  Template split: FIXED text `MicroVM not found: `; for an unparseable identifier the remainder is the FIXED literal `<invalid-microvm-id>` (no variable part at all). The `sim2real-probe-mvm-xxx…<64 hex>` string in the actual is this run's label value, not a literal of any template.

Cause 2 — SuspendMicrovm, lambda-microvms-suspend-identifier-length-edge#task#2 (1 affected step):
  status: expected 404, got 404; only $.message diverges.
  Expected `MicroVM not found: <invalid-microvm-id>`; got `MicroVM not found: microvm-0000…0` (the `microvm-` prefix plus this run's run of `0` filler).
  divergence_key: service=lambda-microvms|SuspendMicrovm|status=404->404|keys=$.message

Cause 3 — ResumeMicrovm, lambdamicrovms-resume-microvm-identifier-length-edge#task#2 (1 affected step):
  status: expected 404, got 404; only $.message diverges.
  Expected `MicroVM not found: <invalid-microvm-id>`; got `MicroVM not found: sim2real-probe-mvm-<hex handle>xxxx…x`.
  divergence_key: service=lambda-microvms|ResumeMicrovm|status=404->404|keys=$.message

Cause 4 — TerminateMicrovm, lambdamicrovms-terminate-microvm-identifier-length-edge#task#2 (1 affected step):
  status: expected 404, got 404; only $.message diverges.
  Expected `MicroVM not found: <invalid-microvm-id>`; got `MicroVM not found: sim2real-probe-mvm-<hex handle>xxxx…x`.
  divergence_key: service=lambda-microvms|TerminateMicrovm|status=404->404|keys=$.message

That the four recordings carry byte-identical `$.message` text while the four requests sent four DIFFERENT labels (two differently-shaped probe names, a `microvm-`+zeros string) is the grounding for reading `<invalid-microvm-id>` as fixed text rather than an elided value: the corpus quotes long probe identifiers in full elsewhere in these same fixtures (task#1's recorded 400 echoes the whole 257-character label), so it does not redact them.

Smithy grounding (model: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/smithy-model/com-amazonaws-lambdamicrovms-lambdamicrovms.json): GetMicrovm / SuspendMicrovm / ResumeMicrovm / TerminateMicrovm each take `microvmIdentifier` -> MicrovmIdentifier, @httpLabel @required, @length {min:1, max:256}; each binds ResourceNotFoundException (client, httpError 404) and ValidationException (client, httpError 400). Nothing in the model states the message text, hence "recorded behavior only" above.

Emulator source: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/state.rs:1097-1101 defines the single builder `microvm_not_found_message(identifier) = format!("MicroVM not found: {identifier}")`; services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/ops/get_microvm.rs:186-198 calls it with `&input.microvm_identifier` on the store miss, and the suspend/resume/terminate handlers reach the same helper for their own misses.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (simparity-wire-aws-v1).
2. Cause 1: GET /2025-09-09/microvms/{microvmIdentifier} with a `microvmIdentifier` that satisfies the modelled @length (1..256) but is not a well-formed MicroVM identifier and names no MicroVM — fixture lambda-microvms-microvm-identifier-length-bound, step task#2. Observe HTTP 404 ResourceNotFoundException (correct) whose `$.message` interpolates the label instead of reading exactly `MicroVM not found: <invalid-microvm-id>`.
3. Cause 2: POST /2025-09-09/microvms/{microvmIdentifier}/suspend with such a label — fixture lambda-microvms-suspend-identifier-length-edge, step task#2. Same substitution.
4. Cause 3: POST /2025-09-09/microvms/{microvmIdentifier}/resume with such a label — fixture lambdamicrovms-resume-microvm-identifier-length-edge, step task#2. Same substitution.
5. Cause 4: DELETE /2025-09-09/microvms/{microvmIdentifier} with such a label — fixture lambdamicrovms-terminate-microvm-identifier-length-edge, step task#2. Same substitution.
6. Re-replay all four fixture#step pairs: each must answer 404 with `$.message` exactly `MicroVM not found: <invalid-microvm-id>` for an unparseable identifier, while the steps that address a well-formed but absent identifier must keep echoing that identifier as sent (they pass today and must not regress), before this is closed.
