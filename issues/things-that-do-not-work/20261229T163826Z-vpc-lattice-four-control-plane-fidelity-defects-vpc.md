Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: vpc-lattice.vpc-association-to-a-second-service-network-rejected vpc-lattice.delete-service-network-with-vpc-association-rejected vpc-lattice.service-policy-reads-after-delete-are-empty-until-the-service-is-gone vpc-lattice.service-network-delete-removes-its-access-log-subscription
Issue-Shape-Id: com.amazonaws.vpclattice#MercuryControlPlane
Issue-Key: vpc-lattice.vpc-association-to-a-second-service-network-rejected|run#17|AssertionError|raise AssertionError(f"a second network association for one VPC was accepted: {extra!r}")
Issue-Key: vpc-lattice.delete-service-network-with-vpc-association-rejected|run#22|AssertionError|assert message == expected, f"refusal message was {message!r}, expected {expected!r}"
Issue-Key: vpc-lattice.service-policy-reads-after-delete-are-empty-until-the-service-is-gone|run#36|AssertionError|assert sharing_read == expected, (
Issue-Key: vpc-lattice.service-network-delete-removes-its-access-log-subscription|run#31|AssertionError|assert "delivery.logs.amazonaws.com" in principals, (
Issue-Finder-Service: com.amazonaws.vpclattice#MercuryControlPlane
Issue-Trace-Services: com.amazonaws.vpclattice#MercuryControlPlane
Issue-Commit: 843c57376d7c5641864bac5ddb5a86eb3e6e104a

# vpc-lattice: four control-plane fidelity defects (VPC-association uniqueness not enforced, ConflictException/ResourceNotFoundException message wording, S3 access-log destination policy never granted)

> _Note: this issue was identified against the code base at commit `843c57376d7c5641864bac5ddb5a86eb3e6e104a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateServiceNetworkVpcAssociation

## Description
Four distinct net-new root causes found by the behavioral suite against the VPC Lattice emulator (service-com-amazonaws-vpclattice-mercurycontrolplane). All four are in vpc-lattice and each must be closed before submitting.

Cause 1 of 4: CreateServiceNetworkVpcAssociation does not enforce that a VPC belongs to at most one service network.
AWS: A VPC can be associated with only one service network at a time (https://docs.aws.amazon.com/vpc-lattice/latest/ug/service-networks.html). Smithy: CreateServiceNetworkVpcAssociation declares ConflictException (httpError 409); AWS refuses the second association with code ConflictException and message "VPC has already been associated to a service network." (that message is entirely fixed text — it carries no request values), and the second service network gains nothing (it is absent from ListServiceNetworkVpcAssociations for that network and its numberOfAssociatedVPCs stays 0).
Emulator: the second CreateServiceNetworkVpcAssociation for the same vpcIdentifier against a different serviceNetworkIdentifier returns HTTP 200 with a brand-new association (id snva-…, status CREATE_IN_PROGRESS), so the VPC ends up associated to two service networks.
Why: a client that relies on the uniqueness invariant — e.g. code that treats the refusal as "already attached, nothing to do", or that reads a VPC's single network from its association — sees two live associations and never gets the 409 it branches on; migrating a VPC between networks appears to succeed without ever detaching.
Fix: the CreateServiceNetworkVpcAssociation handler's validation / the association state must reject when state already holds a non-deleted association for that vpcIdentifier, returning ConflictException.
Traces: vpc-lattice.vpc-association-to-a-second-service-network-rejected.

Cause 2 of 4: DeleteServiceNetwork's ConflictException message mis-cases "VPC(s)".
AWS: Smithy: DeleteServiceNetwork declares ConflictException (httpError 409). Deleting a service network that still has VPC associations is refused with ConflictException and the message "ServiceNetwork <serviceNetworkId> has VPC(s) associated" — the fixed text is "ServiceNetwork " … " has VPC(s) associated" with the acronym upper-cased, and the only variable part is the service-network id taken from the request/state.
Emulator: returns the right code but the message "ServiceNetwork <id> has vpc(s) associated" — lower-case "vpc(s)".
Why: clients and operator tooling that match the refusal reason by message text (the code ConflictException alone does not distinguish a VPC dependency from a service dependency) fail to classify the refusal and retry or abort wrongly.
Fix: the DeleteServiceNetwork handler's conflict message construction.
Traces: vpc-lattice.delete-service-network-with-vpc-association-rejected.

Cause 3 of 4: ResourceNotFoundException for a deleted service names the resource by full ARN instead of by id.
AWS: Smithy: GetResourcePolicy takes resourceArn (an ARN) and declares ResourceNotFoundException (httpError 404). For a service that no longer exists AWS answers ResourceNotFoundException with "Service <serviceId> cannot be found." — the fixed text is "Service " … " cannot be found." and the variable part is the bare resource id (svc-…), not the ARN that was passed in. The same id-only form is used for the other resources' not-found messages this suite exercises ("ServiceNetwork <id> cannot be found.", "Listener <id> cannot be found.", "TargetGroup <id> cannot be found.", "AccessLogSubscription <id> cannot be found.").
Emulator: echoes the caller's identifier verbatim, so GetResourcePolicy on a deleted service returns ResourceNotFoundException with "Service arn:aws:vpc-lattice:<region>:<account>:service/<serviceId> cannot be found."
Why: a client that asserts on or parses the not-found message (to extract the id, or to confirm which resource is gone) sees a different string than AWS produces, and the message varies with how the resource was addressed instead of being stable.
Fix: the not-found message construction shared by the resource-policy handlers — resolve the identifier to its resource id and format the message from the id, never from the ARN form supplied in the request.
Traces: vpc-lattice.service-policy-reads-after-delete-are-empty-until-the-service-is-gone.

Cause 4 of 4: CreateAccessLogSubscription with an S3 destination never grants the log-delivery service on the destination bucket.
AWS: Smithy: CreateAccessLogSubscription(resourceIdentifier, destinationArn) returns 201. When the destination is an S3 bucket, VPC Lattice provisions delivery by adding a resource policy statement on that bucket whose Principal.Service is delivery.logs.amazonaws.com (https://docs.aws.amazon.com/vpc-lattice/latest/ug/monitoring-access-logs.html), so a GetBucketPolicy on the destination bucket shortly after the subscription is created shows delivery.logs.amazonaws.com among the granted service principals.
Emulator: the subscription is created and reads back correctly, but the destination bucket's policy grants no service principals at all — GetBucketPolicy yields no statement with Principal.Service delivery.logs.amazonaws.com even after polling for 60 s (the check observed the granted service set [] ).
Why: a client that verifies log delivery is wired up — or that reads/merges the bucket policy VPC Lattice installed before adding its own statements — sees an unprotected, ungranted bucket and concludes delivery was never configured; any assertion that logs can actually be written fails.
Fix: the CreateAccessLogSubscription handler (and the corresponding teardown on DeleteAccessLogSubscription / cascading service-network delete) must install the delivery.logs.amazonaws.com grant on an S3 destination bucket's policy as part of creating the subscription.
Traces: vpc-lattice.service-network-delete-removes-its-access-log-subscription.

## Evidence
Cause 1 — check vpc-lattice.vpc-association-to-a-second-service-network-rejected:
  expected: ClientError ConflictException, Message == "VPC has already been associated to a service network."
  actual:   HTTP 200 {'id': 'snva-0410a8161fbdc193a', 'status': 'CREATE_IN_PROGRESS', 'arn': 'arn:aws:vpc-lattice:…:servicenetworkvpcassociation/snva-…', 'createdBy': '…'}
  assertion: "a second network association for one VPC was accepted: {...}"

Cause 2 — check vpc-lattice.delete-service-network-with-vpc-association-rejected:
  code ConflictException (correct)
  expected message: "ServiceNetwork <sn-id> has VPC(s) associated"
  actual message:   "ServiceNetwork <sn-id> has vpc(s) associated"
  assertion: "refusal message was 'ServiceNetwork sn-… has vpc(s) associated', expected 'ServiceNetwork sn-… has VPC(s) associated'"

Cause 3 — check vpc-lattice.service-policy-reads-after-delete-are-empty-until-the-service-is-gone:
  code ResourceNotFoundException (correct)
  expected message: "Service <svc-id> cannot be found."
  actual message:   "Service arn:aws:vpc-lattice:<region>:<account>:service/<svc-id> cannot be found."
  assertion: "GetResourcePolicy on the deleted service raised ('ResourceNotFoundException', 'Service arn:aws:vpc-lattice:…:service/svc-… cannot be found.'), expected ('ResourceNotFoundException', 'Service svc-… cannot be found.')"

Cause 4 — check vpc-lattice.service-network-delete-removes-its-access-log-subscription:
  expected: the destination bucket's policy grants Principal.Service delivery.logs.amazonaws.com within 60 s of CreateAccessLogSubscription
  actual:   granted service principals == [] (assertion: "the destination bucket policy grants services []")

## Steps to Reproduce
Cause 1: CreateVpc; CreateServiceNetwork twice (A and B); CreateServiceNetworkVpcAssociation(serviceNetworkIdentifier=A, vpcIdentifier=vpc) and wait for ACTIVE; then CreateServiceNetworkVpcAssociation(serviceNetworkIdentifier=B, vpcIdentifier=same vpc) — expect ConflictException "VPC has already been associated to a service network.", observe HTTP 200 with a new snva- id.

Cause 2: CreateVpc; CreateServiceNetwork; CreateServiceNetworkVpcAssociation and wait for ACTIVE; DeleteServiceNetwork(serviceNetworkIdentifier=<sn-id>) — inspect the ConflictException Message casing of "VPC(s)".

Cause 3: CreateService; PutResourcePolicy; DeleteService; once the service is gone call GetResourcePolicy(resourceArn=<service arn>) — inspect the ResourceNotFoundException Message, which should name the bare svc- id.

Cause 4: CreateBucket; CreateServiceNetwork; CreateAccessLogSubscription(resourceIdentifier=<sn-id>, destinationArn=arn:aws:s3:::<bucket>); then GetBucketPolicy(Bucket=<bucket>) and look for a statement with Principal.Service == delivery.logs.amazonaws.com.
