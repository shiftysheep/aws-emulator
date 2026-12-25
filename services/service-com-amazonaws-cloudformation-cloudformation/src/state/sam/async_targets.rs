// SPDX-License-Identifier: CC0-1.0

//! The ASYNCHRONOUS-INVOCATION targets an `AWS::Serverless::Function` declares: the
//! dead-letter queue or topic a failed event's payload is parked in
//! (`DeadLetterQueue`), and the destinations an invocation record is delivered to
//! (`EventInvokeConfig`).
//!
//! Two things have to be expanded for such a declaration, and this module is both of them:
//!
//! * `EventInvokeConfig` is no member of `AWS::Lambda::Function` at all — it is the
//!   configuration AWS Lambda holds AGAINST one qualifier of a function, which
//!   `PutFunctionEventInvokeConfig` writes — so a declaration stating one expands into an
//!   `AWS::Lambda::EventInvokeConfig` of its own, named for the function
//!   (`<Function>EventInvokeConfig`), held against the alias the expansion publishes where the
//!   declaration asks for one and against the unpublished version otherwise
//!   ([`event_invoke_config`]). Without it a client's asynchronous failure routing is dropped
//!   on deploy: the stack reports success and no failed event ever reaches the destination.
//! * Lambda parks a dead-letter payload, and delivers an invocation record, ACTING AS the
//!   function's execution role, and refuses either configuration outright when the policies in
//!   force on that role withhold the write. So every target a declaration names is also
//!   GRANTED on the role the transform generates for it — one inline policy allowing the write
//!   that target's own service takes ([`target_grants`]) — which is what "AWS SAM … adds the
//!   permissions … to the function's execution role" means for these two properties.
//!
//! A declaration that names a `Role` of its own gets no grant from here: there is no generated
//! role to put one on, and the role the template named is the template's to grant. A target
//! whose kind this module states no write for contributes no policy, rather than one nothing
//! published.

use ::serde_json::{json, Map, Value};

/// The property a function declares its dead-letter target under, and the two members it
/// states that target with: "DeadLetterQueue: … Type: the type of the dead letter queue …
/// TargetArn: the ARN of the queue or topic".
pub(super) const DEAD_LETTER_QUEUE_PROPERTY: &str = "DeadLetterQueue";
const TARGET_ARN_MEMBER: &str = "TargetArn";
const TYPE_MEMBER: &str = "Type";

/// The property a function declares its asynchronous-invocation configuration under, which is
/// also the fragment the generated configuration's logical id ends with: the expansion is
/// "`<Function>EventInvokeConfig`".
pub(super) const EVENT_INVOKE_CONFIG_PROPERTY: &str = "EventInvokeConfig";

/// The resource type that configuration expands into.
const EVENT_INVOKE_CONFIG_TYPE: &str = "AWS::Lambda::EventInvokeConfig";

/// The member the generated configuration names the function it is held on under, and the one
/// it names the version or alias it is held against under
/// (`PutFunctionEventInvokeConfig$FunctionName` / `$Qualifier`, which
/// `AWS::Lambda::EventInvokeConfig` publishes under the same two names).
const FUNCTION_NAME_MEMBER: &str = "FunctionName";
const QUALIFIER_MEMBER: &str = "Qualifier";

/// The qualifier a configuration is held against when the declaration publishes no alias:
/// `$LATEST`, "the unpublished version of the function", which is the version a plain
/// `Invoke` of the function runs.
const UNPUBLISHED_QUALIFIER: &str = "$LATEST";

/// The members an `EventInvokeConfig` and `AWS::Lambda::EventInvokeConfig` spell the same
/// way: the two bounds on how long, and how often, Lambda keeps retrying a failed
/// asynchronous event before it gives the record to a destination.
const RETRY_PASSTHROUGH: &[&str] = &["MaximumEventAgeInSeconds", "MaximumRetryAttempts"];

/// The member the configuration states its destinations under, the two SLOTS it states them
/// in — "OnSuccess … OnFailure", the members `DestinationConfig` declares — and the member one
/// slot names its destination with.
const DESTINATION_CONFIG_MEMBER: &str = "DestinationConfig";
const DESTINATION_SLOTS: &[&str] = &["OnSuccess", "OnFailure"];
const DESTINATION_MEMBER: &str = "Destination";

/// The name the grant on the dead-letter target is embedded under, which is the one SAM gives
/// it: the role carries exactly one such policy, the function having one dead-letter target.
const DEAD_LETTER_QUEUE_POLICY: &str = "DeadLetterQueuePolicy";

/// What a write to a target of ONE KIND takes.
struct TargetWrite {
    /// The `Type` a declaration states for a target of this kind — the values
    /// `DeadLetterQueue$Type` ("SQS or SNS") and a destination's own `Type` admit.
    declared: &'static str,
    /// The service segment of an ARN naming a resource of that kind, which is what the kind is
    /// read off when the declaration spells the target as a literal ARN and states no `Type`.
    vendor: &'static str,
    /// The IAM action Lambda's own delivery to such a target makes.
    action: &'static str,
    /// The fragment the generated policy's name carries after the function's logical id.
    policy: &'static str,
}

/// What each kind of asynchronous-invocation target takes to be written.
///
/// One entry per kind the two properties enumerate: a dead-letter target is "an Amazon SQS
/// queue or Amazon SNS topic", and a destination is one of those, another function, or an
/// Amazon EventBridge event bus. The action per kind is the plain resource-level call that
/// delivers a record there, which is the same reading of the question AWS Lambda's own gate on
/// these configurations makes.
///
/// An Amazon S3 bucket destination is deliberately absent: Lambda writes the record as an
/// OBJECT inside the bucket, and `s3:PutObject` is grantable only on object ARNs, so a grant on
/// the bucket ARN a declaration names would not be the grant that write takes.
const TARGET_WRITES: &[TargetWrite] = &[
    TargetWrite {
        declared: "SQS",
        vendor: "sqs",
        action: "sqs:SendMessage",
        policy: "SqsSendMessagePolicy",
    },
    TargetWrite {
        declared: "SNS",
        vendor: "sns",
        action: "sns:Publish",
        policy: "SnsPublishPolicy",
    },
    TargetWrite {
        declared: "EventBridge",
        vendor: "events",
        action: "events:PutEvents",
        policy: "EventBridgePutEventsPolicy",
    },
    TargetWrite {
        declared: "Lambda",
        vendor: "lambda",
        action: "lambda:InvokeFunction",
        policy: "LambdaInvokePolicy",
    },
];

/// The `AWS::Lambda::EventInvokeConfig` a declaration's `EventInvokeConfig` becomes — its
/// logical id and the resource — or `None` for a declaration stating none.
///
/// The configuration is addressed by the function and ONE qualifier, so the generated resource
/// names the function it belongs to and the qualifier it is held against: the alias the
/// expansion publishes for an `AutoPublishAlias`, which is the version a caller of that alias
/// invokes, and otherwise the unpublished version. Where it is held against the alias, the
/// configuration is ordered AFTER it: the qualifier has to exist before anything can be held
/// against it.
///
/// The destinations travel as `AWS::Lambda::EventInvokeConfig` states them — each slot's
/// `Destination` alone — because the `Type` beside it in a SAM declaration is the macro's own
/// input, read here to decide the grant ([`target_grants`]) and no member of the resource the
/// declaration becomes.
pub(super) fn event_invoke_config(
    logical_id: &str,
    properties: &Value,
) -> Option<(String, Value)> {
    let declared = properties
        .get(EVENT_INVOKE_CONFIG_PROPERTY)
        .filter(|configuration| !configuration.is_null())?;
    let alias = super::auto_published_alias(properties);
    let mut configuration = Map::new();
    configuration.insert(
        FUNCTION_NAME_MEMBER.to_string(),
        json!({ super::REF: logical_id }),
    );
    configuration.insert(
        QUALIFIER_MEMBER.to_string(),
        alias
            .cloned()
            .unwrap_or_else(|| json!(UNPUBLISHED_QUALIFIER)),
    );
    super::copy_through(&mut configuration, declared, RETRY_PASSTHROUGH);
    if let Some(destinations) = destination_config(declared) {
        configuration.insert(DESTINATION_CONFIG_MEMBER.to_string(), destinations);
    }
    let mut generated = super::resource(EVENT_INVOKE_CONFIG_TYPE, configuration);
    if let (Some(alias), Some(members)) = (alias, generated.as_object_mut()) {
        members.insert(
            super::DEPENDS_ON.to_string(),
            json!(super::auto_published_alias_id(logical_id, alias)),
        );
    }
    Some((
        format!("{logical_id}{EVENT_INVOKE_CONFIG_PROPERTY}"),
        generated,
    ))
}

/// The `DestinationConfig` the generated configuration carries: each slot the declaration
/// states a destination in, carrying that destination alone.
///
/// `None` where the declaration names no destination at all, so the generated resource states
/// no empty configuration — a `PutFunctionEventInvokeConfig` with no destinations is a
/// configuration that CLEARS them.
fn destination_config(declared: &Value) -> Option<Value> {
    let declared = super::object(declared.get(DESTINATION_CONFIG_MEMBER));
    let mut config = Map::new();
    for slot in DESTINATION_SLOTS {
        let Some(destination) = declared
            .get(*slot)
            .and_then(|stated| stated.get(DESTINATION_MEMBER))
            .filter(|destination| !destination.is_null())
        else {
            continue;
        };
        config.insert(
            (*slot).to_string(),
            json!({ DESTINATION_MEMBER: destination }),
        );
    }
    (!config.is_empty()).then(|| Value::Object(config))
}

/// The inline policies the generated execution role carries for the asynchronous-invocation
/// targets `properties` names: one per write, allowing it on every target of this declaration
/// that takes that write.
///
/// The dead-letter target's grant is embedded under SAM's own name for it
/// ([`DEAD_LETTER_QUEUE_POLICY`]); a destination's under the function's logical id and the
/// fragment its kind publishes, so a role carries one policy per kind of destination however
/// many slots name one of that kind — two slots naming queues are one `sqs:SendMessage` grant
/// over both, since a second entry of the same name would displace the first rather than add
/// to it.
pub(super) fn target_grants(logical_id: &str, properties: &Value) -> Vec<Value> {
    let mut grants: Vec<Grant> = Vec::new();
    if let Some((target, write)) = declared_target(
        properties.get(DEAD_LETTER_QUEUE_PROPERTY),
        TARGET_ARN_MEMBER,
    ) {
        granted(
            &mut grants,
            DEAD_LETTER_QUEUE_POLICY.to_string(),
            write,
            target,
        );
    }
    let configuration = properties.get(EVENT_INVOKE_CONFIG_PROPERTY);
    let destinations = super::object(
        configuration.and_then(|stated| stated.get(DESTINATION_CONFIG_MEMBER)),
    );
    for slot in DESTINATION_SLOTS {
        let Some((destination, write)) = declared_target(destinations.get(*slot), DESTINATION_MEMBER)
        else {
            continue;
        };
        granted(
            &mut grants,
            format!("{logical_id}{}", write.policy),
            write,
            destination,
        );
    }
    grants.into_iter().map(Grant::inline_policy).collect()
}

/// One inline policy being built: the name it is embedded under, the call it allows and the
/// targets it allows that call on.
struct Grant {
    name: String,
    action: &'static str,
    targets: Vec<Value>,
}

impl Grant {
    /// The `Policies` entry it is, as an `AWS::IAM::Role` carries one: a document allowing the
    /// call on the targets, which is stated as the one value where there is only one — the
    /// form `Resource` takes for a single resource.
    fn inline_policy(self) -> Value {
        let targets = match self.targets.as_slice() {
            [only] => only.clone(),
            many => Value::Array(many.to_vec()),
        };
        json!({
            "PolicyName": self.name,
            "PolicyDocument": {
                "Version": "2012-10-17",
                "Statement": [{
                    "Action": self.action,
                    "Effect": "Allow",
                    "Resource": targets,
                }],
            },
        })
    }
}

/// Record that `target` is granted `write` under the policy name `name`, adding it to the
/// policy of that name where one is already being built.
fn granted(grants: &mut Vec<Grant>, name: String, write: &'static TargetWrite, target: &Value) {
    if let Some(existing) = grants.iter_mut().find(|grant| grant.name == name) {
        if !existing.targets.contains(target) {
            existing.targets.push(target.clone());
        }
        return;
    }
    grants.push(Grant {
        name,
        action: write.action,
        targets: vec![target.clone()],
    });
}

/// The target one declaration names under `member`, with the write it takes — or `None` where
/// it names none, or names one of a kind [`TARGET_WRITES`] states no write for.
fn declared_target<'a>(
    declared: Option<&'a Value>,
    member: &str,
) -> Option<(&'a Value, &'static TargetWrite)> {
    let declared = declared.filter(|stated| !stated.is_null())?;
    let target = declared
        .get(member)
        .filter(|target| !target.is_null())?;
    Some((target, write_of(declared.get(TYPE_MEMBER), target)?))
}

/// The write a target of the kind `declared_type` names takes.
///
/// The declared kind decides it, that property being the one the macro's input states it in.
/// Where the declaration states none, the kind is read off the SERVICE segment of the target's
/// own ARN, for a target spelled as a literal one: the write a record takes is the write of the
/// service the target belongs to, however the declaration happens to say which that is. A
/// target that is neither — a kind no entry carries, or an ARN this expansion does not resolve
/// — takes no stated write, so no policy is generated for it.
fn write_of(declared_type: Option<&Value>, target: &Value) -> Option<&'static TargetWrite> {
    if let Some(kind) = declared_type.and_then(Value::as_str) {
        return TARGET_WRITES.iter().find(|write| write.declared == kind);
    }
    let vendor = ::service_common::arn::vendor(target.as_str()?)?;
    TARGET_WRITES.iter().find(|write| write.vendor == vendor)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the grants table: the case, the function's properties, and the policy name
    /// and action expected of each grant it generates.
    type GrantRow = (&'static str, Value, &'static [(&'static str, &'static str)]);

    /// RULE: every asynchronous-invocation target a declaration names is granted on the
    /// generated role — one inline policy allowing the write that target's own service takes,
    /// over the target as the declaration spells it.
    ///
    /// The rows span what the rule generalises over: which property names the target (the
    /// dead-letter one, each destination slot), the KIND of target (each entry of
    /// [`TARGET_WRITES`], including ones the cited case did not use), how the kind is stated
    /// (the declared `Type`, or the service segment of a literal ARN), how the target itself is
    /// spelled (an intrinsic, a literal ARN) and a declaration that names no target at all.
    #[test]
    fn every_named_target_is_granted_the_write_its_service_takes() {
        let rows: &[GrantRow] = &[
            (
                "a dead-letter queue, as a reference to a queue of the same template",
                json!({
                    "DeadLetterQueue": {
                        "Type": "SQS",
                        "TargetArn": { "Fn::GetAtt": ["Dlq", "Arn"] },
                    },
                }),
                &[("DeadLetterQueuePolicy", "sqs:SendMessage")],
            ),
            (
                "a dead-letter topic",
                json!({
                    "DeadLetterQueue": {
                        "Type": "SNS",
                        "TargetArn": "arn:aws:sns:us-east-1:000000000000:failures",
                    },
                }),
                &[("DeadLetterQueuePolicy", "sns:Publish")],
            ),
            (
                "an on-failure queue destination",
                json!({
                    "EventInvokeConfig": {
                        "DestinationConfig": {
                            "OnFailure": {
                                "Type": "SQS",
                                "Destination": { "Fn::GetAtt": ["Dlq", "Arn"] },
                            },
                        },
                    },
                }),
                &[("FnSqsSendMessagePolicy", "sqs:SendMessage")],
            ),
            (
                "an on-success event bus and an on-failure function",
                json!({
                    "EventInvokeConfig": {
                        "DestinationConfig": {
                            "OnSuccess": {
                                "Type": "EventBridge",
                                "Destination": "arn:aws:events:us-east-1:000000000000:event-bus/default",
                            },
                            "OnFailure": {
                                "Type": "Lambda",
                                "Destination": "arn:aws:lambda:us-east-1:000000000000:function:handler",
                            },
                        },
                    },
                }),
                &[
                    ("FnEventBridgePutEventsPolicy", "events:PutEvents"),
                    ("FnLambdaInvokePolicy", "lambda:InvokeFunction"),
                ],
            ),
            (
                "both slots naming a queue, which is one grant over both",
                json!({
                    "EventInvokeConfig": {
                        "DestinationConfig": {
                            "OnSuccess": {
                                "Type": "SQS",
                                "Destination": "arn:aws:sqs:us-east-1:000000000000:done",
                            },
                            "OnFailure": {
                                "Type": "SQS",
                                "Destination": "arn:aws:sqs:us-east-1:000000000000:failed",
                            },
                        },
                    },
                }),
                &[("FnSqsSendMessagePolicy", "sqs:SendMessage")],
            ),
            (
                "a destination whose kind is read off its own ARN",
                json!({
                    "EventInvokeConfig": {
                        "DestinationConfig": {
                            "OnFailure": {
                                "Destination": "arn:aws:sqs:us-east-1:000000000000:failed",
                            },
                        },
                    },
                }),
                &[("FnSqsSendMessagePolicy", "sqs:SendMessage")],
            ),
            (
                "a dead-letter target and a destination together",
                json!({
                    "DeadLetterQueue": {
                        "Type": "SQS",
                        "TargetArn": "arn:aws:sqs:us-east-1:000000000000:parked",
                    },
                    "EventInvokeConfig": {
                        "DestinationConfig": {
                            "OnFailure": {
                                "Type": "SNS",
                                "Destination": "arn:aws:sns:us-east-1:000000000000:failures",
                            },
                        },
                    },
                }),
                &[
                    ("DeadLetterQueuePolicy", "sqs:SendMessage"),
                    ("FnSnsPublishPolicy", "sns:Publish"),
                ],
            ),
            (
                "a declaration naming no asynchronous target at all",
                json!({ "Handler": "index.handler" }),
                &[],
            ),
        ];
        for (case, properties, expected) in rows {
            let grants = target_grants("Fn", properties);
            let named: Vec<(String, String)> = grants
                .iter()
                .map(|grant| {
                    (
                        grant["PolicyName"].as_str().unwrap_or_default().to_string(),
                        grant["PolicyDocument"]["Statement"][0]["Action"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect();
            let want: Vec<(String, String)> = expected
                .iter()
                .map(|(name, action)| ((*name).to_string(), (*action).to_string()))
                .collect();
            assert_eq!(
                named, want,
                "case {case:?}: expected the grants {want:?}, got {named:?} from {grants:?}"
            );
            for grant in &grants {
                assert_eq!(
                    grant["PolicyDocument"]["Statement"][0]["Effect"].as_str(),
                    Some("Allow"),
                    "case {case:?}: expected every generated grant to ALLOW, got {grant:?}"
                );
            }
        }
    }

    /// RULE: a declaration's `EventInvokeConfig` becomes an `AWS::Lambda::EventInvokeConfig`
    /// named for the function, held against the alias the expansion publishes where there is
    /// one and against the unpublished version otherwise, carrying each slot's destination
    /// alone.
    #[test]
    fn the_configuration_names_the_function_and_the_qualifier_it_is_held_against() {
        // (case, the function's properties, the qualifier, whether it waits for an alias)
        let rows: &[(&str, Value, Value, Option<&str>)] = &[
            (
                "no alias: the unpublished version",
                json!({ "EventInvokeConfig": { "MaximumRetryAttempts": 0 } }),
                json!("$LATEST"),
                None,
            ),
            (
                "an alias the expansion publishes",
                json!({
                    "AutoPublishAlias": "live",
                    "EventInvokeConfig": { "MaximumRetryAttempts": 2 },
                }),
                json!("live"),
                Some("FnAliaslive"),
            ),
            (
                "a declaration that states no configuration at all",
                json!({ "Handler": "index.handler" }),
                Value::Null,
                None,
            ),
        ];
        for (case, properties, qualifier, waits_for) in rows {
            let expanded = event_invoke_config("Fn", properties);
            if qualifier.is_null() {
                assert!(
                    expanded.is_none(),
                    "case {case:?}: expected no configuration, got {expanded:?}"
                );
                continue;
            }
            let (logical_id, generated) = expanded.unwrap_or_else(|| {
                panic!("case {case:?}: expected a generated configuration, got none")
            });
            assert_eq!(
                logical_id, "FnEventInvokeConfig",
                "case {case:?}: expected the configuration to be named for the function, got \
                 {logical_id:?}"
            );
            assert_eq!(
                generated["Type"].as_str(),
                Some(EVENT_INVOKE_CONFIG_TYPE),
                "case {case:?}: expected {EVENT_INVOKE_CONFIG_TYPE:?}, got {generated:?}"
            );
            assert_eq!(
                &generated["Properties"][QUALIFIER_MEMBER],
                qualifier,
                "case {case:?}: expected the qualifier {qualifier:?}, got {generated:?}"
            );
            assert_eq!(
                &generated["Properties"][FUNCTION_NAME_MEMBER],
                &json!({ "Ref": "Fn" }),
                "case {case:?}: expected the configuration to name the function, got {generated:?}"
            );
            assert_eq!(
                generated.get(super::super::DEPENDS_ON).and_then(Value::as_str),
                *waits_for,
                "case {case:?}: expected the configuration to wait for {waits_for:?}, got \
                 {generated:?}"
            );
        }
    }

    /// RULE: a destination travels into the generated resource as its `Destination` alone —
    /// the `Type` beside it is the macro's own input, which the target type publishes no
    /// member for.
    #[test]
    fn a_destination_travels_without_the_macros_own_type_member() {
        let properties = json!({
            "EventInvokeConfig": {
                "DestinationConfig": {
                    "OnFailure": {
                        "Type": "SQS",
                        "Destination": { "Fn::GetAtt": ["Dlq", "Arn"] },
                    },
                },
            },
        });
        let (_, generated) = event_invoke_config("Fn", &properties)
            .expect("a declaration stating a destination expands into a configuration");
        let destinations = &generated["Properties"][DESTINATION_CONFIG_MEMBER];
        assert_eq!(
            destinations,
            &json!({ "OnFailure": { "Destination": { "Fn::GetAtt": ["Dlq", "Arn"] } } }),
            "case \"an on-failure queue\": expected the destination alone, got {destinations:?}"
        );
    }
}
