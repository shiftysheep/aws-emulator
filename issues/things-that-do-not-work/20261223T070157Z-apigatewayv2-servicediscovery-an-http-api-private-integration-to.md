Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__servicediscovery.cloud-map-private-integration-routes-only-to-healthy-instances
Issue-Key: apigatewayv2__servicediscovery.cloud-map-private-integration-routes-only-to-healthy-instances|_until_only#40|AssertionError|raise AssertionError(f"{what}: never {run} answers in a row from port {port}; "
Issue-Finder-Service: com.amazonaws.servicediscovery#Route53AutoNaming_v20170314
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.servicediscovery#Route53AutoNaming_v20170314
Issue-Commit: 82902cd86b2716e5c1975167976af1eba9b88abe

# apigatewayv2__servicediscovery: an HTTP API private integration to a Cloud Map service never serves a request — the invoke URL refuses every connection, so healthy-only routing is unobservable (1 cause)

> _Note: this issue was identified against the code base at commit `82902cd86b2716e5c1975167976af1eba9b88abe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateIntegration

## Description
Cause 1 of 1: an HTTP API route whose integration is IntegrationType=HTTP_PROXY, ConnectionType=VPC_LINK and IntegrationUri=<a Cloud Map service ARN> is created and deployed successfully, but the API's published invoke URL answers nothing at all on the data plane — the connection itself fails, so the request never reaches (or is never synthesised from) the registered Cloud Map instances. Failing check: apigatewayv2__servicediscovery.cloud-map-private-integration-routes-only-to-healthy-instances.

AWS: Smithy (com-amazonaws-apigatewayv2): CreateIntegration POST /v2/apis/{ApiId}/integrations (201) accepts IntegrationType (enum, includes HTTP_PROXY), ConnectionType (enum, includes VPC_LINK), ConnectionId and IntegrationUri (UriWithLengthBetween1And2048); the model places no further constraint on IntegrationUri, and AWS documents a Cloud Map service ARN as a legal private-integration target (http-api-develop-integrations-private). Recorded behavior for the data plane: an unsigned GET to the $default stage's invoke URL + the route path is answered HTTP 200 with the backend's own body by one of the instances DiscoverInstances reports HEALTHY for the integration's Cloud Map service; the set of instances that may answer follows the service's registered instances and their custom health status (RegisterInstance / UpdateInstanceCustomHealthStatus), converging so that an instance marked UNHEALTHY stops answering and answers again once marked HEALTHY. No error code or non-2xx status is part of this contract — the contract is that the invoke URL answers at all.

Emulator: every control-plane call in the scenario succeeded (CreateVpcLink reaching AVAILABLE, CreateHttpNamespace, CreateService, RegisterInstance, CreateApi, CreateIntegration, CreateRoute, CreateStage(AutoDeploy)), but each GET to the invoke URL built from the API's ApiEndpoint + stage + route path returned no HTTP answer whatsoever: `_served_port` saw status None (an OSError on the connection) for twelve consecutive attempts across the whole wait window, failing with `AssertionError: with one instance registered: never 5 answers in a row from port 8080; last answers [None, None, None, None, None, None, None, None, None, None, None, None]`. Because not one request is answered, the first leg of the check never passes and the subsequent legs — the second instance beginning to answer, the UNHEALTHY instance converging to zero answers, and its return to service after it is marked HEALTHY again — are never reached at all.

Why: a client that deploys an HTTP API in front of a Cloud Map service — the standard pattern for service discovery behind API Gateway — gets no response from its API. It cannot distinguish "my integration is misconfigured" from "the gateway is not serving", there is no HTTP status or error code to key on, and the load-balancing/health-filtering behaviour the whole integration exists for (route only to instances DiscoverInstances reports HEALTHY) cannot be exercised, so nothing built on it can be tested against the emulator.

Fix: the apigatewayv2 execute-api data-plane front door and the HTTP_PROXY/VPC_LINK integration dispatch — the component that resolves a route's integration, resolves a Cloud Map service ARN IntegrationUri to the service's currently HEALTHY instances (AWS_INSTANCE_IPV4/AWS_INSTANCE_PORT attributes), forwards the request to one of them and returns its response. Either the invoke address published in ApiEndpoint is not a host/port the emulator actually accepts connections on, or the data plane has no handler bound for this integration shape; both belong in that front door plus the integration dispatcher, not in the control-plane handlers (which all answered correctly here).

Related open issues that do NOT cover this cause (they concern WebSocket upgrades, custom-domain hostnames, AWS_PROXY/Lambda routes or the shape of the published ApiEndpoint rather than an HTTP_PROXY VPC_LINK integration to a Cloud Map service): 20261121T045409Z-apigatewayv2-iam-lambda-apigatewayv2-http-api-the-invoke-address-published-for.md, 20261213T184451Z-apigatewayv2-2-net-new-causes-four-execute-api.md, 20261220T040007Z-apigatewayv2-cloudformation-api-apiendpoint-getapi-and-fn-getatt.md. If the published ApiEndpoint turns out to be the root cause, this check is the Cloud-Map private-integration consequence of it and still needs the integration dispatch to land before it can pass.

Traces: apigatewayv2__servicediscovery.cloud-map-private-integration-routes-only-to-healthy-instances (assertion at check line 354 -> _until_only at line 142).

## Evidence
Expected (AWS): GET <ApiEndpoint>/$default/whoami returns HTTP 200 with a JSON body from the backend instance registered in the Cloud Map service ({"port": <registered AWS_INSTANCE_PORT>, "path": "/whoami"}), served only by instances DiscoverInstances reports HEALTHY; after UpdateInstanceCustomHealthStatus(Status=UNHEALTHY) on one instance the API converges to serving only the other, and the instance is served again after Status=HEALTHY.

Actual (emulator): every GET to that URL fails at the connection (no HTTP status, no error code, no body). The check records twelve consecutive `None` answers:

  File "check_apigatewayv2__servicediscovery_cloud_map_private_integration_routes_only_to_healthy_instances.py", line 354, in run
    _until_only(ctx, url, _PORTS[0], 5, "with one instance registered")
  File "...", line 142, in _until_only
    raise AssertionError(f"{what}: never {run} answers in a row from port {port}; "
  AssertionError: with one instance registered: never 5 answers in a row from port 8080; last answers [None, None, None, None, None, None, None, None, None, None, None, None]

(`None` is the check's encoding for "the connection itself failed" — see _get()'s `except OSError: return None`. Ports 8080/8081 and the sample interval are the check's fixture values, not part of the requirement; the requirement is that the invoke URL answer 200 from a registered healthy instance.)

All preceding control-plane calls succeeded: the VPC link reached AVAILABLE, the Cloud Map namespace/service ids matched ns-[a-z0-9]{16} / srv-[a-z0-9]{16}, the service ARN matched arn:aws:servicediscovery:<region>:<account>:service/<service-id>, RegisterInstance's operation reached SUCCESS, and ApiId/IntegrationId matched their shapes — so the divergence is isolated to the data plane.

## Steps to Reproduce
1. Create a VPC with two subnets and two security groups; launch a backend instance serving HTTP on two ports (ec2 RunInstances with UserData).
2. apigatewayv2 CreateVpcLink(SubnetIds=<the two subnets>, SecurityGroupIds=[<link sg>]) and wait for VpcLinkStatus=AVAILABLE.
3. servicediscovery CreateHttpNamespace, then CreateService(NamespaceId=<ns>, HealthCheckCustomConfig={}); note the service ARN.
4. servicediscovery RegisterInstance(ServiceId=<srv>, InstanceId="port-8080", Attributes={AWS_INSTANCE_IPV4: <instance private ip>, AWS_INSTANCE_PORT: "8080"}) and wait for the operation to reach SUCCESS.
5. apigatewayv2 CreateApi(ProtocolType=HTTP); CreateIntegration(IntegrationType=HTTP_PROXY, IntegrationMethod=GET, ConnectionType=VPC_LINK, ConnectionId=<vpc link id>, IntegrationUri=<the Cloud Map service ARN>, PayloadFormatVersion="1.0"); CreateRoute(RouteKey="GET /whoami", Target=integrations/<integration id>); CreateStage(StageName="$default", AutoDeploy=true).
6. Issue an unsigned GET to <ApiEndpoint>/whoami on the $default stage.
   Expected: HTTP 200 with the registered instance's JSON body. Actual: the connection fails — no HTTP response at all, repeatedly, for the whole wait window.
7. (Blocked by step 6, part of the same contract) RegisterInstance a second instance on port 8081, confirm it also answers; UpdateInstanceCustomHealthStatus(InstanceId="port-8080", Status=UNHEALTHY) and confirm requests converge to only the healthy instance; set it back to HEALTHY and confirm it is served again.
