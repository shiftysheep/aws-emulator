# /// script
# requires-python = ">=3.13,<3.14"
# dependencies = ["boto3==1.45.7", "requests==2.34.2", "requests-aws-sign==0.1.6"]
# ///
"""Run TEAM backend checks in a clean, loopback-only emulator."""

import argparse
import importlib.util
import io
import json
import os
import subprocess
import sys
import tempfile
import time
from contextlib import redirect_stdout
from pathlib import Path
from unittest.mock import patch

import boto3


def report(message):
    print(message, file=sys.stderr, flush=True)


def start(binary, home):
    # Avoid inherited AWS profiles, endpoint overrides, proxy settings and credentials.
    os.environ.clear()
    os.environ.update(
        HOME=home,
        PATH=os.defpath,
        AWS_EC2_METADATA_DISABLED="true",
        AWS_DEFAULT_REGION="us-east-1",
        AWS_MAX_ATTEMPTS="1",
    )
    return subprocess.Popen(
        [binary, "-b", "127.0.0.1", "-p", "0", "-t", "off", "-a", "on"], stdout=subprocess.DEVNULL
    )


def connect(process, home):
    for _ in range(300):
        if process.poll() is not None:
            raise RuntimeError("Emulator exited during startup")
        for ca in Path(home, ".aws/emulator").glob("*/ca.pem"):
            credentials = ca.parent / "emulator_credentials"
            if not credentials.is_file():
                continue
            endpoint = "https://127.0.0.1:" + ca.parent.name
            os.environ.update(
                AWS_ENDPOINT_URL=endpoint,
                AWS_CA_BUNDLE=str(ca),
                AWS_SHARED_CREDENTIALS_FILE=str(credentials),
            )

            # Also reject service-specific endpoint changes or redirects before transport.
            def local_only(request, endpoint=endpoint, **kwargs):
                if not request.url.startswith(endpoint + "/"):
                    raise RuntimeError("Refusing a non-emulator AWS request")

            boto3.setup_default_session()
            boto3.DEFAULT_SESSION.events.register("before-send", local_only)
            return
        time.sleep(0.1)
    raise TimeoutError("Emulator did not publish connection files")


def load(backend, name):
    path = backend / "function" / name / "src/index.py"
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def wait_for(read, pending, expected="SUCCEEDED"):
    deadline = time.monotonic() + 20
    while True:
        state = read()
        if state["Status"] == expected:
            return state
        if state["Status"] != pending:
            raise RuntimeError(f"Operation failed: {state}")
        if time.monotonic() >= deadline:
            raise TimeoutError(f"Still {pending} after 20 seconds")
        time.sleep(0.1)


def workflows(backend, sfn, native):
    """Retain TEAM's task parameters and omit its notification, scheduling and UI steps."""
    iam = boto3.client("iam")
    trust = {
        "Effect": "Allow",
        "Principal": {"Service": "states.amazonaws.com"},
        "Action": "sts:AssumeRole",
    }
    role = iam.create_role(
        RoleName="TeamSfn",
        AssumeRolePolicyDocument=json.dumps({"Version": "2012-10-17", "Statement": [trust]}),
    )["Role"]
    iam.put_role_policy(
        RoleName=role["RoleName"],
        PolicyName="Assignment",
        PolicyDocument=json.dumps(
            {
                "Version": "2012-10-17",
                "Statement": [
                    {
                        "Effect": "Allow",
                        "Action": ["sso:CreateAccountAssignment", "sso:DeleteAccountAssignment"],
                        "Resource": "*",
                    }
                ],
            }
        ),
    )
    template = json.loads(
        (backend / "custom/stepfunctions/stepfunctions-cloudformation-template.json").read_text()
    )
    machines = {}
    for route, operation in [("Approval", None), ("Schedule", "Grant"), ("Revoke", "Revoke")]:
        step = {"Type": "Pass", "End": True}
        if operation:
            machine = template["Resources"][operation + "StateMachine"]["Properties"]["Definition"]
            task = machine["States"][operation + " Permission"]
            step["Parameters"] = task["Parameters"]
            if native:
                step.update(Type="Task", Resource=task["Resource"])
        definition = {"StartAt": route, "States": {route: step}}
        machines[route] = sfn.create_state_machine(
            name="Team" + route, roleArn=role["Arn"], definition=json.dumps(definition)
        )["stateMachineArn"]
        os.environ[route.upper() + "_SM"] = machines[route]
    return machines


def route(router, sfn, machines, request, expected):
    # TEAM consumes DynamoDB stream images. Feed a request that already has its
    # display fields populated, as it would after the AppSync update.
    event = {"Records": [{"dynamodb": {"NewImage": {k: {"S": v} for k, v in request.items()}}}]}
    router.handler(event, None)
    executions = sfn.list_executions(stateMachineArn=machines[expected])["executions"]
    executions = [execution for execution in executions if execution["name"] == request["id"]]
    assert len(executions) == 1, expected

    return json.loads(finish(sfn, executions[0]["executionArn"])["output"])


def finish(sfn, execution_arn, expected="SUCCEEDED"):
    def read():
        execution = sfn.describe_execution(executionArn=execution_arn)
        return {
            "Status": execution["status"],
            "output": execution.get("output"),
            "error": execution.get("error"),
            "cause": execution.get("cause"),
        }

    return wait_for(read, "RUNNING", expected)


def check_denials(sfn, machine, pending, action):
    # Keep the original Allow in place. Each explicit Deny must independently
    # stop the SDK task before it changes Identity Center state.
    iam = boto3.client("iam")
    for resource in [
        pending["instanceARN"],
        pending["roleId"],
        f"arn:aws:sso:::account/{pending['accountId']}",
    ]:
        statement = {
            "Effect": "Deny",
            "Action": action,
            "Resource": resource,
        }
        iam.put_role_policy(
            RoleName="TeamSfn",
            PolicyName="DenyOneResource",
            PolicyDocument=json.dumps({"Version": "2012-10-17", "Statement": [statement]}),
        )
        execution = sfn.start_execution(stateMachineArn=machine, input=json.dumps(pending))
        failure = finish(sfn, execution["executionArn"], "FAILED")
        assert failure["error"] == "SsoAdmin.AccessDeniedException", failure
        assert resource in failure["cause"], failure
    iam.delete_role_policy(RoleName="TeamSfn", PolicyName="DenyOneResource")
    report(f"PASS  Instance, permission set and account denies each block {action}")


def seed_directory(backend, sso, directory):
    instance = sso.list_instances()["Instances"][0]
    arn = instance["InstanceArn"]
    store = instance["IdentityStoreId"]
    sso.update_instance(InstanceArn=arn, PermissionSetsEnabled=True)
    role = sso.create_permission_set(InstanceArn=arn, Name="TEAM-Test", SessionDuration="PT1H")[
        "PermissionSet"
    ]
    user = directory.create_user(
        IdentityStoreId=store,
        UserName="alice",
        DisplayName="Alice Example",
        Name={"GivenName": "Alice", "FamilyName": "Example"},
    )["UserId"]
    group = directory.create_group(IdentityStoreId=store, DisplayName="Responders")["GroupId"]
    directory.create_group_membership(
        IdentityStoreId=store, GroupId=group, MemberId={"UserId": user}
    )
    account = boto3.client("sts").get_caller_identity()["Account"]
    assert any(row["UserId"] == user for row in load(backend, "teamgetUsers").handler({}, None))
    assert any(
        row["GroupId"] == group for row in load(backend, "teamgetIdCGroups").handler({}, None)
    )
    members = load(backend, "teamListGroups").handler({"arguments": {"groupIds": [group]}}, None)[
        "members"
    ]
    assert [m["MemberId"]["UserId"] for m in members] == [user]
    report("PASS  TEAM user, group and membership discovery")

    return arn, role, user, group, account


def check_eligibility(backend, user, group, account, permission):
    os.environ.update(
        ELIGIBILITY_TABLE_NAME="Eligibility",
        POLICY_TABLE_NAME="Eligibility",
        SETTINGS_TABLE_NAME="Settings",
        APPROVER_TABLE_NAME="Approvers",
        REQUESTS_TABLE_NAME="Requests",
    )
    dynamo = boto3.resource("dynamodb")
    for name in ["Eligibility", "Settings"]:
        table = dynamo.create_table(
            TableName=name,
            BillingMode="PAY_PER_REQUEST",
            KeySchema=[{"AttributeName": "id", "KeyType": "HASH"}],
            AttributeDefinitions=[{"AttributeName": "id", "AttributeType": "S"}],
        )
        table.wait_until_exists(WaiterConfig={"Delay": 1, "MaxAttempts": 15})
    dynamo.Table("Eligibility").put_item(
        Item={
            "id": group,
            "accounts": [{"id": account}],
            "permissions": [{"id": permission}],
            "ous": [],
            "duration": "1",
            "approvalRequired": True,
        }
    )
    dynamo.Table("Settings").put_item(Item={"id": "settings", "approval": True, "duration": "2"})
    validator = load(backend, "teamvalidateRequest")
    args = {"accountId": account, "roleId": permission, "userId": user, "groupIds": [group]}
    assert validator.handler({"arguments": args}, None)["valid"] is True
    assert validator.handler({"arguments": dict(args, groupIds=[])}, None)["valid"] is False
    assert (
        validator.handler({"arguments": dict(args, accountId="999999999999")}, None)["valid"]
        is False
    )
    report(
        "PASS  TEAM accepts the group entitlement and rejects missing membership input and an unrelated account"
    )


def await_assignment(describe, arn, action, result):
    key = f"AccountAssignment{action}"
    request_id = result[key + "Status"]["RequestId"]

    def read():
        return describe(InstanceArn=arn, **{key + "RequestId": request_id})[key + "Status"]

    wait_for(read, "IN_PROGRESS")


def run(backend, native):
    report(
        "Assignment mode: "
        + (
            "native Step Functions tasks"
            if native
            else "Step Functions Pass + direct local SSO Admin calls"
        )
    )
    sso = boto3.client("sso-admin")
    directory = boto3.client("identitystore")
    sfn = boto3.client("stepfunctions")
    machines = workflows(backend, sfn, native)
    arn, role, user, group, account = seed_directory(backend, sso, directory)
    permission = role["PermissionSetArn"]
    check_eligibility(backend, user, group, account, permission)
    router = load(backend, "teamRouter")
    request = {
        "id": "local-request",
        "username": "idc_alice",
        "email": "alice@example.invalid",
        "duration": "1",
        "accountId": account,
        "accountName": "Local",
        "role": role["Name"],
        "roleId": permission,
        "startTime": "2026-01-01T00:00:00Z",
        "justification": "Local integration test",
        "status": "pending",
    }

    def assigned():
        rows = sso.list_account_assignments(
            InstanceArn=arn, AccountId=account, PermissionSetArn=permission
        )["AccountAssignments"]
        return [(row["PrincipalType"], row["PrincipalId"]) for row in rows]

    assert assigned() == []
    pending = route(router, sfn, machines, request, "Approval")
    assert (
        pending["approvalRequired"] and pending["userId"] == user and pending["duration"] == "3600"
    )
    assert assigned() == []
    # Capture the error update normally sent to AppSync. No GraphQL endpoint is needed.
    for changes in [{"status": "approved", "approver": request["email"]}, {"duration": "2"}]:
        with patch.object(router, "updateRequest") as update:
            event = {k: {"S": v} for k, v in (request | changes).items()}
            router.process_record(event)
            update.assert_called_once_with({"id": request["id"], "status": "error"})
    assert not sfn.list_executions(stateMachineArn=machines["Schedule"])["executions"]
    report("PASS  Pending requires approval. Self-approval and excessive duration are rejected")

    expected = {
        "InstanceArn": arn,
        "PermissionSetArn": permission,
        "PrincipalType": "USER",
        "PrincipalId": user,
        "TargetType": "AWS_ACCOUNT",
        "TargetId": account,
    }
    for action, status, machine, actor, call, describe in [
        (
            "Creation",
            "approved",
            "Schedule",
            "approver",
            sso.create_account_assignment,
            sso.describe_account_assignment_creation_status,
        ),
        (
            "Deletion",
            "revoked",
            "Revoke",
            "revoker",
            sso.delete_account_assignment,
            sso.describe_account_assignment_deletion_status,
        ),
    ]:
        result = route(
            router,
            sfn,
            machines,
            dict(request, status=status, **{actor: "bob@example.invalid"}),
            machine,
        )
        if not native:
            assert result == expected, "Unexpected TEAM assignment parameters"
            result = call(**result)
        await_assignment(describe, arn, action, result)
        assert assigned() == ([("USER", user)] if status == "approved" else [])
        report(f"PASS  {status} → assignment {action.lower()} completed and verified")
        if native and status == "approved":
            check_denials(sfn, machines["Revoke"], pending, "sso:DeleteAccountAssignment")
            assert assigned() == [("USER", user)]

    if native:
        # A second revoke must surface the service's modeled error to Retry/Catch.
        repeat = sfn.start_execution(stateMachineArn=machines["Revoke"], input=json.dumps(pending))
        failure = finish(sfn, repeat["executionArn"], "FAILED")
        assert failure["error"] == "SsoAdmin.ResourceNotFoundException", failure
        report("PASS  A second revoke returns SsoAdmin.ResourceNotFoundException")
        check_denials(sfn, machines["Schedule"], pending, "sso:CreateAccountAssignment")
        assert assigned() == []


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run with Python assertions enabled")
    sys.dont_write_bytecode = True
    parser = argparse.ArgumentParser()
    parser.add_argument("binary")
    parser.add_argument("team", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument(
        "--native",
        dest="native",
        action="store_true",
        default=True,
        help="Require Step Functions to invoke SSO Admin directly (default)",
    )
    mode.add_argument(
        "--compat",
        dest="native",
        action="store_false",
        help="Run with direct SSO Admin calls against the pinned release",
    )
    parser.add_argument("--verbose", action="store_true", help="Show TEAM handler output")
    options = parser.parse_args()
    with tempfile.TemporaryDirectory() as home:
        process = start(options.binary, home)
        try:
            connect(process, home)
            with redirect_stdout(sys.stdout if options.verbose else io.StringIO()):
                run(options.team / "amplify/backend", options.native)
        except RuntimeError as error:
            raise SystemExit(str(error)) from None
        finally:
            process.terminate()
            try:
                process.wait(timeout=15)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
