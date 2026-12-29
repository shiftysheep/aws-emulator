Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.discovery-enabled-and-disabled-clients-share-items-and-refusals-on-own-table
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.discovery-enabled-and-disabled-clients-share-items-and-refusals-on-own-table|run#43|AssertionError|assert "DescribeEndpoints" in described_ops, (
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: b4a6bdc44de4faa63044279b35b8fd6cb05dd644

# dynamodb: a client with SDK endpoint discovery enabled performs no DescribeEndpoints discovery round-trip against the emulator

> _Note: this issue was identified against the code base at commit `b4a6bdc44de4faa63044279b35b8fd6cb05dd644`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEndpoints

## Description
Cause 1 of 1: DynamoDB's endpoint-discovery contract is not honoured end-to-end by the emulator: a client configured with endpoint discovery ON issues its table requests without ever performing the DescribeEndpoints discovery round-trip, so the discovery leg of the protocol is never exercised against the emulator. Failing check: dynamodb.discovery-enabled-and-disabled-clients-share-items-and-refusals-on-own-table.

AWS: DynamoDB is a client-endpoint-discovery service. Smithy (com.amazonaws.dynamodb#DynamoDB_20120810) carries trait `clientEndpointDiscovery` = {operation: com.amazonaws.dynamodb#DescribeEndpoints, error: com.amazonaws.dynamodb#InvalidEndpointException}; DescribeEndpoints takes no input, has no modeled errors and returns DescribeEndpointsResponse{Endpoints (required, list<Endpoint>)}, Endpoint{Address: String (required, doc "IP address of the endpoint"), CachePeriodInMinutes: Long (required, doc "Endpoint cache time to live (TTL) value")}. Recorded behavior only for the content: real DynamoDB answers HTTP 200 with exactly one endpoint whose Address is the regional service host (of the form dynamodb.<region>.<dns-suffix>) and a positive whole-minute CachePeriodInMinutes; an SDK client with endpoint discovery enabled then sends one DescribeEndpoints request, caches the returned Address for CachePeriodInMinutes, and routes every discovery-traited table request (PutItem/GetItem/Query/UpdateItem) to that Address, while a client with discovery disabled sends no DescribeEndpoints at all. Both clients must observe the same items and the same refusals on the same table.

Emulator: DescribeEndpoints itself answers HTTP 200 with a well-shaped single endpoint (Address + CachePeriodInMinutes, positive integer period), and the data-plane half of the check passes: both clients read the same three items, both get ConditionalCheckFailedException/'The conditional request failed' with ReturnValuesOnConditionCheckFailure=ALL_OLD returning the unchanged item, and the later update with the current rev lands. What diverges is the discovery leg: the client built with botocore Config(endpoint_discovery_enabled=True) put only ['GetItem', 'PutItem', 'Query', 'UpdateItem'] on the wire and no DescribeEndpoints request at all, so no advertised address was ever discovered or used. Hypothesis (neither the model nor the recording states the mechanism): the address the emulator publishes from DescribeEndpoints is a bare loopback socket address rather than a service-and-region-qualified host (see the open issue 20261117T055822Z-dynamodb-describeendpoints-publishes-a-bare-loopback-host-port.md, which covers the Address text itself for check dynamodb.describe-endpoints-returns-server-endpoints but not this discovery-round-trip divergence), so the published endpoint is not a usable discovery target and the discovery leg never engages. That issue does not own this check's replay key, hence this separate item.

Why: a client that relies on DynamoDB endpoint discovery (the SDK feature driven by the clientEndpointDiscovery trait, and the required path for services/accounts where discovery is mandatory) behaves differently against the emulator than against AWS: no discovery request is made, the published Address is never consulted, and any application or test that asserts the discovery round-trip happened, or that traffic follows the advertised endpoint and its cache TTL, cannot be exercised. Endpoint-discovery regressions therefore cannot be caught against the emulator.

Fix: the DescribeEndpoints handler/response construction in the DynamoDB service crate, together with whatever advertises the served address — it must publish a service-and-region-qualified host for the address the emulator is actually reached on (a dynamodb.<region>.<emulator dns suffix> style name, or the request's Host), so that an SDK with endpoint discovery enabled performs the DescribeEndpoints round-trip and routes discovery-traited operations to the advertised address, while a client with discovery disabled still sends none.

Traces: dynamodb.discovery-enabled-and-disabled-clients-share-items-and-refusals-on-own-table (assertion at line 198 of the check: "client with discovery on sent no DescribeEndpoints request").

## Evidence
Check: dynamodb.discovery-enabled-and-disabled-clients-share-items-and-refusals-on-own-table [mismatch]

Expected (AWS): the botocore client created with Config(endpoint_discovery_enabled=True) puts at least one DescribeEndpoints request on the wire, and every subsequent table request of that client goes to the host named by the Address DescribeEndpoints returned; the client created with Config(endpoint_discovery_enabled=False) puts zero DescribeEndpoints requests on the wire. Both clients see the same items and the same refusal.

Actual (emulator): the discovery-enabled client sent only ['GetItem', 'PutItem', 'Query', 'UpdateItem'] — no DescribeEndpoints.

Replay failure:
  File "check_dynamodb_discovery_enabled_and_disabled_clients_share_items_and_refusals_on_own_table.py", line 198, in run
    assert "DescribeEndpoints" in described_ops, (
  AssertionError: client with discovery on sent no DescribeEndpoints request; it sent ['GetItem', 'PutItem', 'Query', 'UpdateItem']

Everything the emulator was asked for in this check answered correctly up to that point: the hand-signed DescribeEndpoints POST returned HTTP 200 with a body whose only key is Endpoints holding exactly one {Address, CachePeriodInMinutes} with an int period > 0; the three PutItems, the ConsistentRead Query (identical item lists for both clients), the stale conditional UpdateItem refusal (ConditionalCheckFailedException / "The conditional request failed" / ALL_OLD item) and the follow-up successful update all matched. The divergence is confined to the endpoint-discovery round trip.

## Steps to Reproduce
1. Point a botocore/AWS SDK DynamoDB client for the run's region at the emulator and call DescribeEndpoints directly (POST / with X-Amz-Target: DynamoDB_20120810.DescribeEndpoints, body {}): note the single Endpoints[] entry and its Address.
2. Build two clients against the emulator, one with Config(endpoint_discovery_enabled=True), one with Config(endpoint_discovery_enabled=False), and register a before-send hook on each that records (X-Amz-Target suffix, request host).
3. Create a PAY_PER_REQUEST table with a HASH+RANGE key, wait for ACTIVE, then issue PutItem/Query/UpdateItem/GetItem through both clients.
4. Inspect the recorded sends. Against AWS the discovery-enabled client's log contains a DescribeEndpoints entry and all its table requests go to the discovered Address; against the emulator it contains no DescribeEndpoints entry at all. The discovery-disabled client correctly sends none in both.
5. Equivalent replay: run behavioral check dynamodb.discovery-enabled-and-disabled-clients-share-items-and-refusals-on-own-table.
