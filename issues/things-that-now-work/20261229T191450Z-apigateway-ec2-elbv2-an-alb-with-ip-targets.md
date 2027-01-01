Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__ec2__elbv2.alb-ip-targets-at-an-execute-api-endpoint-serve-a-private-api-named-by-header apigateway__ec2__elbv2.alb-ip-targets-at-an-execute-api-endpoint-refuse-a-request-naming-no-private-api
Issue-Key: apigateway__ec2__elbv2.alb-ip-targets-at-an-execute-api-endpoint-serve-a-private-api-named-by-header|_poll_until#2|Timeout|time.sleep(interval_s)
Issue-Key: apigateway__ec2__elbv2.alb-ip-targets-at-an-execute-api-endpoint-refuse-a-request-naming-no-private-api|_poll_until#2|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# apigateway__ec2__elbv2: an ALB with IP targets at an execute-api interface endpoint never serves or refuses a private REST API request, so both checks are killed at their budget

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
One cause.

Cause 1 of 1: an HTTP request sent to an Application Load Balancer whose target group holds the IP addresses of an `execute-api` interface VPC endpoint never produces a response — neither the 200 AWS serves when the request names a deployed private REST API by host/`x-apigw-api-id` header, nor the refusal AWS gives when the request names no private API at all. Both checks make no observable progress and are killed at their 60 s budget.

AWS: an `execute-api` interface VPC endpoint answers on the private IPv4 addresses of its endpoint network interfaces. A request forwarded to one of those addresses that carries the API id (host `<api-id>.execute-api.<region>.amazonaws.com` or the `x-apigw-api-id` header) and matches a deployed private API's stage/route is served by that API's integration; a request that names no private API is refused by API Gateway itself (HTTP 403 with the `x-amzn-ErrorType: ForbiddenException` class and body `{"message":"Forbidden"}`), not left unanswered. Recorded behavior only for the exact body; the suite asserts the served/refused pair, not a timeout.

Emulator: the request hangs. The checks report `Error: Check timed out after 60.0s` — no status line, no body, the whole check process outlives its budget. Nothing in the ALB → endpoint-ENI → execute-api path produces a reply.

Why: a client that reaches a private API through an ALB in front of the interface endpoint — the standard pattern for exposing a private REST API to on-premises or cross-VPC callers — gets no answer at all. It cannot distinguish "API not found" (which must be a prompt 403) from a dead data path, and every such request consumes its full client timeout.

Fix: the data path that serves requests arriving on an `execute-api` interface-endpoint network interface — the endpoint's request handler and its dispatch to the private REST API's stage, plus the ALB IP-target forwarding that feeds it. The missing refusal belongs in the same handler's "no private API named" branch.

Traces: apigateway__ec2__elbv2.alb-ip-targets-at-an-execute-api-endpoint-serve-a-private-api-named-by-header (the served case) and apigateway__ec2__elbv2.alb-ip-targets-at-an-execute-api-endpoint-refuse-a-request-naming-no-private-api (the refused case). Related but not covering: open issue 20261225T071720Z-apigateway-ec2-a-private-rest-api-is-served.md, which is about a private API being served outside its VPC, not about the endpoint path answering nothing.

## Evidence
Expected: the header-named private API answers HTTP 200 with its integration's body; a request naming no private API is refused promptly with API Gateway's Forbidden refusal.
Actual: both checks report `Error: Check timed out after 60.0s` — the request never completes and no response of any kind is observed.

## Steps to Reproduce
1. Create a VPC with two subnets and an `execute-api` interface VPC endpoint.
2. Deploy a private REST API (EndpointConfiguration PRIVATE) with a stage and a resource policy admitting the endpoint.
3. Create an internal ALB with a target group of type `ip` registered with the endpoint ENIs' private addresses, and an HTTP listener forwarding to it.
4. From inside the VPC, GET the ALB's DNS name with header `x-apigw-api-id: <api-id>` — AWS answers 200; the emulator never answers.
5. Repeat without the header / with an unknown api id — AWS answers API Gateway's Forbidden refusal; the emulator never answers.
