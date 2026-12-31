// SPDX-License-Identifier: CC0-1.0

//! What a build's `PARAMETER_STORE` environment variable is worth INSIDE the build, and what a
//! build whose service role may not read the parameter comes to.
//!
//! RULE under test: `EnvironmentVariable$type` `PARAMETER_STORE` is "an environment variable
//! stored in Systems Manager Parameter Store. For environment variables of this type, specify the
//! name of the parameter as the `value` of the EnvironmentVariable. The parameter value will be
//! substituted for the name at runtime"
//! (`smithy_query(query="doc", shape="EnvironmentVariable", member="type")`) — so the shell of
//! the build sees the parameter's VALUE under that variable's name, whatever form the reference
//! and the parameter take, and `Build$exportedEnvironmentVariables` carries what that shell
//! computed over it. The substitution is a read made AS the project's service role
//! (`CreateProject$serviceRole` is "the ARN of the IAM role that enables CodeBuild to interact
//! with dependent Amazon Web Services services on behalf of the Amazon Web Services account"),
//! so a build whose role no document in force entitles to the parameter, and one whose reference
//! this endpoint produces no value for, is a build whose environment cannot be provisioned: it
//! ends `FAILED`, carries a phase context naming what the owning service answered, reports no
//! `BUILD` phase and exports nothing. The reference itself is all CodeBuild stores: no response
//! of that service carries the value.
//!
//! Three services have to agree for that to hold — IAM holds the role and the inline document a
//! `PutRolePolicy` rewrites under it, Systems Manager holds the parameter and takes the retrieval
//! decision, CodeBuild provisions the environment and runs the build — so this suite mounts them
//! on ONE engine, with CloudWatch Logs beside them because every build's output is delivered
//! there, the way the assembled emulator does.
//!
//! The rows differ along what the rule generalises over: the parameter's own type (`String`,
//! `StringList`, `SecureString`), whether its name is flat or hierarchical, whether the variable
//! references it by name or by its full ARN, whether the reference selects a version of its own,
//! and the FORM of the value substituted (plain text, a list, text whose byte length differs from
//! its character count).
//!
//! The value is withheld from the build's own LOG too: a command of the build can write what it
//! was given, and what is delivered carries CodeBuild's mask in its place — the rows of that
//! table differ along how the command wrote it (alone, inside a longer line, more than once).

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::state::RESOLVED_VALUE_MASK;
use sha2::{Digest, Sha256};
use smithy_server_runtime::MultiServiceRouter;

use super::build_log_delivery::{
    codebuild, delivered_messages, json_call, logged_lines, project_body, put_role_policy,
    role_stating, settled_build, LOG_ACTIONS,
};

/// Systems Manager's `X-Amz-Target` prefix, from that service's own OPERATIONS.md.
const SSM_TARGET: &str = "AmazonSSM";

/// The IAM actions a build's service role needs for the substitution: the batch read the
/// retrieval is made through, and the single read AWS documents beside it for a Parameter Store
/// build variable (the CodeBuild User Guide's `env/parameter-store` policy).
const READ_ACTIONS: [&str; 2] = ["ssm:GetParameter", "ssm:GetParameters"];

/// The action the retrieval itself performs, which a refusal of it blames ("Actions defined by
/// AWS Systems Manager", IAM Service Authorization Reference).
const WITHHELD_ACTION: &str = "ssm:GetParameters";

/// The name the variable every project below declares is read under inside the build.
const VARIABLE_NAME: &str = "BUILD_PARAMETER";

/// The `EnvironmentVariableType` under test
/// (`smithy_query(query="shape", shape="EnvironmentVariableType")`).
const VARIABLE_TYPE: &str = "PARAMETER_STORE";

/// The names the buildspec below exports, which is the only way a value that must not appear in
/// any response can be asserted on.
const DIGEST_VARIABLE: &str = "PARAMETER_DIGEST";
/// See [`DIGEST_VARIABLE`].
const LENGTH_VARIABLE: &str = "PARAMETER_LENGTH";

/// The buildspec every project below runs: it computes a digest and a byte count over what the
/// shell holds for [`VARIABLE_NAME`] and exports both.
fn buildspec() -> String {
    [
        "version: 0.2".to_string(),
        "env:".to_string(),
        "  exported-variables:".to_string(),
        format!("    - {DIGEST_VARIABLE}"),
        format!("    - {LENGTH_VARIABLE}"),
        "phases:".to_string(),
        "  build:".to_string(),
        "    commands:".to_string(),
        format!(
            "      - export {DIGEST_VARIABLE}=\"$(printf '%s' \"${VARIABLE_NAME}\" | sha256sum \
             | cut -c1-64)\""
        ),
        format!(
            "      - export {LENGTH_VARIABLE}=\"$(printf '%s' \"${VARIABLE_NAME}\" | wc -c)\""
        ),
        String::new(),
    ]
    .join("\n")
}

/// One emulator carrying IAM, Systems Manager, CloudWatch Logs and CodeBuild over ONE shared
/// engine: the read CodeBuild makes for a build's environment is dispatched back into this same
/// emulator, so the parameter it reads is the parameter this suite wrote.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_codebuild_codebuild_20161006::EmulatedService::new(engine),
    );
    router
}

/// One Systems Manager operation, with whatever it answered.
async fn ssm(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    json_call(router, "ssm", SSM_TARGET, operation, body).await
}

/// Write the parameter `name` of type `kind` holding `value`, through that service's own
/// `PutParameter`, and answer the ARN it holds it under — read back through its own
/// `GetParameter`, so the ARN a reference is written with is the one the owning service reports.
async fn put_parameter(router: &MultiServiceRouter, name: &str, kind: &str, value: &str) -> String {
    let (status, written) = ssm(
        router,
        "PutParameter",
        &json!({"Name": name, "Type": kind, "Value": value, "Overwrite": true}),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: PutParameter({name:?}) must succeed, got {status} with {written}"
    );
    let (status, read) = ssm(
        router,
        "GetParameter",
        &json!({"Name": name, "WithDecryption": true}),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: GetParameter({name:?}) must succeed, got {status} with {read}"
    );
    read["Parameter"]["ARN"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: GetParameter({name:?}) reports an ARN, got {read}"))
        .to_string()
}

/// The statements a build's role carries: the log delivery every build needs, and the parameter
/// read on `resources`.
fn statements(resources: &[&str]) -> Value {
    json!([
        {"Effect": "Allow", "Action": LOG_ACTIONS, "Resource": "*"},
        {"Effect": "Allow", "Action": READ_ACTIONS, "Resource": resources},
    ])
}

/// Create a project whose environment declares the one `PARAMETER_STORE` variable `reference`
/// names, running as `role`.
async fn create_project(router: &MultiServiceRouter, name: &str, role: &str, reference: &str) {
    codebuild(
        router,
        name,
        "CreateProject",
        &project_body(
            name,
            role,
            &buildspec(),
            json!({"environment": {
                "type": "LINUX_CONTAINER",
                "image": "aws/codebuild/standard:7.0",
                "computeType": "BUILD_GENERAL1_SMALL",
                "environmentVariables": [
                    {"name": VARIABLE_NAME, "value": reference, "type": VARIABLE_TYPE},
                ],
            }}),
        ),
    )
    .await;
}

/// The variables a build reports as exported, by name.
fn exported(build: &Value) -> BTreeMap<String, String> {
    build["exportedEnvironmentVariables"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|variable| {
            Some((
                variable["name"].as_str()?.to_string(),
                variable["value"].as_str()?.to_string(),
            ))
        })
        .collect()
}

/// The `(phaseType, phaseStatus)` pairs a build reports.
fn phase_pairs(build: &Value) -> Vec<(String, String)> {
    build["phases"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|phase| {
            (
                phase["phaseType"].as_str().unwrap_or_default().to_string(),
                phase["phaseStatus"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// Every message the contexts of a build's phases carry.
fn context_messages(build: &Value) -> Vec<String> {
    build["phases"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .flat_map(|phase| phase["contexts"].as_array().cloned().unwrap_or_default())
        .filter_map(|context| context["message"].as_str().map(str::to_string))
        .collect()
}

/// The hexadecimal SHA-256 of `value`, which is what the build's own command computes over what
/// its shell held.
fn digest_of(value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    hex::encode(hasher.finalize())
}

/// How one row's variable references its parameter.
#[derive(Debug, Clone, Copy)]
enum Reference {
    /// By the parameter's own name.
    ByName,
    /// By the full ARN the owning service holds it under.
    ByArn,
    /// By the parameter's name with the version selector `:1`, which selects the FIRST version —
    /// "to query by parameter version, use "Name": "name:version"" (`GetParameter$Name`).
    FirstVersionByName,
}

/// One row: the parameter written, how the variable references it, and the value the build's
/// shell must then hold.
struct Row {
    case: &'static str,
    name: &'static str,
    kind: &'static str,
    stored: &'static str,
    /// A value written FIRST and overwritten by `stored`, for a row whose reference selects a
    /// version of its own — `None` for a row whose parameter is written once.
    first: Option<&'static str>,
    reference: Reference,
    expected: &'static str,
}

/// RULE: the build's shell sees the parameter's value under the variable's name, whatever form
/// the reference and the parameter take, and the exported variables carry what that shell
/// computed over it; CodeBuild still stores only the typed reference, and no response of it
/// carries the value.
#[tokio::test]
async fn a_parameter_store_variable_is_substituted_inside_the_build() {
    let router = emulator();
    let rows = [
        Row {
            case: "a String parameter under a hierarchical name",
            name: "/codebuild/substituted/token",
            kind: "String",
            stored: "a-hierarchical-parameter-value",
            first: None,
            reference: Reference::ByName,
            expected: "a-hierarchical-parameter-value",
        },
        Row {
            case: "a String parameter under a flat name",
            name: "codebuildSubstitutedFlat",
            kind: "String",
            stored: "a-flat-parameter-value",
            first: None,
            reference: Reference::ByName,
            expected: "a-flat-parameter-value",
        },
        Row {
            case: "a StringList parameter, referenced by its ARN",
            name: "/codebuild/substituted/list",
            kind: "StringList",
            stored: "alpha,beta,gamma-of-the-list",
            first: None,
            reference: Reference::ByArn,
            expected: "alpha,beta,gamma-of-the-list",
        },
        Row {
            case: "a SecureString parameter, whose value the read opens",
            name: "/codebuild/substituted/sealed",
            kind: "SecureString",
            stored: "a-sealed-parameter-value",
            first: None,
            reference: Reference::ByName,
            expected: "a-sealed-parameter-value",
        },
        Row {
            case: "a reference selecting the first version of an overwritten parameter",
            name: "/codebuild/substituted/versioned",
            kind: "String",
            stored: "the-second-version-value",
            first: Some("the-first-version-value"),
            reference: Reference::FirstVersionByName,
            expected: "the-first-version-value",
        },
        Row {
            case: "a value whose byte length differs from its character count",
            name: "/codebuild/substituted/accented",
            kind: "String",
            stored: "clé-paramètre-£",
            first: None,
            reference: Reference::ByName,
            expected: "clé-paramètre-£",
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        if let Some(first) = row.first {
            put_parameter(&router, row.name, row.kind, first).await;
        }
        let arn = put_parameter(&router, row.name, row.kind, row.stored).await;
        let reference = match row.reference {
            Reference::ByName => row.name.to_string(),
            Reference::ByArn => arn.clone(),
            Reference::FirstVersionByName => format!("{}:1", row.name),
        };
        // Every parameter of the account, so what decides these builds is never the grant.
        let role = role_stating(
            &router,
            &format!("codebuild-parameter-role-{index}"),
            statements(&["*"]),
        )
        .await;
        let project = format!("codebuild-parameter-project-{index}");
        create_project(&router, &project, &role, &reference).await;

        let build = settled_build(&router, case, &project).await;
        assert_eq!(
            build["buildStatus"],
            json!("SUCCEEDED"),
            "case {case:?}: the build must succeed, got {build}"
        );
        let reported = exported(&build);
        assert_eq!(
            reported.get(DIGEST_VARIABLE).map(String::as_str),
            Some(digest_of(row.expected).as_str()),
            "case {case:?}: expected the digest of the substituted value, got {reported:?}"
        );
        assert_eq!(
            reported.get(LENGTH_VARIABLE).map(String::as_str),
            Some(row.expected.len().to_string().as_str()),
            "case {case:?}: expected the byte length of the substituted value, got {reported:?}"
        );

        // The reference is all CodeBuild stores, and no answer of it carries the value.
        let projects = codebuild(
            &router,
            case,
            "BatchGetProjects",
            &json!({"names": [project.clone()]}),
        )
        .await;
        let stored_variable =
            projects["projects"][0]["environment"]["environmentVariables"][0].clone();
        assert_eq!(
            stored_variable,
            json!({"name": VARIABLE_NAME, "value": reference, "type": VARIABLE_TYPE}),
            "case {case:?}: the project keeps the typed reference, got {stored_variable}"
        );
        for (what, answered) in [("the build", &build), ("the project", &projects)] {
            assert!(
                !answered.to_string().contains(row.expected),
                "case {case:?}: {what} must carry no value of the parameter, got {answered}"
            );
        }
    }
}

/// RULE: the substitution is a read made as the project's service role, so a build whose role no
/// document in force entitles to the parameter runs nothing — it ends `FAILED`, names the
/// withheld action, reports no `BUILD` phase and exports nothing — and the same project built
/// again once the grant is in force succeeds with the value substituted.
#[tokio::test]
async fn a_build_whose_role_may_not_read_the_parameter_runs_nothing() {
    let router = emulator();
    let value = "the-barriered-parameter-value";
    let arn = put_parameter(&router, "/codebuild/barrier/token", "String", value).await;
    // A second parameter of the account, which the role below is granted and the project does not
    // reference: a grant on another parameter is no grant on this one.
    let decoy = put_parameter(
        &router,
        "/codebuild/barrier/decoy",
        "String",
        "the-decoys-own-value",
    )
    .await;

    let role_name = "codebuild-parameter-barrier-role";
    let role = role_stating(&router, role_name, statements(&[&decoy])).await;
    let project = "codebuild-parameter-barrier-project";
    create_project(&router, project, &role, "/codebuild/barrier/token").await;

    let case = "the role may read only the decoy";
    let refused = settled_build(&router, case, project).await;
    assert_eq!(
        refused["buildStatus"],
        json!("FAILED"),
        "case {case:?}: a build whose parameter cannot be read must fail, got {refused}"
    );
    let messages = context_messages(&refused);
    assert!(
        messages
            .iter()
            .any(|message| message.contains(WITHHELD_ACTION)),
        "case {case:?}: a phase context must name the withheld action, got {messages:?}"
    );
    let pairs = phase_pairs(&refused);
    assert!(
        pairs
            .iter()
            .any(|(phase, status)| phase == "PROVISIONING" && status == "FAILED"),
        "case {case:?}: the phase that provisions the environment carries the failure, got \
         {pairs:?}"
    );
    assert!(
        pairs.iter().all(|(phase, _)| phase != "BUILD"),
        "case {case:?}: no command phase ran, so none may be reported, got {pairs:?}"
    );
    assert!(
        !exported(&refused).contains_key(DIGEST_VARIABLE),
        "case {case:?}: a build that ran nothing exports nothing, got {refused}"
    );
    assert!(
        !refused.to_string().contains(value),
        "case {case:?}: the answer must carry no value of the parameter, got {refused}"
    );

    // The only thing that changes is the document IAM holds for the role.
    put_role_policy(
        &router,
        role_name,
        statements(&[arn.as_str(), decoy.as_str()]),
    )
    .await;
    let case = "the grant on the referenced parameter is put in force";
    let served = settled_build(&router, case, project).await;
    assert_eq!(
        served["buildStatus"],
        json!("SUCCEEDED"),
        "case {case:?}: the identical project must now build, got {served}"
    );
    assert_eq!(
        exported(&served).get(DIGEST_VARIABLE).map(String::as_str),
        Some(digest_of(value).as_str()),
        "case {case:?}: expected the digest of the substituted value, got {served}"
    );
}

/// RULE: there is nothing to substitute for a reference this endpoint produces no value for, so
/// that build's environment cannot be provisioned either — whatever makes the reference resolve
/// to nothing.
///
/// The rows differ along what the rule generalises over: a name the account holds no parameter
/// for, a version selector the parameter does not carry, an ARN of another Region (a parameter is
/// reached through the endpoint it is asked for), and a variable naming nothing at all.
#[tokio::test]
async fn a_reference_with_nothing_to_substitute_fails_the_build() {
    let router = emulator();
    put_parameter(
        &router,
        "/codebuild/unresolved/token",
        "String",
        "the-only-version-value",
    )
    .await;
    // Every parameter of the account, so what refuses these builds is never the grant.
    let role = role_stating(&router, "codebuild-unresolved-role", statements(&["*"])).await;
    // (case, the reference the project declares)
    let rows = [
        (
            "a name this account holds no parameter for",
            "/codebuild/unresolved/absent".to_string(),
        ),
        (
            "a version the parameter does not carry",
            "/codebuild/unresolved/token:7".to_string(),
        ),
        (
            "an ARN of another Region's endpoint",
            format!(
                "arn:aws:ssm:eu-central-1:{}:parameter/codebuild/unresolved/token",
                engine::EMULATOR_ACCOUNT_ID
            ),
        ),
        ("no parameter at all", String::new()),
    ];
    for (index, (case, reference)) in rows.iter().enumerate() {
        let project = format!("codebuild-unresolved-project-{index}");
        create_project(&router, &project, &role, reference).await;
        let build = settled_build(&router, case, &project).await;
        assert_eq!(
            build["buildStatus"],
            json!("FAILED"),
            "case {case:?}: a reference with nothing to substitute fails the build, got {build}"
        );
        let pairs = phase_pairs(&build);
        assert!(
            pairs
                .iter()
                .any(|(phase, status)| phase == "PROVISIONING" && status == "FAILED"),
            "case {case:?}: the phase that provisions the environment carries the failure, got \
             {pairs:?}"
        );
        assert!(
            pairs.iter().all(|(phase, _)| phase != "BUILD"),
            "case {case:?}: no command phase ran, so none may be reported, got {pairs:?}"
        );
        assert!(
            !exported(&build).contains_key(DIGEST_VARIABLE),
            "case {case:?}: a build that ran nothing exports nothing, got {build}"
        );
        let messages = context_messages(&build);
        assert!(
            messages.iter().any(|message| !message.is_empty()),
            "case {case:?}: the failure must say what the environment could not be given, got \
             {messages:?}"
        );
    }
}

/// RULE: a `PLAINTEXT` variable IS its own value, so the same project shape with the parameter's
/// name as a plaintext value holds that NAME inside the build — the difference the type makes is
/// the substitution itself.
#[tokio::test]
async fn a_plaintext_variable_holds_what_it_was_given() {
    let router = emulator();
    let name = "/codebuild/plaintext/token";
    put_parameter(&router, name, "String", "the-parameters-own-value").await;
    let role = role_stating(&router, "codebuild-plaintext-role", statements(&["*"])).await;
    let project = "codebuild-plaintext-project";
    let case = "a plaintext variable whose value is a parameter's name";
    codebuild(
        &router,
        case,
        "CreateProject",
        &project_body(
            project,
            &role,
            &buildspec(),
            json!({"environment": {
                "type": "LINUX_CONTAINER",
                "image": "aws/codebuild/standard:7.0",
                "computeType": "BUILD_GENERAL1_SMALL",
                "environmentVariables": [
                    {"name": VARIABLE_NAME, "value": name, "type": "PLAINTEXT"},
                ],
            }}),
        ),
    )
    .await;
    let build = settled_build(&router, case, project).await;
    assert_eq!(
        build["buildStatus"],
        json!("SUCCEEDED"),
        "case {case:?}: the build must succeed, got {build}"
    );
    assert_eq!(
        exported(&build).get(DIGEST_VARIABLE).map(String::as_str),
        Some(digest_of(name).as_str()),
        "case {case:?}: expected the digest of the name the variable was given, got {build}"
    );
}

/// RULE: a value the build environment resolved for a typed variable is WITHHELD from the log the
/// build delivers, wherever a command of the build wrote it — the delivered line carries the mask
/// in its place, and the rest of the line is delivered as the command wrote it. A `PLAINTEXT`
/// variable's value is the caller's own and is delivered unchanged.
///
/// The rows differ along what the rule generalises over: how the command wrote the value (alone,
/// inside a longer line, twice in one line, beside the plaintext variable).
#[tokio::test]
async fn the_resolved_value_is_withheld_from_the_delivered_log() {
    let router = emulator();
    let value = "the-written-parameter-value";
    let name = "/codebuild/masked/token";
    put_parameter(&router, name, "String", value).await;
    let plain = "a-plaintext-value";
    let role = role_stating(&router, "codebuild-masked-role", statements(&["*"])).await;
    let project = "codebuild-masked-project";
    let case = "a build whose commands write what the environment resolved";
    // The commands below write the value the environment resolved in each of the ways a command
    // can, beside a PLAINTEXT variable the same build carries.
    let spec = [
        "version: 0.2",
        "phases:",
        "  build:",
        "    commands:",
        &format!("      - echo \"${VARIABLE_NAME}\""),
        &format!("      - echo \"the value is ${VARIABLE_NAME} in a line\""),
        &format!("      - echo \"${VARIABLE_NAME} and ${VARIABLE_NAME}\""),
        "      - echo \"the plaintext is $BUILD_PLAINTEXT\"",
        "",
    ]
    .join("\n");
    codebuild(
        &router,
        case,
        "CreateProject",
        &project_body(
            project,
            &role,
            &spec,
            json!({"environment": {
                "type": "LINUX_CONTAINER",
                "image": "aws/codebuild/standard:7.0",
                "computeType": "BUILD_GENERAL1_SMALL",
                "environmentVariables": [
                    {"name": VARIABLE_NAME, "value": name, "type": VARIABLE_TYPE},
                    {"name": "BUILD_PLAINTEXT", "value": plain, "type": "PLAINTEXT"},
                ],
            }}),
        ),
    )
    .await;
    let build = settled_build(&router, case, project).await;
    assert_eq!(
        build["buildStatus"],
        json!("SUCCEEDED"),
        "case {case:?}: the build must succeed, got {build}"
    );
    let group = build["logs"]["groupName"].as_str().unwrap_or_default();
    let stream = build["logs"]["streamName"].as_str().unwrap_or_default();
    let delivered = delivered_messages(&router, group, stream)
        .await
        .map(|messages| logged_lines(&messages))
        .unwrap_or_else(|| panic!("case {case:?}: CloudWatch Logs must hold {group}/{stream}"));
    for row in [
        ("the value written alone", RESOLVED_VALUE_MASK.to_string()),
        (
            "the value inside a longer line",
            format!("the value is {RESOLVED_VALUE_MASK} in a line"),
        ),
        (
            "the value twice in one line",
            format!("{RESOLVED_VALUE_MASK} and {RESOLVED_VALUE_MASK}"),
        ),
        (
            "the plaintext variable beside it",
            format!("the plaintext is {plain}"),
        ),
    ] {
        let (what, expected) = row;
        assert!(
            delivered.iter().any(|message| message == &expected),
            "case {what:?}: expected {expected:?} among the delivered events, got {delivered:?}"
        );
    }
    assert!(
        !delivered.iter().any(|message| message.contains(value)),
        "case {case:?}: no delivered event may carry the resolved value, got {delivered:?}"
    );
}
