// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a request whose value the MODEL's own rules reject — a value
//! outside a declared enum catalog, or text no blob can be read out of — driven over the wire
//! the service actually speaks: `ec2Query`, through the crate's shared [`super::ec2_query`]
//! harness.
//!
//! The rule under test: EC2 declares no error SHAPES at all
//! (`smithy_query(query="operation", …)` reports `errors: []` for every operation), so the
//! `<Code>` is the whole contract a client branches on — and EC2 answers a refusal of this
//! class with ITS OWN code and ITS OWN sentence for the parameter at fault, never the
//! framework's model-constraint code (`ValidationError`, which is no EC2 error code) over a
//! clause that states the whole value set. Which code and which sentence is a fact of the
//! parameter's TYPE:
//!
//! * a location type outside `LocationType` is `InvalidParameterValue` naming the value and the
//!   location types the model publishes (pinned by [`super::instance_type_offerings`], the
//!   operation that carries that member);
//! * an endpoint type outside `VpcEndpointType` is EC2's own `InvalidVpcEndpointType` naming the
//!   value and the types it accepts;
//! * a tag specification's resource type outside `ResourceType` is the request-parameter
//!   layer's `InvalidParameter`, worded about the OPERATION the request named — which resource
//!   types a call may tag being a fact of that call rather than of a global value set;
//! * a key pair's type or format outside its catalog is `InvalidParameterValue` over AWS's own
//!   validation clause for the value, which is what AWS was recorded answering for those two
//!   members;
//! * a value a blob cannot be read out of, or a NAME carrying characters beyond ASCII, is
//!   `InvalidParameterValue` naming the parameter a caller has to fix — the one sentence this
//!   crate words that class with, whichever member carried the value — rather than the
//!   transport-level read failure the framework's own reader reports for a blob.
//!
//! Each table spans the class it is about — the value is wrong in a different way in every row
//! (another case of a published value, a near miss, another vocabulary's word, the empty
//! string) — and each table carries the control that the published values are SERVED, so the
//! refusals are the value's doing rather than a surface this service never serves.

use service_com_amazonaws_ec2_amazonec2 as ec2;

use super::ec2_query::{call, error_code, error_message};
use super::wire::param;

/// The Region every call of this suite is signed for: the refusals here are decided before any
/// Region-scoped store is read, so the Region only selects the endpoint that answers.
const REGION: &str = "us-east-1";

/// A well-formed VPC id, so a `CreateVpcEndpoint` row is refused for the member under test
/// rather than for an id no reader can parse. Nothing of this suite resolves it: every row is
/// answered before the handler runs, and the control row asserts only that the endpoint TYPE is
/// not what it was refused for.
const WELL_FORMED_VPC_ID: &str = "vpc-0123456789abcdef0";

/// The framework's own code for a value it refused against a rule the model declares — the one
/// code no row of this suite may answer, because EC2 answers none of its refusals with it.
const MODEL_CONSTRAINT_CODE: &str = "ValidationError";

/// One `CreateVpcEndpoint` naming `endpoint_type`.
fn endpoint_of_type(endpoint_type: &str) -> Vec<(String, String)> {
    vec![
        param("VpcId", WELL_FORMED_VPC_ID),
        param("ServiceName", "com.amazonaws.us-east-1.s3"),
        param("VpcEndpointType", endpoint_type),
    ]
}

/// One `CreateVpc` whose tag specification names `resource_type`.
fn vpc_tagging(resource_type: &str) -> Vec<(String, String)> {
    vec![
        param("CidrBlock", "10.0.0.0/16"),
        param("TagSpecification.1.ResourceType", resource_type),
        param("TagSpecification.1.Tag.1.Key", "Owner"),
        param("TagSpecification.1.Tag.1.Value", "TeamA"),
    ]
}

/// An endpoint type outside the modelled catalog is EC2's own `InvalidVpcEndpointType`, naming
/// the value and the types EC2 offers.
///
/// The rows differ in how the value is wrong: a published type in another case (the whole value
/// lower-cased and one word of it upper-cased), a near miss, another vocabulary's word, and the
/// empty string.
#[tokio::test]
async fn an_unreadable_vpc_endpoint_type_is_refused_with_ec2s_own_code() {
    let (router, _engine) = super::ec2_query::emulator();
    let cases: [(&str, &str); 5] = [
        ("a published type lower-cased", "interface"),
        ("a published type upper-cased", "GATEWAY"),
        ("a near miss", "GatewayLoadbalancer"),
        ("another vocabulary", "PrivateLink"),
        ("the empty string", ""),
    ];

    for (case, value) in cases {
        let (status, body) = call(&router, REGION, "CreateVpcEndpoint", &endpoint_of_type(value))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code,
            ec2::state::INVALID_VPC_ENDPOINT_TYPE,
            "case {case:?}: expected the code {expected:?}, got {code:?} in {body}",
            expected = ec2::state::INVALID_VPC_ENDPOINT_TYPE,
        );
        let message = error_message(&body);
        let expected = format!(
            "Unrecognized VPC endpoint type {value}, expected one of [Gateway, Interface, \
             GatewayLoadBalancer]"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected EC2's sentence {expected:?}, got {message:?}"
        );
    }
}

/// The control: every type the model publishes passes the boundary, so the refusals above are
/// the value's doing. Each is refused or served for some OTHER reason — the VPC the rows name
/// does not exist, and the three types this emulator holds no store for answer the scaffold's
/// own code — but never for the endpoint type being unreadable.
#[tokio::test]
async fn a_published_vpc_endpoint_type_is_never_refused_as_unreadable() {
    let (router, _engine) = super::ec2_query::emulator();
    for value in ec2::ops::types::VPC_ENDPOINT_TYPE_VALUES {
        let (_status, body) = call(&router, REGION, "CreateVpcEndpoint", &endpoint_of_type(value))
            .await;
        let code = error_code(&body);
        assert_ne!(
            code,
            ec2::state::INVALID_VPC_ENDPOINT_TYPE,
            "case {value:?}: a type the model publishes is readable, got {body}"
        );
        assert_ne!(
            code, MODEL_CONSTRAINT_CODE,
            "case {value:?}: a type the model publishes is readable, got {body}"
        );
    }
}

/// A tag specification naming a resource type EC2 cannot read as one is refused by the
/// request-parameter layer, which words the refusal about the operation the request named.
///
/// The rows differ in how the value is wrong: a published type upper-cased, a plural near miss,
/// another vocabulary's word, and the empty string.
#[tokio::test]
async fn an_unreadable_taggable_resource_type_is_refused_as_a_parameter() {
    let (router, _engine) = super::ec2_query::emulator();
    let cases: [(&str, &str); 4] = [
        ("a published type upper-cased", "VPC"),
        ("a plural near miss", "vpcs"),
        ("another vocabulary", "AWS::EC2::VPC"),
        ("the empty string", ""),
    ];

    for (case, value) in cases {
        let (status, body) = call(&router, REGION, "CreateVpc", &vpc_tagging(value)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code,
            ec2::state::INVALID_PARAMETER,
            "case {case:?}: expected the code {expected:?}, got {code:?} in {body}",
            expected = ec2::state::INVALID_PARAMETER,
        );
        let message = error_message(&body);
        let expected = format!("'{value}' is not a valid taggable resource type for this operation.");
        assert_eq!(
            message, expected,
            "case {case:?}: expected EC2's sentence {expected:?}, got {message:?}"
        );
    }
}

/// The control: the resource type this operation DOES tag passes the boundary and the create
/// stores the tag, so the refusals above are the value's doing.
#[tokio::test]
async fn the_resource_type_the_operation_tags_is_served() {
    let (router, _engine) = super::ec2_query::emulator();
    let (status, body) = call(
        &router,
        REGION,
        "CreateVpc",
        &vpc_tagging(ec2::state::RESOURCE_TYPE_VPC),
    )
    .await;
    assert_eq!(
        status, 200,
        "the resource type this create tags must be served, got {status} with body {body}"
    );
    assert!(
        body.contains("TeamA"),
        "the served create carries the tag the specification named, got {body}"
    );
}

/// A key pair's type or format outside its catalog is refused under EC2's parameter-value code,
/// over AWS's own validation clause for the value.
///
/// The rows differ in which member carries the value and in how it is wrong: a published value
/// in another case, another algorithm, another file format, and the empty string. Each names the
/// path AWS's clause states the member by, which is the member's own name in lowerCamel.
#[tokio::test]
async fn an_unreadable_key_pair_type_or_format_is_refused_as_a_parameter_value() {
    let (router, _engine) = super::ec2_query::emulator();
    // (case, the member, the path AWS's clause names it by, the value)
    let cases: [(&str, &str, &str, &str); 6] = [
        ("a published type upper-cased", "KeyType", "keyType", "RSA"),
        ("another algorithm", "KeyType", "keyType", "dsa"),
        ("the empty type", "KeyType", "keyType", ""),
        (
            "a published format upper-cased",
            "KeyFormat",
            "keyFormat",
            "PEM",
        ),
        ("another file format", "KeyFormat", "keyFormat", "der"),
        ("the empty format", "KeyFormat", "keyFormat", ""),
    ];

    for (case, member, path, value) in cases {
        let params = vec![param("KeyName", "catalog-row"), param(member, value)];
        let (status, body) = call(&router, REGION, "CreateKeyPair", &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code,
            ec2::state::INVALID_PARAMETER_VALUE,
            "case {case:?}: expected the code {expected:?}, got {code:?} in {body}",
            expected = ec2::state::INVALID_PARAMETER_VALUE,
        );
        let message = error_message(&body);
        assert!(
            message.contains(&format!("at '{path}'")),
            "case {case:?}: AWS's clause names the member, got {message:?}"
        );
        assert!(
            message.contains("enum value set"),
            "case {case:?}: AWS's clause states the value set, got {message:?}"
        );
    }
}

/// The control: every value the two catalogs publish is served, so the refusals above are the
/// value's doing. Each create is a distinct key pair name, so none is refused as a duplicate.
#[tokio::test]
async fn every_published_key_pair_type_and_format_is_served() {
    let (router, _engine) = super::ec2_query::emulator();
    // The generated value sets rather than values written here, so a regenerated catalog is
    // covered without editing this suite.
    let rows: Vec<(&str, &[&str])> = vec![
        ("KeyType", ec2::ops::types::KEY_TYPE_VALUES),
        ("KeyFormat", ec2::ops::types::KEY_FORMAT_VALUES),
    ];
    for (member, values) in rows {
        for value in values {
            let name = format!("{member}-{value}");
            let params = vec![param("KeyName", &name), param(member, value)];
            let (status, body) = call(&router, REGION, "CreateKeyPair", &params).await;
            assert_eq!(
                status, 200,
                "case {member}={value:?}: a published value must be served, got {status} with \
                 body {body}"
            );
        }
    }
}

/// Blob material no blob can be read out of is refused as its own parameter, naming it, rather
/// than as a transport-level read failure.
///
/// The rows differ in WHY the text cannot be read: characters beyond ASCII of several kinds
/// (Latin letters with marks, a non-Latin script, a character past the Basic Multilingual Plane,
/// one such character inside otherwise well-formed base64), and ASCII text that is no base64 (a
/// character outside the alphabet, the key's own OpenSSH line sent unencoded, padding in the
/// wrong place). AWS answers the one sentence for the whole class, ASCII material included, which
/// is why the refusal is keyed on readability rather than on the character set
/// (`ec2::state::unreadable_blob_parameter_message` records that reading).
#[tokio::test]
async fn unreadable_blob_material_is_refused_as_its_own_parameter() {
    let (router, _engine) = super::ec2_query::emulator();
    let cases: [(&str, &str); 7] = [
        ("Latin letters with marks", "clé-de-déploiement"),
        ("a non-Latin script", "ключ"),
        ("a character past the BMP", "key-\u{1F511}"),
        ("one non-ASCII character inside base64", "QUJDRA\u{e9}=="),
        ("a character outside the base64 alphabet", "not base64!"),
        (
            "an OpenSSH line sent unencoded",
            "ssh-rsa AAAAB3NzaC1yc2E= imported",
        ),
        ("padding in the wrong place", "QU=JD"),
    ];

    for (case, material) in cases {
        let params = vec![
            param("KeyName", "unreadable-material"),
            param("PublicKeyMaterial", material),
        ];
        let (status, body) = call(&router, REGION, "ImportKeyPair", &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code,
            ec2::state::INVALID_PARAMETER_VALUE,
            "case {case:?}: expected the code {expected:?}, got {code:?} in {body}",
            expected = ec2::state::INVALID_PARAMETER_VALUE,
        );
        let message = error_message(&body);
        let expected = "Value for parameter PublicKeyMaterial is invalid. Character sets beyond \
                        ASCII are not supported.";
        assert_eq!(
            message, expected,
            "case {case:?}: expected EC2's sentence {expected:?}, got {message:?}"
        );
    }
}

/// One row of the beyond-ASCII table: the case, the action it is sent to, the form fields it
/// carries, and the sentence EC2 words for it.
type BeyondAsciiCase = (&'static str, &'static str, Vec<(String, String)>, String);

/// A parameter value carrying characters beyond ASCII is refused with EC2's ONE sentence for
/// that class, naming the parameter the caller has to fix — whichever member carried them.
///
/// The rows differ in which parameter carries the characters and in what the member is: a key
/// pair's name on the import and on the create, a placement group's name, and the public key
/// MATERIAL. A key pair's NAME and a blob's bytes are not echoed back — the refusals of those
/// members name the member alone — where a placement group's name is stated back.
#[tokio::test]
async fn a_value_beyond_ascii_is_refused_naming_its_parameter() {
    let (router, _engine) = super::ec2_query::emulator();
    // Readable material, so an import row is refused for the name rather than for the blob.
    let material = ::aws_smithy_types::base64::encode("not a public key at all");
    // (case, action, form fields, the sentence EC2 words)
    let rows: Vec<BeyondAsciiCase> = vec![
        (
            "an imported key pair's name",
            "ImportKeyPair",
            vec![
                param("KeyName", "clé-de-déploiement"),
                param("PublicKeyMaterial", &material),
            ],
            "Value for parameter KeyName is invalid. Character sets \
             beyond ASCII are not supported."
                .to_string(),
        ),
        (
            "a created key pair's name",
            "CreateKeyPair",
            vec![param("KeyName", "clé-de-déploiement")],
            "Value for parameter KeyName is invalid. Character sets \
             beyond ASCII are not supported."
                .to_string(),
        ),
        (
            "a placement group's name",
            "CreatePlacementGroup",
            vec![param("GroupName", "grüppe"), param("Strategy", "cluster")],
            "Value (grüppe) for parameter groupName is invalid. Character sets beyond ASCII \
             are not supported."
                .to_string(),
        ),
        (
            "the public key material itself",
            "ImportKeyPair",
            vec![
                param("KeyName", "beyond-ascii-material"),
                param("PublicKeyMaterial", "clé-de-déploiement"),
            ],
            "Value for parameter PublicKeyMaterial is invalid. Character sets beyond ASCII \
             are not supported."
                .to_string(),
        ),
    ];

    for (case, action, params, expected) in rows {
        let (status, body) = call(&router, REGION, action, &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code,
            ec2::state::INVALID_PARAMETER_VALUE,
            "case {case:?}: expected the code {expected_code:?}, got {code:?} in {body}",
            expected_code = ec2::state::INVALID_PARAMETER_VALUE,
        );
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected EC2's sentence {expected:?}, got {message:?}"
        );
    }
}

/// The control: material the codec READS reaches the handler, which judges the key itself — so
/// the refusals above are about the text and not about every import. The bytes here are
/// readable base64 of something that is no public key, which is the handler's own refusal
/// rather than the parameter layer's.
#[tokio::test]
async fn readable_blob_material_reaches_the_operations_own_judgement() {
    let (router, _engine) = super::ec2_query::emulator();
    let params = vec![
        param("KeyName", "readable-material"),
        // `aws_smithy_types`' own encoder, the one the wire reader decodes with.
        param(
            "PublicKeyMaterial",
            &::aws_smithy_types::base64::encode("not a public key at all"),
        ),
    ];
    let (status, body) = call(&router, REGION, "ImportKeyPair", &params).await;
    assert_eq!(
        status, 400,
        "readable material is judged by the operation, got {status} with body {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code,
        ec2::state::INVALID_KEY_FORMAT,
        "readable material earns the operation's own refusal, got {code:?} in {body}"
    );
}

