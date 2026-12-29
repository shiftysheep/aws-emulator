Issue-Source: trace-sweep-divergence
Issue-Trace: docdb-cluster-create-accepts-underscore-user-name
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: docdb-cluster-create-accepts-underscore-user-name
Issue-Shape-Id: com.amazonaws.docdb#AmazonRDSv19
Issue-Key: docdb|DeleteDBCluster|2xx->2xx|$.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.Endpoint
Issue-Key: docdb|DeleteDBCluster|2xx->2xx|$.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.ReaderEndpoint
Issue-Finder-Service: com.amazonaws.docdb#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.docdb#AmazonRDSv19
Issue-Commit: 333c434ccdb0ab710a869caac29a65d04b541382

# DocDB DeleteDBCluster publishes Endpoint and ReaderEndpoint as a bare address with a port spliced into the reader member

> _Note: this issue was identified against the code base at commit `333c434ccdb0ab710a869caac29a65d04b541382`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteDBCluster

## Description
ONE net-new wire divergence in the docdb control plane. The DBCluster record DeleteDBCluster returns carries an endpoint pair that is not shaped the way Amazon DocumentDB publishes one: the writer member is a bare interface address and the reader member is that same address with a transport port spliced onto it. Status is 200 and no error is involved; the defect is the VALUE SHAPE of the two published endpoint members.

Cause 1 of 1: DeleteDBCluster's DBCluster.Endpoint/.ReaderEndpoint are not host-only, differ only by an appended port, and name the same host (fixture docdb-cluster-create-accepts-underscore-user-name, step task#8).

AWS: Smithy (com.amazonaws.docdb#AmazonRDSv19) models DBCluster$Endpoint as a String, "Specifies the connection endpoint for the primary instance of the cluster", and DBCluster$ReaderEndpoint as the load-balanced reader endpoint that "load balances connections across the Amazon DocumentDB replicas". Neither member is modelled or documented to carry a port: the cluster carries exactly one DBCluster$Port, "Specifies the port that the database engine is listening on", which a client completes BOTH published hosts with, and the sibling Endpoint structure spells the same split out explicitly (Endpoint$Address "Specifies the DNS address of the instance", Endpoint$Port the engine port). So the requirement on each member is: exactly one resolvable host naming the cluster's writer path and its read-only path respectively, with no ':<port>' and no other transport decoration, and the two members distinguishable from one another (on AWS by the 'cluster-' vs 'cluster-ro-' label). The recording asserts the host's spelling is an environment value ('<shaped-not-asserted>'), not the literal, so what is reportable is the SHAPE, never the host or port of one run.

Emulator: status 200 (expected 200), and replay reports '$.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.Endpoint: value_mismatch (expected "<shaped-not-asserted>", got "127.0.0.1")' and '$.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.ReaderEndpoint: value_mismatch (expected "<shaped-not-asserted>", got "127.0.0.1:44355")'. The '127.0.0.1' and '44355' in those strings are this run's bind interface and core-assigned listener port and are per-run values; what is reportable is that the writer member is published as a bare interface literal rather than a name for the cluster's endpoint, and that the reader member is published as a 'host:port' composite in a member the model gives no port at all — so the two members differ ONLY by that spliced port and resolve to one and the same host, leaving the read-only path not separately addressable.

Why: a client that does what the model documents — read DBCluster.ReaderEndpoint and complete it with DBCluster.Port — composes '<host>:<listener-port>:<engine-port>', which is not a dialable address in any MongoDB driver; a client that instead trusts the value verbatim dials a port the record never says the engine listens on. A client that routes writes to Endpoint and reads to ReaderEndpoint gets one host for both and cannot tell the two cluster paths apart. Because the delete response is the last record a client sees for the cluster, anything that caches or logs the endpoint pair from it records an address shape no DocumentDB tooling can parse.

Fix: the DBCluster endpoint projection — DbClusterRecord::endpoint() and DbClusterRecord::reader_endpoint() in services/service-com-amazonaws-docdb-amazonrdsv19/src/state.rs, and the host spelling they publish through PublishedPath::published_host in services/service-com-amazonaws-docdb-amazonrdsv19/src/state/cluster_data_plane.rs — projected into the delete response by the DeleteDBCluster handler via cluster_to_shape. Both functions already DOCUMENT the contract they break (state.rs: "A HOST and nothing else ... neither carries a port of its own"; cluster_data_plane.rs: "neither published host carries a port the member is not modelled to hold"), so the served reader endpoint's recorded host is being published with its port still attached, and the writer host is published without a cluster-naming spelling. The port belongs in DBCluster$Port only, and the two members must be two distinguishable hosts.

Traces: docdb-cluster-create-accepts-underscore-user-name#task#8 (DeleteDBCluster).

Related open issue, which does NOT cover this step: 20261201T082215Z-docdb-publishes-cluster-and-instance-endpoint-addresses-the.md carries replay keys for CreateDBCluster, DescribeDBClusters and DescribeDBInstances only (its Issue-Key list names no DeleteDBCluster key), and it describes a different observed form — a templated '*.docdb.localhost' name failing the own-host check — whereas this step's values pass the own-host check and fail on shape. The DeleteDBCluster projection is named in no open issue.

## Evidence
Fixture docdb-cluster-create-accepts-underscore-user-name, step task#8, DeleteDBCluster, expected status 200 / actual status 200, verdict mismatch, affected_count 1 (docdb-cluster-create-accepts-underscore-user-name#task#8).

Expected (AWS, recorded): DBCluster.Endpoint and DBCluster.ReaderEndpoint are each a single resolvable host, host-only, one fronting the writer path and one the read-only path (asserted as '<shaped-not-asserted>': the host's spelling is an environment value, the shape is the requirement). The engine port is carried separately in DBCluster.Port.

Actual (emulator): '$.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.Endpoint: value_mismatch (expected "<shaped-not-asserted>", got "127.0.0.1")' and '$.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.ReaderEndpoint: value_mismatch (expected "<shaped-not-asserted>", got "127.0.0.1:44355")'. Fixed, reportable part: the reader member carries a ':<port>' suffix the model gives it no member for, the writer member carries no cluster-naming host, and the two members name one host. Per-run part, not a requirement: the interface literal '127.0.0.1' and the listener port '44355'.

Model read: smithy_query(shape="DBCluster,Endpoint") on services/service-com-amazonaws-docdb-amazonrdsv19/smithy-model/com-amazonaws-docdb-amazonrdsv19.json — DBCluster$Endpoint (String, "the connection endpoint for the primary instance of the cluster"), DBCluster$ReaderEndpoint (String, load-balanced reader endpoint), DBCluster$Port (IntegerOptional, "the port that the database engine is listening on"), Endpoint$Address ("the DNS address of the instance") / Endpoint$Port.

Code read: services/service-com-amazonaws-docdb-amazonrdsv19/src/state.rs lines 506-550 — endpoint() returns served_endpoint.host and reader_endpoint() returns PublishedPath::OtherSpelling.published_host(served_reader_endpoint.host), both documented as "A HOST and nothing else"; services/service-com-amazonaws-docdb-amazonrdsv19/src/state/cluster_data_plane.rs lines 94-151 — ServedEndpoint holds host and port as separate fields, and published_host is documented to return a host that carries no port, falling through to socket_host.to_string() whenever the host does not name the loopback interface (which a 'host:port' string does not).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout.
2. Replay fixture docdb-cluster-create-accepts-underscore-user-name, steps task#1..task#8: the VPC/subnet/subnet-group setup, CreateDBCluster with a master user name containing an underscore, DescribeDBClusters, then DeleteDBCluster on that cluster.
3. Read the DeleteDBCluster response at step task#8: DBCluster.Endpoint is a bare interface address and DBCluster.ReaderEndpoint is that same address with ':<listener-port>' appended. Expected: two distinguishable host-only endpoints (AWS publishes '<cluster-id>.cluster-<token>.<region>.docdb.amazonaws.com' and the 'cluster-ro-' sibling), with the port reported only in DBCluster.Port.
4. Compose the documented connection address from the response — ReaderEndpoint plus DBCluster.Port — and observe it is not a dialable address because the reader member already carries a port.
5. Equivalently, replay the whole simparity-wire-aws-v1 corpus and read the docdb DeleteDBCluster divergence cluster (divergence_key 'service=docdb|DeleteDBCluster|status=200->200|keys=$.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.Endpoint,$.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.ReaderEndpoint').
