// SPDX-License-Identifier: CC0-1.0

//! Creating a CloudFormation HOOK through this API, end to end over the wire.
//!
//! RULE: the two Hook resource types are ordinary CloudFormation resource types, so a resource
//! operation on one acts on a Hook of CloudFormation's extension registry: a create ACTIVATES
//! the Hook under the type-name `Alias` the model states — "CloudFormation treats that alias as
//! the extension's type name within the account and Region" — settles to a terminal
//! `OperationStatus` publishing the registry ARN of that alias as the request's `Identifier`,
//! and is readable back under it; a delete deactivates it, after which the registry resolves the
//! alias no more. An alias the type's schema does not admit is refused by the model validator at
//! the front door, before any Hook is activated.
//!
//! Why a client cares: a Hook created this way is the Hook `DescribeType` reports and the Hook
//! CloudFormation invokes on a stack operation. Without it a client that creates one through
//! this API is handed a request that never settles and a registry that holds no Hook.
//!
//! The rows span what the rule generalises over: WHICH of the two Hook resource types is created
//! (the Guard Hook, whose handler is a rule set, and the Lambda Hook, whose handler is a
//! function), and the alias namespace — a private one, and the namespace CloudFormation keeps
//! for the extensions it publishes itself, which no alias of either type may begin with.

use serde_json::{json, Value};

use crate::emulator::{code, element, message, text, Emulator};

/// The `TypeName`s of the two Hook resource types.
const GUARD_HOOK: &str = "AWS::CloudFormation::GuardHook";
const LAMBDA_HOOK: &str = "AWS::CloudFormation::LambdaHook";

/// The registry kind a Hook's extension record is held under.
const HOOK_KIND: &str = "HOOK";

/// The role the Hook's handler would be run under, which both types declare required.
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/hook-execution";

/// The desired state one row creates its Hook with: the alias it is activated under, the
/// handler the Hook's verdict comes from, and the configuration both types declare required.
fn desired_state(type_name: &str, alias: &str) -> Value {
    let mut model = json!({
        "Alias": alias,
        "ExecutionRole": EXECUTION_ROLE,
        "FailureMode": "WARN",
        "HookStatus": "DISABLED",
        "TargetOperations": ["STACK"],
    });
    let handler = match type_name {
        GUARD_HOOK => ("RuleLocation", json!({ "Uri": "s3://rules/queues.guard" })),
        _ => (
            "LambdaFunction",
            json!("arn:aws:lambda:us-east-1:000000000000:function:hook"),
        ),
    };
    if let Some(properties) = model.as_object_mut() {
        properties.insert(handler.0.to_string(), handler.1);
    }
    model
}

/// What CloudFormation's own registry reports for the Hook `type_name`, as a `(status, body)`
/// pair.
async fn describe_hook(emulator: &Emulator, type_name: &str) -> (u16, String) {
    emulator
        .cfn("DescribeType", &[("Type", HOOK_KIND), ("TypeName", type_name)])
        .await
}

#[tokio::test]
async fn a_hook_created_through_this_api_is_the_hook_the_registry_holds() {
    for (case, type_name, alias) in [
        (
            "a Guard Hook under a private alias",
            GUARD_HOOK,
            "Simreal::Guard::QueueEncryption",
        ),
        (
            "a Lambda Hook under a private alias",
            LAMBDA_HOOK,
            "Simreal::Lambda::QueueEncryption",
        ),
    ] {
        let emulator = Emulator::with_hook_estate();
        let model = desired_state(type_name, alias);

        // The request settles to a terminal status of its own, publishing the Hook's registry
        // ARN as the identifier the resource answers to.
        let accepted = emulator.create_ok(type_name, &model, None).await;
        let settled = emulator.settled(&text(&accepted, "RequestToken")).await;
        let identifier = text(&settled, "Identifier");
        assert!(
            !identifier.is_empty(),
            "case {case:?}: expected the settled request to publish the Hook's identifier, got \
             {settled:?}"
        );

        // ...which is the ARN CloudFormation's own registry holds that alias under, activated.
        let (status, described) = describe_hook(&emulator, alias).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the registry to hold the Hook, got {status} {described}"
        );
        assert_eq!(
            element(&described, "Arn"),
            identifier,
            "case {case:?}: expected the registry to hold the Hook under the identifier the \
             request published, got {described}"
        );
        assert_eq!(
            element(&described, "IsActivated"),
            "true",
            "case {case:?}: expected the Hook to be activated, got {described}"
        );

        // ...and the resource reads back through this API under that identifier, carrying the
        // model it was created with and the identity CloudFormation assigned it.
        let read = emulator.properties(type_name, &identifier).await;
        assert_eq!(
            text(&read, "HookArn"),
            identifier,
            "case {case:?}: expected the read model to carry the Hook's own ARN, got {read:?}"
        );
        assert_eq!(
            text(&read, "Alias"),
            alias,
            "case {case:?}: expected the read model to carry the alias, got {read:?}"
        );
        assert_eq!(
            text(&read, "ExecutionRole"),
            EXECUTION_ROLE,
            "case {case:?}: expected the read model to carry the execution role, got {read:?}"
        );

        // A delete deactivates it: the registry resolves the alias no more.
        emulator.delete_and_settle(type_name, &identifier).await;
        let (status, described) = describe_hook(&emulator, alias).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the registry to hold no Hook once it is deleted, got \
             {status} {described}"
        );
    }
}

#[tokio::test]
async fn an_alias_in_the_reserved_namespace_is_refused_and_activates_nothing() {
    // The namespace CloudFormation keeps for the extensions it publishes itself, which an
    // alias may not begin with in any case — beside a near miss that may, so the refusal is
    // about the reserved prefix rather than about the letters it is spelled with.
    for (case, type_name, alias, admitted) in [
        ("the reserved namespace", GUARD_HOOK, "AWS::Hooks::Guarded", false),
        ("the reserved namespace in lower case", GUARD_HOOK, "aws::Hooks::Guarded", false),
        ("the reserved namespace on a Lambda Hook", LAMBDA_HOOK, "AWSHooks::Test::Guarded", false),
        ("a namespace that merely starts with A", GUARD_HOOK, "Awx::Hooks::Guarded", true),
        ("a namespace of two characters", GUARD_HOOK, "Aw::Hooks::Guarded", true),
    ] {
        let emulator = Emulator::with_hook_estate();
        let (status, body) = emulator
            .create(type_name, &desired_state(type_name, alias), None)
            .await;
        if admitted {
            assert_eq!(
                status, 200,
                "case {case:?} ({alias:?}): expected the alias to be admitted, got {status} \
                 {body:?}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?} ({alias:?}): expected the create to be refused, got {status} {body:?}"
        );
        assert_eq!(
            code(&body),
            "ValidationException",
            "case {case:?} ({alias:?}): expected the model validator's refusal, got {body:?}"
        );
        assert_eq!(
            message(&body),
            "Model validation failed (#/Alias: failed validation constraint for keyword \
             [pattern])",
            "case {case:?} ({alias:?}): expected the validator's own diagnostic, got {body:?}"
        );

        // Nothing was activated: the registry holds no Hook under the refused alias.
        let (status, described) = describe_hook(&emulator, alias).await;
        assert_eq!(
            status, 404,
            "case {case:?} ({alias:?}): expected the registry to hold nothing for a refused \
             alias, got {status} {described}"
        );
    }
}
