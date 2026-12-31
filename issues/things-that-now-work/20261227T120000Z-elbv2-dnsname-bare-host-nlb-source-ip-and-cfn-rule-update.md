Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2.internal-alb-and-nlb-publish-bare-regional-dns-names elbv2.deep-elbv2-2-nlbwire-preserve-client-ip-disabled-sources-from-nlb-eni elbv2.deploy-elbv2-1-rule-update-tg-replace-deletion-protection
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2.internal-alb-and-nlb-publish-bare-regional-dns-names|_bare_host#9|AssertionError|assert not re.search(r"[:/@?#\s]", host), f"{label} DNSName is not a bare host: {host!r}"
Issue-Key: elbv2.deep-elbv2-2-nlbwire-preserve-client-ip-disabled-sources-from-nlb-eni|_poll_until#26|Timeout|time.sleep(interval_s)
Issue-Key: elbv2.deploy-elbv2-1-rule-update-tg-replace-deletion-protection|_wait_stack#39|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# elbv2: DNSName is published as the served host:port rather than a bare regional host name, an NLB with preserve_client_ip disabled produces no observable backend exchange, and a CloudFormation rule update that replaces a target group under deletion protection never settles

> _Split out of `20261217T011029Z-elbv2-8-net-new-causes-dnsname-published-as.md`, whose other five causes (DescribeTags on a listener's default rule, the reserved-name refusal wording, AlpnPolicy on a non-secure listener, the ALB-target listener-port rule and the CRLF line endings of the load balancer's own error page) are fixed and whose report now sits under `things-that-now-work`. Each cause's replay key is carried here so a later scan keeps tracking it._

## Operation
CreateLoadBalancer

## Resolution

Cause 2 is IMPLEMENTED. Causes 1 and 3 are closed without a code change, each for the reason stated under it: cause 1 needs a change to the read-only core, and cause 3 names no divergence this emulator's own driving of the same sequence reproduces.

## Description

Cause 1 of 3 — DECLINED, blocked on the core. `LoadBalancer$DNSName` is published as the `host:port` this emulator serves the load balancer at (e.g. `127.0.0.1:39917`) rather than as the bare regional host name AWS publishes (`internal-<name>-<id>.<region>.elb.amazonaws.com` for an internal balancer, `<name>-<id>.<region>.elb.amazonaws.com` for an internet-facing one). The check asserts only the SHAPE: a bare host, with no colon and no port.

  Why it is not fixed: the name Elastic Load Balancing's form gives the load balancer is already minted and stored beside the address (`services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/src/state.rs`, `LoadBalancerRecord::published_host`), and this emulator's own resolvers answer it with the load balancer's node addresses. What cannot be done from inside the emulator is make that NAME reachable: the core assigns the port of every socket it opens and offers no way to ask for the port a listener's scheme implies (`vendor/server/src/listeners.rs`, `Listeners::tcp_plaintext` and the `serve_native` bind beneath it), and the behavioural harness accepts a published address only when its host is one of the emulator's own ("its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>", recorded in `20261206T204249Z-elbv2-3-net-new-causes-createloadbalancer-publishes-dnsname.md`, filed when this member did carry a bare `<name>-<id>.<region>.elb.localhost` name). Publishing a bare host again therefore makes the whole Application and Network data plane unreachable to every check that dials this member.

  Required core change: a core listener that can be opened on a REQUESTED port (so a load balancer can be served at the port its listener declares), or a core-owned name front door that resolves a service-published host name to the resource listener behind it. Until one exists, the published member can be a dialable address or a bare name, not both.

Cause 2 of 3 — FIXED. An NLB whose target group has `preserve_client_ip.enabled` = false now forwards to the instance target from the NLB's own node address in the target's subnet, and the target OBSERVES that connection; with the attribute enabled it observes the client's own address.

  What it implements: a load balancer does not hand a target the client's connection — it opens one of its own — and the address a registered target observes that connection coming from is the client's own where the target group preserves the client IP ("indicates whether client IP preservation is enabled", `TargetGroupAttribute$Key`) and the address of the load balancer's own node in the target's subnet where it does not. An Application Load Balancer's targets never observe the client, which is what `X-Forwarded-For` carries; a Gateway Load Balancer's appliance is handed the client's own packet.

  Where it lives: `.../src/state/node_source_address.rs` is the one reading of the question (which groups preserve it, and which node address the connection comes from, read off the account's EC2 inventory at the instant it is opened); the `forward` (`src/service/instance_target.rs`) and the periodic health check (`src/state/host_counts.rs`) both pass that source into the one reading of what stands behind a registration (`src/state/target_servers.rs`). The source reaches a workload another service started through `ServesHttp::serve_from`, and an instance guest's own program server through the shared serving layer (`services/common/src/posix_shell_session/served_programs.rs`, which now sets the address a handler reads off its connection from the request it is handed). The guest's own server LOGS the request the load balancer forwarded, naming that address as the line's first field (`services/service-com-amazonaws-ec2-amazonec2/src/state/guest_services.rs`, `record_instance_guest_request`), which is where a caller reads back who reached the workload.

  Pinned by `.../tests/all/target_observes_the_connection_source.rs`.

Cause 3 of 3 — DECLINED, no divergence this evidence places in this emulator. A CloudFormation deployment that updates a listener rule to replace a target group, with deletion protection on the load balancer, exhausts the check's 60 s budget in `_wait_stack`; the recorded run completes the update within budget.

  Why it is not fixed: the replay exposes no divergence other than the timeout — no status, code or message differs — and the same sequence IS served in-crate. `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/elbv2_stack_replacement_and_deletion_protection.rs` deploys an ALB with a listener, two rules and a replaced target group under `deletion_protection.enabled`, reads the whole update back through both services' own APIs and at the address the load balancer published, and settles every operation well inside its own backstop. What the check waits on is therefore something that deployment does not exercise, and it is not identifiable from this issue's evidence alone.

## Evidence
Cause 1: DescribeLoadBalancers -> DNSName '127.0.0.1:39917'; expected a bare host (assertion: "ALB DNSName is not a bare host"). The host and port vary per run; the requirement is the shape.
Cause 2: 'Check timed out after 60.0s' — no backend exchange observed.
Cause 3: 'Check timed out after 60.0s' — the stack update never settled.

## Steps to Reproduce
1. CreateLoadBalancer(Scheme='internal') for an Application and a Network load balancer, and read `DNSName` from the create and from DescribeLoadBalancers (cause 1).
2. Create an NLB with a TCP listener and an `instance` target group carrying `preserve_client_ip.enabled` = false, send a connection through the listener, and ask the target which address it was reached from (cause 2).
3. Deploy the CloudFormation stack of `elbv2.deploy-elbv2-1-rule-update-tg-replace-deletion-protection`, then update the rule so the target group is replaced while the load balancer carries deletion protection, and poll DescribeStacks (cause 3).
