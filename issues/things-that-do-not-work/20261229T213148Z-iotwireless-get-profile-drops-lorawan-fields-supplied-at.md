Issue-Source: trace-sweep-divergence
Issue-Trace: iot-wireless-device-profile-max-duty-cycle-range-edges
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-wireless-device-profile-max-duty-cycle-range-edges iot-wireless-service-profile-tx-power-index-max-range
Issue-Shape-Id: com.amazonaws.iotwireless#iotwireless
Issue-Key: iotwireless|GetDeviceProfile|2xx->2xx|$.LoRaWAN.MaxEirp
Issue-Key: iotwireless|GetServiceProfile|2xx->2xx|$.LoRaWAN.DrMax
Issue-Finder-Service: com.amazonaws.iotwireless#iotwireless
Issue-Trace-Services: com.amazonaws.iotwireless#iotwireless
Issue-Commit: a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f

# iotwireless Get*Profile drops LoRaWAN fields supplied at profile creation

> _Note: this issue was identified against the code base at commit `a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDeviceProfile

## Description
Profile reads in iotwireless do not round-trip the LoRaWAN settings that were accepted at create time: the emulator either omits the member entirely or serves a zero/default in its place, while the create call returned 2xx and so reported the value as stored. Two causes are bundled here, one per profile type; both must be closed.

Cause 1 of 2: GetDeviceProfile drops LoRaWAN.MaxEirp (fixture iot-wireless-device-profile-max-duty-cycle-range-edges, step task#2).
AWS: Smithy iotwireless GetDeviceProfile (GET /device-profiles/{Id}, 200) returns LoRaWAN: LoRaWANDeviceProfile, whose member MaxEirp is an integer with @range(min:0,max:36). A value accepted by CreateDeviceProfile is persisted and echoed back verbatim by GetDeviceProfile; the model declares no default for MaxEirp, so it is present in the response exactly when it was set.
Emulator: GetDeviceProfile answers 200 but $.LoRaWAN.MaxEirp is absent (expected 5, got None) even though the preceding CreateDeviceProfile in the same fixture supplied it and succeeded.
Why: a client that configures a device profile and then reads it back cannot see the EIRP it configured; code that reads the field gets a null/absent and either crashes or silently reconfigures the device with a different radio power than intended. Round-trip assertions in provisioning tooling fail against the emulator while passing on AWS.
Fix: the device-profile state/serializer behind GetDeviceProfile — the LoRaWANDeviceProfile members accepted by CreateDeviceProfile must be stored and re-serialized, including MaxEirp.
Traces: iot-wireless-device-profile-max-duty-cycle-range-edges#task#2 and #task#5.

Cause 2 of 2: GetServiceProfile returns LoRaWAN.DrMax as 0 instead of the configured value (fixture iot-wireless-service-profile-tx-power-index-max-range, step task#4).
AWS: Smithy iotwireless GetServiceProfile (GET /service-profiles/{Id}, 200) returns LoRaWAN: LoRaWANGetServiceProfileInfo, whose member DrMax is an integer with @range(min:0,max:15) and @default 0. The default applies only when the value was never set; a profile created with DrMax=15 reads back as 15.
Emulator: GetServiceProfile answers 200 but $.LoRaWAN.DrMax is 0 (expected 15) — the modeled default is emitted in place of the stored value, so the configured maximum data rate is lost.
Why: this is worse than an omission, because the response looks well-formed: a client reads DrMax=0 and concludes the service profile pins the device to the lowest data rate. Any read-modify-write over the profile then writes that wrong value back.
Fix: the service-profile state/serializer behind GetServiceProfile — persist the LoRaWANServiceProfile members from CreateServiceProfile and serialize the stored value, falling back to the modeled default only when unset.
Traces: iot-wireless-service-profile-tx-power-index-max-range#task#4 and #task#6.

Neither cause is covered by the open issue 20261228T223424Z-iotwireless-listwirelessdevices-serializes-an-empty-nexttoken-instead-of.md (ListWirelessDevices pagination).

## Evidence
Cause 1 — GetDeviceProfile, fixture iot-wireless-device-profile-max-duty-cycle-range-edges step task#2, expected 200 / actual 200:
  $.LoRaWAN.MaxEirp: missing (expected 5, got None)
  cluster also affects #task#5

Cause 2 — GetServiceProfile, fixture iot-wireless-service-profile-tx-power-index-max-range step task#4, expected 200 / actual 200:
  $.LoRaWAN.DrMax: value_mismatch (expected 15, got 0)
  cluster also affects #task#6

In both cases the create step earlier in the fixture accepted the value (2xx) and the read-back lost it.

## Steps to Reproduce
1. Boot the emulator and replay the iotwireless wire corpus.
2. Cause 1: POST /device-profiles with LoRaWAN.MaxEirp set to a value in 0..36 (the fixture uses 5), then GET /device-profiles/{Id}. Observe 200 with LoRaWAN.MaxEirp absent from the body.
3. Cause 2: POST /service-profiles with LoRaWAN.DrMax set to a value in 0..15 (the fixture uses 15), then GET /service-profiles/{Id}. Observe 200 with LoRaWAN.DrMax = 0.
