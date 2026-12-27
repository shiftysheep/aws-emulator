Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pcs.slurmctld-endpoint-native-protocol-reachability
Issue-Shape-Id: com.amazonaws.pcs#AWSParallelComputingService
Issue-Key: pcs.slurmctld-endpoint-native-protocol-reachability|run#22|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.pcs#AWSParallelComputingService
Issue-Trace-Services: com.amazonaws.pcs#AWSParallelComputingService
Issue-Commit: 31d2b5ee490be4bf06a95af84cf7dd6be5c4a5bb

# PCS cluster reaches ACTIVE and advertises a SLURMCTLD endpoint whose privateIpAddress:port accepts no TCP connection from inside the cluster's own VPC

> _Note: this issue was identified against the code base at commit `31d2b5ee490be4bf06a95af84cf7dd6be5c4a5bb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCluster

## Description
Cause 1 of 1: an ACTIVE PCS cluster advertises a SLURMCTLD endpoint address that nothing is listening on, so the reported endpoint is fabricated rather than backed by a data plane. Failing check: pcs.slurmctld-endpoint-native-protocol-reachability.

AWS: Smithy (com.amazonaws.pcs) models Cluster.endpoints as a list of Endpoint, with Endpoint.type (enum EndpointType = SLURMCTLD | SLURMDBD | SLURMRESTD), Endpoint.privateIpAddress (@required; documented as "the endpoint's private IP address", example 10.1.2.3), optional publicIpAddress/ipv6Address, and Endpoint.port (@required, example 1234). Cluster.status is @required and ClusterStatus=ACTIVE means the cluster is provisioned. In real AWS a cluster whose GetCluster reports status ACTIVE with a SLURMCTLD endpoint has an actual Slurm controller listening on that private address and port inside the cluster's VPC: a TCP connect from a client in the same VPC, whose security group is admitted by the cluster ENI's group, is ACCEPTED (slurmctld then speaks Slurm's own protocol, so no application-level exchange is required — the completed TCP handshake is the observable contract). The endpoint has no public route, which is why the check connects from inside the VPC.

Emulator: GetCluster returns status ACTIVE and a SLURMCTLD endpoint with a privateIpAddress in the VPC range and port 6817, but a TCP connect to that advertised address:port from a probe inside the cluster's own VPC (security group explicitly authorized for all traffic from the cluster group and TCP 0-65535 from the probe group) fails at the network layer: `connect: OSError: [Errno 101] Network is unreachable`. No socket is bound at the advertised address, and no route to it exists; the control plane reports endpoint data for a data plane that was never stood up. The emulator announces an address other than one it can be reached on, so this is the emulator's own refusal, not a runner/network defect.

Why: every client that uses PCS the way it is meant to be used breaks. A caller reads the SLURMCTLD endpoint from GetCluster and connects to it to submit or query jobs (sbatch/squeue/scontrol against the controller, or any SDK/tool that resolves the controller from the cluster description). Against the emulator that connect fails outright, so a workflow that correctly waits for ACTIVE and then uses the endpoint cannot proceed, and the ACTIVE status plus required privateIpAddress/port become misinformation: a client has no way to distinguish "provisioned and usable" from "status invented". Retry and health-check logic keyed on connectivity to the endpoint also never converges.

Fix: belongs in the PCS cluster state/provisioning component that transitions a cluster to ACTIVE and populates Cluster.endpoints, together with whatever data-plane listener backs those endpoints. Either stand up a listener bound to the address and port the endpoint reports (and make it routable from the cluster's VPC/subnet so an in-VPC client's TCP connect is accepted), or stop reporting an endpoint the emulator cannot serve. The address and port in Cluster.endpoints must be whatever the emulator actually accepts connections on — the requirement is that the advertised address equals a reachable one, not any particular IP or port value (the IP and port seen in one run are generated per environment and are not part of the contract).

Traces: pcs.slurmctld-endpoint-native-protocol-reachability.

## Evidence
Check: pcs.slurmctld-endpoint-native-protocol-reachability (verdict: mismatch).

Steps the check performed: create_cluster(clusterName=<generated>, scheduler={type: SLURM, version: 25.05}, size=SMALL, networking={subnetIds:[<vpc subnet>], securityGroupIds:[<sg allowing all traffic from itself and TCP 0-65535 from the in-VPC probe's sg>]}) -> poll get_cluster until status in (ACTIVE, CREATE_FAILED).

Expected (real AWS): cluster status ACTIVE; endpoints contains {type: SLURMCTLD, privateIpAddress: <in-VPC address>, port: <controller port>}; a plain TCP connect from a Lambda in the same VPC to that address:port is accepted (error is None), because a real slurmctld is listening there.

Actual (emulator): cluster status ACTIVE and a SLURMCTLD endpoint IS reported (private address in the VPC range, port 6817), but the TCP connect to the advertised address and port from inside the cluster's own VPC fails with:
  AssertionError: SLURMCTLD control-plane endpoint (['172.31.0.5']:6817) is not reachable from inside the cluster's own VPC: {'172.31.0.5': 'connect: OSError: [Errno 101] Network is unreachable'}. A real Slurm controller listens there; a control plane that fakes ACTIVE status and endpoint data does not.
(raised at check_pcs_slurmctld_endpoint_native_protocol_reachability.py line 65)

The address 172.31.0.5 and port 6817 above are this run's generated values filling the template; the requirement is that whatever address:port Cluster.endpoints advertises for an ACTIVE cluster accepts a TCP connection from inside that cluster's VPC — not these literal values. Smithy backing: Endpoint.privateIpAddress and Endpoint.port are @required members of Endpoint; EndpointType enum includes SLURMCTLD; Cluster.status is @required with ACTIVE in ClusterStatus.

Note: no error code or HTTP status diverges here — GetCluster returns 200 with a well-formed body. The divergence is that the body's endpoint data does not correspond to anything reachable. This is distinct from the open issue 20261216T205831Z-pcs-updatecluster-success-response-carries-cluster-createdat-and.md (UpdateCluster response shape), which does not cover it.

## Steps to Reproduce
1. Boot the emulator and create a VPC with at least one subnet, plus a probe (e.g. a Lambda function) attached to that subnet so TCP connects can be issued from inside the VPC.
2. Create a security group in that VPC that authorizes all traffic from itself and TCP 0-65535 from the probe's security group (PCS CreateCluster rejects networking with no securityGroupIds).
3. pcs.create_cluster(clusterName='sim2real-slurmnet-<unique>', scheduler={'type':'SLURM','version':'25.05'}, size='SMALL', networking={'subnetIds':[<subnet>], 'securityGroupIds':[<sg from step 2>]}).
4. Poll pcs.get_cluster(clusterIdentifier=<id from step 3>) until cluster.status is ACTIVE.
5. Read the endpoint with type == 'SLURMCTLD' from cluster.endpoints and note its privateIpAddress (and publicIpAddress if present) and port.
6. From the in-VPC probe, open a plain TCP connection (no TLS, no commands sent) to that address and port.
   Observed: connect fails with OSError [Errno 101] Network is unreachable for every candidate address.
   Expected: the TCP handshake completes (connection accepted) because a Slurm controller listens at the advertised endpoint.
