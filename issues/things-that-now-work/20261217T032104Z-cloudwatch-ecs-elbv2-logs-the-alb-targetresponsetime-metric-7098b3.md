Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__elbv2__logs.alb-target-response-time-metric-in-cloudwatch
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# cloudwatch__ecs__elbv2__logs: the ALB TargetResponseTime metric never appears in CloudWatch, so the metric scenario runs out its 600s budget

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricStatistics / GetMetricData (AWS/ApplicationELB TargetResponseTime)

## Description
Cause 1 of 1: load-balancer request traffic publishes no AWS/ApplicationELB TargetResponseTime metric.
AWS: recorded behavior only — an Application Load Balancer that forwards requests to a healthy target publishes AWS/ApplicationELB metrics (TargetResponseTime among them), dimensioned by LoadBalancer (and TargetGroup), within a couple of metric periods; the check polls CloudWatch for those datapoints.
Emulator: no datapoint ever arrives. The check's process outlived its 600s budget and was killed with no verdict, so either the requests are not counted or the AWS/ApplicationELB namespace is never populated for the balancer.
Why: a client that alarms or scales on TargetResponseTime (or any AWS/ApplicationELB metric) sees an empty metric forever — alarms stay INSUFFICIENT_DATA, target tracking never scales, and dashboards are blank, with no error to distinguish 'not published' from 'no traffic'.
Fix: the elbv2 request path's metric emission into the cloudwatch metric store (the component that publishes AWS/ApplicationELB datapoints for forwarded requests).
Traces: cloudwatch__ecs__elbv2__logs.alb-target-response-time-metric-in-cloudwatch

## Evidence
cloudwatch__ecs__elbv2__logs.alb-target-response-time-metric-in-cloudwatch:
  Error: the check timed out: its process outlived its 600s budget and was killed
  Expected: after requests are served through the ALB, CloudWatch returns TargetResponseTime datapoints in namespace AWS/ApplicationELB dimensioned by the load balancer.
  Actual: no datapoint is ever returned; the check reaches no verdict inside 600s.

## Steps to Reproduce
1. Stand up an ALB with a target group backed by a running ECS service and confirm the target is healthy.
2. Send requests through the load balancer's DNS name.
3. Poll CloudWatch GetMetricStatistics for AWS/ApplicationELB TargetResponseTime with the LoadBalancer dimension — no datapoints are ever published.
