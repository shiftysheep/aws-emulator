Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot__iotwireless.thing-held-by-one-wireless-device-rejected-for-another iot__iotwireless.deleting-bound-thing-releases-wireless-device-binding
Issue-Key: iot__iotwireless.thing-held-by-one-wireless-device-rejected-for-another|_refusal#21|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {accepted!r}")
Issue-Key: iot__iotwireless.deleting-bound-thing-releases-wireless-device-binding|_await_binding#15|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.iotwireless#iotwireless
Issue-Trace-Services: com.amazonaws.iot#AWSIotService com.amazonaws.iotwireless#iotwireless
Issue-Commit: 03cd26b83202c955d6b2ec8214e867bd4b581d6e

# IoT Wireless thing binding is not single-holder and is not released when the IoT thing is deleted

> _Note: this issue was identified against the code base at commit `03cd26b83202c955d6b2ec8214e867bd4b581d6e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateWirelessDeviceWithThing

## Description
Two net-new root causes in the IoT Wireless ↔ AWS IoT thing-binding linkage. Both are grounded in failing behavioral checks under the `iot__iotwireless` heading. Neither is covered by any open issue: the open iotwireless issues concern read-response members (20261209T082312Z), ResourceNotFoundException payload members (20261213T124346Z), UpdateWirelessGateway not-found wording (20261214T143746Z) and GetResourcePosition (20261215T233506Z) — none of them touch the thing binding's holder rule or its release on thing deletion.

Cause 1 of 2: AssociateWirelessDeviceWithThing accepts a thing that is already held by ANOTHER wireless device instead of refusing it with ConflictException.
  AWS:      the thing binding is single-HOLDER, not merely single-valued: a thing already attached to one wireless device cannot be attached to a second one. Smithy: AssociateWirelessDeviceWithThing (PUT /wireless-devices/{Id}/thing, success 204) models ConflictException with httpError 409, documented "Adding, updating, or deleting the resource can cause an inconsistent state." The recorded refusal is HTTP 409, error code `ConflictException`, message `ThingName was attached to other WirelessDevice` — that message is entirely FIXED text for this error class; it carries no value from the request or from state. After the refusal the recording shows both bindings unchanged: the rival device still reports no ThingArn, and GetWirelessDevice(IdentifierType="ThingName") on the thing still resolves to the original holder. Once the holder calls DisassociateWirelessDeviceFromThing the same association succeeds.
  Emulator: the call is ACCEPTED — it returns the success status 204 with an empty body (`{'ResponseMetadata': {'HTTPStatusCode': 204, ...}}`) and writes the thing onto the second device, so two devices then hold the same thing and resolution by ThingName becomes ambiguous. services/service-com-amazonaws-iotwireless-iotwireless/src/ops/associate_wireless_device_with_thing.rs tests only the FORWARD direction — whether the addressed device already carries a DIFFERENT ThingArn (lines 168-184 and again 207-221) — and never asks whether any other device in `store.wireless_devices` already carries this ThingArn, so the reverse conflict is never detected.
  Why:      a client that uses this API as the registry's exclusivity guarantee silently ends up with one AWS IoT thing attached to two wireless devices. Uplink routing and every ThingName-keyed lookup then resolve to whichever device the emulator happens to return, and the client never sees the 409 it was written to handle, so it never retries after releasing the thing.
  Fix:      the AssociateWirelessDeviceWithThing handler's conflict check (services/service-com-amazonaws-iotwireless-iotwireless/src/ops/associate_wireless_device_with_thing.rs) — it must also reject when another device already holds the requested ThingArn, under the same store guard that performs the write, using the existing ConflictException channel.
  Traces:   iot__iotwireless.thing-held-by-one-wireless-device-rejected-for-another

Cause 2 of 2: deleting the AWS IoT thing a wireless device is bound to does not release the device's binding.
  AWS:      recorded behavior only (the Smithy model states no cross-plane rule). The recording shows that after iot:DeleteThing on the bound thing, GetWirelessDevice(IdentifierType="WirelessDeviceId") stops reporting ThingArn/ThingName (the members become absent), GetWirelessDevice(IdentifierType="ThingName") for the deleted thing's name is refused with `ResourceNotFoundException` (modeled httpError 404) whose message is the fixed prefix `Record for ` + the looked-up thing name from the request + the fixed suffix ` not found`, and the device immediately accepts an association with a NEW thing.
  Emulator: the device keeps its stale ThingArn/ThingName forever. The check polls GetWirelessDevice for the binding to clear and never sees it, so the check is consumed by that wait and reported as `Check timed out after 60.0s`. The binding is stored only on the device record (associate_wireless_device_with_thing.rs lines 222-223 set `device.thing_arn`/`device.thing_name`); nothing observes the AWS IoT control plane's deletion of the thing, and no read re-validates the thing's existence, so the device also still resolves by the deleted thing's name instead of answering the modeled 404.
  Why:      a client that deletes a thing to free it finds the thing still held: re-creating it and binding it elsewhere is refused (or, worse under Cause 1, accepted into a duplicate), and lookups by the deleted thing name keep returning a device that AWS would say does not exist. The dangling binding never drains.
  Fix:      the thing-binding state and its readers (crate::state's device record plus services/service-com-amazonaws-iotwireless-iotwireless/src/ops/get_wireless_device.rs) — the binding must be released when the owning thing is gone, either by observing the AWS IoT plane's thing deletion or by re-resolving the thing on read through the same `crate::state::resolve_thing_name` seam the associate handler already uses, and the ThingName identifier kind must then answer the modeled ResourceNotFoundException.
  Traces:   iot__iotwireless.deleting-bound-thing-releases-wireless-device-binding

## Evidence
Cause 1 — check iot__iotwireless.thing-held-by-one-wireless-device-rejected-for-another:
  Expected: AssociateWirelessDeviceWithThing(Id=<second device>, ThingArn=<ARN of a thing already held by the first device>) -> HTTP 409, Error.Code "ConflictException", Error.Message "ThingName was attached to other WirelessDevice"; both devices' ThingArn unchanged; GetWirelessDevice(IdentifierType="ThingName") still resolves to the first device.
  Actual:   the call succeeded — AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 204, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '2', ...}, 'RetryAttempts': 0}}
  (204 is the operation's modeled success code; the divergence is that a success was returned at all.)

Cause 2 — check iot__iotwireless.deleting-bound-thing-releases-wireless-device-binding:
  Expected: after iot.delete_thing(thingName=<bound thing>), GetWirelessDevice(Identifier=<device>, IdentifierType="WirelessDeviceId") no longer reports ThingArn; GetWirelessDevice(Identifier=<thing name>, IdentifierType="ThingName") -> HTTP 404, Error.Code "ResourceNotFoundException", Error.Message "Record for <thing name> not found" (fixed text "Record for " / " not found", variable part = the thing name from the request); a fresh thing then binds to the same device immediately.
  Actual:   the device's ThingArn stays at the deleted thing's ARN for the whole polling budget, so the check never reaches the not-found assertion — Error: Check timed out after 60.0s.

## Steps to Reproduce
Cause 1:
1. Create an IAM role trusted by iotwireless.amazonaws.com and an IoT Wireless RuleName destination using it.
2. CreateDeviceProfile(LoRaWAN={"MacVersion":"1.0.3"}) and CreateServiceProfile(LoRaWAN={}).
3. CreateWirelessDevice twice (Type="LoRaWAN", same destination and profiles, distinct DevEui) -> `holder` and `rival`.
4. iot:CreateThing -> note thingArn.
5. AssociateWirelessDeviceWithThing(Id=holder, ThingArn=thingArn); poll GetWirelessDevice(Identifier=holder, IdentifierType="WirelessDeviceId") until ThingArn == thingArn.
6. AssociateWirelessDeviceWithThing(Id=rival, ThingArn=thingArn) -> emulator returns 204; AWS returns HTTP 409 ConflictException "ThingName was attached to other WirelessDevice".

Cause 2:
1. Build one LoRaWAN wireless device as in steps 1-3 above.
2. iot:CreateThing -> thingArn; AssociateWirelessDeviceWithThing(Id=device, ThingArn=thingArn); confirm GetWirelessDevice(IdentifierType="WirelessDeviceId") reports that ThingArn and that GetWirelessDevice(Identifier=<thing name>, IdentifierType="ThingName") resolves to the device.
3. iot:DeleteThing(thingName=<thing name>).
4. Poll GetWirelessDevice(Identifier=device, IdentifierType="WirelessDeviceId") -> the emulator keeps reporting the deleted thing's ThingArn indefinitely; AWS clears it.
5. GetWirelessDevice(Identifier=<thing name>, IdentifierType="ThingName") -> the emulator still resolves the device; AWS returns HTTP 404 ResourceNotFoundException "Record for <thing name> not found".
