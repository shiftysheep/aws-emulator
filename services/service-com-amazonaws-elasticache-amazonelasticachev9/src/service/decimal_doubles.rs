// SPDX-License-Identifier: CC0-1.0

//! How this front door WRITES a floating-point member: as a decimal carrying a fractional
//! part.
//!
//! AWS renders a Smithy `double` in an XML response as a decimal that always has a
//! fractional part — a whole value reads `0.0`, `1146.0`, never `0`, `1146` — while Rust's
//! own rendering drops it (`0.0_f64.to_string() == "0"`), which is what the framework's XML
//! writer hands a value to. Every `double` this service answers with is a MONEY amount or a
//! percentage (a reservation's `FixedPrice`, its `UsagePrice`, its
//! `RecurringCharges[].RecurringChargeAmount`, a slot migration's `ProgressPercentage`), so
//! a client parsing one as a fixed-point decimal reads a lexical form no AWS service emits
//! wherever the amount happens to be whole — which is exactly the amounts a reservation
//! publishes zero for.
//!
//! The rule belongs to the PROTOCOL rather than to any operation or shape, and it is the
//! same rule on every XML wire, so the rendering itself lives in the crate the services
//! share (`service_common::query_decimal_floats`) and this module is only where THIS
//! service joins it: the body of every success response is written through that rendering,
//! at the one seam every response passes through, so the rule reaches every operation and
//! every depth rather than being restated per shape.
//!
//! Nothing else about the wire changes. Reading a request — including a boolean member's
//! text, the one reading this service's protocol already differs by
//! ([`super::xsd_boolean`]) — routing, the response envelope, the error envelope and every
//! INTEGER member stay what they were: an integer member of a response keeps the digits it
//! has, which is what AWS answers for one.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::serde::{SerializableStruct, ShapeDeserializer};
use aws_smithy_schema::{Schema, ShapeId};
use aws_smithy_schema_server::protocol::{ProtocolError, ServerProtocol};
use service_common::query_boolean_values::QueryBooleanValues;
use service_common::query_decimal_floats::DecimalFloatsRef;

/// This service's `awsQuery` wire: the protocol it already read a request with
/// ([`super::xsd_boolean`]), writing every floating-point member of a success body as the
/// decimal text AWS renders one as.
#[derive(Debug)]
pub struct DecimalDoubleQuery {
    /// The protocol every call is read and answered through; this type changes one thing
    /// about the body it writes and delegates the rest.
    inner: QueryBooleanValues,
}

impl DecimalDoubleQuery {
    /// Wrap the protocol this service reads with, so the two readings compose into the one
    /// protocol `Service::override_protocol` hands back.
    pub fn over(inner: QueryBooleanValues) -> Self {
        Self { inner }
    }
}

impl ServerProtocol for DecimalDoubleQuery {
    type Request = RtRequest;
    type Response = RtResponse;

    fn protocol_id(&self) -> &ShapeId {
        self.inner.protocol_id()
    }

    fn routing_key<'a>(&self, request: &'a RtRequest) -> Result<&'a str, ProtocolError> {
        self.inner.routing_key(request)
    }

    fn deserialize_input<'a>(
        &self,
        request: &'a RtRequest,
        input_schema: &Schema,
    ) -> Result<Box<dyn ShapeDeserializer + 'a>, ProtocolError> {
        self.inner.deserialize_input(request, input_schema)
    }

    /// The one write this type changes: the body is serialized with every floating-point
    /// member rendered as its decimal text ([`DecimalFloatsRef`], which re-enters at each
    /// nested structure so a member at any depth is reached). The element's name, its order
    /// and its schema stay the ones the model gave it.
    fn serialize_output(
        &self,
        output: &dyn SerializableStruct,
        output_schema: &Schema,
        operation_name: &str,
        success_status: u16,
    ) -> Result<RtResponse, ProtocolError> {
        self.inner.serialize_output(
            &DecimalFloatsRef(output),
            output_schema,
            operation_name,
            success_status,
        )
    }

    fn serialize_error(
        &self,
        error: &dyn SerializableStruct,
        error_schema: &Schema,
        error_code: &str,
        http_status: u16,
    ) -> Result<RtResponse, ProtocolError> {
        self.inner
            .serialize_error(error, error_schema, error_code, http_status)
    }
}

/// The protocol this service serves: the one it reads a boolean member's text with
/// ([`super::xsd_boolean::protocol`]), writing a floating-point member as the decimal AWS
/// renders one as.
pub fn protocol() -> DecimalDoubleQuery {
    DecimalDoubleQuery::over(super::xsd_boolean::protocol())
}
