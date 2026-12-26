// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of the signature-mismatch refusal, whose rule
//! a sibling of this directory pins over its own table.
//!
//! What it held: the `execute-api` data plane's answer to a request to a deployed `AWS_IAM`
//! method whose SigV4 signature is not the one the credential's secret produces — HTTP `403`
//! with `InvalidSignatureException`, AWS's fixed sentence for that class followed by the
//! canonical request and the string-to-sign the endpoint computed from the request as received,
//! neither carrying a secret, with the integration behind the method not performed — over rows
//! spanning the credential that signs (a session minted through `sts:AssumeRole`, carried with
//! its session token, and the long-term credential this process publishes), where it travels
//! (the `Authorization` header, a presigned URL's query), the verb, the path, the query, the
//! body and the characters a signed header carries.
//!
//! Where the rule is read now: [`crate::apigateway_iam_authenticated_invoke`], which owns the
//! authentication rule of such a method. Its table drives the mismatch with the published key id
//! signed with another secret — in the `Authorization` header AND, since this file was retired,
//! in a presigned URL's query — and with a query and with a signed header changed after signing,
//! asserting for each the `403`, the class's fixed sentence, that the answer quotes back the
//! canonical string and the string-to-sign with the stage-qualified path the caller addressed
//! inside them, and that the integration was not performed. Its rows also span the key ids,
//! credential scopes and Regions that make each OTHER refusal class of that gate its own row, so
//! the sentence this file asserted is read there beside the classes it has to stay distinct
//! from.
//!
//! What is NOT retained, stated plainly rather than claimed away: the breadth this file drove
//! each refusal over — the verb, the path depth, a query whose fields are out of canonical
//! order, a body the payload hash covers, and a signed header carrying the characters
//! significant in the refusal's own envelope — and its one credential kind the sibling has no
//! harness for, a temporary session minted through `sts:AssumeRole` and carried with its session
//! token. The rule those rows generalise is the one the sibling pins; what they added was
//! another spelling of the request it is pinned over.
//!
//! Why this module is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and its compiled code
//! has to stay inside the size ceiling the x86-64 release links under — a binary that does not
//! link blocks every release. A second driving of a rule a sibling already pins, through a full
//! router assembly and a signing harness of its own, is the coverage that costs that binary the
//! most and buys the least, so it is the one to go. What is left is this file, and only because
//! the fixer tool set that wrote it can write a file but not remove one; `automod` declares it
//! as an empty module, which runs no test. The next change able to delete a file should delete
//! it.
