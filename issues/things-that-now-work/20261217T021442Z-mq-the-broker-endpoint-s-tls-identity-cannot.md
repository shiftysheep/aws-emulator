Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mq.broker-endpoint-fqdn-is-named-by-its-tls-certificate-san
Issue-Shape-Id: com.amazonaws.mq#mq
Issue-Key: mq.broker-endpoint-fqdn-is-named-by-its-tls-certificate-san|_run_probe#39|AssertionError|assert result["Status"] == "Success", (
Issue-Finder-Service: com.amazonaws.mq#mq
Issue-Trace-Services: com.amazonaws.mq#mq
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# mq: the broker endpoint's TLS identity cannot be read — the SSM-run guest Python has no _ssl module, so no TLS client can run inside the emulated VPC

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeBroker

## Description
Cause 1 of 1 — the in-VPC probe that opens TLS to each broker endpoint and reads the server certificate's subjectAltName cannot execute at all: the Python the emulator runs on the managed instance has no `_ssl` extension module.

AWS: recorded behavior only. Smithy (mq) models DescribeBroker as GET /v1/brokers/{BrokerId} returning BrokerInstances (__listOfBrokerInstance, jsonName brokerInstances) whose members carry the broker's Endpoints; the model says nothing about TLS. The recorded run shows that each endpoint URI DescribeBroker publishes is a TLS listener, and that the certificate it presents carries a subjectAltName dNSName matching the endpoint's own host under RFC 6125 — either the exact FQDN or a wildcard standing for its left-most label. The host, the ports and the certificate's names are all values of the broker under test, not fixed text.

Emulator: nothing about the certificate was observed, because the probe process died before it made a connection. The SSM command result is Status 'Failed' with the guest traceback: `File "node_guest_python.py", line 27, in _ran / exec(compile(source, name, "exec"), namespace) / File "<stdin>", line 2, in <module> / ModuleNotFoundError: No module named '_ssl'`. The failing line is the probe's `import json, socket, ssl, sys, _ssl`, so the interpreter the emulator supplies for a managed instance lacks the stdlib TLS extension; `ssl` itself is unusable there as well, since it imports `_ssl`. This is the emulator's own guest runtime (node_guest_python), not a tool of the replay runner: the script was shipped through SSM to an instance the emulator provisioned and the emulator executed it.

Why: any client workload that runs inside the emulated VPC and speaks TLS — an mq broker's openwire/amqp/stomp/mqtt/wss endpoints, the broker web console, or anything else reached over HTTPS from an instance — cannot connect. Certificate-identity behavior of the broker endpoints is therefore unverifiable and in-VPC TLS consumers are unrunnable, so a scenario that works on AWS fails for a reason unrelated to the API under test.

Fix: the guest Python runtime of the emulator's managed-instance/SSM execution component (node_guest_python), which must provide the `_ssl` extension so `ssl` is importable; and, once a TLS client can run, the TLS identity served on the endpoints DescribeBroker publishes for a broker.

Traces: mq.broker-endpoint-fqdn-is-named-by-its-tls-certificate-san (probe ended 'Failed' with ModuleNotFoundError: No module named '_ssl'). Note this is the emulator's guest runtime rather than an mq handler; it is filed under the service heading the suite lists the check under.

## Evidence
Expected (recorded AWS run): the probe runs on an instance in the broker's VPC, connects to each (host, port) taken from DescribeBroker's BrokerInstances endpoints, and prints the peer certificate's subjectAltName DNS entries; every endpoint's host matches one of those names (exact dNSName, or a wildcard covering the left-most label).

Actual (emulator): the SSM command result is Status 'Failed' with StandardError:
  Traceback (most recent call last):
    File "node_guest_python.py", line 27, in _ran
      exec(compile(source, name, "exec"), namespace)
    File "<stdin>", line 2, in <module>
  ModuleNotFoundError: No module named '_ssl'
No TLS connection was attempted and no subjectAltName was returned.

## Steps to Reproduce
1. Create an mq broker and read its endpoint URIs from DescribeBroker's BrokerInstances.
2. Launch an instance in the broker's VPC with the AmazonSSMManagedInstanceCore role and wait for it to be a managed instance.
3. Send it a command that runs Python with `import ssl` (or `import _ssl`) and opens a TLS connection to one of those endpoints, e.g. ssl.create_default_context().wrap_socket(socket.create_connection((host, port))) followed by getpeercert(binary_form=True).
4. Read the command invocation: it ends Status 'Failed' with ModuleNotFoundError: No module named '_ssl', so no TLS handshake occurs.
