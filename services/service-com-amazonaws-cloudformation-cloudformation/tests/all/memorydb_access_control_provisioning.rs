// SPDX-License-Identifier: CC0-1.0

//! A stack that reports `CREATE_COMPLETE` has really created the `AWS::MemoryDB::User` and
//! `AWS::MemoryDB::ACL` its template declares — in Amazon MemoryDB, with the configuration the
//! declaration carries — and a declaration that service REFUSES fails the resource with that
//! service's own sentence.
//!
//! The rule under test: **a resource type CloudFormation provisions is created through the
//! OWNING service's own create, so the handle the stack publishes for it (`Ref`, and the ARN
//! `Fn::GetAtt` answers) resolves in that service's own reads, and a stack that reports the
//! resource created is a stack whose resource that service lists.** Amazon MemoryDB addresses a
//! user by its `UserName` and an ACL by its `ACLName` (`DescribeUsers$UserName`,
//! `DescribeACLs$ACLName`, `UpdateUser`, `UpdateACL`, `DeleteUser`, `DeleteACL`), so the id
//! this stack publishes is that name and the UNFILTERED listing — the only thing a client
//! auditing an account can do — reports the user and the ACL the stack claims to own.
//!
//! The rows differ along what the rule generalises over: the template spelling (JSON with
//! long-form intrinsics, YAML with short-form), the authentication mode a user's credentials
//! are issued under (`password` with one password, `password` with two, `iam` with none), the
//! shape of the access string (one already in its canonical form, one the service canonicalises),
//! the ACL's membership size (one member, two, and a stack with no ACL at all), and whether the
//! template NAMES the user or leaves the name to CloudFormation.
//!
//! Beside the table, the other half of the same agreement: a user whose declared password
//! breaks that service's own length rule fails the resource with MemoryDB's own sentence and
//! leaves no user behind
//! ([`a_user_memorydb_refuses_fails_the_resource_and_creates_nothing`]), and a stack whose
//! update DROPS the ACL leaves the user it listed `active` and listed
//! ([`dropping_the_acl_leaves_the_user_active_in_memorydb`]).

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    assert_sdk_diagnostic_with_attempts, call_in, member, physical_resource_id_in,
    quoted_and_class, reported_failures, router, settled_stack, settled_stack_status, xml_text,
    xml_texts, REGION,
};
use service_com_amazonaws_memorydb_amazonmemorydb::state::{
    acl_arn, normalise_access_string, user_arn, MAX_PASSWORD_LEN, MAX_RESOURCE_NAME_LEN,
    MIN_PASSWORD_LEN,
};

/// Amazon MemoryDB's `X-Amz-Target` prefix, from its model's service shape
/// (`AmazonMemoryDB`), on the `awsJson1_1` wire that service publishes.
const MEMORYDB_TARGET_PREFIX: &str = "AmazonMemoryDB";

/// The name Amazon MemoryDB's SDK reports that service under, which the diagnostic it appends
/// to a refused call's message states (that model's own `sdkId`, as its client name spells it).
const MEMORYDB_SDK_NAME: &str = "MemoryDb";

/// The status Amazon MemoryDB reports a user and an ACL in once it is serving
/// (`User$Status` / `ACL$Status`).
const ACTIVE: &str = "active";

/// How many pages of an unfiltered listing a case reads before it gives up: the listing is
/// `@paginated`, so a client auditing the account pages it rather than reading one answer.
const MAX_PAGES: usize = 20;

/// Call one Amazon MemoryDB operation over the awsJson1_1 wire its model declares, signed for
/// `REGION` — the credential scope is what routes it and what that service reads its Region
/// from.
async fn memorydb(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("memorydb.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("{MEMORYDB_TARGET_PREFIX}.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/memorydb/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(&response.into_body()).unwrap_or(Value::Null);
    (status, payload)
}

/// Every entry of one UNFILTERED listing, paged the way a client auditing the account pages
/// it: `operation` is the describe and `list` the member its answer carries the page under.
async fn every_listed(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    list: &str,
) -> Vec<Value> {
    let mut entries = Vec::new();
    let mut next: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut request = json!({});
        if let Some(token) = &next {
            request["NextToken"] = Value::String(token.clone());
        }
        let (status, answer) = memorydb(router, operation, &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} with no filter must answer 200, got {status} {answer}"
        );
        entries.extend(
            answer
                .get(list)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        );
        next = answer
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if next.is_none() {
            return entries;
        }
    }
    panic!("case {case:?}: {operation} never stopped paging")
}

/// The one entry of an unfiltered listing whose `Name` is `name`, or `None` when the listing
/// carries none — which is the defect this suite is about.
fn listed_as(entries: &[Value], name: &str) -> Option<Value> {
    let matching: Vec<&Value> = entries
        .iter()
        .filter(|entry| entry.get("Name").and_then(Value::as_str) == Some(name))
        .collect();
    assert!(
        matching.len() <= 1,
        "expected at most one row named {name:?}, got {matching:?}"
    );
    matching.first().map(|entry| (*entry).clone())
}

/// The tags Amazon MemoryDB holds on `arn`, as the key/value map a client reads them as.
async fn held_tags(router: &MultiServiceRouter, case: &str, arn: &str) -> BTreeMap<String, String> {
    let (status, answer) = memorydb(router, "ListTags", &json!({ "ResourceArn": arn })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListTags({arn}) must answer 200, got {status} {answer}"
    );
    answer
        .get("TagList")
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(|tag| {
                    Some((
                        tag.get("Key")?.as_str()?.to_string(),
                        tag.get("Value")?.as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A `DescribeStacks` answer's `Outputs`, as the key/value map a client reads it as.
fn outputs_of(xml: &str) -> BTreeMap<String, String> {
    xml_texts(xml, "OutputKey")
        .into_iter()
        .zip(xml_texts(xml, "OutputValue"))
        .collect()
}

/// One row of the table: a template, and what the rule says the user — and the ACL beside it,
/// where the row declares one — must then be in Amazon MemoryDB.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    /// The template body, in the form the row writes it (JSON or YAML).
    template: &'static str,
    /// The name the template declares for the user, or `None` for a template that names it
    /// nowhere — whose user carries the name CloudFormation generated.
    declared_user: Option<&'static str>,
    /// The access string the declaration states, whose CANONICAL form is what the service
    /// stores and reports.
    declared_access_string: &'static str,
    /// The `Authentication.Type` that service must report for the user, and the number of
    /// passwords it must report (`None` for an `iam` user, which holds none).
    expected_authentication: (&'static str, Option<i64>),
    /// The ACL the row declares and the members it lists, or `None` for a row that declares no
    /// ACL at all.
    declared_acl: Option<(&'static str, &'static [&'static str])>,
    /// The tags the user's own declaration asks for.
    declared_tags: &'static [(&'static str, &'static str)],
}

const ROWS: &[Row] = &[
    // The reported case: a user and an ACL listing it, declared in JSON with a password.
    Row {
        case: "a password user and the acl listing it, in json",
        stack_name: "memorydb-access-json",
        template: r#"{
            "Parameters": { "UserPassword": { "Type": "String", "NoEcho": true } },
            "Resources": {
                "User": {
                    "Type": "AWS::MemoryDB::User",
                    "Properties": {
                        "UserName": "orders-reader",
                        "AccessString": "on ~* &* +@all",
                        "AuthenticationMode": {
                            "Type": "password",
                            "Passwords": [{ "Ref": "UserPassword" }]
                        },
                        "Tags": [
                            { "Key": "Owner", "Value": "orders" },
                            { "Key": "Tier", "Value": "prod" }
                        ]
                    }
                },
                "Acl": {
                    "Type": "AWS::MemoryDB::ACL",
                    "Properties": {
                        "ACLName": "orders-access",
                        "UserNames": [{ "Ref": "User" }]
                    }
                }
            },
            "Outputs": {
                "UserRef": { "Value": { "Ref": "User" } },
                "UserArn": { "Value": { "Fn::GetAtt": ["User", "Arn"] } },
                "AclRef": { "Value": { "Ref": "Acl" } },
                "AclArn": { "Value": { "Fn::GetAtt": ["Acl", "Arn"] } }
            }
        }"#,
        declared_user: Some("orders-reader"),
        declared_access_string: "on ~* &* +@all",
        expected_authentication: ("password", Some(1)),
        declared_acl: Some(("orders-access", &["orders-reader"])),
        declared_tags: &[("Owner", "orders"), ("Tier", "prod")],
    },
    // The YAML spelling with the short-form intrinsics, an `iam` user that holds no password
    // at all, an access string the service CANONICALISES, and an ACL with two members.
    Row {
        case: "an iam user, a canonicalised access string and a two-member acl, in yaml",
        stack_name: "memorydb-access-yaml",
        template: concat!(
            "Resources:\n",
            "  User:\n",
            "    Type: AWS::MemoryDB::User\n",
            "    Properties:\n",
            "      UserName: carts-reader\n",
            "      AccessString: on ~cart:* +@read\n",
            "      AuthenticationMode:\n",
            "        Type: iam\n",
            "      Tags:\n",
            "        - Key: Owner\n",
            "          Value: carts\n",
            "  Other:\n",
            "    Type: AWS::MemoryDB::User\n",
            "    Properties:\n",
            "      UserName: carts-writer\n",
            "      AccessString: on ~cart:* &* +@all\n",
            "      AuthenticationMode:\n",
            "        Type: password\n",
            "        Passwords:\n",
            "          - a-sixteen-chars0\n",
            "          - another-sixteen0\n",
            "  Acl:\n",
            "    Type: AWS::MemoryDB::ACL\n",
            "    Properties:\n",
            "      ACLName: carts-access\n",
            "      UserNames:\n",
            "        - !Ref User\n",
            "        - !Ref Other\n",
            "Outputs:\n",
            "  UserRef:\n",
            "    Value: !Ref User\n",
            "  UserArn:\n",
            "    Value: !GetAtt User.Arn\n",
            "  AclRef:\n",
            "    Value: !Ref Acl\n",
            "  AclArn:\n",
            "    Value: !GetAtt Acl.Arn\n",
        ),
        declared_user: Some("carts-reader"),
        declared_access_string: "on ~cart:* +@read",
        expected_authentication: ("iam", None),
        declared_acl: Some(("carts-access", &["carts-reader", "carts-writer"])),
        declared_tags: &[("Owner", "carts")],
    },
    // A user the template does not NAME — whose name CloudFormation generates, held to the
    // rule Amazon MemoryDB accepts a name under — and no ACL at all.
    Row {
        case: "a user whose name cloudformation generates, with two passwords and no acl",
        stack_name: "memorydb-access-generated",
        template: r#"{
            "Resources": {
                "User": {
                    "Type": "AWS::MemoryDB::User",
                    "Properties": {
                        "AccessString": "off ~audit:* resetchannels -@all",
                        "AuthenticationMode": {
                            "Type": "password",
                            "Passwords": ["a-sixteen-chars0", "another-sixteen0"]
                        }
                    }
                }
            },
            "Outputs": {
                "UserRef": { "Value": { "Ref": "User" } },
                "UserArn": { "Value": { "Fn::GetAtt": ["User", "Arn"] } }
            }
        }"#,
        declared_user: None,
        declared_access_string: "off ~audit:* resetchannels -@all",
        expected_authentication: ("password", Some(2)),
        declared_acl: None,
        declared_tags: &[],
    },
];

/// RULE: a user and an ACL an `CREATE_COMPLETE` stack declares exist in Amazon MemoryDB — the
/// unfiltered listing reports each under the name the stack published, with the ARN, the access
/// string, the authentication and the membership the declaration asked for — and a delete of
/// the stack takes both out of that service again.
#[tokio::test]
async fn a_complete_stack_has_created_its_memorydb_user_and_acl() {
    for row in ROWS {
        let case = row.case;
        let router = router();

        let mut members = vec![
            member("StackName", row.stack_name),
            member("TemplateBody", row.template),
            member("Tags.member.1.Key", "Stack"),
            member("Tags.member.1.Value", "memorydb-access-suite"),
        ];
        if row.template.contains("UserPassword") {
            members.push(member("Parameters.member.1.ParameterKey", "UserPassword"));
            members.push(member(
                "Parameters.member.1.ParameterValue",
                "a-sixteen-chars0",
            ));
        }
        let (status, body) = call_in(&router, REGION, "CreateStack", &members).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
        );

        let described = settled_stack(case, &router, REGION, row.stack_name).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected CREATE_COMPLETE, got {described} after {:?}",
            reported_failures(&router, REGION, row.stack_name).await
        );

        // The physical id IS the name Amazon MemoryDB addresses the user by, over the name the
        // template asked for or the one CloudFormation generated for a template that named
        // nothing.
        let user_name =
            physical_resource_id_in(&router, case, REGION, row.stack_name, "User").await;
        if let Some(declared) = row.declared_user {
            assert_eq!(
                user_name, declared,
                "case {case:?}: expected the id to be the declared name {declared:?}, got \
                 {user_name:?}"
            );
        }
        assert!(
            (1..=MAX_RESOURCE_NAME_LEN).contains(&user_name.chars().count()),
            "case {case:?}: expected a name inside MemoryDB's own name rule, got {user_name:?}"
        );

        let outputs = outputs_of(&described);
        let expected_user_arn = user_arn(REGION, &user_name);
        assert_eq!(
            outputs.get("UserRef").map(String::as_str),
            Some(user_name.as_str()),
            "case {case:?}: expected Ref to be the user's name, got {outputs:?}"
        );
        assert_eq!(
            outputs.get("UserArn"),
            Some(&expected_user_arn),
            "case {case:?}: expected Fn::GetAtt Arn to be {expected_user_arn}, got {outputs:?}"
        );

        // The listing a client auditing the account reads — unfiltered, every page — reports
        // the user the stack claims to own.
        let users = every_listed(&router, case, "DescribeUsers", "Users").await;
        let listed = listed_as(&users, &user_name).unwrap_or_else(|| {
            panic!("case {case:?}: DescribeUsers found {users:?} for name {user_name:?}")
        });
        assert_eq!(
            listed.get("ARN").and_then(Value::as_str),
            Some(expected_user_arn.as_str()),
            "case {case:?}: expected the listed user's ARN to be the one the stack published, \
             got {listed}"
        );
        let expected_access_string = normalise_access_string(row.declared_access_string);
        assert_eq!(
            listed.get("AccessString").and_then(Value::as_str),
            Some(expected_access_string.as_str()),
            "case {case:?}: expected the declared access string in its canonical form \
             {expected_access_string:?}, got {listed}"
        );
        let (expected_type, expected_passwords) = row.expected_authentication;
        assert_eq!(
            listed
                .get("Authentication")
                .and_then(|authentication| authentication.get("Type"))
                .and_then(Value::as_str),
            Some(expected_type),
            "case {case:?}: expected Authentication.Type {expected_type:?}, got {listed}"
        );
        assert_eq!(
            listed
                .get("Authentication")
                .and_then(|authentication| authentication.get("PasswordCount"))
                .and_then(Value::as_i64),
            expected_passwords,
            "case {case:?}: expected PasswordCount {expected_passwords:?}, got {listed}"
        );
        assert_eq!(
            listed.get("Status").and_then(Value::as_str),
            Some(ACTIVE),
            "case {case:?}: a user a complete stack created is usable at once, got {listed}"
        );

        // ...and the FILTERED read of the same user answers the same row.
        let (status, filtered) =
            memorydb(&router, "DescribeUsers", &json!({ "UserName": user_name })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeUsers({user_name}) must answer 200, got {status} {filtered}"
        );
        assert_eq!(
            filtered
                .get("Users")
                .and_then(Value::as_array)
                .map(Vec::as_slice),
            Some([listed.clone()].as_slice()),
            "case {case:?}: expected the filtered read to answer the listed user, got {filtered}"
        );

        // The tags the declaration asked for are on the user in MemoryDB, beside the stack's
        // own, resolved by the ARN the stack published.
        let tags = held_tags(&router, case, &expected_user_arn).await;
        for (key, value) in row.declared_tags {
            assert_eq!(
                tags.get(*key).map(String::as_str),
                Some(*value),
                "case {case:?}: expected tag {key:?} to be {value:?}, got {tags:?}"
            );
        }
        assert_eq!(
            tags.get("Stack").map(String::as_str),
            Some("memorydb-access-suite"),
            "case {case:?}: expected the stack's own tag to be propagated, got {tags:?}"
        );

        // And the ACL the row declares, with the membership it listed, reported `active`.
        if let Some((declared_acl, members)) = row.declared_acl {
            let acl_name =
                physical_resource_id_in(&router, case, REGION, row.stack_name, "Acl").await;
            assert_eq!(
                acl_name, declared_acl,
                "case {case:?}: expected the ACL's id to be its declared name, got {acl_name:?}"
            );
            let expected_acl_arn = acl_arn(REGION, &acl_name);
            assert_eq!(
                outputs.get("AclArn"),
                Some(&expected_acl_arn),
                "case {case:?}: expected the ACL's Fn::GetAtt Arn to be {expected_acl_arn}, got \
                 {outputs:?}"
            );
            let acls = every_listed(&router, case, "DescribeACLs", "ACLs").await;
            let listed_acl = listed_as(&acls, &acl_name).unwrap_or_else(|| {
                panic!("case {case:?}: DescribeACLs found {acls:?} for name {acl_name:?}")
            });
            assert_eq!(
                listed_acl.get("ARN").and_then(Value::as_str),
                Some(expected_acl_arn.as_str()),
                "case {case:?}: expected the listed ACL's ARN to be the published one, got \
                 {listed_acl}"
            );
            assert_eq!(
                listed_acl.get("Status").and_then(Value::as_str),
                Some(ACTIVE),
                "case {case:?}: a complete stack's ACL is serving, got {listed_acl}"
            );
            let mut listed_members: Vec<String> = listed_acl
                .get("UserNames")
                .and_then(Value::as_array)
                .map(|names| {
                    names
                        .iter()
                        .filter_map(|name| name.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            listed_members.sort();
            let mut expected_members: Vec<String> =
                members.iter().map(|name| (*name).to_string()).collect();
            expected_members.sort();
            assert_eq!(
                listed_members, expected_members,
                "case {case:?}: expected the declared membership, got {listed_acl}"
            );
        }

        // The other half of the lifecycle: a stack whose delete completes has taken the user —
        // and the ACL — out of Amazon MemoryDB, so the names it published resolve to nothing.
        let (status, body) = call_in(
            &router,
            REGION,
            "DeleteStack",
            &[member("StackName", row.stack_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
        );
        let settled = settled_stack(case, &router, REGION, row.stack_name).await;
        let reported = xml_text(&settled, "StackStatus").unwrap_or_default();
        assert!(
            reported.is_empty() || reported == "DELETE_COMPLETE",
            "case {case:?}: expected the delete to complete, got {reported:?} after {:?}",
            reported_failures(&router, REGION, row.stack_name).await
        );
        let users = every_listed(&router, case, "DescribeUsers", "Users").await;
        assert!(
            listed_as(&users, &user_name).is_none(),
            "case {case:?}: expected the deleted stack's user to be gone, got {users:?}"
        );
        if let Some((declared_acl, _)) = row.declared_acl {
            let acls = every_listed(&router, case, "DescribeACLs", "ACLs").await;
            assert!(
                listed_as(&acls, declared_acl).is_none(),
                "case {case:?}: expected the deleted stack's ACL to be gone, got {acls:?}"
            );
        }
    }
}

/// RULE, the refusal half: a declaration the owning service refuses fails the resource with
/// THAT service's own sentence and leaves nothing behind — the stack does not report a user
/// MemoryDB never made.
///
/// The case is the password LENGTH rule, which that service states as a bound
/// (`MIN_PASSWORD_LEN`), so the row below is one value outside it and the table above carries
/// values inside it.
#[tokio::test]
async fn a_user_memorydb_refuses_fails_the_resource_and_creates_nothing() {
    let case = "a password shorter than the service's own bound";
    let router = router();
    let template = r#"{
        "Resources": {
            "User": {
                "Type": "AWS::MemoryDB::User",
                "Properties": {
                    "UserName": "short-password-user",
                    "AccessString": "on ~* &* +@all",
                    "AuthenticationMode": { "Type": "password", "Passwords": ["tooshort"] }
                }
            }
        }
    }"#;
    let (status, body) = call_in(
        &router,
        REGION,
        "CreateStack",
        &[
            member("StackName", "memorydb-short-password"),
            member("TemplateBody", template),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );

    let settled = settled_stack_status(case, &router, REGION, "memorydb-short-password").await;
    assert!(
        settled.starts_with("ROLLBACK") || settled == "CREATE_FAILED",
        "case {case:?}: expected the stack not to complete, got {settled:?}"
    );
    let failures = reported_failures(&router, REGION, "memorydb-short-password").await;
    let reason = failures
        .iter()
        .find(|(logical_id, _, _)| logical_id == "User")
        .map(|(_, _, reason)| reason.clone())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a failed User resource, got {failures:?}")
        });
    // The reason is the OWNING service's own sentence, carrying the bound it states, wrapped in
    // the diagnostic its SDK appends to the exception it raises for a refused call — and filed
    // under the class the provider puts a refusal it has no mapping for in.
    let (quoted, class) = quoted_and_class(case, &reason);
    assert!(
        quoted.starts_with(&format!(
            "Passwords length must be between {MIN_PASSWORD_LEN}-{MAX_PASSWORD_LEN} characters."
        )),
        "case {case:?}: expected the owning service's own password-length sentence, got \
         {quoted:?}"
    );
    assert_sdk_diagnostic_with_attempts(case, &quoted, MEMORYDB_SDK_NAME, 400);
    assert_eq!(
        class, "GeneralServiceException",
        "case {case:?}: expected the class a provider files an unmapped refusal under, got \
         {reason:?}"
    );

    let users = every_listed(&router, case, "DescribeUsers", "Users").await;
    assert!(
        listed_as(&users, "short-password-user").is_none(),
        "case {case:?}: expected no user for a refused create, got {users:?}"
    );
}

/// RULE, the update half: a deployment that DROPS the ACL takes it out of Amazon MemoryDB and
/// leaves the user it listed `active` and listed — the user is a resource of its own, not part
/// of the ACL.
#[tokio::test]
async fn dropping_the_acl_leaves_the_user_active_in_memorydb() {
    let case = "an update that drops the acl";
    let router = router();
    let stack = "memorydb-access-update";
    let with_acl = r#"{
        "Resources": {
            "User": {
                "Type": "AWS::MemoryDB::User",
                "Properties": {
                    "UserName": "audit-reader",
                    "AccessString": "on ~* &* +@all",
                    "AuthenticationMode": { "Type": "iam" }
                }
            },
            "Acl": {
                "Type": "AWS::MemoryDB::ACL",
                "Properties": { "ACLName": "audit-access", "UserNames": [{ "Ref": "User" }] }
            }
        }
    }"#;
    let without_acl = r#"{
        "Resources": {
            "User": {
                "Type": "AWS::MemoryDB::User",
                "Properties": {
                    "UserName": "audit-reader",
                    "AccessString": "on ~audit:* &* +@all",
                    "AuthenticationMode": { "Type": "iam" }
                }
            }
        }
    }"#;

    let (status, body) = call_in(
        &router,
        REGION,
        "CreateStack",
        &[
            member("StackName", stack),
            member("TemplateBody", with_acl),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled, "CREATE_COMPLETE",
        "case {case:?}: expected CREATE_COMPLETE, got {settled:?} after {:?}",
        reported_failures(&router, REGION, stack).await
    );

    let (status, body) = call_in(
        &router,
        REGION,
        "UpdateStack",
        &[
            member("StackName", stack),
            member("TemplateBody", without_acl),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with body {body}"
    );
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled, "UPDATE_COMPLETE",
        "case {case:?}: expected UPDATE_COMPLETE, got {settled:?} after {:?}",
        reported_failures(&router, REGION, stack).await
    );

    // The ACL is gone from the service that owned it...
    let acls = every_listed(&router, case, "DescribeACLs", "ACLs").await;
    assert!(
        listed_as(&acls, "audit-access").is_none(),
        "case {case:?}: expected the dropped ACL to be gone, got {acls:?}"
    );
    // ...and the user it listed is still there, serving, carrying the access string the new
    // revision declares — applied in place through that service's own `UpdateUser`.
    let users = every_listed(&router, case, "DescribeUsers", "Users").await;
    let listed = listed_as(&users, "audit-reader").unwrap_or_else(|| {
        panic!("case {case:?}: expected the user to outlive the ACL, got {users:?}")
    });
    assert_eq!(
        listed.get("Status").and_then(Value::as_str),
        Some(ACTIVE),
        "case {case:?}: expected the user to be active, got {listed}"
    );
    let expected = normalise_access_string("on ~audit:* &* +@all");
    assert_eq!(
        listed.get("AccessString").and_then(Value::as_str),
        Some(expected.as_str()),
        "case {case:?}: expected the re-declared access string {expected:?}, got {listed}"
    );
    assert_eq!(
        listed
            .get("ACLNames")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(0),
        "case {case:?}: expected the user to belong to no ACL now, got {listed}"
    );
}
