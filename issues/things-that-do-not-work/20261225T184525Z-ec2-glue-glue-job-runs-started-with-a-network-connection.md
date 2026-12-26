Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__glue.glue-job-on-a-network-connection-holds-an-interface-in-its-subnet-while-it-runs ec2__glue.security-group-held-by-a-running-glue-job-interface-delete-rejected ec2__glue.spark-connect-session-url-falls-under-the-sessions-interface-endpoint-private-dns
Issue-Key: ec2__glue.glue-job-on-a-network-connection-holds-an-interface-in-its-subnet-while-it-runs|_poll#23|AssertionError|raise AssertionError(f"{what} did not settle within {budget_s:.0f}s; last {value!r}")
Issue-Key: ec2__glue.security-group-held-by-a-running-glue-job-interface-delete-rejected|_poll#35|AssertionError|raise AssertionError(f"{what} did not settle within {budget_s:.0f}s; last {value!r}")
Issue-Key: ec2__glue.spark-connect-session-url-falls-under-the-sessions-interface-endpoint-private-dns|run#50|AssertionError|assert re.fullmatch(r"[A-Za-z0-9-]+", label), (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.glue#AWSGlue
Issue-Commit: 57deee8ce87fadc6c02351306d58b04613584288

# Glue job runs started with a network connection never leave STARTING, and GetSessionEndpoint's Spark Connect URL is not one label under the sessions private-DNS zone (2 causes)

> _Note: this issue was identified against the code base at commit `57deee8ce87fadc6c02351306d58b04613584288`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetJobRun

## Description
TWO net-new root causes in the Glue side of the ec2__glue cross-service checks.

Cause 1 of 2 — a job run started on a NETWORK connection never advances past STARTING, so it never reaches a terminal JobRunState.
AWS: Smithy (com.amazonaws.glue#AWSGlue) models JobRun.JobRunState over the JobRunState enum, whose members include STARTING, RUNNING, STOPPING, STOPPED, SUCCEEDED, FAILED, TIMEOUT and ERROR; a StartJobRun-issued run transitions out of STARTING and settles in exactly one terminal state, and GetJobRun reports ExecutionTime and CompletedOn once it does. Recorded behavior: the run leaves STARTING and ends in a terminal state well inside the check's 900 s budget, which is what lets the dependent EC2 assertions (an elastic network interface held in the connection's subnet while the run is live, and DeleteSecurityGroup being refused while that interface exists) be observed and then released.
Emulator: GetJobRun keeps answering JobRunState 'STARTING' for the whole budget, with ExecutionTime 0 and no CompletedOn/ErrorMessage; the poll exhausts and the check cannot proceed to its EC2 assertions.
Why: any client that waits for a Glue job run to finish — a get_job_run poll, a waiter, a Step Functions .sync task, an EventBridge Glue Job State Change consumer — blocks forever, and nothing downstream of a job run (VPC interface lifecycle, log delivery, output tables) can be observed.
Fix: the job-run state machine behind StartJobRun/GetJobRun (the run-lifecycle state owned by the Glue job handlers) must drive runs out of STARTING to a terminal state. Note this looks like the same lifecycle fault already filed for the single-service checks in 20261224T212911Z-glue-job-runs-never-reach-a-terminal-jobrunstate.md; that issue is scoped to the `glue` service checks and the replay marked neither check below as owned by it, so the ec2__glue path stays broken when it is closed.
Traces: ec2__glue.glue-job-on-a-network-connection-holds-an-interface-in-its-subnet-while-it-runs, ec2__glue.security-group-held-by-a-running-glue-job-interface-delete-rejected.

Cause 2 of 2 — GetSessionEndpoint hands back a Spark Connect URL whose host does not sit one label under the Glue sessions private-DNS zone.
AWS: Smithy: GetSessionEndpoint output member SparkConnect (jsonName SPARK_CONNECT) is @required and targets SessionEndpoint, which carries Url, AuthToken and AuthTokenExpirationTime. The hostname shape is recorded behavior only: for a READY session the Url's scheme is `sc` and its host is exactly ONE label beneath the zone the glue sessions interface-endpoint service publishes as its PrivateDnsName — that name's labels 2-4 are `sessions`, `glue`, `<region>`, and the endpoint's wildcard DnsEntries are the single entry `*.sessions.glue.<region>.amazonaws.com`. So the host must match `<one-label>.sessions.glue.<region>.amazonaws.com`, the single leading label being the per-session value; the rest is fixed apart from the region taken from the request's endpoint.
Emulator: the returned host has 4 labels in total and does not end in the published zone at all, so it cannot be split into one label plus `*.sessions.glue.<region>.amazonaws.com`.
Why: a caller connecting through the interface endpoint resolves the session host inside the VPC via the wildcard private-DNS record; a host outside that zone resolves to nothing (or escapes to the public endpoint), so Spark Connect clients configured for a private session cannot reach the session at all.
Fix: the GetSessionEndpoint handler's SparkConnect.Url construction (the session-endpoint hostname builder), which must emit a single session label under the region's sessions.glue zone.
Traces: ec2__glue.spark-connect-session-url-falls-under-the-sessions-interface-endpoint-private-dns.

## Evidence
Cause 1: ec2__glue.glue-job-on-a-network-connection-holds-an-interface-in-its-subnet-while-it-runs — AssertionError: the job run did not settle within the budget; last GetJobRun payload {'Id': 'jr_0bd2...', 'JobName': 'sim2real-xsvc-gluenet-...', 'JobMode': 'SCRIPT', 'JobRunState': 'STARTING', 'ExecutionTime': 0, 'Timeout': 12, 'MaxCapacity': 0.0625, 'GlueVersion': '3.0', 'DPUSeconds': 0.0} — StartedOn and LastModifiedOn are identical, so the run never advanced. ec2__glue.security-group-held-by-a-running-glue-job-interface-delete-rejected — identical shape: last state 'STARTING', ExecutionTime 0, LastModifiedOn == StartedOn.

Cause 2: ec2__glue.spark-connect-session-url-falls-under-the-sessions-interface-endpoint-private-dns — AssertionError: "the session host has 4 labels and does not sit one label under '*.sessions.glue.us-west-2.amazonaws.com'". The check had already confirmed the interface endpoint reached state 'available' with PrivateDnsEnabled true and a single wildcard DnsEntry equal to the service's published PrivateDnsName, and that the session reached READY; the assertion is on the host of GetSessionEndpoint's SparkConnect.Url only.

(Run ids, job names and the region above are this run's values; the requirements are the terminal-state transition and the one-label-under-the-sessions-zone host shape.)

## Steps to Reproduce
Cause 1: create a Glue NETWORK connection on a VPC subnet, create a Python-shell job that references it, call glue.start_job_run, then poll glue.get_job_run(JobName, RunId) — the emulator reports JobRunState 'STARTING' indefinitely instead of transitioning to a terminal state.
Cause 2: create a com.amazonaws.<region>.glue interface endpoint with private DNS enabled, note the service's PrivateDnsName ('*.sessions.glue.<region>.amazonaws.com'), open a Glue session and wait for READY, then call glue.get_session_endpoint(SessionId=...) and compare SparkConnect.Url's hostname against that zone — it is not one label beneath it.
Then replay the three behavioral checks listed in trace_ids.
