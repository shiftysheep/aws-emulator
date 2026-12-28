Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2.desync-mitigation-strictest-blocks-ambiguous-framing-before-the-target
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2.desync-mitigation-strictest-blocks-ambiguous-framing-before-the-target|_drain#43|Timeout|got = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: e3e6cd7c7a446cbceb7ff09e5e2f50003feb5d84

# elbv2: routing.http.desync_mitigation_mode=strictest is unobservable — the ALB data plane never answers the ambiguously framed POST, so neither the 400 refusal nor the withheld invocation is produced (check killed at the 60 s ceiling)

> _Note: this issue was identified against the code base at commit `e3e6cd7c7a446cbceb7ff09e5e2f50003feb5d84`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyLoadBalancerAttributes

## Description
One net-new root cause, grounded in the only elbv2 failure this replay leaves unmarked (every other elbv2 failure in the run is marked OWNED or ALREADY FILED).

Related open filing, named here so a fixer can correlate rather than re-discover: 20261116T083232Z-elbv2-2-net-new-causes-the-alb-data.md. That issue describes the same scenario but its stored replay key is `elbv2.desync-mitigation-strictest-blocks-ambiguous-framing-before-the-target|_drain#38|Timeout|got = sqs.receive_message(` — i.e. it was recorded with the failure pinned inside the SQS side-channel drain. This run's failure carries no frame at all (the bare suite ceiling), so the replay report does NOT mark the check as owned by it and it is filed here. The failure is not a refusal — no error code and no non-2xx was returned — so this is reported as a no-response defect, not as a reopened refusal.

Cause 1 of 1: with routing.http.desync_mitigation_mode=strictest the ALB never answers an ambiguously framed request at all, so the attribute has no observable effect on the data plane. Failing check id: elbv2.desync-mitigation-strictest-blocks-ambiguous-framing-before-the-target.
AWS: Smithy (elasticloadbalancingv2, ElasticLoadBalancing_v10) LoadBalancerAttribute.Key documents, under "supported by only Application Load Balancers", `routing.http.desync_mitigation_mode` — "Determines how the load balancer handles requests that might pose a security risk to your application. The possible values are monitor, defensive, and strictest. The default is defensive." The wire effect is recorded behavior only: under `monitor`, a raw `POST /<path> HTTP/1.1` with `Content-Length` + body, and the identical bytes additionally carrying `Transfer-Encoding: chunked` alongside `Content-Length` (the request-smuggling vector: two mutually exclusive framing headers), are both forwarded — each returns a status line ending `200 OK` with the registered target's own response body, and each produces exactly one target invocation. After ModifyLoadBalancerAttributes sets the key to `strictest` (and DescribeLoadBalancerAttributes echoes `strictest`), the ambiguously framed POST is answered by the load balancer itself with exactly the status line `HTTP/1.1 400 Bad Request` (fixed text; it carries no variable part) and the target is NOT invoked — zero invocations observed on the target's own side channel over a window calibrated from the latency a compliant POST needed on the same wiring — while a compliant POST over the same listener in the same instant still returns 200 with the target's body. Restoring `monitor` forwards the identical ambiguous bytes again, proving the refusal is attributable to the mode alone.
Emulator: none of that is observed. The replay detail is the bare `Error: Check timed out after 60.0s` — the emulator never produced any response for the request the check was polling. Every step preceding the first data-plane poll is a control-plane call that would surface its own ClientError rather than hang (CreateQueue, VPC/IGW/subnets/SG, IAM role, CreateFunction + a direct Invoke verified on the side channel, CreateLoadBalancer + wait-for-active, CreateTargetGroup(TargetType=lambda), lambda AddPermission, RegisterTargets, CreateListener, then ModifyLoadBalancerAttributes/DescribeLoadBalancerAttributes which assert the round trip), so the emulator is blocked in the raw-socket poll against the published DNSName (or in the Lambda side-channel collect that immediately follows it) and no bytes ever come back. Consequently the `HTTP/1.1 400 Bad Request` status line, the effect-absent leg (zero target invocations behind a 400), the same-instant compliant-POST positive control, and the restore-to-monitor leg are all unproduced.
Why: a client that sets desync_mitigation_mode=strictest is buying protection against HTTP request smuggling. Against the emulator the setting has no observable consequence whatsoever: a request AWS answers 400 and never forwards yields no answer at all, so application code and tests cannot distinguish "ambiguous framing rejected at the load balancer" from "ambiguous framing silently forwarded to the target". Anything validated against the emulator can ship with a smuggling path open, and a client that waits on the load balancer's own 400 hangs instead of receiving it.
Fix: the ALB data-plane request path — the raw HTTP listener that must accept a connection on the load balancer's published DNSName, parse HTTP/1.1 request framing, and apply the load balancer's stored `routing.http.desync_mitigation_mode` before forwarding (answering `HTTP/1.1 400 Bad Request` itself under `strictest`, forwarding under `monitor`) — together with the lambda-target forwarding path that must invoke the registered function and return its response as the listener's answer.
Traces: elbv2.desync-mitigation-strictest-blocks-ambiguous-framing-before-the-target (mismatch, `Check timed out after 60.0s`).

## Evidence
Replay of suite simparity-behavioral-aws-v1: total 666/775 passed (85.9%); elbv2 314/345, 31 failed. 30 of the 31 elbv2 failures are marked OWNED/ALREADY FILED; the one below is unmarked.

[mismatch] elbv2.desync-mitigation-strictest-blocks-ambiguous-framing-before-the-target
  Error: Check timed out after 60.0s

Expected (real AWS):
- routing.http.desync_mitigation_mode=monitor: raw `POST /<probe> HTTP/1.1` with `Content-Length: 8` + body -> status line ending `200 OK`, body = the target's own body; the identical bytes with `Content-Length: 8` AND `Transfer-Encoding: chunked` (body `0\r\n\r\n`) -> also `200 OK` with the target's body; each produces exactly one target invocation on the side channel.
- routing.http.desync_mitigation_mode=strictest (DescribeLoadBalancerAttributes echoes `strictest`): the identical ambiguous POST -> exactly the status line `HTTP/1.1 400 Bad Request`, repeatably (3/3), with ZERO target invocations (ApproximateNumberOfMessages=0 and ApproximateNumberOfMessagesNotVisible=0 on the side channel) held for max(15 s, 3x the latency the compliant POST just needed on the same wiring); a compliant POST in the same instant -> `200 OK` with the target's body and exactly one invocation.
- Restoring `monitor`: the identical ambiguous POST -> `200 OK` with the target's body again.

Actual (emulator): no response at all. The check is killed at the suite's 60 s ceiling while polling the published DNSName, so neither the 400 status line nor the zero-invocation effect-absent leg nor the positive control is ever produced.

The DNS name, the per-run probe path, the function/queue/role names and the measured latency are per-run values and are not part of the requirement. The status line `HTTP/1.1 400 Bad Request` (entirely fixed text), the 200 status for the compliant POST, and the zero-invocation effect under `strictest` are.

## Steps to Reproduce
1. Create an SQS queue; a VPC (DNS support + hostnames on) with an internet gateway and public subnets in two AZs; a security group open on TCP 80; an IAM role for Lambda allowing sqs:SendMessage; and a Python Lambda whose handler sends {"path": event["path"], "method": event["httpMethod"], "request_id": context.aws_request_id} to that queue BEFORE returning {"statusCode": 200, "statusDescription": "200 OK", "isBase64Encoded": false, "headers": {"Content-Type": "text/plain"}, "body": "TARGET-REACHED"}.
2. Control: lambda Invoke the function directly with {"path": "/direct", "httpMethod": "POST"} and confirm the side-channel message arrives — the artifact and its side channel work before any load balancer is involved.
3. CreateLoadBalancer(Scheme=internet-facing, those subnets, that SG); wait for State=active. CreateTargetGroup(TargetType="lambda"); lambda AddPermission for elasticloadbalancing.amazonaws.com with SourceArn=<target group arn>; RegisterTargets(Targets=[{"Id": <function arn>}]); CreateListener(Port=80, Protocol=HTTP, DefaultActions=[forward -> that group]).
4. ModifyLoadBalancerAttributes(routing.http.desync_mitigation_mode=monitor); assert DescribeLoadBalancerAttributes echoes `monitor`. On a raw socket to <DNSName>:80 send a compliant POST (`Content-Length` + body, `Connection: close`) — expect a status line ending `200 OK` with body `TARGET-REACHED` and one side-channel message. Drain the queue, then send the ambiguous POST (`Content-Length: 8` together with `Transfer-Encoding: chunked`, body `0\r\n\r\n`) — expect the same `200 OK`/`TARGET-REACHED` and one side-channel message.
5. ModifyLoadBalancerAttributes(routing.http.desync_mitigation_mode=strictest); assert the Describe echo. Drain the queue. Send the identical ambiguous POST three times: expect exactly `HTTP/1.1 400 Bad Request` each time, and ZERO messages on the queue (both ApproximateNumberOfMessages and ApproximateNumberOfMessagesNotVisible == 0) held for max(15 s, 3x the compliant POST's measured side-channel latency). Send a compliant POST in the same instant: expect `200 OK`/`TARGET-REACHED` and exactly one message.
6. ModifyLoadBalancerAttributes(routing.http.desync_mitigation_mode=monitor) and resend the identical ambiguous POST: expect `200 OK`/`TARGET-REACHED` and one side-channel message.
Observed on the emulator: the raw socket gets no answer at all and the check is killed at the 60 s ceiling, so no step from 4 onward reaches a verdict.
7. Re-replay elbv2.desync-mitigation-strictest-blocks-ambiguous-framing-before-the-target.
