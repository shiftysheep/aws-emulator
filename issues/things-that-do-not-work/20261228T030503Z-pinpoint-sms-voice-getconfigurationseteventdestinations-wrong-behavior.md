Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pinpointsmsvoice#PinpointSMSVoice
Issue-Commit: 638e48a3cd209138fdbb64c3d06c23e6412d3351

# The refusal-wording suite's census says its table spans five operations and seven value forms, while the table spans six operations and the file's own header names six forms

_Filed: 2026-12-28T03:05:03Z_
_Operation: GetConfigurationSetEventDestinations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `638e48a3cd209138fdbb64c3d06c23e6412d3351`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/parameter_refusal_wording.rs` is the suite that pins how this service words a refused parameter across the whole surface, and it carries a census of what its `CASES` table generalises over. That census disagrees with the table it sits on, and with the file's own header, in two ways:

1. It claims the rows span "five operations". The rows actually address SIX distinct operations: GetConfigurationSetEventDestinations, CreateConfigurationSetEventDestination, DeleteConfigurationSet, ListConfigurationSets, CreateConfigurationSet and SendVoiceMessage.
2. It claims "seven forms of unusable value", while the same file's module header enumerates the forms as a list of SIX ("absent, empty, blank, unparseable, out of range, contradictory").

Nothing on the wire is wrong — every row passes — but the census is the only statement of what this cross-operation suite covers, so a reader (or the next person extending it) cannot tell from it which operations and which value forms are actually exercised, and whether an operation is deliberately left out or was simply never added. A census that is off by one is exactly as useless as no census for deciding whether a newly added refusal path is covered.

## Evidence

The census, services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/tests/all/parameter_refusal_wording.rs:202-206:

    /// Every row refuses one request for one parameter. They span three bindings (a URI path
    /// label, a query parameter, a body member), five operations and seven forms of unusable
    /// value — and, for a parameter that is PRESENT either way, both layers: ...

The table under it, same file, spans six operations (one row quoted per operation):
* :210 `name: "GetConfigurationSetEventDestinations with an EMPTY path label"`
* :217 `name: "CreateConfigurationSetEventDestination with an EMPTY path label"`
* :235 `name: "DeleteConfigurationSet with a BLANK path label"`
* :250 `name: "ListConfigurationSets with a NextToken that is not even hexadecimal"`
* :320 `name: "CreateConfigurationSet with no ConfigurationSetName at all"`
* :355 `name: "SendVoiceMessage with no DestinationPhoneNumber"`

The same file's header enumerates SIX forms, not seven, parameter_refusal_wording.rs:38-41:

    //! generalises over: the operation, the HTTP method, where the parameter travels (a URI
    //! path label, a query parameter, a body member), and the FORM of the unusable value
    //! (absent, empty, blank, unparseable, out of range, contradictory).

Test coverage: the table is driven by `a_parameter_this_service_cannot_use_is_refused_in_its_own_wording` (parameter_refusal_wording.rs:429-502), which asserts status, `__type`, `x-amzn-errortype` and the detail member for every row; the counts in the census are asserted by nothing, which is why the drift is invisible at test time.

## Steps to Reproduce

1. Open services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/tests/all/parameter_refusal_wording.rs and read the census at lines 202-206: "They span three bindings ..., five operations and seven forms of unusable value".
2. Walk the `CASES` table (lines 207-382) and collect the operation each row addresses by its method+path: GetConfigurationSetEventDestinations, CreateConfigurationSetEventDestination, DeleteConfigurationSet, ListConfigurationSets, CreateConfigurationSet, SendVoiceMessage — six distinct operations, not five.
3. Compare "seven forms of unusable value" (line 204) with the file header's own enumeration at lines 40-41, which names six: absent, empty, blank, unparseable, out of range, contradictory.
4. Observe that `cargo test -p service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice` still passes: no assertion pins either count, so the census can drift from the table it describes without any test failing.
