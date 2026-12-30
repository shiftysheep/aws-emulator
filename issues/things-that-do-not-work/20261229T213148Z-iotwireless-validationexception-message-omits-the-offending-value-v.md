Issue-Source: trace-sweep-divergence
Issue-Trace: iot-wireless-position-estimate-tdscdma-mcc-range
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-wireless-position-estimate-tdscdma-mcc-range iot-wireless-position-estimate-tdscdma-nmr-cell-params-range-edges iot-wireless-position-estimate-tdscdma-nmr-uarfcn-range-edges iotwireless-position-estimate-input-constraint-refusals iotwireless-position-estimate-lte-cell-count-bound iot-wireless-multicast-group-participating-gateway-list-bound
Issue-Shape-Id: com.amazonaws.iotwireless#iotwireless
Issue-Key: iotwireless|GetPositionEstimate|4xx->4xx|$.message
Issue-Key: iotwireless|CreateMulticastGroup|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.iotwireless#iotwireless
Issue-Trace-Services: com.amazonaws.iotwireless#iotwireless
Issue-Commit: a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f

# iotwireless ValidationException message omits the offending Value '<v>' segment

> _Note: this issue was identified against the code base at commit `a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPositionEstimate

## Description
The emulator's constraint-violation rendering for iotwireless drops the `Value '<offending value>' ` segment that AWS always places between `1 validation error detected:` and `at '<member path>'`. The status (400) and the error code (ValidationException) are right; only the message text diverges, and it diverges the same way for every constrained member, so this is one shared serialization fault in the validation-message formatter, not a per-operation bug. Two causes are bundled here; both must be closed.

Cause 1 of 2: GetPositionEstimate range constraints (fixture iot-wireless-position-estimate-tdscdma-mcc-range, step task#1; same cluster also covers cellTowers.tdscdma NMR cellParams/uarfcn edges and the LTE cell-count bound).
AWS: Smithy iotwireless TdscdmaObj.Mcc is @required @range(min:200,max:999) (TdscdmaNmrObj.Uarfcn @range(0..16383), TdscdmaNmrObj.CellParams @range(0..127)); GetPositionEstimate models ValidationException with httpError 400. For a range violation AWS returns HTTP 400, code ValidationException, and a message whose FIXED text is "1 validation error detected: Value '" ... "' at '" ... "' failed to satisfy constraint: Member must have value greater than or equal to " (or "less than or equal to") ... and whose VARIABLE parts are the rejected value taken from the request, the member's wire path (e.g. cellTowers.tdscdma.1.member.mcc), and the limit taken from the model's @range. Recorded response for the mcc case: "1 validation error detected: Value '199' at 'cellTowers.tdscdma.1.member.mcc' failed to satisfy constraint: Member must have value greater than or equal to 200".
Emulator: returns 400/ValidationException but with "1 validation error detected: Value at 'cellTowers.tdscdma.1.member.mcc' failed to satisfy constraint: Member must have value greater than or equal to 200" — the quoted request value and the surrounding quotes are absent.
Why: clients and test harnesses that scrape the rejected value out of the message (to point a user at the field value they sent, or to assert on the exact AWS message) see a message AWS never emits; log/diff comparisons against real AWS fail even though the request was rejected for the right reason.
Fix: the shared validation-message formatter for iotwireless constraint failures — it must interpolate the rejected value as `Value '<v>' at '<path>'`.
Traces: iot-wireless-position-estimate-tdscdma-mcc-range#task#1 and #task#2; iot-wireless-position-estimate-tdscdma-nmr-cell-params-range-edges#task#2,#task#4; iot-wireless-position-estimate-tdscdma-nmr-uarfcn-range-edges#task#2,#task#4; iotwireless-position-estimate-input-constraint-refusals#task#1,#task#2,#task#3; iotwireless-position-estimate-lte-cell-count-bound#task#2,#task#3.

Cause 2 of 2: CreateMulticastGroup gateway-list length constraint (fixture iot-wireless-multicast-group-participating-gateway-list-bound, step task#2).
AWS: Smithy iotwireless ParticipatingGateways.GatewayList is @required with a bounded list (max 20 members); CreateMulticastGroup models ValidationException with httpError 400. AWS returns 400/ValidationException with fixed text "1 validation error detected: Value '" ... "' at '" ... "' failed to satisfy constraint: Member must have length less than or equal to 20", where the variable parts are the serialized list value from the request, rendered as a bracketed comma-separated list, the member path 'loRaWAN.participatingGateways.gatewayList', and the limit 20 from the model. The recorded response shows the full bracketed gateway-id list inside the quotes.
Emulator: returns 400/ValidationException with "1 validation error detected: Value at 'loRaWAN.participatingGateways.gatewayList' failed to satisfy constraint: Member must have length less than or equal to 20" — again no quoted value, confirming the omission is in the common formatter and affects list-length violations as well as numeric ranges.
Why: same as cause 1; additionally, for collection constraints the omitted segment is the only place the response reports what the client actually sent.
Fix: same formatter; list values must be rendered into the `Value '[a, b, c]'` segment.
Traces: iot-wireless-multicast-group-participating-gateway-list-bound#task#2.

Neither cause is covered by the open issue 20261228T223424Z-iotwireless-listwirelessdevices-serializes-an-empty-nexttoken-instead-of.md, which concerns ListWirelessDevices pagination only.

## Evidence
Cause 1 — GetPositionEstimate, fixture iot-wireless-position-estimate-tdscdma-mcc-range step task#1, expected 400 / actual 400, $.message value_mismatch:
  expected: "1 validation error detected: Value '199' at 'cellTowers.tdscdma.1.member.mcc' failed to satisfy constraint: Member must have value greater than or equal to 200"
  actual:   "1 validation error detected: Value at 'cellTowers.tdscdma.1.member.mcc' failed to satisfy constraint: Member must have value greater than or equal to 200"
  cluster: 11 steps across 5 fixtures (tdscdma mcc, tdscdma nmr cellParams, tdscdma nmr uarfcn, position-estimate input-constraint refusals, lte cell-count bound)

Cause 2 — CreateMulticastGroup, fixture iot-wireless-multicast-group-participating-gateway-list-bound step task#2, expected 400 / actual 400, $.message value_mismatch:
  expected: "1 validation error detected: Value '[<gateway-id>, <gateway-id>, ... 21 entries]' at 'loRaWAN.participatingGateways.gatewayList' failed to satisfy constraint: Member must have length less than or equal to 20"
  actual:   "1 validation error detected: Value at 'loRaWAN.participatingGateways.gatewayList' failed to satisfy constraint: Member must have length less than or equal to 20"

In both: fixed text and limit correct, the `Value '<request value>' ` segment missing.

## Steps to Reproduce
1. Boot the emulator and replay the iotwireless wire corpus.
2. Cause 1: POST /position-estimate with CellTowers.Tdscdma[0].Mcc = 199 (below the modeled minimum 200). Observe 400/ValidationException and compare $.message against AWS's: the `Value '199' ` segment is missing.
3. Cause 2: POST /multicast-groups with LoRaWAN.ParticipatingGateways.GatewayList containing 21 gateway ids (one over the max of 20). Observe 400/ValidationException and compare $.message: the bracketed `Value '[...]' ` segment is missing.
4. Equivalent repros for the other cluster members: NMR CellParams > 127, NMR Uarfcn > 16383, and the LTE cell-count bound fixtures.
