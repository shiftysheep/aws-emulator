Issue-Source: trace-sweep-divergence
Issue-Trace: greengrassv2-connectivity-info-port-number-bounds
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: greengrassv2-connectivity-info-port-number-bounds
Issue-Shape-Id: com.amazonaws.greengrassv2#GreengrassV2
Issue-Key: greengrass|UpdateConnectivityInfo|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.greengrassv2#GreengrassV2
Issue-Trace-Services: com.amazonaws.greengrassv2#GreengrassV2
Issue-Commit: 37838d1d7c19bfe5900471b47dd8b6091afd3f83

# greengrass UpdateConnectivityInfo rejects an out-of-range PortNumber with an SDK-style validation message instead of BadRequestException "Invalid json format found in the request body."

> _Note: this issue was identified against the code base at commit `37838d1d7c19bfe5900471b47dd8b6091afd3f83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateConnectivityInfo

## Description
Cause 1 of 1: UpdateConnectivityInfo (PUT /greengrass/things/{ThingName}/connectivityInfo) returns the wrong error message body when a ConnectivityInfo entry carries a PortNumber outside the TCP port range.

AWS: Smithy (services/service-com-amazonaws-greengrass-greengrass): UpdateConnectivityInfo input ConnectivityInfo -> __listOfConnectivityInfo of ConnectivityInfo; ConnectivityInfo.PortNumber targets __integer and carries NO @range trait, and the operation's only client error is BadRequestException (httpError 400, members Message/ErrorDetails). So the model declares no member-level port constraint and therefore no constraint-violation message. Recorded behavior only: real Greengrass answers an out-of-range port with HTTP 400 and the BadRequestException body whose Message is the fixed text "Invalid json format found in the request body." — the whole message is fixed text with no variable parts interpolated from the request (it names neither the offending member path nor the rejected value), because the service rejects the payload while binding it to the integer port field rather than running a declared range check.

Emulator: answers HTTP 400 (status is correct) but serializes Message as an SDK-style constraint report: "1 validation error detected: Value '65536' at 'connectivityInfo.1.member.portNumber' failed to satisfy constraint: Member must have value less than or equal to 65535". In that template only "1 validation error detected: Value '" / "' at '" / "' failed to satisfy constraint: Member must have value less than or equal to 65535" is fixed text, and the rejected value and the member path are interpolated from the request — a shape of message this operation never produces. It also invents an upper bound of 65535 that the model does not declare, and the member path it reports uses lowerCamel wire names with a "<n>.member" infix that does not match this API's member naming.

Why: a client (and the Greengrass core device provisioning flow that calls this API) that parses or matches on the BadRequestException Message to distinguish a malformed connectivity payload sees an unrecognized string, so it misclassifies the failure; and because the emulator reports a specific per-member constraint, a client is led to believe the service performs and reports member-level range validation here, which it does not. Test suites asserting on the documented "Invalid json format found in the request body." text fail against the emulator even though the status code matches.

Fix: the UpdateConnectivityInfo handler's request validation / error construction in the greengrass service crate — the out-of-range (and generally unbindable) port must raise BadRequestException with the fixed Message "Invalid json format found in the request body." rather than being routed through the generic Smithy constraint-violation message builder, which should not be applied to a member that carries no @range in this model.

Traces: greengrassv2-connectivity-info-port-number-bounds#task#3 (expected status 400 / actual 400; $.Message value_mismatch).

## Evidence
Fixture greengrassv2-connectivity-info-port-number-bounds, step task#3, operation UpdateConnectivityInfo (service greengrass).
Expected (recorded AWS): HTTP 400, BadRequestException, $.Message == "Invalid json format found in the request body."
Actual (emulator): HTTP 400, $.Message == "1 validation error detected: Value '65536' at 'connectivityInfo.1.member.portNumber' failed to satisfy constraint: Member must have value less than or equal to 65535"
Replay verdict: mismatch; divergence_key service=greengrass|UpdateConnectivityInfo|status=400->400|keys=$.Message; affected_count 1.
Model evidence: ConnectivityInfo.PortNumber -> __integer with no @range trait; UpdateConnectivityInfo errors = [BadRequestException(400), InternalServerErrorException(500)].

## Steps to Reproduce
1. Boot the emulator and replay fixture greengrassv2-connectivity-info-port-number-bounds.
2. At step task#3, send PUT /greengrass/things/<thingName>/connectivityInfo with a ConnectivityInfo list whose entry has a PortNumber above the TCP port range (the fixture uses 65536) alongside a valid HostAddress/Id.
3. Observe the 400 response body: the emulator returns the SDK constraint-violation Message; AWS returns BadRequestException with Message "Invalid json format found in the request body.".
