// SPDX-License-Identifier: CC0-1.0

//! The Managed API resource: the record an API page documents, the forms of the
//! identifiers this service mints for it, and the readings of its API signature a page
//! is built from.
//!
//! A Managed API is "a managed API that was promoted from the API inventory"
//! (`smithy_query(query="shape", shape="ManagedApi")`), and its `apiSignature` is "the
//! attributes that identify an API" — the resource that serves it, the method, the host,
//! the port and the path (`smithy_query(query="shape", shape="ApiSignature")`). That
//! signature IS the identity of the API an API page documents, so a page takes its
//! `apiId` and its invoke URL from this record rather than from the request that created
//! it.
//!
//! The operations that mint a Managed API (`CreateManagedApi`) and associate one with a
//! product (`AssociateManagedApis`) are still scaffolds, so nothing writes this map yet;
//! `CreateProductApiPage` READS it, through the product the Managed API is associated
//! with, and `ListManagedApis` reports the account's whole map one bounded page at a
//! time.

use crate::ops::types::{ApiId, ApiSignature, IdentifierParts, ManagedApiSummary};

// The port an API reached over HTTPS listens on — the one this service already reads a
// front door's published authority against (`super::api_inventory`), so the scheme a
// page's invoke URL takes and the port a discovered API reports cannot disagree.
use super::api_inventory::HTTPS_PORT;

/// The `ResourceNotFoundException` message for a Managed API the product the request
/// names does not document.
///
/// The whole sentence is fixed text, in the same form as the other resources of this
/// control plane ([`super::PRODUCT_NOT_FOUND_MESSAGE`] and its siblings): the resource's
/// name, then `not found`. The id the request named is part of the request rather than of
/// the sentence.
pub const MANAGED_API_NOT_FOUND_MESSAGE: &str = "Managed API not found";

/// The port an API reached over HTTP listens on.
const HTTP_PORT: i32 = 80;

/// The most characters an `OperationName` carries: `@length(min: 1, max: 255)`
/// (`smithy_query(query="shape", shape="OperationName")`), which the title generated for
/// a page is held to as well.
const OPERATION_NAME_MAX: usize = 255;

/// The `managedApiId` for the `sequence`-th Managed API this store minted.
///
/// `ManagedApiId` is `@length(min: 10, max: 30)` with pattern `^[a-z0-9]+$`
/// (`smithy_query(query="shape", shape="ManagedApiId")`), which this form satisfies: two
/// lowercase letters and eight lowercase hex digits, ten characters in all. It is drawn
/// from a monotonic counter, so an id is unique for the life of the store.
pub fn managed_api_id(sequence: u64) -> String {
    format!("ma{sequence:08x}")
}

/// The `managedApiArn` of `managed_api_id` in `region`.
///
/// `ManagedApi`'s ARN template is `managedapis/{managedApiId}`
/// (`smithy_query(query="shape", shape="ManagedApi")`), so that is the resource portion;
/// the partition and account segments come from the emulator's own ARN builder.
pub fn managed_api_arn(region: &str, managed_api_id: &str) -> String {
    ::engine::emulator_arn(
        "apiportal",
        region,
        &format!("managedapis/{managed_api_id}"),
    )
}

/// One Managed API, as the store holds it.
#[derive(Debug, Clone)]
pub struct ManagedApi {
    pub managed_api_id: String,
    pub managed_api_arn: String,
    /// `apiSignature`, "the attributes that identify an API". Every reading below is of
    /// this one record, so a page and a read of the Managed API cannot disagree about
    /// which API is meant.
    pub api_signature: ApiSignature,
    pub created_at_millis: i64,
    pub updated_at_millis: i64,
}

impl ManagedApi {
    /// A Managed API as a promotion mints it: created and last updated at the same
    /// instant, since nothing has changed it yet.
    pub fn new(
        managed_api_id: String,
        managed_api_arn: String,
        api_signature: ApiSignature,
        now_millis: i64,
    ) -> Self {
        Self {
            managed_api_id,
            managed_api_arn,
            api_signature,
            created_at_millis: now_millis,
            updated_at_millis: now_millis,
        }
    }

    /// `apiId`, "the API the page documents": the resource, method and path that
    /// identify it (`smithy_query(query="shape", shape="IdentifierParts")`), each taken
    /// from this Managed API's own signature.
    pub fn api_id(&self) -> ApiId {
        ApiId {
            identifier_parts: Some(IdentifierParts {
                path: self.api_signature.path.clone(),
                method: self.api_signature.method.clone(),
                resource_arn: self.api_signature.resource_arn.clone(),
            }),
        }
    }

    /// The invoke URL this API is called at: "the invoke URL shown on the page and used
    /// by Try-It" (`smithy_query(query="shape", shape="ApiPageDisplayContentResponse",
    /// member="apiUrl")`), as `scheme://host[:port]<path>`.
    ///
    /// The signature carries a host, a port and a path but no scheme, so the scheme
    /// follows the PORT: an API served on [`HTTPS_PORT`] is reached over HTTPS and one on
    /// any other port over HTTP, and the port segment is left out when it is the default
    /// for that scheme — the same reading of a port this service already applies to a
    /// front door's published authority.
    pub fn invoke_url(&self) -> String {
        let signature = &self.api_signature;
        let scheme = if signature.port == HTTPS_PORT {
            "https"
        } else {
            "http"
        };
        let authority = match signature.port {
            HTTPS_PORT | HTTP_PORT => signature.hostname.clone(),
            port => format!("{}:{port}", signature.hostname),
        };
        // `Path` is "the request path of the API", which a URL spells from its root.
        if signature.path.starts_with('/') {
            format!("{scheme}://{authority}{}", signature.path)
        } else {
            format!("{scheme}://{authority}/{}", signature.path)
        }
    }

    /// The page title generated for this API when the caller overrides none:
    /// "the operation name shown as the page title", which for an API identified by its
    /// method and path is that request. Held to `OperationName`'s own
    /// [`OPERATION_NAME_MAX`], so a generated title satisfies the member it is reported
    /// in.
    pub fn generated_operation_name(&self) -> String {
        let signature = &self.api_signature;
        format!("{} {}", signature.method, signature.path)
            .chars()
            .take(OPERATION_NAME_MAX)
            .collect()
    }

    /// `createdAt`, in the modelled timestamp shape.
    pub fn created_at(&self) -> ::aws_smithy_types::DateTime {
        ::aws_smithy_types::DateTime::from_millis(self.created_at_millis)
    }

    /// `updatedAt`, in the modelled timestamp shape.
    pub fn updated_at(&self) -> ::aws_smithy_types::DateTime {
        ::aws_smithy_types::DateTime::from_millis(self.updated_at_millis)
    }

    /// This Managed API as one `ListManagedApis` item.
    ///
    /// Every member is read off this one record, so a listing and a read of the same
    /// Managed API cannot disagree about the API it identifies or about when it was
    /// minted and last changed.
    pub fn summary(&self) -> ManagedApiSummary {
        ManagedApiSummary {
            managed_api_id: self.managed_api_id.clone(),
            managed_api_arn: self.managed_api_arn.clone(),
            api_signature: self.api_signature.clone(),
            created_at: self.created_at(),
            updated_at: self.updated_at(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A signature on `port` at `path`, every other member fixed.
    fn signature(port: i32, path: &str) -> ApiSignature {
        ApiSignature {
            resource_arn: "arn:aws:apigateway:us-west-2::/restapis/r1/stages/prod".to_string(),
            method: "GET".to_string(),
            hostname: "api.example.com".to_string(),
            port,
            path: path.to_string(),
        }
    }

    /// RULE: the invoke URL is read off the signature — HTTPS on the HTTPS port and HTTP
    /// on any other, the default port of that scheme left out, and the path spelled from
    /// the root.
    ///
    /// The rows differ in the port (both default ports, a non-default one, the published
    /// bounds of `ApiSignature.port`'s `@range(0, 65535)`) and in the form of the path.
    #[test]
    fn the_invoke_url_follows_the_port_the_api_is_served_on() {
        let rows = [
            ("the HTTPS port", 443, "/orders", "https://api.example.com/orders"),
            ("the HTTP port", 80, "/orders", "http://api.example.com/orders"),
            (
                "a non-default port",
                8080,
                "/orders",
                "http://api.example.com:8080/orders",
            ),
            (
                "the lowest port the model admits",
                0,
                "/orders",
                "http://api.example.com:0/orders",
            ),
            (
                "the highest port the model admits",
                65535,
                "/orders",
                "http://api.example.com:65535/orders",
            ),
            ("the root path", 443, "/", "https://api.example.com/"),
            (
                "a path spelled without its leading slash",
                443,
                "orders",
                "https://api.example.com/orders",
            ),
        ];
        for (case, port, path, expected) in rows {
            let managed_api = ManagedApi::new(
                "ma00000001".to_string(),
                managed_api_arn("us-west-2", "ma00000001"),
                signature(port, path),
                0,
            );
            let actual = managed_api.invoke_url();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the generated page title is the request the API answers, and never longer
    /// than `OperationName` admits.
    #[test]
    fn the_generated_title_names_the_request_the_api_answers() {
        let managed_api = ManagedApi::new(
            "ma00000001".to_string(),
            managed_api_arn("us-west-2", "ma00000001"),
            signature(443, "/orders/{orderId}"),
            0,
        );
        assert_eq!(
            managed_api.generated_operation_name(),
            "GET /orders/{orderId}",
            "the title must name the method and path of the API, got {:?}",
            managed_api.generated_operation_name()
        );

        // `Path` admits up to 4096 characters, far past what a title may carry.
        let long = ManagedApi::new(
            "ma00000002".to_string(),
            managed_api_arn("us-west-2", "ma00000002"),
            signature(443, &format!("/{}", "a".repeat(4_000))),
            0,
        );
        let title = long.generated_operation_name();
        assert_eq!(
            title.chars().count(),
            OPERATION_NAME_MAX,
            "case {:?}: a generated title must stay inside OperationName's length, got {} \
             characters",
            "a path longer than a title may carry",
            title.chars().count()
        );
    }
}
