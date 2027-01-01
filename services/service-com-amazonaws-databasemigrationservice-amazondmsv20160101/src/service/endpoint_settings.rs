// SPDX-License-Identifier: CC0-1.0

//! How DMS states a value an endpoint's engine-specific SETTINGS block does not admit, and
//! the operation wrapper that lets it.
//!
//! # The rule
//!
//! An endpoint carries its engine's own settings in a block of its own
//! (`PostgreSQLSettings`, `MySQLSettings`, `S3Settings`, … — one member per engine on
//! `CreateEndpoint` and `ModifyEndpoint`), and DMS validates that block as the endpoint
//! settings of the engine rather than as a member of the request like any other: a value a
//! settings field does not admit comes back in the endpoint-settings layer's own sentence
//! (`crate::state::endpoint_setting_value_message`), naming the settings block and the field,
//! and not in the constraint envelope that would name the member path and the value set — while
//! a value one of the settings DMS reads WITH the endpoint's credentials does not admit comes
//! back as the credential combination it is
//! (`crate::state::INVALID_CREDENTIAL_SETTINGS_MESSAGE`), and an authentication method the
//! engine does not offer in the sentence DMS words for that setting
//! (`crate::state::INVALID_AUTHENTICATION_METHOD_MESSAGE`). WHICH of the three is a fact about
//! the setting (`crate::state::refused_setting_value`).
//!
//! WHICH values a settings field admits, and the words of both sentences, are the one reading
//! this service has of its endpoint settings ([`crate::state::endpoint_setting_values`]), so
//! the value carried in a settings block and the same value carried in the
//! `ExtraConnectionAttributes` bag are held to the same set and refused in the same words.
//!
//! # Why the sentence cannot be worded at the refusal seam
//!
//! The sentence belongs to the endpoint-settings layer rather than to the constraint that was
//! broken, and the credential refusal carries another error CODE than the one the framework
//! rendered — which `Service::override_refusal` cannot answer, since it is handed the
//! violations alone and can only reword under the code already chosen. So the two halves are
//! split: the refusal seam recognises the refused settings field and NOTES it
//! ([`refused_settings_member`], noted through
//! [`::service_common::restated_refusal::note_refusal`]), and [`restate`] — which the shared
//! operation wrapper hands the request and the rendered response — writes the answer. Nothing
//! else about the response moves: the status and every other body member stay as the renderer
//! wrote them.
//!
//! The wrapper is also what puts the operation being served in scope, which the rest of this
//! service's refusal wording reads back ([`super::refusals`]).

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_types::body::SdkBody;
use serde_json::Value;
use smithy_server_runtime::{Violation, ViolationKind};

/// The suffix the model names every engine-settings member of an endpoint request with
/// (`PostgreSQLSettings`, `MySQLSettings`, `DmsTransferSettings`, … —
/// `smithy_query(query="operation",operation="CreateEndpoint")`), which is how a refusal
/// recognises one without a row per engine: a block the model adds later is recognised the
/// same way.
const SETTINGS_SUFFIX: &str = "Settings";

/// The operations that carry an endpoint's settings blocks, and so the only ones whose
/// refusals this layer words: the create and the modify
/// (`smithy_query(query="operation",operation="CreateEndpoint,ModifyEndpoint")`, whose inputs
/// are the two that declare them).
const ENDPOINT_SETTINGS_OPERATIONS: [&str; 2] = ["CreateEndpoint", "ModifyEndpoint"];

/// The error code the answer this layer rewords carries, which is the one body it owns: the
/// refusal DMS states for a rejected argument ([`super::INVALID_PARAMETER_VALUE_EXCEPTION`]).
const REWORDED_CODE: [&str; 1] = [super::INVALID_PARAMETER_VALUE_EXCEPTION];

/// The error code DMS answers a credential COMBINATION it will not accept with, which is the
/// code this service's handlers refuse one with
/// ([`crate::scaffolded::Scaffolded::invalid_parameter_combination`]).
const INVALID_PARAMETER_COMBINATION_EXCEPTION: &str = "InvalidParameterCombinationException";

/// The body member the refusal's text travels in, which the framework's pre-handler renderer
/// writes under its synthetic shape's lowercase name.
const DETAIL_MEMBER: &str = "message";

/// Where a JSON error body names the error SHAPE, which is what a client branches on.
const SHAPE_DISCRIMINATOR: &str = "__type";

/// The header a client that reads the error shape from the response rather than from the body
/// takes it from, where the renderer set one.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// The settings field a refusal is about — `<settings block>.<field>`, as the boundary reads
/// the path — or `None` for a refusal this layer does not word.
///
/// Four things have to hold, and each is what makes the sentence the right one:
///
/// * the operation is one that carries an endpoint's settings blocks
///   ([`ENDPOINT_SETTINGS_OPERATIONS`]), since another operation's two-segment member path is
///   not an endpoint setting;
/// * the refusal is about ONE thing: the sentence names one field, so a request that broke
///   more than one rule is stated in the envelope, which carries a clause for each;
/// * the path names a field of a settings BLOCK — two segments, the first of which is a
///   settings member ([`SETTINGS_SUFFIX`]);
/// * the rule broken is about the VALUE the field carried, which is every rule but the
///   absence of a member: "invalid value provided" says nothing about a member the request
///   left out.
#[must_use]
pub(crate) fn refused_settings_member(
    operation: Option<&str>,
    violations: &[Violation],
) -> Option<String> {
    if !operation.is_some_and(|served| ENDPOINT_SETTINGS_OPERATIONS.contains(&served)) {
        return None;
    }
    let [only] = violations else {
        return None;
    };
    if matches!(only.kind, ViolationKind::MissingRequiredMember) {
        return None;
    }
    let (block, field) = only.path.split_once('.')?;
    if !block.ends_with(SETTINGS_SUFFIX) || field.contains('.') {
        return None;
    }
    Some(only.path.clone())
}

/// The restatement this service hands the shared operation wrapper
/// ([`super::endpoint_setting_spelling`], which serves the modelled operation the routing
/// table names — so the framework keeps the whole deserialize -> validate -> handle ->
/// serialize walk and every status, code and message it answers with — and then hands what it
/// answered to [`restate`]).
pub(crate) const REFUSAL_RESTATEMENT: ::service_common::restated_refusal::Restatement = restate;

/// State DMS's own answer for a refused endpoint setting on the response the framework
/// rendered, where the refusal seam noted a refused settings field
/// ([`refused_settings_member`]).
///
/// Everything else is left exactly as it was rendered, byte for byte: a response for which
/// nothing was noted, and one whose body is not the refusal this layer owns.
fn restate(req: &RtRequest, resp: RtResponse, noted: Option<String>) -> RtResponse {
    // The answer is a fact about the SETTING, which the noted path names in full; nothing
    // about the request itself is read for it.
    let _ = req;
    let Some(path) = noted else {
        return resp;
    };
    let Some((block, field)) = path.split_once('.') else {
        return resp;
    };
    let refused =
        crate::state::refused_setting_value(&super::refusals::as_the_model_spells_it(block), field);
    if refused.is_credential_combination() {
        return as_a_credential_combination(resp);
    }
    ::service_common::error_detail_member::with_restated_detail_member(
        resp,
        &REWORDED_CODE,
        DETAIL_MEMBER,
        DETAIL_MEMBER,
        &refused.message(),
    )
}

/// `resp` answered as the credential COMBINATION DMS will not accept: the same status, under
/// the credential-combination code and that refusal's one fixed sentence.
///
/// Only the refusal this layer owns is answered this way ([`REWORDED_CODE`]); every other
/// response is handed back byte for byte. The rewrite is this service's own because the
/// workspace's shared body rewriting restates the TEXT of a refusal under the code it was
/// rendered with, and this answer carries another code — the one a client retries or reports
/// on — in both places a JSON failure names its shape.
fn as_a_credential_combination(mut resp: RtResponse) -> RtResponse {
    let Some(rewritten) = resp.body().bytes().and_then(as_a_credential_body) else {
        return resp;
    };
    if resp.headers().get(ERROR_TYPE_HEADER).is_some()
        && resp
            .headers_mut()
            .try_insert(ERROR_TYPE_HEADER, INVALID_PARAMETER_COMBINATION_EXCEPTION)
            .is_err()
    {
        resp.headers_mut().remove(ERROR_TYPE_HEADER);
    }
    if resp.headers().get("content-length").is_some() {
        let length = rewritten.len().to_string();
        if resp
            .headers_mut()
            .try_insert("content-length", length)
            .is_err()
        {
            resp.headers_mut().remove("content-length");
        }
    }
    *resp.body_mut() = SdkBody::from(rewritten);
    resp
}

/// `body` named and worded as the credential-combination refusal, or `None` when it is not the
/// refusal this layer owns: a body that is not a JSON object, and one whose `__type` names
/// another shape — a modelled error a handler answered with keeps every byte it wrote.
fn as_a_credential_body(body: &[u8]) -> Option<Vec<u8>> {
    let mut document: Value = ::serde_json::from_slice(body).ok()?;
    let object = document.as_object_mut()?;
    let named = object.get(SHAPE_DISCRIMINATOR)?.as_str()?;
    if !REWORDED_CODE
        .iter()
        .any(|code| named == *code || named.ends_with(&format!("#{code}")))
    {
        return None;
    }
    object.insert(
        SHAPE_DISCRIMINATOR.to_string(),
        Value::String(INVALID_PARAMETER_COMBINATION_EXCEPTION.to_string()),
    );
    object.insert(
        DETAIL_MEMBER.to_string(),
        Value::String(crate::state::INVALID_CREDENTIAL_SETTINGS_MESSAGE.to_string()),
    );
    ::serde_json::to_vec(&document).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `kind` on `path`.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("wal2json".to_string()),
            sensitive: false,
        }
    }

    /// The body `restate` answered for a refusal noted at `path`, rendered as the framework's
    /// pre-handler renderer writes one.
    fn answered(path: &str) -> Value {
        let rendered = format!(
            r#"{{"__type":"{}","message":"1 validation error detected"}}"#,
            super::super::INVALID_PARAMETER_VALUE_EXCEPTION
        );
        let resp = RtResponse::new(400.try_into().expect("a status"), SdkBody::from(rendered));
        let answered = restate(
            &RtRequest::new(SdkBody::empty()),
            resp,
            Some(path.to_string()),
        );
        ::serde_json::from_slice(answered.body().bytes().expect("a body")).expect("JSON")
    }

    /// A value outside what a settings field admits is recognised at every settings block,
    /// for either operation that carries one and for every rule a VALUE can break.
    #[test]
    fn a_refused_settings_value_is_recognised_by_its_block_and_its_field() {
        let admitted = vec!["no-preference".to_string(), "pglogical".to_string()];
        for (case, operation, path, kind) in [
            (
                "a PostgreSQL plugin outside the set its field admits",
                "CreateEndpoint",
                "postgreSQLSettings.pluginName",
                ViolationKind::EnumValue(admitted.clone()),
            ),
            (
                "the same field on the modify",
                "ModifyEndpoint",
                "postgreSQLSettings.pluginName",
                ViolationKind::EnumValue(admitted.clone()),
            ),
            (
                "another engine's block",
                "CreateEndpoint",
                "mySQLSettings.targetDbType",
                ViolationKind::EnumValue(admitted.clone()),
            ),
            (
                "a field past a bound rather than outside a set",
                "CreateEndpoint",
                "s3Settings.bucketName",
                ViolationKind::MaxLength(8),
            ),
        ] {
            let found = refused_settings_member(Some(operation), &[violation(path, kind)]);
            assert_eq!(
                found.as_deref(),
                Some(path),
                "case {case:?}: expected {path:?}, got {found:?}"
            );
        }
    }

    /// Every refusal this layer does NOT word, so the envelope states those.
    #[test]
    fn a_refusal_outside_the_settings_blocks_is_left_to_the_envelope() {
        let admitted = vec!["source".to_string(), "target".to_string()];
        let rows: Vec<(&str, Option<&str>, Vec<Violation>)> = vec![
            (
                "an argument of the request itself",
                Some("CreateEndpoint"),
                vec![violation(
                    "endpointType",
                    ViolationKind::EnumValue(admitted.clone()),
                )],
            ),
            (
                "a two-segment path that is no settings block",
                Some("CreateMigrationProject"),
                vec![violation(
                    "schemaConversionApplicationAttributes.s3BucketPath",
                    ViolationKind::MaxLength(4),
                )],
            ),
            (
                "an operation that carries no settings block",
                Some("CreateReplicationConfig"),
                vec![violation(
                    "computeConfig.availabilityZone",
                    ViolationKind::MaxLength(4),
                )],
            ),
            (
                "a settings member the request left out",
                Some("CreateEndpoint"),
                vec![violation(
                    "postgreSQLSettings.pluginName",
                    ViolationKind::MissingRequiredMember,
                )],
            ),
            (
                "two broken rules at once",
                Some("CreateEndpoint"),
                vec![
                    violation(
                        "postgreSQLSettings.pluginName",
                        ViolationKind::EnumValue(admitted.clone()),
                    ),
                    violation("endpointIdentifier", ViolationKind::MissingRequiredMember),
                ],
            ),
            (
                "a member nested deeper than a settings field",
                Some("CreateEndpoint"),
                vec![violation(
                    "postgreSQLSettings.babelfishDatabaseName.inner",
                    ViolationKind::MaxLength(4),
                )],
            ),
            (
                "no operation in scope at all",
                None,
                vec![violation(
                    "postgreSQLSettings.pluginName",
                    ViolationKind::EnumValue(admitted),
                )],
            ),
        ];
        for (case, operation, violations) in rows {
            let found = refused_settings_member(operation, &violations);
            assert_eq!(
                found, None,
                "case {case:?}: expected nothing noted, got {found:?}"
            );
        }
    }

    /// What the answer carries per class of setting: the endpoint-settings sentence under the
    /// parameter-value code, and the credential-combination refusal for a setting DMS reads
    /// with the endpoint's credentials — whichever role the endpoint was declared in, which
    /// the sentence does not vary with.
    #[test]
    fn the_answer_names_the_class_of_setting_that_was_refused() {
        for (case, path, code, message) in [
            (
                "a source endpoint's PostgreSQL plugin",
                "postgreSQLSettings.pluginName",
                super::super::INVALID_PARAMETER_VALUE_EXCEPTION,
                "Invalid value provided for PostgreSQLSettings source field pluginName",
            ),
            (
                "a target endpoint's Kinesis message format",
                "kinesisSettings.messageFormat",
                super::super::INVALID_PARAMETER_VALUE_EXCEPTION,
                "Invalid value provided for KinesisSettings source field messageFormat",
            ),
            (
                "a MongoDB endpoint's authentication type",
                "mongoDbSettings.authType",
                INVALID_PARAMETER_COMBINATION_EXCEPTION,
                crate::state::INVALID_CREDENTIAL_SETTINGS_MESSAGE,
            ),
            (
                "an authentication method the engine does not offer",
                "mySQLSettings.authenticationMethod",
                super::super::INVALID_PARAMETER_VALUE_EXCEPTION,
                crate::state::INVALID_AUTHENTICATION_METHOD_MESSAGE,
            ),
        ] {
            let body = answered(path);
            assert_eq!(
                (
                    body["__type"].as_str(),
                    body[DETAIL_MEMBER].as_str()
                ),
                (Some(code), Some(message)),
                "case {case:?}: expected {code} {message:?}, got {body}"
            );
        }
    }
}
