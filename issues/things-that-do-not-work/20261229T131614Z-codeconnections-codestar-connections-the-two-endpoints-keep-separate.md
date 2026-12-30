Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeconnections__codestar-connections.connection-deleted-through-codestar-endpoint-rejected-by-codeconnections
Issue-Key: codeconnections__codestar-connections|GetConnection|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.codeconnections#CodeConnections_20231201
Issue-Trace-Services: com.amazonaws.codeconnections#CodeConnections_20231201 com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Commit: fd41ee292427ad83f1fcfac7310f658a72dcc039

# codeconnections__codestar-connections: the two endpoints keep separate connection stores, so a connection created through one namespace is unknown to the other (GetConnection answers ResourceNotFoundException)

> _Note: this issue was identified against the code base at commit `fd41ee292427ad83f1fcfac7310f658a72dcc039`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConnection

## Description
Cause 1 of 1: the codeconnections and codestar-connections endpoints do not share one resource store, so a connection created through either endpoint is invisible to the other.

AWS: CodeStar Connections and CodeConnections are two wire namespaces for ONE service and ONE set of resources — a connection created through either endpoint is the same resource read, listed, tagged and deleted through the other. The model states this directly: codeconnections GetConnection.ConnectionArn (and CreateConnection's output ConnectionArn, and TagResource.ResourceArn) is constrained to pattern ^arn:aws(-[\w]+)*:(codestar-connections|codeconnections):[a-z0-9\-]+:[0-9]{12}:connection\/[\w\-]+$ — i.e. each endpoint accepts ARNs minted in BOTH namespaces, which is only meaningful if each endpoint resolves the other's resources (Smithy: codeconnections#GetConnection, member ConnectionArn; the codestar-connections model carries the same union pattern). Recorded behavior for the rest: GetConnection through codestar-connections of a connection created through codeconnections returns that Connection (same ConnectionArn, ConnectionName, ProviderType, OwnerAccountId, ConnectionStatus PENDING) and vice versa; ListConnections on each endpoint lists the connection created through the other; a tag added with codeconnections:TagResource reads back through codestar-connections:ListTagsForResource; and after DeleteConnection through one endpoint BOTH endpoints refuse the ARN with ResourceNotFoundException whose message is the service's fixed sentence 'No connection exists with the ARN' (no ARN interpolated). Each endpoint still MINTS ARNs in its own namespace — that part the emulator already gets right (the check's ARN-namespace assertions passed).

Emulator: GetConnection of a cross-namespace ARN is refused with ResourceNotFoundException, message 'No connection exists with the ARN', for a connection created seconds earlier through the sibling endpoint. The two service crates each own an independent state map keyed by ARN — services/service-com-amazonaws-codeconnections-codeconnections-20231201/src/ops/get_connection.rs looks the ARN up in its crate::state store, and services/service-com-amazonaws-codestarconnections-codestar-connections-20191201/src/ops/get_connection.rs looks it up in a different crate::state store — so no connection, host, repository link, tag or delete performed through one endpoint is observable through the other.

Why: a client migrating from the legacy codestar-connections client to the codeconnections client (the documented migration, with the SAME resources on both) sees every existing connection disappear; CloudFormation-created AWS::CodeStarConnections::Connection resources cannot be read or tagged through codeconnections; and a DeleteConnection issued on one endpoint leaves a live, billable-looking connection answering 200 on the other, so cleanup and idempotency logic silently diverges.

Fix: the state layer shared by the two service crates — both wire namespaces must resolve ONE connection/host/repository-link/tag store (either one crate serving both namespaces, or state::service_state handing both crates the same engine-held store), while each crate keeps its own ARN_NAMESPACE for the ARNs it mints.

Traces: codeconnections__codestar-connections.connection-deleted-through-codestar-endpoint-rejected-by-codeconnections (the single-service codeconnections and codestar-connections checks all pass, so the divergence is exactly the cross-namespace identity).

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the emulator:
- [error] codeconnections__codestar-connections.connection-deleted-through-codestar-endpoint-rejected-by-codeconnections: botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetConnection operation: No connection exists with the ARN — raised on an un-guarded GetConnection of a connection created through the sibling endpoint, before the check's deletion phase (the recording has that same cross-endpoint read return the connection with ConnectionStatus 'PENDING' and the creating account as OwnerAccountId).
Expected (AWS): the cross-endpoint GetConnection answers 200 with the Connection; ListConnections on each endpoint lists the other's connection; codestar-connections:ListTagsForResource reports the tag codeconnections:TagResource added; and only AFTER DeleteConnection do both endpoints answer ResourceNotFoundException / 'No connection exists with the ARN'.
Actual (emulator): the cross-endpoint read is refused as never-existing. Source: each endpoint's GetConnection resolves input.connection_arn against its own crate-local store (services/service-com-amazonaws-codeconnections-codeconnections-20231201/src/ops/get_connection.rs:172, services/service-com-amazonaws-codestarconnections-codestar-connections-20191201/src/ops/get_connection.rs:157).
Generated connection ids, the account id, region and timestamps in the replay output are per-run values and are not part of the requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout and run the behavioral suite.
2. Create a GitHub connection through the codeconnections client (CreateConnection, with a tag) and a Bitbucket connection through the codestar-connections client.
3. Call GetConnection on the codeconnections-created ARN through the codestar-connections client, and on the codestar-connections-created ARN through the codeconnections client — both must answer 200 with the stored Connection; the emulator refuses with ResourceNotFoundException 'No connection exists with the ARN'.
4. Call ListConnections (ProviderTypeFilter=GitHub / Bitbucket) on the opposite endpoint and confirm each lists the other's connection; TagResource through codeconnections and ListTagsForResource through codestar-connections on the same ARN.
5. DeleteConnection through codestar-connections, then GetConnection/DeleteConnection through codeconnections: both must answer ResourceNotFoundException with message 'No connection exists with the ARN', and the unrelated connection must still read back PENDING.
