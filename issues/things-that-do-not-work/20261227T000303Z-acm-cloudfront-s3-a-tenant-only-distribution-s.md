Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__cloudfront__s3.tenant-only-distribution-routing-endpoint-rejects-direct-viewer-request
Issue-Key: acm__cloudfront__s3.tenant-only-distribution-routing-endpoint-rejects-direct-viewer-request|_tls_handshake_rejection#29|PublishedUrlRejected|url, headers = ctx.endpoint_route(published_host_and_path)
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.s3#AmazonS3
Issue-Commit: 34c4026a07cdda1bd00efd288e7a50ea468e48ca

# acm__cloudfront__s3: a tenant-only distribution's default connection group publishes RoutingEndpoint as an unserved <d-label>.cloudfront.net host, so no viewer request can be addressed to it

> _Note: this issue was identified against the code base at commit `34c4026a07cdda1bd00efd288e7a50ea468e48ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConnectionGroup

## Description
1 cause.

Cause 1 of 1: the ConnectionGroup the emulator creates for the first tenant of a tenant-only distribution announces a RoutingEndpoint on a host the emulator does not serve, so the endpoint it publishes is not an address any client of this emulator can reach.

AWS: Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31) models GetConnectionGroup GET /2020-05-31/connection-group/{Identifier} returning ConnectionGroup, whose RoutingEndpoint member is documented as "The routing endpoint (also known as the DNS name) that is assigned to the connection group, such as d111111abcdef8.cloudfront.net." On AWS that name resolves and terminates TLS: a viewer request addressed to the routing endpoint itself, rather than to a tenant domain CNAMEd to it, completes a TCP connection and then fails the TLS handshake with SSLV3_ALERT_HANDSHAKE_FAILURE, because the edge has no certificate for that name. That differential — reachable host, refused handshake — is the behavior under test.

Emulator: the connection group reports RoutingEndpoint as a d-label host under cloudfront.net (recorded instance: ddatp4g7o3owe3.cloudfront.net). That host is not one of the emulator's own hosts, so the request is refused before it leaves the harness: "endpoint_url was given https://<routing-endpoint>/index.html (published by the emulator or built by the check): its host is not one of the emulator's own hosts". The emulator is announcing an address other than the endpoint it is reached on. The check therefore never gets to attempt a handshake and the TLS-refusal differential is unreachable. Note the mirror-image defect: sibling distribution endpoints are published as the bare loopback authority instead (see open 20261223T183118Z-cloudfront-wafv2-..., 20261221T182558Z-cloudfront-lambda-createdistribution-publishes-distribution-domainname-as-the.md, 20261126T004507Z-cloudfront-ec2-elbv2-...); none of those issues covers ConnectionGroup.RoutingEndpoint, which is a distinct published value on a distinct operation.

Why: a client that takes RoutingEndpoint and uses it as AWS documents — as the CNAME target for a tenant domain, or as a host to probe directly — gets a name that resolves to nothing in this environment. Multi-tenant routing cannot be exercised end to end: tenant domains have nothing real to point at, and the negative control (a request to the routing endpoint is refused at TLS, never reaching the origin, so the literal unsubstituted "{{TenantPath}}/index.html" canary object is never served) cannot be observed at all.

Fix: the connection-group state/serializer that mints RoutingEndpoint, together with the edge listener that must answer on it. RoutingEndpoint must keep AWS's <d-label>.cloudfront.net shape AND be an address this emulator actually serves (a per-resource listener it is reached on), and a viewer request addressed to the routing endpoint itself must be refused at the TLS handshake rather than served or left unroutable.

Traces: acm__cloudfront__s3.tenant-only-distribution-routing-endpoint-rejects-direct-viewer-request — refused at context.py _published_target before the handshake attempt. The check's earlier assertions (tenant-only distribution reports DomainName '-', the first tenant gets the default connection group with IsDefault=true, distribution/connection group/tenant all reach Deployed) all passed, so the control plane is otherwise healthy here; only the published endpoint is wrong.

## Evidence
Expected: the viewer request to <RoutingEndpoint>/index.html connects and fails TLS with reason 'SSLV3_ALERT_HANDSHAKE_FAILURE'.

Actual: the request is never issued — the published host is not served by the emulator:

  File "context.py", line 740, in endpoint_route
    return self._published_target(url, "endpoint_url"), {}
  File "context.py", line 756, in _published_target
    raise PublishedUrlRejected(...)
  simparity.published.PublishedUrlRejected: endpoint_url was given https://ddatp4g7o3owe3.cloudfront.net/index.html (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

The d-label and port are per-run values and are not part of the requirement; the requirement is that ConnectionGroup.RoutingEndpoint be a <d-label>.cloudfront.net-shaped name that this emulator answers on, and that a direct request to it be refused at the TLS handshake.

## Steps to Reproduce
1. CreateOriginAccessControl (type s3, SigningBehavior always, SigningProtocol sigv4).
2. Create an S3 bucket with all four public-access blocks on; put an object at key "{{TenantPath}}/index.html" as a canary.
3. CreateDistribution with ConnectionMode=tenant-only, the bucket's regional domain as the origin with that OAC, and an origin path of "/{{TenantPath}}"; attach a bucket policy allowing cloudfront.amazonaws.com s3:GetObject with AWS:SourceArn = the distribution ARN.
4. CreateDistributionTenant(DistributionId=<dist>, Name=<tok>-t, Domains=[{Domain: <tok>.test}], Enabled=true, ManagedCertificateRequest={ValidationTokenHost:'self-hosted'}); note ConnectionGroupId.
5. Wait for the distribution, the connection group and the tenant to all read Deployed; GetConnectionGroup(Identifier=<ConnectionGroupId>) and read RoutingEndpoint.
6. Issue an HTTPS GET to https://<RoutingEndpoint>/index.html. Expected: TLS handshake failure SSLV3_ALERT_HANDSHAKE_FAILURE from a host that resolves. Observed: the published host is not an address the emulator serves, so the request cannot be made.
