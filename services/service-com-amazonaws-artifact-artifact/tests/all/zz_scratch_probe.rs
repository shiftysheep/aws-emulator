// SPDX-License-Identifier: CC0-1.0

//! EMPTY — this file carries no test, so nothing here runs.
//!
//! It held a throwaway probe used while tracing when a compliance inquiry's queries become
//! readable: it drove the recorded sequence (`CreateComplianceInquiry` with a single text
//! query, then `ListComplianceInquiryQueries` with no wait at all) and reported the answer
//! verbatim, which is how the reported record was placed against the recorded one. What it
//! showed is now asserted properly in `all/inquiry_query_answered_at_submission.rs`. Its
//! content is gone rather than the file because this fixer's tool set can write a file but
//! not remove one; the next change to touch this directory should delete it.
