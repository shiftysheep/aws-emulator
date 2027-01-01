// SPDX-License-Identifier: CC0-1.0

//! The endpoint-settings layer every request this service serves goes through: how an endpoint
//! request's settings are READ.
//!
//! # The rule
//!
//! DMS reads an endpoint's engine-specific settings through its own settings layer rather than
//! as members of the request like any other: the structure that carries them and each setting
//! inside it are named by their letters and digits — one setting has more than one spelling, the
//! model's leading capital and the lower camel a caller writes as a connection attribute, and
//! * an enumerated setting's value is read against the set that setting publishes, without
//!   regard to case. What the endpoint then holds is the spelling the model publishes. The
//!   reading itself, and what grounds it, is `crate::state::endpoint_setting_values`.
//!
//! # Why a wrapper and not a line in each handler
//!
//! The reading decides whether the setting ever BECOMES a value: the framework reads the
//! request against the operation's schema — the member names and the value sets the model
//! declares included — before any handler runs, so a setting written another way is dropped, or
//! refused, before the endpoint settings are read at all. The only place the reading is still
//! open is the request, so this wrapper re-reads the settings of the body it is handed, writes
//! each name and value it recognises as the model spells it, and then serves the operation
//! unchanged.
//!
//! The wrapper is the shared one ([`::service_common::restated_refusal::RestatedRefusalOperation`])
//! with this rule in front of it: deserialization, constraint validation, the handler and every
//! response stay the framework's and this service's own, and what the response says about a
//! value NO spelling names is still [`super::endpoint_settings`].

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_types::body::SdkBody;
use ::serde_json::Value;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// The wrapper this service hands back from `Service::override_operation`: every request the
/// generated routing table can serve, read with its endpoint settings in the modelled spelling
/// and then served through the shared refusal wrapper.
pub(crate) struct EndpointSettingSpelling {
    /// The operation this one wraps, served for every request, re-read or not.
    served: ::service_common::restated_refusal::RestatedRefusalOperation,
}

impl EndpointSettingSpelling {
    /// Serve through `served`, with every settings value of a request read in the modelled
    /// spelling first.
    pub(crate) const fn new(
        served: ::service_common::restated_refusal::RestatedRefusalOperation,
    ) -> Self {
        Self { served }
    }
}

impl ErasedOperation for EndpointSettingSpelling {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            match in_the_modelled_spelling(req) {
                Some(reread) => self.served.run(svc, &reread, ctx).await,
                None => self.served.run(svc, req, ctx).await,
            }
        })
    }

    /// The wrapped operation's modelled auth schemes: how a request's settings values are read
    /// cannot change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.served.auth_schemes()
    }
}

/// `req` with every endpoint setting it carries named and valued as the model spells it, or
/// `None` when there is nothing to re-read.
///
/// `None` covers every request already read as the model spells it: an empty body, a body that
/// is not a JSON object, one carrying no endpoint settings structure, and one whose settings are
/// named and valued as the model spells them already.
fn in_the_modelled_spelling(req: &RtRequest) -> Option<RtRequest> {
    let bytes = req.body().bytes().filter(|bytes| !bytes.is_empty())?;
    let Ok(Value::Object(carried)) = ::serde_json::from_slice::<Value>(bytes) else {
        return None;
    };
    let mut object = ::serde_json::Map::with_capacity(carried.len());
    let mut reread = false;
    for (member, mut value) in carried {
        // A member naming one of the structures an endpoint's engines publish their settings
        // in: no other member of any operation of this service carries endpoint settings, so
        // the rest of the body is read exactly as it was written.
        let Some((structure, settings)) = crate::state::settings_structure_read_as(&member) else {
            object.insert(member, value);
            continue;
        };
        if let Some(block) = value.as_object_mut() {
            reread |= read_settings_block(settings, block);
        }
        reread |= structure != member;
        object.insert(structure.to_string(), value);
    }
    reread.then(|| reread_request(req, object)).flatten()
}

/// `req` with `object` as its body, or `None` where the request could not be rebuilt.
fn reread_request(req: &RtRequest, object: ::serde_json::Map<String, Value>) -> Option<RtRequest> {
    let body = ::serde_json::to_vec(&Value::Object(object)).ok()?;
    let length = body.len().to_string();
    let mut out = RtRequest::new(SdkBody::from(body));
    out.set_uri(req.uri()).ok()?;
    out.set_method(req.method()).ok()?;
    for (name, value) in req.headers().iter() {
        // `append`, not `insert`: a repeated or multi-valued header must keep every value,
        // exactly as the router's own request rebuild does.
        out.headers_mut().append(name.to_string(), value.to_string());
    }
    // The re-read body is a different number of bytes, so a request that declared its length
    // declares the new one. A decimal length is always a valid header value; a value the HTTP
    // layer refused would leave a length describing the body that is no longer there, so the
    // header is REMOVED in that case.
    if out.headers().get("content-length").is_some()
        && out
            .headers_mut()
            .try_insert("content-length", length)
            .is_err()
    {
        out.headers_mut().remove("content-length");
    }
    Some(out)
}

/// Read one settings `block` of `settings` as DMS reads it — each setting under the name the
/// model spells it, and each enumerated value at the value DMS reads it as — answering whether
/// anything was written differently from the way it arrived.
///
/// A value NO value of the set names is written back as the text the request wrote, so the
/// refusal states it ([`super::endpoint_settings`]); a setting the structure does not publish,
/// and one the model constrains to no value set, are left exactly as they arrived.
fn read_settings_block(
    settings: &'static ::aws_smithy_schema::Schema,
    block: &mut ::serde_json::Map<String, Value>,
) -> bool {
    let mut reread = false;
    let mut read: Vec<(String, String, Value)> = Vec::new();
    for (field, value) in block.iter() {
        let Some((member, admitted)) = crate::state::published_setting_value_set(settings, field)
        else {
            continue;
        };
        // The authentication method is read against what the engine OFFERS: an engine whose
        // alternative to the password login is one the store arranges reads a method it does
        // not offer as that login, while one offering the identity method DMS itself arranges
        // takes its own set alone. Every other enumerated setting is read against its own set,
        // in whichever spelling of a value the request wrote.
        let modelled = value.as_str().and_then(|written| {
            match member == crate::state::AUTHENTICATION_METHOD_SETTING {
                true => crate::state::authentication_method_read_at(admitted, written).held(),
                false => crate::state::admitted_setting_value(admitted, written),
            }
        });
        let at = match modelled {
            Some(modelled) => Value::String(modelled.to_string()),
            None => value.clone(),
        };
        if member != field || at != *value {
            read.push((field.clone(), member.to_string(), at));
        }
    }
    for (field, member, value) in read {
        block.remove(&field);
        block.insert(member, value);
        reread = true;
    }
    reread
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One `CreateEndpoint` request carrying `body`.
    fn request(body: Value) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::from(::serde_json::to_vec(&body).expect("JSON")));
        req.headers_mut()
            .append("x-amz-target", "AmazonDMSv20160101.CreateEndpoint");
        req
    }

    /// The body `req` would be served with.
    fn served(body: Value) -> Value {
        let req = request(body.clone());
        match in_the_modelled_spelling(&req) {
            Some(reread) => {
                ::serde_json::from_slice(reread.body().bytes().expect("a body")).expect("JSON")
            }
            None => body,
        }
    }

    /// Every case of a value the set publishes is served as the modelled spelling, at every
    /// settings structure and under either spelling of the setting's own name.
    #[test]
    fn a_settings_value_is_served_in_the_modelled_spelling() {
        let rows: Vec<(&str, Value, Value)> = vec![
            (
                "the structure named in plain camel, which the model spells with the engine's\
                 own capitals",
                ::serde_json::json!({ "MicrosoftSqlServerSettings": { "TlogAccessMode": "TlogOnly" } }),
                ::serde_json::json!({ "MicrosoftSQLServerSettings": { "TlogAccessMode": "TlogOnly" } }),
            ),
            (
                "a case the member's own doc publishes",
                ::serde_json::json!({ "KinesisSettings": { "MessageFormat": "JSON-UNFORMATTED" } }),
                ::serde_json::json!({ "KinesisSettings": { "MessageFormat": "json-unformatted" } }),
            ),
            (
                "another engine's structure, in another case",
                ::serde_json::json!({ "MicrosoftSQLServerSettings": { "TlogAccessMode": "prefertlog" } }),
                ::serde_json::json!({ "MicrosoftSQLServerSettings": { "TlogAccessMode": "PreferTlog" } }),
            ),
            (
                "a setting written in another case, under the name in another case",
                ::serde_json::json!({ "MongoDbSettings": { "authMechanism": "SCRAM_SHA_1" } }),
                ::serde_json::json!({ "MongoDbSettings": { "AuthMechanism": "scram_sha_1" } }),
            ),
            (
                "the modelled spelling itself, beside the members around it",
                ::serde_json::json!({
                    "EndpointIdentifier": "kinesis-target",
                    "EndpointType": "target",
                    "EngineName": "kinesis",
                    "KinesisSettings": { "MessageFormat": "json", "IncludeNullAndEmpty": true },
                }),
                ::serde_json::json!({
                    "EndpointIdentifier": "kinesis-target",
                    "EndpointType": "target",
                    "EngineName": "kinesis",
                    "KinesisSettings": { "MessageFormat": "json", "IncludeNullAndEmpty": true },
                }),
            ),
            (
                "a value no spelling of the set names, left for the refusal to state",
                ::serde_json::json!({ "KinesisSettings": { "MessageFormat": "avro" } }),
                ::serde_json::json!({ "KinesisSettings": { "MessageFormat": "avro" } }),
            ),
            (
                "a setting the model constrains to no set",
                ::serde_json::json!({ "S3Settings": { "BucketName": "Mixed-Case-Bucket" } }),
                ::serde_json::json!({ "S3Settings": { "BucketName": "Mixed-Case-Bucket" } }),
            ),
            (
                "a member naming no endpoint settings structure",
                ::serde_json::json!({ "ReplicationTaskSettings": "{\"Logging\":{}}" }),
                ::serde_json::json!({ "ReplicationTaskSettings": "{\"Logging\":{}}" }),
            ),
            (
                "an argument of the request itself, which keeps the model's own rules",
                ::serde_json::json!({ "EndpointType": "SOURCE", "EngineName": "kinesis" }),
                ::serde_json::json!({ "EndpointType": "SOURCE", "EngineName": "kinesis" }),
            ),
        ];
        for (case, body, expected) in rows {
            let read = served(body);
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected}, got {read}"
            );
        }
    }

    /// A body the rule cannot read at all is served exactly as it arrived.
    #[test]
    fn a_body_that_is_no_json_object_is_served_as_it_arrived() {
        for body in ["", "not json", "[1,2,3]", "{}"] {
            let mut req = RtRequest::new(SdkBody::from(body));
            req.headers_mut()
                .append("x-amz-target", "AmazonDMSv20160101.CreateEndpoint");
            assert!(
                in_the_modelled_spelling(&req).is_none(),
                "case {body:?}: expected the request to be served as it arrived"
            );
        }
    }

    /// The re-read request keeps everything the walk routes and signs by.
    #[test]
    fn the_reread_request_keeps_the_method_the_uri_and_the_headers() {
        let req = request(
            ::serde_json::json!({ "KinesisSettings": { "MessageFormat": "JSON" } }),
        );
        let reread = in_the_modelled_spelling(&req).expect("a re-read request");
        assert_eq!(
            (
                reread.method(),
                reread.uri(),
                reread.headers().get("x-amz-target")
            ),
            (
                req.method(),
                req.uri(),
                Some("AmazonDMSv20160101.CreateEndpoint")
            ),
            "expected the method, the URI and every header to be kept"
        );
    }
}
