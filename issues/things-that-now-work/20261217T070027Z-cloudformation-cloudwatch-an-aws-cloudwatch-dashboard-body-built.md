Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudwatch.deploy-dashboard-body-from-join-and-sub-is-served-at-its-full-resolved-length cloudformation__cloudwatch.deploy-dashboard-body-widget-wider-than-the-grid-rejected-and-rolled-back
Issue-Key: cloudformation__cloudwatch.deploy-dashboard-body-from-join-and-sub-is-served-at-its-full-resolved-length|run#15|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__cloudwatch.deploy-dashboard-body-widget-wider-than-the-grid-rejected-and-rolled-back|run#13|AssertionError|assert status == "ROLLBACK_COMPLETE", f"stack with a 25-column widget ended {status!r}"
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# cloudformation__cloudwatch: an AWS::CloudWatch::Dashboard body built by Fn::Join fails to create, and a 25-column widget is accepted instead of rolling the stack back

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two net-new root causes in the AWS::CloudWatch::Dashboard resource handler: a dashboard whose DashboardBody comes from an intrinsic function fails to create, and a body CloudWatch must reject is accepted.

Cause 1 of 2: a DashboardBody produced by Fn::Join (and Fn::Sub) does not deploy.
AWS: DashboardBody is a string property, so an Fn::Join over chunks (resolving to an 8,193-byte body of text widgets) and an Fn::Sub carrying ${AWS::Region} (resolving to a 20,000-byte body) both deploy: the Board resource reaches CREATE_COMPLETE, the stack reaches CREATE_COMPLETE, Ref returns the dashboard name, ListDashboards shows it, and GetDashboard serves the resolved body byte for byte. (Documented at aws-resource-cloudwatch-dashboard and intrinsic-function-reference-sub; the byte-for-byte round trip is recorded behavior.)
Emulator: the Fn::Join stack ends ROLLBACK_COMPLETE — the Board resource goes CREATE_FAILED then DELETE_COMPLETE — so the dashboard is never created and the Sub leg is never reached. Hypothesis: the resolved intrinsic value is not handed to PutDashboard as a plain string, or a body-size ceiling is applied to the resolved value.
Why: every template that assembles a dashboard body with Fn::Join/Fn::Sub (the normal way to interpolate a region or account into widgets) rolls the whole stack back, so no such stack can be deployed against the emulator.
Fix: the AWS::CloudWatch::Dashboard create handler — resolve the DashboardBody intrinsic to the string PutDashboard takes, with no extra length ceiling.
Traces: cloudformation__cloudwatch.deploy-dashboard-body-from-join-and-sub-is-served-at-its-full-resolved-length.

Cause 2 of 2: a dashboard whose widget is 25 grid columns wide is accepted.
AWS: the dashboard grid is 24 columns, so a widget with width 25 is refused by CloudWatch and the stack rolls back: the Board resource goes CREATE_FAILED then DELETE_COMPLETE, the stack ends ROLLBACK_COMPLETE, the CREATE_FAILED reason is 'Resource handler returned message: "The dashboard body is invalid, there are 1 validation errors:\n[{"dataPath":"/widgets/0/width","message":"Should be <= 24"}] (Service: CloudWatch, Status Code: 400, Request ID: <uuid>)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)' — the fixed wrapper, the validation-error list naming the offending dataPath and the "Should be <= 24" rule, with the request/token ids supplied per call — and GetDashboard of that name answers ResourceNotFound "Dashboard <name> does not exist". The 24-column control deploys. (Documented at CloudWatch-Dashboard-Body-Structure.)
Emulator: the 25-column stack ends CREATE_COMPLETE — the invalid body is stored and served.
Why: a client's over-wide widget is accepted here and then refused by AWS, and the deploy-time validation feedback (the dataPath of the broken widget) is never produced.
Fix: the AWS::CloudWatch::Dashboard handler's body validation / PutDashboard's widget-geometry validation, and the CREATE_FAILED reason it surfaces.
Traces: cloudformation__cloudwatch.deploy-dashboard-body-widget-wider-than-the-grid-rejected-and-rolled-back.

## Evidence
Cause 1: expected stack status CREATE_COMPLETE; actual ROLLBACK_COMPLETE with decisive rows [('Board', 'CREATE_FAILED'), ('Board', 'DELETE_COMPLETE'), ('<stack>', 'ROLLBACK_COMPLETE')] for a template whose DashboardBody is {"Fn::Join": ["", <1000-byte chunks of an 8193-byte widget body>]} (check cloudformation__cloudwatch.deploy-dashboard-body-from-join-and-sub-is-served-at-its-full-resolved-length).
Cause 2: expected stack status ROLLBACK_COMPLETE with the Board CREATE_FAILED reason carrying [{"dataPath": "/widgets/0/width", "message": "Should be <= 24"}]; actual CREATE_COMPLETE (check cloudformation__cloudwatch.deploy-dashboard-body-widget-wider-than-the-grid-rejected-and-rolled-back).

## Steps to Reproduce
1. CreateStack with a single AWS::CloudWatch::Dashboard whose DashboardBody is {"Fn::Join": ["", [...]]} over 1000-byte chunks of a valid 8,193-byte text-widget body, and an Output {"Ref": "Board"}; wait for the stack and read DescribeStackEvents — the Board goes CREATE_FAILED and the stack rolls back. Then repeat with {"Fn::Sub": <20,000-byte body containing ${AWS::Region}>} and compare GetDashboard's body byte for byte.
2. CreateStack with an AWS::CloudWatch::Dashboard whose Fn::Sub body holds one text widget with "width": 25 — the stack reaches CREATE_COMPLETE instead of ROLLBACK_COMPLETE; the 24-column control deploys in both AWS and the emulator.
