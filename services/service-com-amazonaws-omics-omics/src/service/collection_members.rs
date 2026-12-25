// SPDX-License-Identifier: CC0-1.0

//! This service's `restJson1` codec, with the rule this API's wire follows for a COLLECTION it
//! reports NOTHING for applied to every response it renders.
//!
//! # The rule
//!
//! A collection member this API has nothing to report in is stated with NULL, never as an
//! empty array: the body carries the member, and its value says the service holds no
//! collection there rather than a collection of zero elements. Two kinds of member are
//! reported that way, and both are computed per call rather than echoed:
//!
//! * the items of a PAGE — the member each listing's `@paginated` trait binds as its `items`
//!   ([`PAGE_ITEM_MEMBERS`]) — when the page produced none;
//! * the per-item outcome report of a batch mutation ([`OUTCOME_REPORT_MEMBERS`]), the only
//!   place such a call says which of the items it was given failed, when every item
//!   succeeded. The report is on the wire for every answer, so the all-succeeded path stays
//!   distinguishable from a partial failure by what the report holds.
//!
//! Which form an empty page takes is a property of the OPERATION, not of this service as a
//! whole: the listings named in [`PAGES_STATING_AN_EMPTY_ARRAY`] — every one the workflow plane
//! serves, and the two listings of a multipart read-set upload — carry their item member as the
//! EMPTY ARRAY the handler built instead, so a client paging one of them reads a page of nothing
//! rather than a member that is not there.
//!
//! Nothing else is touched. A collection a request STATED and the answer echoes back (a
//! sequence store created with an empty `propagatedSetLevelTags`), a map with no entries (the
//! tags of a resource created with none, carried as `{}`) and every collection nested inside
//! a reported record are written exactly as the handler produced them.
//!
//! # Why this service needs a codec for it
//!
//! The only `null` a JSON body can carry is one a serializer writes: a handler hands the
//! framework a typed value, and the generated serializer writes an unset `Option` by leaving
//! the member out and a collection by writing its elements. Nor can a handler leave a
//! `@required` member out — which three of the item members below are
//! (`ListReadSetsResponse$readSets`, `ListSequenceStoresResponse$sequenceStores`,
//! `ListReferenceStoresResponse$referenceStores`): `#[smithy_macros::smithy(shape = ..)]`
//! derives a member's Rust optionality from the model and forces such a member to a
//! NON-`Option` field. Writing either by hand would mean hand-writing the `Schema` and the
//! codec of every shape that carries one, which is a copy of generated code per shape. So the
//! rule is applied once, here, at the protocol seam `super`'s `service.rs` already owns — on
//! top of the shared date-time codec, whose rendering of every instant this service reports
//! is unchanged.
//!
//! Every list here is a TRANSCRIPTION of this model, so `tests/all/collection_member_presence.rs`
//! and `tests/all/workflow_plane_page_items.rs` re-derive them from the shipped model file
//! rather than trusting them: a listing the model later gains, an `items` binding it moves, or a
//! listing it serves from another plane fails there.
//!
//! The REQUEST side is the framework's own: nothing here reads a body.

use aws_smithy_runtime_api::http::{Request, Response};
use aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeDeserializer, ShapeSerializer};
use aws_smithy_schema::{Schema, ShapeId};
use aws_smithy_schema_server::protocol::{ProtocolError, ServerProtocol};
use aws_smithy_types::{BigDecimal, BigInteger, DateTime, Document};
use service_common::date_time_json::DateTimeRestJson;

/// The item member of every PAGE this API answers, by absolute member id (`"ns#Shape$member"`,
/// the id the generated member schema carries) — the member each listing's `@paginated` trait
/// binds as its `items`, stated with null by a page that produced no item EXCEPT where
/// [`PAGES_STATING_AN_EMPTY_ARRAY`] names that listing, which is the exception this set is read
/// against.
///
/// Source: the `@paginated` `items` binding of every listing this model declares
/// (`smithy_query(query="operation", operation="List…")`), transcribed shape by shape;
/// `tests/all/collection_member_presence.rs` re-derives the set from the shipped model.
pub const PAGE_ITEM_MEMBERS: &[&str] = &[
    "com.amazonaws.omics#ListAnnotationImportJobsResponse$annotationImportJobs",
    "com.amazonaws.omics#ListAnnotationStoreVersionsResponse$annotationStoreVersions",
    "com.amazonaws.omics#ListAnnotationStoresResponse$annotationStores",
    "com.amazonaws.omics#ListBatchResponse$items",
    "com.amazonaws.omics#ListConfigurationsResponse$items",
    "com.amazonaws.omics#ListMultipartReadSetUploadsResponse$uploads",
    "com.amazonaws.omics#ListReadSetActivationJobsResponse$activationJobs",
    "com.amazonaws.omics#ListReadSetExportJobsResponse$exportJobs",
    "com.amazonaws.omics#ListReadSetImportJobsResponse$importJobs",
    "com.amazonaws.omics#ListReadSetUploadPartsResponse$parts",
    "com.amazonaws.omics#ListReadSetsResponse$readSets",
    "com.amazonaws.omics#ListReferenceImportJobsResponse$importJobs",
    "com.amazonaws.omics#ListReferenceStoresResponse$referenceStores",
    "com.amazonaws.omics#ListReferencesResponse$references",
    "com.amazonaws.omics#ListRunCachesResponse$items",
    "com.amazonaws.omics#ListRunGroupsResponse$items",
    "com.amazonaws.omics#ListRunTasksResponse$items",
    "com.amazonaws.omics#ListRunsInBatchResponse$runs",
    "com.amazonaws.omics#ListRunsResponse$items",
    "com.amazonaws.omics#ListSequenceStoresResponse$sequenceStores",
    "com.amazonaws.omics#ListSharesResponse$shares",
    "com.amazonaws.omics#ListVariantImportJobsResponse$variantImportJobs",
    "com.amazonaws.omics#ListVariantStoresResponse$variantStores",
    "com.amazonaws.omics#ListWorkflowVersionsResponse$items",
    "com.amazonaws.omics#ListWorkflowsResponse$items",
];

/// The per-item OUTCOME REPORT of every batch mutation this API answers, by absolute member
/// id — the list of the items the call could not carry out, stated with null when every item
/// it was given succeeded.
///
/// Source: `smithy_query(query="operation", operation="BatchDeleteReadSet")` —
/// `BatchDeleteReadSetResponse` models the single member `errors` (`ReadSetBatchErrorList`),
/// documented "Errors returned by individual delete operations", and the operation documents
/// that the errors of a partial delete are what it returns. A delete in which every requested
/// read set was deleted answers that report holding nothing.
pub const OUTCOME_REPORT_MEMBERS: &[&str] =
    &["com.amazonaws.omics#BatchDeleteReadSetResponse$errors"];

/// The page item members this API carries as an EMPTY ARRAY when the page produced no item,
/// rather than with the null above — the exceptions to the rule, by absolute member id.
///
/// The form is the OPERATION's, so this set is transcribed listing by listing. Every listing
/// the workflow plane serves — the operations whose `@endpoint` host prefix is
/// [`WORKFLOW_PLANE_HOST_PREFIX`] — is one of them, and so are the two listings of a multipart
/// read-set upload (`ListMultipartReadSetUploads`, `ListReadSetUploadParts`), which this API
/// answers with `[]` for a store holding no upload in progress and for a part source nothing
/// was uploaded to even though both are served under the storage plane's host prefix. Every
/// other listing states such a member with nothing. A member named here is written exactly as
/// the handler produced it, which for a page of nothing is the empty list the handler built.
///
/// Source: the `@paginated` `items` binding of every operation this model gives that host
/// prefix (`smithy_query(query="operation", operation="List…")` — `endpoint.hostPrefix`), plus
/// the two upload listings (`smithy_query(query="operation",
/// operation="ListMultipartReadSetUploads,ListReadSetUploadParts")`), transcribed operation by
/// operation; `tests/all/workflow_plane_page_items.rs` re-derives the plane's bindings from the
/// shipped model, so a listing the model later adds to that plane fails there, and
/// `tests/all/upload_page_empty_arrays.rs` drives the two upload listings over the wire.
pub const PAGES_STATING_AN_EMPTY_ARRAY: &[&str] = &[
    "com.amazonaws.omics#ListBatchResponse$items",
    "com.amazonaws.omics#ListConfigurationsResponse$items",
    "com.amazonaws.omics#ListMultipartReadSetUploadsResponse$uploads",
    "com.amazonaws.omics#ListReadSetUploadPartsResponse$parts",
    "com.amazonaws.omics#ListRunCachesResponse$items",
    "com.amazonaws.omics#ListRunGroupsResponse$items",
    "com.amazonaws.omics#ListRunTasksResponse$items",
    "com.amazonaws.omics#ListRunsInBatchResponse$runs",
    "com.amazonaws.omics#ListRunsResponse$items",
    "com.amazonaws.omics#ListWorkflowVersionsResponse$items",
    "com.amazonaws.omics#ListWorkflowsResponse$items",
];

/// The `@endpoint` host prefix of the plane whose listings carry an empty page as `[]`.
///
/// Source: `smithy_query(query="operation", operation="ListWorkflows")` and its siblings —
/// `endpoint.hostPrefix`, which this model gives every workflow, run, run-group, run-cache,
/// run-batch and configuration operation.
pub const WORKFLOW_PLANE_HOST_PREFIX: &str = "workflows-";

/// Whether the member `schema` names is one this API states with null when it holds nothing:
/// a page's items or a batch mutation's outcome report, less the pages that carry an empty
/// array ([`PAGES_STATING_AN_EMPTY_ARRAY`]).
///
/// A member schema carries its own absolute id, so one member of one shape is named exactly
/// and two shapes declaring a member of the same name are told apart.
fn stated_with_nothing(schema: &Schema) -> bool {
    let id = schema.shape_id().to_string();
    if PAGES_STATING_AN_EMPTY_ARRAY.contains(&id.as_str()) {
        return false;
    }
    PAGE_ITEM_MEMBERS.contains(&id.as_str()) || OUTCOME_REPORT_MEMBERS.contains(&id.as_str())
}

/// Whether `write_elements` writes NO element at all — the collection that holds nothing.
///
/// The elements are counted by running the very closure the codec would run against a
/// serializer that records whether it was written to and descends into nothing, so the
/// question is answered off the value itself rather than off a length the walk does not
/// carry. The closure is one pass over a collection already in hand and writes nowhere else,
/// so running it twice costs the iteration and changes nothing.
fn writes_no_element(
    write_elements: &dyn Fn(&mut dyn ShapeSerializer) -> Result<(), SerdeError>,
) -> bool {
    let mut counted = ElementCounter { wrote: false };
    match write_elements(&mut counted) {
        Ok(()) => !counted.wrote,
        // A value the codec itself could not write is handed to the codec unchanged, so the
        // failure is the codec's own rather than one reported from here.
        Err(_) => false,
    }
}

/// One shape, serialized the way this API states its collections — the form the protocol
/// hands its codec in place of the shape itself.
pub struct StatedCollections<'a>(pub &'a dyn SerializableStruct);

impl SerializableStruct for StatedCollections<'_> {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        self.0.serialize_members(&mut MemberWriter {
            inner: s,
            of_a_structure: true,
        })
    }
}

/// The serializer a shape's members are written through: every call is the codec's own,
/// except a structure member this API states with nothing whose list holds no element, which
/// is written as null.
///
/// A nested structure re-enters the wrapper, so the rule reaches such a member at any depth.
/// A list or a map re-enters it with `of_a_structure` cleared, because the values written
/// inside one are elements and entries, not members: an empty list nested as an ELEMENT of
/// another list keeps its position, which is part of what the enclosing collection reports.
struct MemberWriter<'a> {
    inner: &'a mut dyn ShapeSerializer,
    /// Whether what is being written is a MEMBER of a structure — the only position the rule
    /// applies in.
    of_a_structure: bool,
}

impl ShapeSerializer for MemberWriter<'_> {
    fn write_struct(
        &mut self,
        schema: &Schema,
        value: &dyn SerializableStruct,
    ) -> Result<(), SerdeError> {
        self.inner.write_struct(schema, &StatedCollections(value))
    }

    /// The one rewrite on the way out: a structure member this API reports nothing in — a
    /// page's items or a batch mutation's outcome report — is written as null when its list
    /// holds no element. Every other list (one that holds elements, one written as a
    /// collection's element, and a collection this API carries empty) is the codec's own.
    fn write_list(
        &mut self,
        schema: &Schema,
        write_elements: &dyn Fn(&mut dyn ShapeSerializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        if self.of_a_structure && stated_with_nothing(schema) && writes_no_element(write_elements)
        {
            return self.inner.write_null(schema);
        }
        self.inner.write_list(schema, &|inner| {
            write_elements(&mut MemberWriter {
                inner,
                of_a_structure: false,
            })
        })
    }

    fn write_map(
        &mut self,
        schema: &Schema,
        write_entries: &dyn Fn(&mut dyn ShapeSerializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        self.inner.write_map(schema, &|inner| {
            write_entries(&mut MemberWriter {
                inner,
                of_a_structure: false,
            })
        })
    }

    fn write_boolean(&mut self, schema: &Schema, value: bool) -> Result<(), SerdeError> {
        self.inner.write_boolean(schema, value)
    }

    fn write_byte(&mut self, schema: &Schema, value: i8) -> Result<(), SerdeError> {
        self.inner.write_byte(schema, value)
    }

    fn write_short(&mut self, schema: &Schema, value: i16) -> Result<(), SerdeError> {
        self.inner.write_short(schema, value)
    }

    fn write_integer(&mut self, schema: &Schema, value: i32) -> Result<(), SerdeError> {
        self.inner.write_integer(schema, value)
    }

    fn write_long(&mut self, schema: &Schema, value: i64) -> Result<(), SerdeError> {
        self.inner.write_long(schema, value)
    }

    fn write_float(&mut self, schema: &Schema, value: f32) -> Result<(), SerdeError> {
        self.inner.write_float(schema, value)
    }

    fn write_double(&mut self, schema: &Schema, value: f64) -> Result<(), SerdeError> {
        self.inner.write_double(schema, value)
    }

    fn write_big_integer(&mut self, schema: &Schema, value: &BigInteger) -> Result<(), SerdeError> {
        self.inner.write_big_integer(schema, value)
    }

    fn write_big_decimal(&mut self, schema: &Schema, value: &BigDecimal) -> Result<(), SerdeError> {
        self.inner.write_big_decimal(schema, value)
    }

    fn write_string(&mut self, schema: &Schema, value: &str) -> Result<(), SerdeError> {
        self.inner.write_string(schema, value)
    }

    fn write_blob(&mut self, schema: &Schema, value: &[u8]) -> Result<(), SerdeError> {
        self.inner.write_blob(schema, value)
    }

    fn write_timestamp(&mut self, schema: &Schema, value: &DateTime) -> Result<(), SerdeError> {
        self.inner.write_timestamp(schema, value)
    }

    fn write_document(&mut self, schema: &Schema, value: &Document) -> Result<(), SerdeError> {
        self.inner.write_document(schema, value)
    }

    fn write_null(&mut self, schema: &Schema) -> Result<(), SerdeError> {
        self.inner.write_null(schema)
    }
}

/// The serializer a collection's elements are counted against: it records that something was
/// written and descends into nothing, so asking a collection whether it holds an element
/// costs one pass over it and no output at all.
struct ElementCounter {
    /// Whether any value was written — one element is enough to settle the question.
    wrote: bool,
}

impl ShapeSerializer for ElementCounter {
    fn write_struct(
        &mut self,
        _schema: &Schema,
        _value: &dyn SerializableStruct,
    ) -> Result<(), SerdeError> {
        self.wrote = true;
        Ok(())
    }

    fn write_list(
        &mut self,
        _schema: &Schema,
        _write_elements: &dyn Fn(&mut dyn ShapeSerializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        self.wrote = true;
        Ok(())
    }

    fn write_map(
        &mut self,
        _schema: &Schema,
        _write_entries: &dyn Fn(&mut dyn ShapeSerializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        self.wrote = true;
        Ok(())
    }

    fn write_boolean(&mut self, _schema: &Schema, _value: bool) -> Result<(), SerdeError> {
        self.wrote = true;
        Ok(())
    }

    fn write_byte(&mut self, _schema: &Schema, _value: i8) -> Result<(), SerdeError> {
        self.wrote = true;
        Ok(())
    }

    fn write_short(&mut self, _schema: &Schema, _value: i16) -> Result<(), SerdeError> {
        self.wrote = true;
        Ok(())
    }

    fn write_integer(&mut self, _schema: &Schema, _value: i32) -> Result<(), SerdeError> {
        self.wrote = true;
        Ok(())
    }

    fn write_long(&mut self, _schema: &Schema, _value: i64) -> Result<(), SerdeError> {
        self.wrote = true;
        Ok(())
    }

    fn write_float(&mut self, _schema: &Schema, _value: f32) -> Result<(), SerdeError> {
        self.wrote = true;
        Ok(())
    }

    fn write_double(&mut self, _schema: &Schema, _value: f64) -> Result<(), SerdeError> {
        self.wrote = true;
        Ok(())
    }

    fn write_big_integer(
        &mut self,
        _schema: &Schema,
        _value: &BigInteger,
    ) -> Result<(), SerdeError> {
        self.wrote = true;
        Ok(())
    }

    fn write_big_decimal(
        &mut self,
        _schema: &Schema,
        _value: &BigDecimal,
    ) -> Result<(), SerdeError> {
        self.wrote = true;
        Ok(())
    }

    fn write_string(&mut self, _schema: &Schema, _value: &str) -> Result<(), SerdeError> {
        self.wrote = true;
        Ok(())
    }

    fn write_blob(&mut self, _schema: &Schema, _value: &[u8]) -> Result<(), SerdeError> {
        self.wrote = true;
        Ok(())
    }

    fn write_timestamp(&mut self, _schema: &Schema, _value: &DateTime) -> Result<(), SerdeError> {
        self.wrote = true;
        Ok(())
    }

    fn write_document(&mut self, _schema: &Schema, _value: &Document) -> Result<(), SerdeError> {
        self.wrote = true;
        Ok(())
    }

    fn write_null(&mut self, _schema: &Schema) -> Result<(), SerdeError> {
        self.wrote = true;
        Ok(())
    }
}

/// This service's codec: the shared date-time `restJson1` protocol, with the collection rule
/// above applied to every shape it renders.
#[derive(Debug)]
pub struct CollectionMembersRestJson {
    inner: DateTimeRestJson,
}

impl CollectionMembersRestJson {
    /// Build the protocol once, at service construction:
    /// [`smithy_server_runtime::Service::override_protocol`] hands back a borrow of it and
    /// must never build one per request.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: DateTimeRestJson::new(),
        }
    }
}

impl Default for CollectionMembersRestJson {
    fn default() -> Self {
        Self::new()
    }
}

impl ServerProtocol for CollectionMembersRestJson {
    type Request = Request;
    type Response = Response;

    fn protocol_id(&self) -> &ShapeId {
        self.inner.protocol_id()
    }

    fn routing_key<'a>(&self, request: &'a Self::Request) -> Result<&'a str, ProtocolError> {
        self.inner.routing_key(request)
    }

    fn deserialize_input<'a>(
        &self,
        request: &'a Self::Request,
        input_schema: &Schema,
    ) -> Result<Box<dyn ShapeDeserializer + 'a>, ProtocolError> {
        // The REQUEST side is untouched: the rule is about what an answer carries.
        self.inner.deserialize_input(request, input_schema)
    }

    fn serialize_output(
        &self,
        output: &dyn SerializableStruct,
        output_schema: &Schema,
        operation_name: &str,
        success_status: u16,
    ) -> Result<Self::Response, ProtocolError> {
        self.inner.serialize_output(
            &StatedCollections(output),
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
    ) -> Result<Self::Response, ProtocolError> {
        // Wrapped for the same reason the success body is: the seam is uniform. Every error
        // shape of this service carries a message and no collection at all, so the wrapper is
        // a no-op for them.
        self.inner
            .serialize_error(&StatedCollections(error), error_schema, error_code, http_status)
    }

    fn serialize_event_stream_message(
        &self,
        event_type: &str,
        is_exception: bool,
        event: &dyn SerializableStruct,
        event_schema: &Schema,
    ) -> Result<Self::Response, ProtocolError> {
        self.inner.serialize_event_stream_message(
            event_type,
            is_exception,
            &StatedCollections(event),
            event_schema,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{stated_with_nothing, writes_no_element};
    use aws_smithy_schema::serde::{SerdeError, ShapeSerializer};
    use aws_smithy_schema::{Schema, ShapeId, ShapeType};

    /// One member schema as the codegen builds one: its absolute id is the owning shape's id
    /// with `$<member>` appended.
    fn member(id: &'static str, name: &'static str) -> Schema {
        Schema::new_member(
            ShapeId::from_static(id, "com.amazonaws.omics", name),
            ShapeType::List,
            name,
            0,
        )
    }

    /// RULE: a member holding nothing is stated with null when it is a page's items or a
    /// batch mutation's outcome report, and otherwise carried as the handler produced it —
    /// decided by the member's own absolute id, so a member of another shape sharing the name
    /// is a different member.
    ///
    /// The rows span what the predicate generalises over: a `@required` and an optional item
    /// member of the storage plane, an analytics-plane one, two workflow-plane members (one
    /// named `items`, which every workflow-plane listing but one shares, and one not), the two
    /// storage-plane upload listings that carry an empty array even so, the batch report, an
    /// `errors` member of ANOTHER shape, and a collection member that is neither.
    #[test]
    fn a_members_own_id_decides_whether_it_is_stated_with_nothing() {
        // (the row, the member schema, stated with nothing)
        let rows: [(&str, Schema, bool); 10] = [
            (
                "a required item member",
                member(
                    "com.amazonaws.omics#ListReadSetsResponse$readSets",
                    "readSets",
                ),
                true,
            ),
            (
                "an optional item member",
                member(
                    "com.amazonaws.omics#ListReadSetActivationJobsResponse$activationJobs",
                    "activationJobs",
                ),
                true,
            ),
            (
                "an analytics-plane item member",
                member(
                    "com.amazonaws.omics#ListAnnotationStoresResponse$annotationStores",
                    "annotationStores",
                ),
                true,
            ),
            (
                "a workflow-plane item member named items",
                member("com.amazonaws.omics#ListRunsResponse$items", "items"),
                false,
            ),
            (
                "a workflow-plane item member named otherwise",
                member("com.amazonaws.omics#ListRunsInBatchResponse$runs", "runs"),
                false,
            ),
            (
                "a storage-plane upload listing carried as an empty array",
                member(
                    "com.amazonaws.omics#ListMultipartReadSetUploadsResponse$uploads",
                    "uploads",
                ),
                false,
            ),
            (
                "a storage-plane upload-part listing carried as an empty array",
                member(
                    "com.amazonaws.omics#ListReadSetUploadPartsResponse$parts",
                    "parts",
                ),
                false,
            ),
            (
                "the batch delete's own outcome report",
                member(
                    "com.amazonaws.omics#BatchDeleteReadSetResponse$errors",
                    "errors",
                ),
                true,
            ),
            (
                "an errors member of another shape",
                member(
                    "com.amazonaws.omics#DeleteAnnotationStoreVersionsResponse$errors",
                    "errors",
                ),
                false,
            ),
            (
                "a collection a response echoes back",
                member(
                    "com.amazonaws.omics#CreateSequenceStoreResponse$propagatedSetLevelTags",
                    "propagatedSetLevelTags",
                ),
                false,
            ),
        ];
        for (case, schema, expected) in rows {
            let stated = stated_with_nothing(&schema);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected stated_with_nothing {expected}, got {stated}"
            );
        }
    }

    /// RULE: a collection holds nothing exactly when the walk that writes its elements writes
    /// none. The rows span what the predicate generalises over — no element, one element, and
    /// several, and two element kinds the codec writes through different leaf calls.
    #[test]
    fn a_collection_holds_nothing_exactly_when_no_element_is_written() {
        let element = member("com.amazonaws.omics#ReadSetList$member", "member");
        let rows: [(&str, usize, bool); 4] = [
            ("no element", 0, true),
            ("one element", 1, false),
            ("two elements", 2, false),
            ("many elements", 7, false),
        ];
        for (case, count, expected) in rows {
            let writes = |s: &mut dyn ShapeSerializer| -> Result<(), SerdeError> {
                for index in 0..count {
                    s.write_string(&element, &format!("{index}"))?;
                }
                Ok(())
            };
            let empty = writes_no_element(&writes);
            assert_eq!(
                empty, expected,
                "case {case:?}: expected writes_no_element {expected}, got {empty}"
            );
            // The same question asked of a list of numbers, written through the integer leaf
            // call: what settles it is that something was written, not what.
            let integers = |s: &mut dyn ShapeSerializer| -> Result<(), SerdeError> {
                for index in 0..count {
                    s.write_integer(&element, index as i32)?;
                }
                Ok(())
            };
            let empty = writes_no_element(&integers);
            assert_eq!(
                empty, expected,
                "case {case:?} (integer elements): expected writes_no_element {expected}, got {empty}"
            );
        }
    }
}
