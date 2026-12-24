Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-discovery-mode-refusals
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-discovery-mode-refusals
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|PutCatalogDiscovery|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: eeab302c4d62f204aa4eaa44bce3c6a7cb9e4e35

# Glue PutCatalogDiscovery Mode refusal carries the generic constraint sentence, not AWS's "Mode must be OPTED_IN or OPTED_OUT."

> _Note: this issue was identified against the code base at commit `eeab302c4d62f204aa4eaa44bce3c6a7cb9e4e35`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutCatalogDiscovery

## Description
One cause.

Cause 1 of 1: PutCatalogDiscovery called with a Mode that is not one of the catalog-discovery modes (absent, or a value outside the enum, which the emulator's deserializer discards and then reports as null).

AWS: status 400 with Glue's own refusal for this operation and the message "Mode must be OPTED_IN or OPTED_OUT." — that sentence is entirely fixed text, with no variable part taken from the request or from state. Smithy: PutCatalogDiscovery input member `Mode` targets com.amazonaws.glue#CatalogDiscoveryMode, an enum whose only values are OPTED_IN and OPTED_OUT, documented "The catalog discovery mode to set. Valid values are OPTED_IN and OPTED_OUT. This field is required."; the operation binds InvalidInputException (client error, httpError 400). The recorded response pins status 400 and that message; the error type the emulator returns already matches the recording (only $.Message diverged).

Emulator: status 400 with $.Message = "1 validation error detected: Value at 'mode' failed to satisfy constraint: Member must not be null" — the generic modelled-constraint sentence produced by the shared validation layer, naming the wire member `mode` rather than stating the valid set.

Why: a client that keys off the refusal text (or surfaces it to an operator) is told the member was null, which is wrong when the member was supplied with an unaccepted value, and is never told which values PutCatalogDiscovery accepts. The caller cannot distinguish "you omitted Mode" from "your Mode is not a catalog-discovery mode", and any message assertion against AWS's wording fails.

Fix: PutCatalogDiscovery's own input validation in its handler must raise this refusal with Glue's sentence instead of letting the generic constraint layer claim it — the same shape of fault as the already-open issue 20261209T190429Z-glue-input-validation-refusals-answer-validationexception-instead-of (generic layer claiming refusals Glue words itself), which does not carry this operation or this replay key.

Traces: glue-catalog-discovery-mode-refusals#task#3.

## Evidence
glue-catalog-discovery-mode-refusals#task#3, PutCatalogDiscovery: expected_status 400, actual_status 400; $.Message value_mismatch — expected 'Mode must be OPTED_IN or OPTED_OUT.', got "1 validation error detected: Value at 'mode' failed to satisfy constraint: Member must not be null". No other member of the body diverged (the error type matches the recording). Divergence key: service=glue|PutCatalogDiscovery|status=400->400|keys=$.Message.

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 against the emulator and inspect glue-catalog-discovery-mode-refusals#task#3: the PutCatalogDiscovery refusal returns HTTP 400 with the generic "1 validation error detected: Value at 'mode' failed to satisfy constraint: Member must not be null" instead of the recorded "Mode must be OPTED_IN or OPTED_OUT.".
