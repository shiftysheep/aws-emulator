Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: devicefarm.list-devices-in-operator-on-single-value-attribute-rejected
Issue-Shape-Id: com.amazonaws.devicefarm#DeviceFarm_20150623
Issue-Key: devicefarm.list-devices-in-operator-on-single-value-attribute-rejected|run#14|AssertionError|assert (code, message) == expected_refusal, (
Issue-Finder-Service: com.amazonaws.devicefarm#DeviceFarm_20150623
Issue-Trace-Services: com.amazonaws.devicefarm#DeviceFarm_20150623
Issue-Commit: 7c0949c7204595ab78142d840127067c89976030

# DeviceFarm ListDevices: wrong ArgumentException message for an operator an attribute does not support

> _Note: this issue was identified against the code base at commit `7c0949c7204595ab78142d840127067c89976030`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDevices

## Description
One net-new root cause in the Device Farm emulator's device-filter validation.

Cause 1 of 1: ListDevices refuses an unsupported attribute/operator pair with the correct error class but the wrong message text.

AWS: Smithy (com-amazonaws-devicefarm-devicefarm-20150623): ListDevices.filters -> DeviceFilters -> DeviceFilter{attribute: DeviceFilterAttribute, operator: RuleOperator, values}; modeled error ArgumentException (client error, HTTP 400). The model's documentation for DeviceFilter.attribute enumerates the supported operators per attribute — PLATFORM: EQUALS only; FORM_FACTOR: EQUALS only; MANUFACTURER: EQUALS, IN, NOT_IN. So PLATFORM with IN and FORM_FACTOR with NOT_IN must be refused. Recorded behavior for the text: AWS answers HTTP 400 with __type ArgumentException and message "The operator <OPERATOR> is not valid for the attribute <ATTRIBUTE>". Fixed text: "The operator ", " is not valid for the attribute "; variable parts: <OPERATOR> is the request's filter operator value and <ATTRIBUTE> is the request's filter attribute value, both echoed verbatim from the rejected DeviceFilter. AWS does not enumerate the permitted operators in this message.

Emulator: answers with the right class, ArgumentException, but the message "Invalid operator IN for attribute PLATFORM. Supported operators: EQUALS" — a differently worded sentence that leads with "Invalid operator", inverts the operator/attribute phrasing, and appends a "Supported operators: ..." clause AWS never emits. (Observed for PLATFORM+IN; the check also exercises FORM_FACTOR+NOT_IN through the same formatter, which it did not reach because the first assertion failed.)

Why: the error message is part of the API contract. A client that asserts on, logs, or surfaces DeviceFarm's refusal text for an illegal filter operator sees a sentence that never appears on AWS, and a client that parses the message gets an extra trailing clause. Negative tests written against AWS wording pass on AWS and fail on the emulator (and vice versa).

Fix: the shared device-filter validation that produces this refusal — crate::state::device_filters::filter_refusal, reached from the ListDevices handler's filter check. It must format the unsupported-operator refusal as AWS words it ("The operator <operator> is not valid for the attribute <attribute>") with no supported-operator list; the per-attribute operator table itself is correct and is not the defect. The same formatter backs other filter-taking operations, so the wording must be fixed once in that helper rather than at the ListDevices call site.

Note: the open issue 20261229T114426Z-devicefarm-request-validation-diverges-from-aws-generic-constraint covers DeviceFarm ARN/enum/collection constraint-envelope rendering for GetDevicePoolCompatibility, CreateProject, ListTestGridSessionArtifacts and CreateTestGridProject; it does not mention ListDevices or device-filter operator validation, so it does not cover this cause. 20261229T124029Z-devicefarm-3-causes-out-of-range-network-profile covers network-profile and upload causes, also unrelated.

Traces: devicefarm.list-devices-in-operator-on-single-value-attribute-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service devicefarm (8/19 passed; emulator serving).

[mismatch] devicefarm.list-devices-in-operator-on-single-value-attribute-rejected
  check_devicefarm_list_devices_in_operator_on_single_value_attribute_rejected.py line 75:
    assert (code, message) == expected_refusal
  AssertionError: PLATFORM IN gave ('ArgumentException', 'Invalid operator IN for attribute PLATFORM. Supported operators: EQUALS')

  expected Error.Code:    "ArgumentException"        -> actual: "ArgumentException" (matches)
  expected Error.Message: "The operator IN is not valid for the attribute PLATFORM"
  actual   Error.Message: "Invalid operator IN for attribute PLATFORM. Supported operators: EQUALS"

In the expected message the fixed text is "The operator " + " is not valid for the attribute "; "IN" is the operator from the request's DeviceFilter and "PLATFORM" is that filter's attribute. The same check next asserts the identical template for FORM_FACTOR + NOT_IN, which was not reached.

The check's positive controls passed on the way in: MANUFACTURER IN <two makers> selected exactly those devices and MANUFACTURER NOT_IN <one maker> selected the complement, so filter evaluation and the per-attribute operator table are working — only the refusal wording diverges.

Model facts cited: DeviceFilter.attribute documentation lists "Supported operators: EQUALS" for PLATFORM, FORM_FACTOR, AVAILABILITY, DEVICE_TYPE, REMOTE_ACCESS_ENABLED, REMOTE_DEBUG_ENABLED and FLEET_TYPE, and "EQUALS, IN, NOT_IN" for ARN, MANUFACTURER and INSTANCE_ARN; ArgumentException is a client error defaulting to HTTP 400 on ListDevices.

Handler path: services/service-com-amazonaws-devicefarm-devicefarm-20150623/src/ops/list_devices.rs lines 188-197 return ArgumentException with the message returned by crate::state::device_filters::filter_refusal.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the behavioral check devicefarm.list-devices-in-operator-on-single-value-attribute-rejected.
3. Or by hand against the emulator's devicefarm endpoint:
   a. ListDevices with filters=[{attribute: "MANUFACTURER", operator: "IN", values: [<two manufacturers present in the fleet>]}] — succeeds (positive control).
   b. ListDevices with filters=[{attribute: "PLATFORM", operator: "IN", values: ["ANDROID", "IOS"]}] — expect HTTP 400, Code ArgumentException, Message "The operator IN is not valid for the attribute PLATFORM"; observe the same code with Message "Invalid operator IN for attribute PLATFORM. Supported operators: EQUALS".
   c. ListDevices with filters=[{attribute: "FORM_FACTOR", operator: "NOT_IN", values: ["TABLET"]}] — expect Message "The operator NOT_IN is not valid for the attribute FORM_FACTOR" from the same formatter.
4. Compare only Error.Message; Error.Code and the HTTP status already match.
