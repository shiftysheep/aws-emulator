Issue-Source: trace-sweep-divergence
Issue-Trace: observabilityadmin-third-party-enrichment-and-table-integration-refusals
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: observabilityadmin-third-party-enrichment-and-table-integration-refusals
Issue-Shape-Id: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Key: observabilityadmin|GetThirdPartyTelemetryEnrichment|4xx->4xx|$.Message
Issue-Key: observabilityadmin|StopThirdPartyTelemetryEnrichment|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Trace-Services: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Commit: 01288ea6c92b1ed8c19146cd2e85eb20801de251

# Third-party telemetry enrichment not-found message diverges from AWS wording

> _Note: this issue was identified against the code base at commit `01288ea6c92b1ed8c19146cd2e85eb20801de251`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetThirdPartyTelemetryEnrichment

## Description
Every observabilityadmin operation that addresses a third-party telemetry enrichment by identifier answers 404 ResourceNotFoundException with the emulator's own internal wording instead of AWS's sentence. The status, the error shape and the error code are right; only the Message member's text is wrong, and it is wrong identically in both operations because they share one not-found error constructor. There are TWO causes to fix here, both of which must be closed before this issue is resolved.

Cause 1 of 2: GetThirdPartyTelemetryEnrichment on an identifier that does not resolve. AWS: Smithy GetThirdPartyTelemetryEnrichment takes a required TelemetryEnrichmentIdentifier (ThirdPartyTelemetryEnrichmentIdentifier, @length 1..2048) and models ResourceNotFoundException (errorKind client, httpError 404, members Message / ResourceId / ResourceType), documented as "The specified resource (such as a telemetry rule) could not be found." The recorded response carries Message "The specified telemetry enrichment does not exist." — the whole sentence is fixed text for this error class, naming the resource kind (telemetry enrichment) rather than the particular identifier; no part of it is taken from the request. Emulator: answers 404 with Message "Telemetry enrichment not found" — a different sentence (no article, no "does not exist", no terminating period). Why: a client that distinguishes AWS error conditions by message text, or a test that asserts the documented not-found sentence, does not recognize the emulator's error even though the status and code match; the emulator's wording also looks like a generic internal string rather than an AWS API message. Fix: the ResourceNotFoundException constructed by GetThirdPartyTelemetryEnrichment's handler (the shared enrichment-lookup not-found path) must set Message to AWS's fixed sentence. Traces: observabilityadmin-third-party-enrichment-and-table-integration-refusals#task#1.

Cause 2 of 2: StopThirdPartyTelemetryEnrichment on an identifier that does not resolve. AWS: Smithy StopThirdPartyTelemetryEnrichment takes the same required TelemetryEnrichmentIdentifier and models the same ResourceNotFoundException (client, 404); its success code is 202. The recorded response shows the same fixed sentence "The specified telemetry enrichment does not exist." — AWS does not vary the not-found text by operation. Emulator: answers 404 with the same wrong Message "Telemetry enrichment not found". Why: as cause 1 — a caller stopping an enrichment that was already deleted gets an error whose message does not match AWS, so message-based handling and assertions diverge. Fix: the same not-found path in StopThirdPartyTelemetryEnrichment's handler; fixing it in one shared helper closes both causes, but both fixtures must be re-replayed to confirm. Traces: observabilityadmin-third-party-enrichment-and-table-integration-refusals#task#2.

No existing open observabilityadmin issue covers this: 20261105T122721Z and 20261217T091144Z concern unauthorized telemetry-pipeline writes, 20261229T015010Z and 20261229T173535Z concern aws:-prefixed tag keys, and 20261209T124555Z concerns a CloudFormation resource type.

## Evidence
Both clusters replayed with the EXPECTED status (404) and the expected error shape; verdict mismatch on the $.Message body only.

Cause 1 — GetThirdPartyTelemetryEnrichment (observabilityadmin-third-party-enrichment-and-table-integration-refusals#task#1), status 404 -> 404:
  expected $.Message: "The specified telemetry enrichment does not exist."
  actual   $.Message: "Telemetry enrichment not found"

Cause 2 — StopThirdPartyTelemetryEnrichment (observabilityadmin-third-party-enrichment-and-table-integration-refusals#task#2), status 404 -> 404:
  expected $.Message: "The specified telemetry enrichment does not exist."
  actual   $.Message: "Telemetry enrichment not found"

The expected sentence is entirely fixed text for this error class; it contains no value drawn from the request or from emulator state, so it must be reproduced verbatim including the trailing period.

Model references used: smithy_query operation=GetThirdPartyTelemetryEnrichment,StopThirdPartyTelemetryEnrichment — both require TelemetryEnrichmentIdentifier (@length 1..2048) and list ResourceNotFoundException (errorKind client, httpError 404); smithy_query shape=ResourceNotFoundException — members Message, ResourceId, ResourceType, doc "The specified resource (such as a telemetry rule) could not be found."

## Steps to Reproduce
Boot the emulator from this checkout and replay the observabilityadmin wire fixtures.

1. Cause 1: POST /GetThirdPartyTelemetryEnrichment with a TelemetryEnrichmentIdentifier that does not name an existing enrichment. Expect 404 ResourceNotFoundException with Message "The specified telemetry enrichment does not exist."; the emulator returns Message "Telemetry enrichment not found". Fixture observabilityadmin-third-party-enrichment-and-table-integration-refusals, step task#1.
2. Cause 2: POST /StopThirdPartyTelemetryEnrichment with a TelemetryEnrichmentIdentifier that does not name an existing enrichment. Expect the same 404 and the same Message sentence; the emulator returns the same wrong "Telemetry enrichment not found". Fixture observabilityadmin-third-party-enrichment-and-table-integration-refusals, step task#2.

Both steps already return the correct 404 and error type, so compare the Message text only.
