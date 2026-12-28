Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__elbv2.sni-match-incompatible-with-the-client-fails-the-handshake-rejected acm__elbv2.sni-selects-only-among-certificates-matching-the-hostname
Issue-Key: acm__elbv2.sni-match-incompatible-with-the-client-fails-the-handshake-rejected|_wait_for#12|AssertionError|raise AssertionError(f"timed out waiting for {what}; last observed {last!r}")
Issue-Key: acm__elbv2.sni-selects-only-among-certificates-matching-the-hostname|_wait_for#12|AssertionError|raise AssertionError(f"timed out waiting for {what}; last observed {last!r}")
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: dcff63fc4924675e21a147f37afe299c94da9c40

# acm__elbv2: the HTTPS listener's SNI data plane never settles — both SNI checks get exactly one handshake before their budget is gone, so SNI certificate selection is never confirmed

> _Note: this issue was identified against the code base at commit `dcff63fc4924675e21a147f37afe299c94da9c40`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddListenerCertificates

## Description
Cause 1 of 1: an ALB HTTPS listener carrying SNI certificates does not become steadily serviceable inside a check's time budget — the control-plane setup plus the first TLS handshake consumes it all, so none of the SNI selection behaviour each check grades is ever reached. Failing check ids: acm__elbv2.sni-match-incompatible-with-the-client-fails-the-handshake-rejected, acm__elbv2.sni-selects-only-among-certificates-matching-the-hostname.

AWS: recorded behavior only for the TLS data plane (the Smithy model covers only the control plane: AddListenerCertificates takes ListenerArn + Certificates and answers Certificates, with CertificateNotFound/ListenerNotFound/TooManyCertificates as its modeled 400s; there is no modeled shape for which certificate a handshake is shown). AWS documents the behaviour in the Application Load Balancer 'HTTPS listener certificates' guide the two checks cite: once a certificate is added to a listener's certificate list, every subsequent TLS handshake carrying a matching SNI name is promptly and repeatedly served the matching certificate — an ECDSA match is preferred for a client that accepts both key types, an unmatched SNI name falls back to the listener's default certificate, and an SNI name that matches only certificates whose key type the client cannot use ends the handshake with a close alert (no certificate, no fallback to the usable default). The recordings show these outcomes repeating on consecutive connections within seconds of AddListenerCertificates returning.

Emulator: the listener's address does answer one TLS handshake, and that single handshake presents a certificate of the expected key type, but the check's remaining time is already exhausted at that point, so the required three consecutive identical handshakes are never observed. Both checks die in their FIRST _settled() call with an observation streak of length one:
  - sni-match-incompatible-...: `AssertionError: timed out waiting for SNI '<host>' to present its ECDSA certificate to an ECDSA client; last observed [('presented', <serial>, 'ECDSA')]`
  - sni-selects-only-...: `AssertionError: timed out waiting for SNI '<host>' to present the one matching RSA certificate; last observed [(<serial>, 'RSA')]`
In both messages the fixed text is the harness's `timed out waiting for ... last observed`; the host label, the serial and the key kind are per-run values. A one-element streak means exactly one handshake was attempted before the deadline derived from the check's remaining time had already passed — i.e. the ACM imports, security group, CreateLoadBalancer + wait-for-active, CreateListener and AddListenerCertificates consumed the whole budget. Hypothesis: the load balancer's transition to State.Code=active and/or the first availability of its published HTTPS address is paced far more slowly than the emulator needs to be, since neither the model nor the recording requires any provisioning delay.

Why: a client that depends on an ALB serving its SNI certificate list gets a load balancer that is effectively unusable for the duration of a normal test or deployment step — the ECDSA-preference rule, the default-certificate fallback for unmatched names, and the handshake refusal when SNI matches only an unusable key type can none of them be exercised. Anything that reconfigures certificates and then verifies the served chain (cert rotation, mTLS bring-up, multi-tenant SNI) stalls rather than converging.

Fix: the ELBv2 load-balancer/listener lifecycle and the HTTPS data plane behind it — CreateLoadBalancer should reach State.Code=active and CreateListener/AddListenerCertificates should make the published address serve TLS promptly, and repeated handshakes against the same SNI name must be served steadily (same certificate on consecutive connections) rather than only once.

Traces: acm__elbv2.sni-match-incompatible-with-the-client-fails-the-handshake-rejected, acm__elbv2.sni-selects-only-among-certificates-matching-the-hostname. Related open issues describe the HTTPS listener answering nothing at all (20261207T112603Z-acm-ec2-elbv2-iam-lambda-route53-reopens-an-active-alb-s-https-listener-still.md) and the DNSName being published on an unserved authority (20261206T204249Z-elbv2-3-net-new-causes-createloadbalancer-publishes-dnsname.md); neither covers this: here the published address DOES complete a TLS handshake and presents a plausible certificate, and the divergence is that the listener does not stay serviceable long enough inside the budget for SNI selection to be graded.

## Evidence
Suite report, ### acm__elbv2 (13/15, 2 failed):

[mismatch] acm__elbv2.sni-match-incompatible-with-the-client-fails-the-handshake-rejected
  check_..._rejected.py line 217 in _settled -> _wait_for
  AssertionError: timed out waiting for SNI 'app-6f39bfe55e43.example.com' to present its ECDSA certificate to an ECDSA client; last observed [('presented', 64386712660800249744143074493373318405159702725, 'ECDSA')]

[mismatch] acm__elbv2.sni-selects-only-among-certificates-matching-the-hostname
  check_..._hostname.py line 215 in _settled -> _wait_for
  AssertionError: timed out waiting for SNI 'app-53b271c36655.example.com' to present the one matching RSA certificate; last observed [(193917686010880290643497818313355098062609035741, 'RSA')]

Expected (AWS, per the ALB HTTPS-listener-certificates behaviour the checks replay): three consecutive handshakes for the SNI name each present the matching listed certificate — the ECDSA one for an ECDSA-only client, the single matching RSA one for a client accepting either key type — and the later phases then show the default certificate for an unmatched SNI name, a close-alert refusal (no certificate) for an RSA-only client whose SNI matches only an ECDSA certificate, and ECDSA preference once both key types are listed.

Actual (emulator): one handshake is served, of the expected key type, and the streak of observations stops at a single entry because the check's remaining time is already spent; `_settled` never collects the three consecutive results it needs, and the later phases of both checks are never executed. Hosts, ports, certificate serials and name labels in the quoted messages are per-run values, not requirements; the requirement is that repeated handshakes for a listed SNI name converge promptly on the matching certificate.

## Steps to Reproduce
1. acm: ImportCertificate three self-signed one-host certificates — a default for `default-<label>.example.com` and two for `app-<label>.example.com` (one RSA, one ECDSA).
2. ec2: create a VPC security group allowing tcp/443 from the client.
3. elbv2: CreateLoadBalancer (Type=application, Scheme=internet-facing, two subnets), poll DescribeLoadBalancers until State.Code=active.
4. elbv2: CreateListener Protocol=HTTPS Port=443 SslPolicy=ELBSecurityPolicy-TLS13-1-2-2021-06 Certificates=[default], DefaultActions=[fixed-response 200].
5. elbv2: AddListenerCertificates with the certificate matching `app-<label>.example.com`.
6. Open TLS 1.2 connections to the published DNSName:443 with server_hostname=`app-<label>.example.com`, once with ECDHE-ECDSA-AES128-GCM-SHA256 only and once with ECDHE-RSA-AES128-GCM-SHA256 only, and read the presented certificate's serial and key type on three consecutive connections.
7. Observe that steps 1-5 plus the first handshake consume the whole per-check budget, so the three consecutive observations never complete and the subsequent phases (unmatched-SNI fallback to the default, close-alert refusal for the incompatible key type, ECDSA preference after adding the second match) are never reached.
