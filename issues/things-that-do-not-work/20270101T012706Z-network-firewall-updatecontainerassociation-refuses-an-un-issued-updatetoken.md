Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: network-firewall.container-association-ecs-filter-update-round-trips-and-delete-removes
Issue-Shape-Id: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Key: network-firewall.container-association-ecs-filter-update-round-trips-and-delete-removes|run#27|AssertionError|assert stale == ("InvalidRequestException", _MISMATCH), (
Issue-Finder-Service: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Trace-Services: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Commit: f4c2f78c8cbff2c0c7467172311a282de996f6e6

# network-firewall: UpdateContainerAssociation refuses an un-issued UpdateToken with the wrong InvalidRequestException message

> _Note: this issue was identified against the code base at commit `f4c2f78c8cbff2c0c7467172311a282de996f6e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateContainerAssociation

## Description
Cause 1 of 1: UpdateContainerAssociation's refusal of an update token the service never issued carries a message that is not the one AWS words for that error class. Failing check: network-firewall.container-association-ecs-filter-update-round-trips-and-delete-removes.

AWS: Smithy (services/service-com-amazonaws-networkfirewall-networkfirewall-20201112/smithy-model/com-amazonaws-networkfirewall-networkfirewall-20201112.json) models UpdateContainerAssociation with required Type, ContainerMonitoringConfigurations and UpdateToken (UpdateToken @length 1..1024, pattern ^([0-9a-f]{8})-([0-9a-f]{4}-){3}([0-9a-f]{12})$), and declares InvalidRequestException and InvalidTokenException (both client, HTTP 400). Recorded behavior: an update that is well-formed in every other respect but carries a UUID-shaped UpdateToken the service never issued for that association is refused with HTTP 400, code InvalidRequestException and the message "resource ARN is invalid, parameter: [Update token does not match.]", and the association's configuration and state are left untouched. The whole message is fixed text for this class — the bracketed parameter note is the fixed diagnosis, not a value interpolated from the request.

Emulator: the same call is refused with code InvalidRequestException but the message "Update token isn't valid." — different fixed text.

Why: a client that distinguishes a concurrency conflict (its read token was superseded) from a malformed request by matching the refusal text gets no match, so it neither re-reads the association nor retries with a fresh token; operators see a message AWS never emits. Nothing downstream of the refusal in this scenario — that the refused update leaves the filter at its previous value, and the subsequent delete/ResourceNotFoundException reads — was reached by the check, so only the refusal text is known to diverge.

Fix: the UpdateToken validation in the UpdateContainerAssociation handler (services/service-com-amazonaws-networkfirewall-networkfirewall-20201112/src/ops/update_container_association.rs) — the token-mismatch branch must emit AWS's fixed message for that class.

Traces: network-firewall.container-association-ecs-filter-update-round-trips-and-delete-removes (assertion at check line 164).

## Evidence
Expected (AWS): HTTP 400, Error.Code = "InvalidRequestException", Error.Message = "resource ARN is invalid, parameter: [Update token does not match.]" (fixed text).
Actual (emulator): HTTP 400, Error.Code = "InvalidRequestException", Error.Message = "Update token isn't valid."
Replay output: AssertionError: an update with a token never issued answered ('InvalidRequestException', "Update token isn't valid.")

## Steps to Reproduce
1. CreateContainerAssociation with Type=ECS and one ContainerMonitoringConfigurations entry naming an existing ECS cluster ARN; wait for DescribeContainerAssociation to report Status=ACTIVE.
2. Call UpdateContainerAssociation with that ContainerAssociationName, Type=ECS, a valid ContainerMonitoringConfigurations list, and UpdateToken set to a freshly generated UUID (a token the service never issued).
3. Observe the ClientError: code InvalidRequestException with message "Update token isn't valid." instead of AWS's "resource ARN is invalid, parameter: [Update token does not match.]".
4. Equivalent: replay check network-firewall.container-association-ecs-filter-update-round-trips-and-delete-removes.
