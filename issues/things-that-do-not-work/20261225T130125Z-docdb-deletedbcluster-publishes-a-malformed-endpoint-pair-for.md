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
Issue-Commit: 0f5da7afafcc38d1be0e4a229b2b631fd978c1e8

# DocDB DeleteDBCluster publishes a malformed endpoint pair for the deleting cluster

> _Note: this issue was identified against the code base at commit `0f5da7afafcc38d1be0e4a229b2b631fd978c1e8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteDBCluster

## Description
One net-new wire divergence: the DBCluster record DeleteDBCluster returns publishes DBCluster$Endpoint and DBCluster$ReaderEndpoint in a form AWS never emits — the two members of one cluster disagree in form, one carrying a bare address and the other an address with a ':<port>' suffix appended to it. Status is 200 and no error is involved; the defect is the VALUE of the two published endpoint members on the delete response path.

=== Cause 1 of 1: DeleteDBCluster's DBCluster.Endpoint and DBCluster.ReaderEndpoint are not endpoint addresses of AWS's form (fixture docdb-cluster-create-accepts-underscore-user-name, step task#8) ===
AWS: Smithy (com.amazonaws.docdb#AmazonRDSv19) models DeleteDBCluster -> DeleteDBClusterResult$DBCluster, i.e. the same DBCluster record the create and describe paths serve, whose DBCluster$Endpoint is 'Specifies the connection endpoint for the primary instance of the cluster', DBCluster$ReaderEndpoint is the load-balanced reader endpoint of the cluster, and DBCluster$Port — a SEPARATE member — is 'Specifies the port that the database engine is listening on'. Both endpoint members therefore carry a connection ADDRESS and never a port: the port is published once, in Port. The recording asserts the host itself as '<shaped-not-asserted>' because the AWS-side spelling of the host is an environment value, but it asserts the FORM of the pair: two address strings of the same shape, with no port embedded in either.
Emulator: status 200, but replay reports '$.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.Endpoint: value_mismatch (expected "<shaped-not-asserted>", got "127.0.0.1")' and '$.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.ReaderEndpoint: value_mismatch (expected "<shaped-not-asserted>", got "127.0.0.1:34145")'. The loopback address and the port number are per-run values of this environment and are not themselves reportable; what diverges is that ReaderEndpoint carries an embedded ':<port>' where the member takes an address alone, and that the cluster's two endpoint members are published in two different forms — one bare address, one address:port — for one and the same cluster. Hypothesis: the reader endpoint is projected from a socket address (host and port together) while the writer endpoint is projected from the host only, so the port that belongs in DBCluster$Port leaks into the ReaderEndpoint string.
Why: a client does what the model documents — read DBCluster.Endpoint or DBCluster.ReaderEndpoint, pair it with DBCluster.Port and open a session. Given 'host:port' in the member it will compose 'host:port:port' and resolve nothing, while code that splits the member on ':' to recover a host silently gets a different answer for the writer and the reader endpoint of one cluster. Because the same record projection feeds create, describe and delete, a client that caches the pair from any of them carries the malformed value forward.
Fix: the DBCluster endpoint projection — DbClusterRecord::endpoint() / reader_endpoint() and the cluster_to_shape projection in services/service-com-amazonaws-docdb-amazonrdsv19/src/state.rs, reached here by the DeleteDBCluster handler — must publish both members as an address with no port embedded, with the engine port published only in DBCluster$Port.
Related: open issue 20261201T082215Z-docdb-publishes-cluster-and-instance-endpoint-addresses-the.md covers the SAME projection on the CreateDBCluster, DescribeDBClusters and DescribeDBInstances paths (and is what owns the create/describe steps of this very fixture), but it carries no replay key for the DeleteDBCluster response, so this step is unowned and is filed here; a fixer closing that issue should re-replay this step too rather than assume it is covered.
Traces: docdb-cluster-create-accepts-underscore-user-name#task#8.

## Evidence
Fixture docdb-cluster-create-accepts-underscore-user-name, step task#8, DeleteDBCluster, expected status 200 / actual 200, verdict mismatch.
Diverging keys: $.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.Endpoint and $.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster.ReaderEndpoint.
Expected (AWS, recorded): both members are connection addresses of the same form, asserted shape-only as '<shaped-not-asserted>' (the host's spelling is an environment value); no port is embedded in either, since the engine port is published in DBCluster.Port.
Actual (emulator): Endpoint = '127.0.0.1' (bare address, no port — this run's loopback host is a per-run value); ReaderEndpoint = '127.0.0.1:34145' (the same address with a ':<port>' suffix — the port is this run's listener port and likewise per-run). The reportable facts are the embedded port in ReaderEndpoint and the two members' disagreeing forms, not those literals.
The immediately preceding steps of the same fixture — task#6 (CreateDBCluster) and task#7 (DescribeDBClusters) — report the identical pair of values and are already owned by 20261201T082215Z-docdb-publishes-cluster-and-instance-endpoint-addresses-the.md; task#8 is reported by replay with no owner, which is why the delete path is filed here.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout.
2. Replay fixture docdb-cluster-create-accepts-underscore-user-name, steps task#1..task#8: create the VPC/subnets/subnet group, CreateDBCluster (Engine 'docdb', master user name containing an underscore), DescribeDBClusters, then DeleteDBCluster(SkipFinalSnapshot=true) on that cluster.
3. Read the DeleteDBCluster response (task#8): DBCluster.Endpoint is a bare address while DBCluster.ReaderEndpoint is that same address with ':<listener port>' appended. Expected: two address-only endpoint strings of the same form, with the engine port published only in DBCluster.Port.
4. Equivalently, replay the whole simparity-wire-aws-v1 corpus and read the docdb divergence cluster for DeleteDBCluster.
