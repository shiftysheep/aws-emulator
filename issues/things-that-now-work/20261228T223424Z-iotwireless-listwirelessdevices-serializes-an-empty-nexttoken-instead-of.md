Issue-Source: trace-sweep-divergence
Issue-Trace: iot-wireless-wireless-device-lifecycle
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-wireless-wireless-device-lifecycle iotwireless-fuota-task-device-association-round-trip iotwireless-lorawan-device-deregister-rejected
Issue-Shape-Id: com.amazonaws.iotwireless#iotwireless
Issue-Key: iotwireless|ListWirelessDevices|2xx->2xx|$.NextToken
Issue-Finder-Service: com.amazonaws.iotwireless#iotwireless
Issue-Trace-Services: com.amazonaws.iotwireless#iotwireless
Issue-Commit: 32edf2b7403b83135ae3b61aa056158afd643a92

# iotwireless ListWirelessDevices serializes an empty NextToken instead of omitting it on the last page

> _Note: this issue was identified against the code base at commit `32edf2b7403b83135ae3b61aa056158afd643a92`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListWirelessDevices

## Description
Cause 1 of 1: ListWirelessDevices emits a NextToken member whose value is the empty string on a terminal (last/only) page, where AWS omits the member entirely.

AWS: Smithy model services/service-com-amazonaws-iotwireless-iotwireless/smithy-model/com-amazonaws-iotwireless-iotwireless.json - ListWirelessDevices, GET /wireless-devices, HTTP 200, output shape ListWirelessDevicesResponse with members WirelessDeviceList (WirelessDeviceStatisticsList) and NextToken (string, @length min 0 max 4096); @paginated {inputToken: NextToken, outputToken: NextToken, pageSize: MaxResults}. NextToken is an optional (non-required, no @default) member, and for a paginated AWS JSON/REST-JSON operation an absent optional member is left out of the body. The recorded responses confirm it: on the final page the 200 body contains only WirelessDeviceList and no NextToken key at all, which is what makes an SDK paginator terminate. Hypothesis: the emulator initialises the token field to String::default() and always serializes it rather than modelling it as Option and skipping None.

Emulator: the replay reports, for the same request and the same HTTP 200, `$.NextToken: type_mismatch (expected None, got '')` - the body carries "NextToken": "" on the terminal page. Status and the WirelessDeviceList contents match; only the presence of this member diverges. The divergence reproduces on three fixtures across three different list contexts (plain lifecycle listing, FUOTA-task-filtered listing, listing after a deregister), so it is the response serializer, not one scenario's state.

Why: a client relying on AWS's behaviour treats "NextToken present" as "there is another page". AWS SDK paginators and the CLI loop while the output token is non-null; with an always-present token the loop either re-requests page one forever or sends nextToken="" back, which the service must then treat as a fresh request - so any paginated traversal of wireless devices never terminates or silently repeats. Code that checks `if (resp.nextToken() != null)` breaks even for single-page results, and strict response-shape comparisons (SDK round-trip tests, golden-body assertions) fail on the extra key.

Fix: the ListWirelessDevices response serializer / output model in the iotwireless crate - make the output NextToken an Option<String> (or skip_serializing_if empty) and emit the member only when the handler actually produced a continuation token; the same omission rule should hold for every paginated iotwireless list operation that shares this output-serialization path.

Traces: iot-wireless-wireless-device-lifecycle#task#7 (representative); also iotwireless-fuota-task-device-association-round-trip#task#12 and iotwireless-lorawan-device-deregister-rejected#task#10, all clustered under divergence_key service=iotwireless|ListWirelessDevices|status=200->200|keys=$.NextToken.

Not covered by any open issue: the two open iotwireless issues concern CloudFormation AWS::IoTWireless::* resource types and TagResource reserved aws: tag keys, neither of which touches list pagination.

## Evidence
Expected (AWS, recorded fixture): HTTP 200, body = {"WirelessDeviceList": [...]} with NO "NextToken" member on the terminal page.
Actual (emulator): HTTP 200, body contains "NextToken": "" in addition to WirelessDeviceList.
Replay detail, verbatim: `$.NextToken: type_mismatch (expected None, got '')` - expected_status 200, actual_status 200, verdict mismatch, affected_count 3.
Smithy: ListWirelessDevices output NextToken is optional (@length 0..4096, no @required, no @default) and is the @paginated outputToken, so absence - not an empty string - signals end of pagination.

## Steps to Reproduce
1. Boot the emulator from this checkout and point an iotwireless client at the data listener.
2. Create/register a small number of wireless devices so that one page suffices (fewer than MaxResults).
3. Call GET /wireless-devices (ListWirelessDevices) with no nextToken, or with any of the fixture filters (fuotaTaskId=..., or after deregistering a LoRaWAN device).
4. Inspect the 200 response body: the emulator includes "NextToken": ""; AWS omits the member.
5. Equivalently, replay fixture iot-wireless-wireless-device-lifecycle step task#7 (also iotwireless-fuota-task-device-association-round-trip#task#12, iotwireless-lorawan-device-deregister-rejected#task#10) and observe the $.NextToken mismatch.
6. Client-visible form: run an SDK paginator over ListWirelessDevices and observe it does not terminate after the single page.
