// SPDX-License-Identifier: CC0-1.0

//! The resource-based policy one stream carries, as the DynamoDB control plane published
//! it.
//!
//! A stream is not a resource this service creates: it comes into existence when
//! DynamoDB's `CreateTable`/`UpdateTable` is given a `StreamSpecification`, and the
//! document a caller attaches to it arrives the same way — through DynamoDB's
//! `PutResourcePolicy`, whose resource "can be a table or stream". The actions such a
//! document may name are this service's own and no other
//! (`dynamodb:DescribeStream`, `dynamodb:GetShardIterator`, `dynamodb:GetRecords`,
//! `dynamodb:ListStreams`), and the requests it decides are the ones this service serves,
//! so the document is published into the stream's own record here through
//! [`super::ComAmazonawsDynamodbstreamsDynamodbstreams20120810State::publish_stream_resource_policy`]
//! — the same seam the stream itself, its disable and its records arrive through — and is
//! read by the authorization gate in front of every read ([`super::authorization`]).
//!
//! What is published is the revision the writes have left on the stream, applied to this
//! service's reads from the instant of the attach: "the policy application is eventually
//! consistent" (the `PutResourcePolicy` doc) bounds how LATE a revision may take effect
//! and not how early, so a read made after the attach is decided by the document the
//! attach left. The document is read ONCE, when it is published, so deciding a request
//! walks its statements instead of parsing it again.

use ::service_common::iam_authorization as iam;

/// One revision of a stream's resource-based policy: the document as it was attached, and
/// the form the shared evaluator reads it in.
#[derive(Debug, Clone)]
pub struct StreamResourcePolicy {
    /// The document as it was published, byte for byte.
    document: String,
    /// That same document as the tree's one evaluation of policy documents reads it, so
    /// deciding a request costs a walk of its statements rather than a parse.
    prepared: iam::PreparedDocument,
}

impl StreamResourcePolicy {
    /// Read `document` once, as the policy the stream now carries.
    #[must_use]
    pub fn read(document: &str) -> Self {
        Self {
            document: document.to_string(),
            prepared: iam::PreparedDocument::read(document),
        }
    }

    /// The document as it was published — what the control plane attached to the stream.
    #[must_use]
    pub fn document(&self) -> &str {
        &self.document
    }

    /// What this document says about `request`: an explicit `Deny` about it, a grant, or
    /// nothing at all.
    ///
    /// Decided by [`::service_common::iam_authorization`], the tree's one evaluation of a
    /// policy document against an access request, so a statement of a stream's policy is
    /// read here exactly as a statement of any other resource-based policy is — its
    /// `Principal` element included, which is what makes an `Allow` that names the caller
    /// a permission of its own.
    #[must_use]
    pub fn decision(&self, request: &iam::Request<'_>) -> iam::Decision {
        iam::resource_outcome_prepared(&self.prepared, request).decision
    }
}

impl super::ComAmazonawsDynamodbstreamsDynamodbstreams20120810State {
    /// Publish the resource-based policy now attached to the stream `stream_arn`, or
    /// `None` for a stream whose policy has been removed — the publishing seam DynamoDB's
    /// `PutResourcePolicy`/`DeleteResourcePolicy` call when the resource they address is a
    /// table's stream.
    ///
    /// `false` when no stream is registered under that ARN, which is the same answer the
    /// disable seam gives: there is nothing to attach a document to.
    pub fn publish_stream_resource_policy(
        &mut self,
        stream_arn: &str,
        document: Option<&str>,
    ) -> bool {
        let Some(stream) = self.streams.get_mut(stream_arn) else {
            return false;
        };
        stream.resource_policy = document.map(StreamResourcePolicy::read);
        true
    }
}
