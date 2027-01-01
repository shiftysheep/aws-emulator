// SPDX-License-Identifier: CC0-1.0

//! How this front door READS the apply method a parameter change asks for: as one of the two
//! methods whichever letter case the request spells it in.
//!
//! `Parameter$ApplyMethod` targets an enumerated type of two values (`immediate` and
//! `pending-reboot`), and the request validator in front of the operation holds the text a
//! request carries to those spellings verbatim — so a change asking for `Immediate` is refused
//! as a value outside the set and the handler never runs. This front door does not refuse it:
//! the method a change asks for is read as the value it NAMES, and such a request is then
//! answered by the rule the method is actually about — a change to a STATIC parameter cannot be
//! applied immediately
//! (`service_common::rds_cluster_parameters::validate_apply_method`), which is a different
//! error code and a different sentence from "that is not an apply method".
//!
//! The fold has to happen while the request is READ, ahead of that validator, so it lives in the
//! protocol this service serves. The reading itself is the shared one every `awsQuery` front
//! door that admits such text takes (`service_common::query_enum_member_case`), named here with
//! the one member of this model it applies to and with the values that member's own type
//! declares (`crate::ops::types::APPLY_METHOD_VALUES`, generated from the model), so nothing
//! here can name a method the model does not.
//!
//! Nothing else about the wire changes: routing, the response envelope, the error envelope, the
//! namespace and every other member's reading stay the ones the protocol underneath this one
//! already takes — including a boolean member's text
//! (`service_common::query_boolean_values`), the other reading of this wire.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::serde::{SerializableStruct, ShapeDeserializer};
use aws_smithy_schema::{Schema, ShapeId};
use aws_smithy_schema_server::{ProtocolError, ServerProtocol};
use service_common::query_boolean_values::QueryBooleanValues;
use service_common::query_enum_member_case::{reading_enum_member_case, EnumMemberCases};

/// The member this front door reads without regard to letter case, with the values its own
/// enumerated type declares.
///
/// `Parameter$ApplyMethod` is the only one: it is the member whose recorded refusals show the
/// service accepting a value of the set in another case and then answering the rule that value
/// is about, where every other enumerated member of this model is recorded refused for the value
/// itself.
const APPLY_METHOD: EnumMemberCases = &[("ApplyMethod", crate::ops::types::APPLY_METHOD_VALUES)];

/// This service's `awsQuery` wire: the protocol it already reads a request with, reading the
/// apply method a parameter change asks for as the method it names.
#[derive(Debug)]
pub struct ApplyMethodCaseQuery {
    /// The protocol every call is read and answered through; this type changes one reading of
    /// the request body and delegates the rest.
    inner: QueryBooleanValues,
}

impl ApplyMethodCaseQuery {
    /// Wrap the protocol this service reads with, so the two readings compose into the one
    /// protocol `Service::override_protocol` hands back.
    pub fn over(inner: QueryBooleanValues) -> Self {
        Self { inner }
    }
}

impl ServerProtocol for ApplyMethodCaseQuery {
    type Request = RtRequest;
    type Response = RtResponse;

    fn protocol_id(&self) -> &ShapeId {
        self.inner.protocol_id()
    }

    fn routing_key<'a>(&self, request: &'a RtRequest) -> Result<&'a str, ProtocolError> {
        self.inner.routing_key(request)
    }

    /// The one read this type changes: the text of the apply method, handed on as the value of
    /// its set it names in some case ([`reading_enum_member_case`], which re-enters at each
    /// nested structure and list element so the member is reached wherever it sits — it is a
    /// member of an element of `Parameters`, never of an input itself).
    fn deserialize_input<'a>(
        &self,
        request: &'a RtRequest,
        input_schema: &Schema,
    ) -> Result<Box<dyn ShapeDeserializer + 'a>, ProtocolError> {
        Ok(reading_enum_member_case(
            self.inner.deserialize_input(request, input_schema)?,
            APPLY_METHOD,
        ))
    }

    fn serialize_output(
        &self,
        output: &dyn SerializableStruct,
        output_schema: &Schema,
        operation_name: &str,
        success_status: u16,
    ) -> Result<RtResponse, ProtocolError> {
        self.inner
            .serialize_output(output, output_schema, operation_name, success_status)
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
