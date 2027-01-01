// SPDX-License-Identifier: CC0-1.0

//! The protocol seam itself: how a request of this service is READ and how its answer is
//! WRITTEN.
//!
//! One concern, split out of [`super`] so that module holds the rules a value is judged and
//! rendered by and this file holds the walk that applies them: the `ServerProtocol`
//! implementation of [`UnwrappedXmlRestXml`] — routing, `deserialize_input` (the request-scoped
//! notes it records and the folds it hands the codec), `serialize_output` (the notes it takes
//! and the document and header corrections it applies) and `serialize_error`.
//!
//! Everything it reads lives in [`super`] and is reached through the glob below, so nothing is
//! duplicated here and the rules stay in one place.

use super::*;

impl ServerProtocol for UnwrappedXmlRestXml {
    type Request = Request;
    type Response = Response;

    fn protocol_id(&self) -> &ShapeId {
        self.inner.protocol_id()
    }

    fn routing_key<'a>(&self, request: &'a Self::Request) -> Result<&'a str, ProtocolError> {
        // Routing is the generated entry's protocol's job (see `new`); this answers
        // through the same code path, which with no routes reports the request as naming
        // no operation rather than guessing one.
        self.inner.routing_key(request)
    }

    fn deserialize_input<'a>(
        &self,
        request: &'a Self::Request,
        input_schema: &Schema,
    ) -> Result<Box<dyn ShapeDeserializer + 'a>, ProtocolError> {
        // Whatever this worker thread may still hold from an earlier response is dropped
        // before this request's handler can record its own pair, so no response can ever
        // be named by another request's id (see [`crate::state::request_ids`]).
        crate::state::request_ids::forget_any_unanswered();
        // And whatever restore note it may hold, for the same reason: the note a response
        // reads has to be its own request's (see [`with_accepted_status`]).
        forget_any_unanswered_restore();
        // And the delete-marker note, under the same discipline (see
        // [`DELETE_MARKER_HEADER`]).
        forget_any_unanswered_delete_marker();
        // And the two notes a refusal of its own carries: what a not-modified answer
        // reports about the representation the caller holds (see [`NOT_MODIFIED_STATUS`])
        // and the methods a 405 advertises (see [`ALLOW_HEADER`]).
        forget_any_unanswered_representation();
        forget_any_unanswered_allowed_methods();
        // And the encryption context an answer about a stored object reports, under the same
        // discipline (see [`REPORTED_ENCRYPTION_CONTEXT`]), together with the instant the
        // retention header of such an answer carries (see [`REPORTED_RETAIN_UNTIL_DATE`]).
        forget_any_unanswered_encryption_context();
        forget_any_unanswered_retain_until_date();
        // And the encoding method a listing echoes, under the same discipline (see
        // [`ECHOED_ENCODING_TYPE`]).
        forget_any_unanswered_encoding_type();
        // Whether this request asked for its target's METADATA alone, which is what decides
        // whether the answer describes a representation it does not send (see
        // [`ANSWERING_HEAD_REQUEST`]). Recorded for EVERY request this service reads.
        remember_request_method(request.method());
        // The ACCESS POINT this request was addressed THROUGH, when its address reaches one
        // ([`Self::addressed_access_point`]), recorded for the decision taken on the path it
        // names: an access point has a policy of its own, and that policy governs the
        // requests made through the access point and no others
        // ([`crate::state::access_points`], and
        // [`crate::service::request_authorization::denial`] for the decision). Recorded for
        // EVERY request this service reads, so a request addressed to a bucket directly
        // records `None` rather than leaving the previous request's note behind.
        let through_access_point = self.served_access_point(request);
        crate::state::access_points::remember(through_access_point.clone());
        // And the ADDRESS the request was made FROM, for the decisions taken about the network
        // it arrived over: a bucket policy clause over `aws:SourceIp` confines a grant — or a
        // refusal — to a set of addresses, and the seams that decide one are handed the store
        // rather than the request (see [`crate::state::source_address`]). Recorded for EVERY
        // request this service reads, so the note a decision reads is always its own
        // request's.
        crate::state::source_address::remember(
            request.headers().get(crate::state::FORWARDED_FOR_HEADER),
        );
        // The request's address in the PATH-STYLE form every route of this service is bound
        // in ([`Self::path_style_path`]), which is the path the three notes below and the
        // `@httpLabel` members are read from: a virtual-hosted-style request's bucket comes
        // back in front of its key, and an access point's address becomes the bucket it
        // fronts.
        let path_style = self
            .path_style_path(request)
            .unwrap_or_else(|| request_path(request.uri()).to_string());
        // The BUCKET this request addresses, recorded for the one thing that needs it once
        // the handler has returned: the `BucketName` a bucket-scoped error document names
        // the bucket by when the refusal did not name one itself
        // ([`crate::state::addressed_bucket`]). Recorded for EVERY request this service
        // reads, before anything here can refuse one, so the slot a response reads is
        // always its own request's — a request that addresses no bucket (`GET /`) records
        // nothing rather than leaving the previous one's note behind.
        //
        // It is the bucket the request's address REACHES, in either form: the first label of
        // the host for a virtual-hosted-style request ([`crate::service::addressed_in_host`]), else
        // the first segment of the path, which is the `{Bucket}` label every bucket-scoped
        // route binds. A name S3 can address no bucket by ([`crate::service::names_a_bucket`]) names
        // no bucket at all and is not recorded: the element is a bucket's name, not an echo
        // of arbitrary request text — and such a request is refused for the NAME anyway
        // (`crate::service::invalid_bucket_name`).
        let addressed_bucket = crate::service::first_path_segment(&path_style)
            .map(str::to_string)
            .filter(|name| crate::service::names_a_bucket(name));
        crate::state::addressed_bucket::remember(addressed_bucket.as_deref());
        // And the OBJECT it addresses, for the `<Key>` and `<VersionId>` an object-scoped
        // error document names it by — recorded under the same discipline, from the request's
        // address in PATH-STYLE form, so a virtual-hosted-style request (whose path is the
        // key alone) records the same key a path-style one does. A request that addresses a
        // bucket or the service root records nothing.
        crate::state::addressed_bucket::remember_object(addressed_object(
            &path_style,
            request_query(request.uri()),
        ));
        // And the multipart UPLOAD it addresses, for the `<UploadId>` an upload-scoped error
        // document names the upload that was not there by — the `uploadId` query parameter
        // every operation that addresses an upload binds that member from
        // (`smithy_query(query="operation",operation="CompleteMultipartUpload")` reports
        // `UploadId: {httpQuery: "uploadId"}`, as do `UploadPart`, `UploadPartCopy`,
        // `ListParts` and `AbortMultipartUpload`). Recorded under the same discipline: a
        // request that addresses no upload records nothing.
        crate::state::addressed_bucket::remember_upload(
            crate::service::sigv4::query_parameter(
                request_query(request.uri()),
                UPLOAD_ID_PARAMETER,
            )
                .as_deref(),
        );
        // And the PART of that upload it addresses, for the `<PartNumber>` a part-scoped error
        // document names the part that was not there by — the `partNumber` query parameter the
        // part-scoped operations bind that member from
        // (`smithy_query(query="operation",operation="GetPart")` reports
        // `PartNumber: {httpQuery: "partNumber"}`). Recorded under the same discipline, and only
        // where the value states a number at all: text that is no part number addresses no part
        // of any upload and is refused for the value itself
        // (`crate::state::part_number_addresses_a_part`), so nothing of it belongs in an element
        // that names a part.
        crate::state::addressed_bucket::remember_part(
            crate::service::sigv4::query_parameter(
                request_query(request.uri()),
                crate::state::PART_NUMBER_ARGUMENT,
            )
            .and_then(|value| value.parse::<i32>().ok()),
        );
        // And the DOCUMENT it carried, for a refusal that has to echo a value AS THE REQUEST
        // SPELLED IT once the codec has parsed it ([`spelled_in_request`]). Only a request
        // whose body IS an XML document carries one; every other request records nothing,
        // which is what clears whatever the previous request on this thread recorded.
        let document = match carries_xml_document_payload(input_schema) {
            true => request.body().bytes(),
            false => None,
        };
        remember_request_document(document);
        // And whether it carried an `x-amz-object-attributes` header, which is what tells a
        // request that sent none from one that sent it empty once the codec has bound both to
        // an empty list (see [`object_attributes_header_as_sent`]). Recorded for EVERY
        // request, so the note a refusal reads is always its own request's.
        remember_object_attributes_header(
            request.headers().get(crate::state::OBJECT_ATTRIBUTES_HEADER),
        );
        // And WHICH header each member of this operation binds its value from, which is what
        // a refusal of a header value S3 cannot use names the header by (see
        // [`remember_bound_headers`]). Recorded for EVERY request, so the note a refusal
        // reads is always its own request's.
        remember_bound_headers(input_schema);
        // A request whose body IS an XML document is refused here when the document the
        // operation REQUIRES did not arrive at all. See
        // [`missing_request_body_violation`].
        if let Some(violation) = missing_request_body_violation(request, input_schema) {
            return Err(ProtocolError::Invalid(vec![violation]));
        }
        // A request whose body IS an XML document is refused here when that document
        // carries a character XML cannot hold, before any codec reads it. See
        // [`xml_charset_violation`].
        if let Some(violation) = xml_charset_violation(request, input_schema) {
            return Err(ProtocolError::Invalid(vec![violation]));
        }
        // And when that document is not WELL-FORMED XML at all, before anything is read out
        // of it and so before any handler can act on it. See
        // [`xml_well_formedness_violation`].
        if let Some(violation) = xml_well_formedness_violation(request, input_schema) {
            return Err(ProtocolError::Invalid(vec![violation]));
        }
        // And when a UNION member of that document does not carry exactly one member, which
        // is not a document of the shape it claims to be. See [`union_arity_violation`].
        //
        // Not for a document whose own operation refuses it
        // (`crate::state::analytics_document_rejection`, withheld from the codec below): S3
        // reports the configuration's missing analysis ahead of the shape of its filter, and
        // this refusal would report the filter instead.
        let withheld_analytics_document = carries_analytics_document(input_schema)
            && request
                .body()
                .bytes()
                .is_some_and(|body| crate::state::analytics_document_rejection(body).is_some());
        if !withheld_analytics_document {
            if let Some(violation) = union_arity_violation(request, input_schema) {
                return Err(ProtocolError::Invalid(vec![violation]));
            }
        }
        // And when a TIMESTAMP element of that document states no instant at all, which is
        // not a value of the member it was written for. See
        // [`document_timestamp_violation`].
        if let Some(violation) = document_timestamp_violation(request, input_schema) {
            return Err(ProtocolError::Invalid(vec![violation]));
        }
        // The PATH the `@httpLabel` members are bound from, when it is not the path the
        // request arrived with — the PATH-STYLE address resolved above
        // ([`Self::path_style_path`]): a virtual-hosted-style request names its bucket in
        // the host and leaves its path as the key alone, so the bucket is put back in front
        // of it — the same normalization the routing seam resolved the operation from
        // (`crate::service::Service::override_operation`), so the operation that was matched binds the
        // bucket that was addressed — and a request addressed to an ACCESS POINT binds the
        // bucket that access point fronts. And a key that ENDS in a slash keeps it, as an
        // escape the label's own decode undoes ([`key_trailing_slashes_escaped`]), in either
        // address form. And a RAW `+` anywhere in the path is the SPACE it stands for
        // ([`raw_plus_as_space`]), which is the key the request addressed. `None` for a request
        // that needs none of it, whose path already IS the path the labels bind from.
        let addressed_path = self.path_style_path(request);
        let as_sent = request_path(request.uri());
        let base = addressed_path.as_deref().unwrap_or(as_sent);
        let base = raw_plus_as_space(base).unwrap_or_else(|| base.to_string());
        let bound_path = key_trailing_slashes_escaped(&base)
            .or_else(|| (base != as_sent).then_some(base));
        // The HEADERS the bound members are read from, normalized where a value the request
        // carried is not one the framework's codec reads as the request meant it — a MODE
        // spelled in another case, a percent-encoded copy source, an HTTP-date, and the one
        // value an OPERATION judges ([`normalized_headers`]). `None` leaves the headers
        // exactly as they arrived, which is every request that needs no normalization.
        let folded_headers = normalized_headers(request, input_schema);
        // The QUERY the bound members are read from, with every PARAMETER an OPERATION judges
        // withheld ([`QUERY_PARAMETERS_JUDGED_BY_THE_HANDLER`]) and a MODE value spelled in
        // another case folded onto the model's spelling ([`normalized_query`]): a page bound
        // that bounds no page is kept from the codec, whose own report of a value that is no
        // integer is a sentence about Rust types, so the listing answers the refusal S3
        // publishes for it instead, and so is one stated with no value at all, which states no
        // bound; and so is a response override the answer only echoes. `None` leaves the query
        // exactly as it arrived.
        let folded_query = normalized_query(request_query(request.uri()), input_schema);
        // Only a request whose BODY IS AN XML DOCUMENT can carry a member the framework's
        // codec cannot bind as the document spells it, and only a body that actually
        // spells one needs normalizing; everything else — every request whose body is not
        // a document, and every document whose members are already spelled the way the
        // codec binds them — is the framework's own path, byte for byte.
        if carries_xml_document_payload(input_schema) {
            let body = request
                .body()
                .bytes()
                .ok_or_else(|| ProtocolError::BodyRead("body is not available as bytes".into()))?;
            // Each normalization is applied only to a document that calls for it, and each
            // over the result of the one before it so a document needing several is served.
            let mut normalized: Option<Vec<u8>> = None;
            if XML_ATTRIBUTE_MEMBERS
                .iter()
                .any(|member| holds(body, format!("{}=", member.attribute).as_bytes()))
            {
                normalized = attributes_as_elements(body);
            }
            let current: &[u8] = normalized.as_deref().unwrap_or(body);
            if XML_NAMED_UNION_MEMBERS
                .iter()
                .any(|member| holds(current, format!("<{}", member.published).as_bytes()))
            {
                if let Some(document) = published_names_as_members(current) {
                    normalized = Some(document);
                }
            }
            // And a THIRD, for a BOOLEAN the document spells in any of the forms this service
            // reads one in — the numeric forms, the affirmative and negative words, any of
            // them in any case — where the codec reads the two words alone: each is folded
            // onto the word it states ([`document_booleans_folded`]). The byte scan comes
            // first, so only a document that carries a boolean element at all is walked.
            let current: &[u8] = normalized.as_deref().unwrap_or(body);
            if XML_BOOLEAN_DOCUMENT_ELEMENTS
                .iter()
                .any(|element| holds(current, format!("<{element}>").as_bytes()))
            {
                if let Some(document) = document_booleans_folded(current) {
                    normalized = Some(document);
                }
            }
            // And a FOURTH, for a boolean element that states no VALUE but turns a MODE on: its
            // published rule is that adding it with the value `true` turns the mode on, so text
            // stating no true leaves the mode off — the reading the element's own absence has —
            // rather than making the document one that does not validate
            // ([`mode_switch_booleans_folded`]). The byte scan comes first, so only a document
            // that carries such an element at all is walked.
            let current: &[u8] = normalized.as_deref().unwrap_or(body);
            if XML_MODE_SWITCH_DOCUMENT_ELEMENTS
                .iter()
                .any(|element| holds(current, format!("<{element}").as_bytes()))
            {
                if let Some(document) = mode_switch_booleans_folded(current) {
                    normalized = Some(document);
                }
            }
            // And a FIFTH, for the whitespace an OBJECT KEY's or an IDENTIFIER's element begins
            // or ends with: the codec reads an element's text trimmed, and that whitespace is
            // part of the key or the identifier, so it is re-spelled as the character
            // references that state it ([`verbatim_text_folded`]). The byte scan comes first,
            // so only a document that carries such an element at all is walked.
            let current: &[u8] = normalized.as_deref().unwrap_or(body);
            if XML_VERBATIM_TEXT_DOCUMENT_ELEMENTS
                .iter()
                .any(|element| holds(current, format!("<{element}>").as_bytes()))
            {
                if let Some(document) = verbatim_text_folded(current) {
                    normalized = Some(document);
                }
            }
            // And a SIXTH, for the one document whose refusals `PutBucketWebsite` is the
            // one place that can state them: a website document that operation refuses on
            // the DOCUMENT — because the published schema rejects it, or because a member
            // carries a value only the document still holds — is withheld from the codec in
            // full, so the operation answers the refusal S3 publishes, naming the member,
            // rather than the boundary refusing it in a document with no room for the
            // member's name. Judged on the body AS IT ARRIVED, which is the same bytes the
            // handler reads it from ([`request_document`]), so the two cannot disagree
            // about which documents that operation is the one to refuse. See
            // `crate::state::website_document_rejection`.
            if carries_website_document(input_schema)
                && crate::state::website_document_rejection(body).is_some()
            {
                normalized = Some(EMPTY_WEBSITE_CONFIGURATION.to_vec());
            }
            // And a SEVENTH, for the one VALUE a create's configuration carries that the
            // operation rather than the boundary refuses: a location constraint naming no
            // Region the model publishes is withheld from the codec — the whole container is
            // replaced by [`EMPTY_CREATE_BUCKET_CONFIGURATION`] — so `CreateBucket` answers
            // the refusal S3 publishes for it, which names the value in a member of its own,
            // rather than the boundary reporting the document as one that does not validate.
            // See [`rejected_location_constraint`].
            if rejected_location_constraint(input_schema).is_some() {
                normalized = Some(EMPTY_CREATE_BUCKET_CONFIGURATION.to_vec());
            }
            // And the other value of that same document the operation rather than the boundary
            // refuses: a redundancy naming nothing `BucketInfo$DataRedundancy` publishes is
            // withheld from the codec by DROPPING its element alone, the rest of the
            // configuration travelling on, so `CreateBucket` judges the NAME it is asked to mint
            // before it answers the value — a name S3 can hold no bucket under is refused for
            // that name whatever the document says — and then answers the member's own refusal.
            // See [`rejected_data_redundancy`].
            let current: &[u8] = normalized.as_deref().unwrap_or(body);
            if rejected_data_redundancy(input_schema).is_some() {
                if let Some(document) = without_element(current, DATA_REDUNDANCY_MEMBER) {
                    normalized = Some(document);
                }
            }
            // And an EIGHTH, for the two values of a NOTIFICATION document that Amazon S3
            // judges itself. A document naming an event or a filter rule name the published
            // vocabulary does not carry is withheld from the codec whole — replaced by
            // [`EMPTY_NOTIFICATION_CONFIGURATION`] — so
            // `PutBucketNotificationConfiguration` answers the refusal S3 publishes for it,
            // which names the field in a member of its own, rather than the boundary
            // reporting the document as one that does not validate. Judged on the body AS IT
            // ARRIVED, which is the same bytes the handler reads it from
            // ([`request_document`]), so the two cannot disagree about which documents that
            // operation is the one to refuse. Otherwise a rule name spelled in another case
            // is folded onto the published spelling, which S3 accepts
            // ([`filter_rule_names_folded`]).
            if carries_notification_document(input_schema) {
                let current: &[u8] = normalized.as_deref().unwrap_or(body);
                if crate::state::notification_document_rejection(body).is_some() {
                    normalized = Some(EMPTY_NOTIFICATION_CONFIGURATION.to_vec());
                } else if let Some(document) = filter_rule_names_folded(current) {
                    normalized = Some(document);
                }
            }
            // And a NINTH, for the one configuration document whose own refusals
            // `PutBucketAnalyticsConfiguration` is the one place that states them: a document
            // the published schema rejects, or one naming no storage class analysis, is
            // withheld from the codec in full — replaced by
            // [`EMPTY_ANALYTICS_CONFIGURATION`] — so that operation answers the code S3
            // publishes for the fault, which for a configuration naming no analysis at all is
            // a code of its own, rather than the boundary reporting every such document as
            // one that does not validate. Judged on the body AS IT ARRIVED, which is the same
            // bytes the handler reads it from ([`request_document`]), so the two cannot
            // disagree about which documents that operation is the one to refuse. See
            // `crate::state::analytics_document_rejection`.
            if withheld_analytics_document {
                normalized = Some(EMPTY_ANALYTICS_CONFIGURATION.to_vec());
            }
            // And a TENTH, for the Block Public Access document, whose own refusal
            // `PutPublicAccessBlock` is the one place that states it: a document the published
            // schema rejects — an element it does not declare where it arrived, or bytes no XML
            // reader can walk — is withheld from the codec in full, replaced by
            // [`EMPTY_PUBLIC_ACCESS_BLOCK_CONFIGURATION`], so that operation answers S3's own
            // code for a document that does not validate rather than the boundary reporting it
            // as a document nobody sent. Every member of that container is OPTIONAL, so the
            // stand-in parses to a configuration; nothing is read from it, because the operation
            // refuses the request from the bytes it actually carried ([`request_document`])
            // before it reads the configuration at all. Judged on the body AS IT ARRIVED, which
            // is those same bytes, so the two cannot disagree about which documents that
            // operation is the one to refuse. See
            // `crate::state::public_access_block_document_is_malformed`.
            if carries_public_access_block_document(input_schema)
                && crate::state::public_access_block_document_is_malformed(body)
            {
                normalized = Some(EMPTY_PUBLIC_ACCESS_BLOCK_CONFIGURATION.to_vec());
            }
            // And an ELEVENTH, for a TIMESTAMP element spelled in a format the body codec
            // does not read: the codec reads every one of them as an ISO 8601 `date-time`
            // ([`DOCUMENT_TIMESTAMP_FORMAT`]) whatever format the member itself declares, so
            // an SDK that writes the member's own format — the HTTP-date
            // `ObjectIdentifier$LastModifiedTime` declares — sends an instant that codec
            // cannot read, and the whole request would be refused for a value it in fact
            // carried. Each is re-spelled into the format the codec reads, which names the
            // same instant ([`document_timestamps_folded`]); text that states no instant at
            // all is refused above ([`document_timestamp_violation`]). Last of the rules, so
            // a document withheld from the codec whole stays withheld. The byte scan comes
            // first, so only a document that carries such an element at all is walked.
            let current: &[u8] = normalized.as_deref().unwrap_or(body);
            if timestamp_document_elements()
                .iter()
                .any(|element| holds(current, format!("<{element}").as_bytes()))
            {
                if let Some(document) = document_timestamps_folded(current) {
                    normalized = Some(document);
                }
            }
            // And a TWELFTH, for a RETENTION PERIOD the one document that states one opened and
            // closed around nothing: such an element states a period of none, which that
            // operation refuses for what it is — no positive period, named with the element and
            // the text as submitted — rather than as a document the codec could read nothing
            // from ([`unstated_retention_periods_as_zero`]). Scoped to that document
            // ([`carries_object_lock_document`]), and the byte scan comes first, so only a
            // document that carries such an element at all is walked.
            let current: &[u8] = normalized.as_deref().unwrap_or(body);
            if carries_object_lock_document(input_schema)
                && XML_RETENTION_PERIOD_DOCUMENT_ELEMENTS
                    .iter()
                    .any(|element| holds(current, format!("<{element}").as_bytes()))
            {
                if let Some(document) = unstated_retention_periods_as_zero(current) {
                    normalized = Some(document);
                }
            }
            // And a THIRTEENTH, for an element whose published schema BOUNDS the figure it
            // states at neither end: the lexical space such an element carries a figure in is
            // unbounded, where the member it binds is a 32-bit integer, so a figure past that
            // width is one the codec cannot build and the whole document would be refused for
            // a schema it satisfies. S3 serves such a document, so the figure is folded onto
            // the value the member holds ([`unbounded_integers_at_the_member_width`]). Scoped
            // by the elements of that catalog, as the timestamp fold above is scoped by its
            // own, and the byte scan comes first, so only a document that carries such an
            // element at all is walked.
            let current: &[u8] = normalized.as_deref().unwrap_or(body);
            if XML_UNBOUNDED_INTEGER_DOCUMENT_ELEMENTS
                .iter()
                .any(|element| holds(current, format!("<{element}").as_bytes()))
            {
                if let Some(document) = unbounded_integers_at_the_member_width(current) {
                    normalized = Some(document);
                }
            }
            // And a FOURTEENTH, for the tag-set CONTAINER a `Tagging` document may leave out:
            // the tag set is the one required member of this service's write documents that
            // restXml spells with a container of its OWN (`Tagging$TagSet` is a list the model
            // marks neither `@xmlFlattened` nor renamed), and a document naming no such
            // container states a tag set with no entries — the very thing a container spelled
            // empty states, which the codec cannot tell from it. S3 serves such a write
            // (recorded behaviour) rather than refusing it for a member nobody left out, so the
            // empty container is written in and the codec binds the list the document states;
            // what a tag set with no entries DOES to the resource is judged by the operation,
            // which takes every tag away. Scoped to that document
            // ([`carries_tagging_document`]), and the byte scan comes first, so only a document
            // that really names no container is rewritten.
            let current: &[u8] = normalized.as_deref().unwrap_or(body);
            if carries_tagging_document(input_schema) && !holds(current, TAG_SET_CONTAINER_OPENING) {
                if let Some(document) = with_stated_empty_tag_set(current) {
                    normalized = Some(document);
                }
            }
            if let Some(document) = normalized {
                let uri = request.uri();
                let binding = HttpBindingDeserializer::new(
                    input_schema.http().map(|http| http.uri()),
                    bound_path.as_deref().unwrap_or(request_path(uri)),
                    folded_query.as_deref().unwrap_or_else(|| request_query(uri)),
                    folded_headers.unwrap_or_else(|| request_headers(request)),
                    OwnedXmlBody {
                        document: document.clone(),
                    },
                )
                .with_payload_bytes(document);
                return Ok(Box::new(binding));
            }
        }
        if bound_path.is_some() || folded_headers.is_some() || folded_query.is_some() {
            // The framework's own deserializer reads the path, the query and the headers off
            // the request, which for a virtual-hosted-style request carries no bucket in its
            // path, for a key that ends in a separator loses it, for a request spelling a mode
            // in another case carries a value the model's enum does not list, and for a page
            // bound the operation judges carries a value the codec cannot read — so this one
            // is built over the normalized path, query and headers instead. Everything else
            // is the framework's: the same binding deserializer, over the same body.
            let path = match bound_path {
                Some(path) => path,
                None => request_path(request.uri()).to_string(),
            };
            let body = request
                .body()
                .bytes()
                .ok_or_else(|| ProtocolError::BodyRead("body is not available as bytes".into()))?;
            // The body has to be IN MEMORY to be read here, which is the same condition the
            // framework's own restXml deserializer puts on EVERY request it reads, so this
            // branch asks no more of a request than the path it stands in for: a body not
            // available as bytes is refused there too, whatever made this branch the one taken.
            let uri = request.uri();
            let binding = HttpBindingDeserializer::new(
                input_schema.http().map(|http| http.uri()),
                &path,
                folded_query.as_deref().unwrap_or_else(|| request_query(uri)),
                folded_headers.unwrap_or_else(|| request_headers(request)),
                OwnedXmlBody {
                    document: body.to_vec(),
                },
            );
            // An `@httpPayload` member IS the body, so the raw bytes are wired for it (the
            // binding deserializer picks them for a scalar payload and the codec above for
            // a structured one). An input with no payload member never reads them.
            let binding = match input_schema
                .members()
                .iter()
                .any(|member| member.http_payload().is_some())
            {
                true => binding.with_payload_bytes(body.to_vec()),
                false => binding,
            };
            return Ok(Box::new(binding));
        }
        self.inner.deserialize_input(request, input_schema)
    }

    fn serialize_output(
        &self,
        output: &dyn SerializableStruct,
        output_schema: &Schema,
        operation_name: &str,
        success_status: u16,
    ) -> Result<Self::Response, ProtocolError> {
        // Taken FIRST, before anything that can fail: see [`answering_request`].
        let correlation = answering_request();
        // The same, for the note that decides which of the two statuses one operation's
        // success is answered with (see [`with_accepted_status`]).
        let accepted = restore_initiated();
        // And for the delete-marker note, which a SUCCESS never carries: taking it here is
        // what keeps a note an earlier refusal left from naming this response.
        let _ = addressed_delete_marker();
        // The same for the two notes only a refusal carries.
        let _ = not_modified_representation();
        let _ = allowed_methods();
        // And the encryption context this answer reports about the object it is about, which
        // a SUCCESS is what carries (see [`REPORTED_ENCRYPTION_CONTEXT`]).
        let encryption_context = reported_encryption_context();
        // The same for the instant the retention header reports (see
        // [`REPORTED_RETAIN_UNTIL_DATE`]).
        let retain_until = reported_retain_until_date();
        // And for the encoding method a listing echoes in a document member it binds none for
        // (see [`ECHOED_ENCODING_TYPE`]).
        let encoding_type = echoed_encoding_type();
        if UNWRAPPED_XML_OUTPUT_OPERATIONS.contains(&operation_name) {
            if let Some(body) =
                unwrapped_document(output, output_schema).map_err(ProtocolError::Serde)?
            {
                let status = StatusCode::try_from(success_status).map_err(|_| {
                    ProtocolError::Malformed(format!(
                        "{operation_name} declares the unusable success status {success_status}"
                    ))
                })?;
                let mut response = Response::new(status, SdkBody::from(body));
                response
                    .headers_mut()
                    .insert("content-type", "application/xml");
                return Ok(with_request_correlation(response, correlation));
            }
        }
        let response =
            self.inner
                .serialize_output(output, output_schema, operation_name, success_status)?;
        // A response whose body is a JSON document says so, whatever media type the generic
        // serializer derived for its payload member.
        let response = match JSON_PAYLOAD_OUTPUT_OPERATIONS.contains(&operation_name) {
            true => with_json_payload_content_type(response),
            false => response,
        };
        // A member the model marks `@xmlAttribute` has been written as an element; it
        // belongs on its parent's start tag, where the API publishes it and where a
        // namespace-aware parser can read it. Every instant the document reports is
        // rendered in the fixed-width form S3 writes one in
        // ([`with_second_resolution_timestamps`]). And a response that reports a
        // `Content-Range` carries PART of the object, which HTTP answers with 206, while a
        // retrieval one operation INITIATED is the 202 its documentation states. A
        // timestamp header the model binds in the `date-time` format is re-rendered in it.
        // An output that binds nothing to the body answers with no body at all, and describes
        // no media type unless the operation is a HEAD, whose answer carries the header
        // fields of the matching GET.
        let served = without_unbound_body(
            with_date_time_timestamp_headers(
                with_accepted_status(
                    with_partial_content_status(with_second_resolution_timestamps(
                        with_served_root_element(with_attribute_members(response), operation_name),
                        output_schema,
                    )),
                    operation_name,
                    accepted,
                ),
                retain_until,
            ),
            output_schema,
            answering_head_request(),
        );
        Ok(with_request_correlation(
            with_encryption_context_header(
                with_echoed_encoding_type(served, encoding_type),
                encryption_context,
            ),
            correlation,
        ))
    }

    fn serialize_error(
        &self,
        error: &dyn SerializableStruct,
        error_schema: &Schema,
        error_code: &str,
        http_status: u16,
    ) -> Result<Self::Response, ProtocolError> {
        // TAKEN before anything that can fail, the way the correlation pair is: the two
        // headers an answer about a key whose current version is a delete marker carries
        // (see [`DELETE_MARKER_HEADER`]).
        let marker = addressed_delete_marker();
        // The same for the two notes a refusal of its own carries.
        let representation = not_modified_representation();
        let allowed = allowed_methods();
        // And for the two only a served answer carries: a refusal reports nothing about an
        // object's encryption and nothing about its retention, so those notes are taken and
        // dropped here rather than left to describe a later response (see
        // [`REPORTED_ENCRYPTION_CONTEXT`]).
        let _ = reported_encryption_context();
        let _ = reported_retain_until_date();
        // And the encoding method a listing echoes: a refusal carries no listing document at
        // all (see [`ECHOED_ENCODING_TYPE`]).
        let _ = echoed_encoding_type();
        // A read whose caller already holds the current representation is answered with the
        // bare status, the validators of that representation and the version it is held as,
        // and NO document: see [`NOT_MODIFIED_STATUS`].
        if http_status == NOT_MODIFIED_STATUS {
            let status = StatusCode::try_from(http_status).map_err(|_| {
                ProtocolError::Malformed(format!("the unusable refusal status {http_status}"))
            })?;
            let mut response = Response::new(status, SdkBody::empty());
            if let Some(representation) = representation {
                let _ = response
                    .headers_mut()
                    .try_insert(ETAG_HEADER, representation.etag);
                let _ = response
                    .headers_mut()
                    .try_insert(LAST_MODIFIED_HEADER, representation.last_modified);
                // The version the read evaluated, named the way every other answer about a
                // version names it, so a caller revalidating a cached copy learns WHICH
                // version is unchanged and can pin a later read to it.
                if let Some(version_id) = representation.version_id {
                    let _ = response
                        .headers_mut()
                        .try_insert(VERSION_ID_RESPONSE_HEADER, version_id);
                }
                // And what this answer says ABOUT that version, which is what a cache
                // refreshing its stored copy updates from (see [`NOT_MODIFIED_STATUS`]).
                // Each value is one a response header field can carry
                // ([`crate::state::reported_metadata_value`] states the rest as an encoded
                // word), and each name is a modelled header or that header's own prefix
                // followed by a stored pair's name, so a value a header map refuses is
                // dropped — as it is for the ids above — rather than turning an answer S3
                // gives into a transport failure.
                for (name, value) in representation.metadata {
                    let _ = response.headers_mut().try_insert(name, value);
                }
            }
            return Ok(with_request_correlation(
                response,
                crate::state::request_ids::RequestCorrelation::mint(),
            ));
        }
        // One refusal of this service carries NO error document: a request S3 rejects before
        // its API layer answers the bare status and an empty body, which is what an SDK
        // reports the status itself as the code it saw. The handler names it by
        // [`crate::service::object_write::ERRORLESS_REFUSAL_CODE`], and writing an `<Error>`
        // for it would hand a client a code AWS never sent.
        if error_code == crate::service::object_write::ERRORLESS_REFUSAL_CODE {
            let status = StatusCode::try_from(http_status).map_err(|_| {
                ProtocolError::Malformed(format!("the unusable refusal status {http_status}"))
            })?;
            let mut response = Response::new(status, SdkBody::empty());
            // A metadata read answers "the header fields of the matching GET" — "the response
            // is identical to the GET response except that there is no response body"
            // (`HeadObject`'s own documentation) — so its refusal still DESCRIBES the error
            // document the GET of the same request would have carried, in the media type every
            // refusal of this service goes out in, while carrying none of it
            // ([`METADATA_REQUEST_REFUSAL_STATUS`]).
            if answering_head_request() {
                response
                    .headers_mut()
                    .insert(CONTENT_TYPE_HEADER, ERROR_DOCUMENT_MEDIA_TYPE);
            }
            return Ok(crate::service::server_header::naming_amazon_s3(
                with_delete_marker_headers(response, marker),
            ));
        }
        // The pair an error response names its request by. This model sets
        // `noErrorWrapping` ([`NO_ERROR_WRAPPING`]), so the inner serializer writes one
        // pair of its own into both the `<RequestId>` / `<HostId>` elements of the body and
        // the matching response headers — in a shape of its own choosing, which is not the
        // shape S3's ids have. A refusal publishes no event notification and so records no
        // pair, so the pair is minted here and written over the one the envelope carries,
        // keeping the body and the headers in agreement.
        Ok(with_allow_header(
            with_delete_marker_headers(
                with_envelope_request_correlation(self.inner.serialize_error(
                    error,
                    error_schema,
                    error_code,
                    http_status,
                )?),
                marker,
            ),
            allowed,
        ))
    }

    fn serialize_event_stream_message(
        &self,
        event_type: &str,
        is_exception: bool,
        event: &dyn SerializableStruct,
        event_schema: &Schema,
    ) -> Result<Self::Response, ProtocolError> {
        self.inner
            .serialize_event_stream_message(event_type, is_exception, event, event_schema)
    }
}
