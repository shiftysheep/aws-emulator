// SPDX-License-Identifier: CC0-1.0

//! WHICH reports the service-owned catalog publishes — the membership rule the enumeration
//! and every single-report read are held to.
//!
//! RULE: AWS Artifact has no `CreateReport`, so no caller brings a report into being and
//! nothing in a request decides what the catalog holds: every entry is a document the
//! service itself publishes, under the `ReportId` it assigned that document
//! (`smithy_query(query="operation",operation="ListReports")` fixes the shape of an entry
//! and never the catalog's content). An emulator may therefore seed an entry only for a
//! report the publisher's own record NAMES — a recording of the live listing keying it
//! `arn:aws:artifact:<region>::report/<id>:<version>` is that statement, and it is what
//! admits the row, whether or not the same recording also discloses the title, description
//! and periods published for the id — and may not mint one of its
//! own: an id that merely satisfies `ReportId`'s `^report-[a-zA-Z0-9]{16}$` names no
//! published report, so an entry keyed by it is a report the service does not serve, and a
//! client that lists the catalog and then names that id is handed a document AWS never
//! published.
//!
//! The rule has two halves, and this suite asserts both over a SET of inputs:
//!
//! 1. Every entry the enumeration reports is one of the published reports — asserted over
//!    the whole paged walk at several page sizes, so an entry reached on a later page is
//!    held to it as much as one on the first.
//! 2. An id the catalog does not publish is served by NO report operation — asserted over
//!    rows that differ along the FORM of the unpublished id: the ids this emulator itself
//!    once minted for reports whose published identity it did not have, an id of one
//!    repeated digit, an id of one repeated letter, a published id with one character
//!    changed, and a published id with its case flipped.

use crate::harness::{
    emulator, get_report, get_report_metadata, get_term_for_report, list_report_versions,
    list_reports, page_size_case, walk_reports, Answer, CATALOG,
};

/// The report ids the catalog publishes.
///
/// Source: the ids a recording of a live `ListReports` keys an entry by, which is what makes
/// them published identities — `report-073F0fUCdVVNKJrF`, `report-5eevElBv6MyRmQsD`,
/// `report-6tWXUYrEgWzLlxAR` and `report-CKWRe4CwVxUEA8yg`, and `report-0QjvdIs6Bsw4uPxb`,
/// `report-0c1IXmudeXuTlHJJ`, `report-7e9Lry5mRqaZefUf`,
/// `report-7g5j2DTVeNXWx7St`, `report-AHwka8cgwSd8kbj5`, `report-DqUA3nN9SgiaZDRm`,
/// `report-EoPCqoQjoEEMygkU` and
/// `report-G1t3WuRDBH148xiD` of the
/// accessibility-conformance class, plus `report-6V7DLoWXc5DU5VeM`, which the catalog
/// publishes under an accepted term, and `report-ACMviMe3x6fbaA9b`,
/// `report-Cd8YrsCXl2dESBcz` and `report-Ci1od57vfDdFobb2`, three more ids of the same
/// recorded listing (it keys every entry by `arn:aws:artifact:<region>::report/<id>:<version>`
/// and those keys are quoted in
/// `issues/things-that-now-work/20261130T193055Z-artifact-listreports-serves-a-subset-of-the-report.md`),
/// whose entries report the acceptance published for them rather than one their class file
/// chose — `PASSTHROUGH` for those three, as `harness::CATALOG` carries it —
/// `report-CBwlYI1PGW4jKnah` and `report-AgbrChD2I7XfDGTs`, two further keys of that listing
/// whose recorded entries disclose their titles and series, and the keys the same listing
/// names while disclosing no published member of them at all (the rows of
/// `src/state/keyed_reports.rs`, from `report-2qxiJVQcB8Y6i4h4` to
/// `report-yAXlZy0I5WGmD1TV`), each of which is a published report just as much as a fully
/// disclosed one. Spelled out here,
/// independently of `harness::CATALOG` (which carries each one's published members), so a
/// catalog that grows an entry under an id nothing published fails this suite.
const PUBLISHED_IDS: &[&str] = &[
    "report-073F0fUCdVVNKJrF",
    "report-0QjvdIs6Bsw4uPxb",
    "report-0c1IXmudeXuTlHJJ",
    "report-0nXRsThNM4eHtuyn",
    "report-0rFcyFMKMKeV4r7E",
    "report-0tuV14iFC4pwSHN8",
    "report-1KaYpOBS1YqdkgLq",
    "report-1eeKakKqkqNogdxu",
    "report-1gzd64WKTKBTmkWL",
    "report-24ZPZtKtq4lXM7xK",
    "report-2CT7khLdHVukyFrr",
    "report-2eb6Lw3okRxAr46L",
    "report-2qxiJVQcB8Y6i4h4",
    "report-2yywphQJLJKFJbqK",
    "report-3CyU4KfcUSoTTugQ",
    "report-3GPLgTvoK6hNNlCM",
    "report-3LgCBR1UcBMJrgZQ",
    "report-3WVRBLePOhJq9Ps2",
    "report-3aNG2JkvUOoRMJke",
    "report-3eT3e9E7lskzdfzg",
    "report-3uXXAP052cP70xWZ",
    "report-3vlDroh1ZfDCy54Z",
    "report-44fCKoiTqg5ukTmG",
    "report-4EOEHbrWabh3GXCc",
    "report-4PqLatIiw2rzPQ4r",
    "report-4Ti2BohPRQ2orMGi",
    "report-4ZWXj1ySRufvzpvZ",
    "report-4bczfzeG1YlRAWWh",
    "report-4lTPw8JiQNeAMNr6",
    "report-4q124TUw3Unqqumi",
    "report-4y9GefzXYQ9Akd9A",
    "report-4yhjoely7xZEVoSJ",
    "report-5WYmKFxO0e7UFeZf",
    "report-5eevElBv6MyRmQsD",
    "report-6TPJASCatHU5f4Ee",
    "report-6V7DLoWXc5DU5VeM",
    "report-6VGZEmNyEh5RtVkI",
    "report-6an5Mwl7c0aIcuMW",
    "report-6kppaB7Xqr53biLL",
    "report-6lQxFXmgheGrxTyS",
    "report-6tWXUYrEgWzLlxAR",
    "report-6xdplykjRJbHIgym",
    "report-7CKH3Ut6fUqGOa5b",
    "report-7FWSUONRBMsiJt4d",
    "report-7Hqlu31FYzy6WpME",
    "report-7e9Lry5mRqaZefUf",
    "report-7g5j2DTVeNXWx7St",
    "report-7uLZ2776Z6xQ7MH5",
    "report-83oLlIW0DJFUJI5W",
    "report-89hNnK79CoCrDfPj",
    "report-8LtTmJefCJN9jTPx",
    "report-8UIPaR1wmWheUaKS",
    "report-8edLvaBFbvnQCR1L",
    "report-8j2BiWbiRgJ8ko8V",
    "report-8tMAlk91hsGoE95s",
    "report-9QgRYt2G9bMBZoCM",
    "report-9RNhIQWolrSBhJxz",
    "report-9ohI1VfLJP8UQQAt",
    "report-9rOuhxSq0oC1FJho",
    "report-A3jx4mv7vqyL3ocP",
    "report-ACMviMe3x6fbaA9b",
    "report-AHwka8cgwSd8kbj5",
    "report-AJT6BTPRtqzJZcI8",
    "report-AgbrChD2I7XfDGTs",
    "report-B4mFXVKnwRbIzvqy",
    "report-BVAV6AAjv9T7d4ab",
    "report-BX6Qx9htxRicefQJ",
    "report-BunjwWEmIz0uBKZG",
    "report-CBwlYI1PGW4jKnah",
    "report-CEVi8nHE9HNRoa7i",
    "report-CKWRe4CwVxUEA8yg",
    "report-CZRF1twa94yeXLbu",
    "report-Cd8YrsCXl2dESBcz",
    "report-Ci1od57vfDdFobb2",
    "report-ClfCtG1RHbGJOXYi",
    "report-CpMpZKkg0hZvBho8",
    "report-Cz5P9ecUeFN9nshB",
    "report-DD1SyYGWGoJxCIQv",
    "report-DG7RK1e6cHgUh0Ss",
    "report-DHoJ12xBoTEJ8UAv",
    "report-Dp6XRFDdEkdWzThH",
    "report-DqSUP2IRJj2cKe6w",
    "report-DqUA3nN9SgiaZDRm",
    "report-DqaUidbAUEASpTan",
    "report-EBdwoTy2hKP5yBsL",
    "report-EDeEjVGX4MLA2dAZ",
    "report-EF7AoY17ksDEe5Ig",
    "report-EYlrJkQrqRbZFHs9",
    "report-EbeSHrwSFD35VSPj",
    "report-EbkRyg8ZrFKqELAE",
    "report-Ee4EtE8iql0L2lvY",
    "report-Ej5ZeunrMGbkLr44",
    "report-Ek8gUzpBx0XsvGXi",
    "report-EoPCqoQjoEEMygkU",
    "report-EqmQhOuWvrxgehaj",
    "report-F4SvcHaoI6BDjNk7",
    "report-F8MUiGlrespwdMAP",
    "report-FafQSyPAGQGN01IS",
    "report-G1t3WuRDBH148xiD",
    "report-GPgCvOpdYAXj0Dhs",
    "report-GUjPwj5aoYBp5bmz",
    "report-H54AWYvvCyD2eg3u",
    "report-H7LJssDJFhd4CyDX",
    "report-HDnyY89Xu5CWmbG1",
    "report-HGvDhm69Sixsb6i5",
    "report-HIIDfXs8KNQp29dd",
    "report-HQCgRQx66KQ5cWZP",
    "report-HWd27Vwo1kAuzBe9",
    "report-HZw1r3Ecaki6VSJ3",
    "report-HbTPKmdoXsXJHDub",
    "report-IIj9QiLe6GaK4wVM",
    "report-J5ppzAs19et6dOR0",
    "report-JIE5Y57zGd662kkX",
    "report-JTBYALnB4EUTTl3l",
    "report-JUiEHe1YLyokvmOT",
    "report-K2mlT6jJvst0H25i",
    "report-KI3Zsvr52MEXAVlz",
    "report-KTqi76HDRY1fHhy6",
    "report-KWVJzcrPHzKJhwab",
    "report-Kf03HDbkLHLXcfA4",
    "report-Ki98xlDeQ6UO5xPL",
    "report-KtuQZIUoTnZq8MOi",
    "report-LDd0By2OZSsD1Nqj",
    "report-LIE0oFai46aosWjf",
    "report-LJQxjAd6H3rJu35l",
    "report-LbEfCUQNhNArdDB6",
    "report-LefDR4dJ4lJEmzjG",
    "report-Lp48Ohx8OLFSTTWT",
    "report-Lq21PTxTKoffz9dx",
    "report-LqJU7iEXG3nJwhUz",
    "report-MBGyvhVdl463zGof",
    "report-MRIuy1WmVmqjrux8",
    "report-MXvCagfD6qCK5pNM",
    "report-MdhLgcBQiscT8hml",
    "report-MeHokp29POlUzMnK",
    "report-MthAhY4cKE5QA8HX",
    "report-N48y6n8tIBuRI8Ej",
    "report-NIOYxJahsTrC5WMf",
    "report-NL2fTxSlrjqznJHU",
    "report-NLA8MHchjPXwUepK",
    "report-NLRDCoa1e9TWSmU0",
    "report-NOTJxZ7TZTfPgmPR",
    "report-NY8wUqBmuSKmLgcn",
    "report-NYqi5FLTSQAAMj0V",
    "report-Nh3K6O7k01l695OG",
    "report-O7LQJpryTmkr6u0c",
    "report-OFftmmcKOnaBCVxb",
    "report-Ob7TiHQQaUgYUB0H",
    "report-OszIdbbOGw9P6tRD",
    "report-P4znPOcS3jytpZrX",
    "report-P70QCzswAHRD2Jj8",
    "report-PNCmhRXJDTe5l0na",
    "report-PQ50Z4y13n1sj4s9",
    "report-PTdYK3WweXDcW7W5",
    "report-PaRtRcGNsYau1Rrt",
    "report-PayOnUkvk9Y2XAZi",
    "report-PbK908vvJuKyJKk2",
    "report-PwXC5myJ6mNqc6v0",
    "report-QCDzgwqwIbbNNKdK",
    "report-QTrovNMeJT8Zlg0b",
    "report-QjrDZyWBNdeRQc4f",
    "report-Qkuzy9w83mWdvBdQ",
    "report-QsSAxv9WCa68SIyV",
    "report-RY5JIU5pTHNnvOje",
    "report-Rc5aqCV2uF6KMfiX",
    "report-RjDQnj7Q7S3NFknv",
    "report-RnPJYy3ZfXeCO9tx",
    "report-Rv5133Q0g5Ze0eVs",
    "report-RyIfVM32zPhZMGzp",
    "report-S4E5EGfz4cX6aH7D",
    "report-S7DWZKRNsZRr2XhM",
    "report-SCV12VPg8gC1fEjW",
    "report-SKRnQ7WHSwhC3efI",
    "report-SWA5kcRC9fnNZcSg",
    "report-T4ECGzOigCheipJH",
    "report-TBRRKNR4C1BYqnmT",
    "report-TSkTnyWEGCcAHsjv",
    "report-TcvSGRnPZceYZUwY",
    "report-ThIlbrCitE0sFjof",
    "report-TlGE8aucf2QFHn8k",
    "report-TtBg0vUvRlVfQh7H",
    "report-TydM32Slo2Jj0FsW",
    "report-U1PowM2ecV8Zfzqr",
    "report-U8hPICAumbq7a9u4",
    "report-UKMojZFx3nADqRcA",
    "report-UWYeZiCCOjSozoHp",
    "report-Uwv3bgJchwOtKyff",
    "report-V4EkrY5Sxp39dwOR",
    "report-VSxyOnartQVOqW85",
    "report-Vfr8Y45ouKtQdt1V",
    "report-VlH1oWduNuG7ncL5",
    "report-VzFxwQ4ogqmEqb3W",
    "report-W3Ooqt5BJESdzbDL",
    "report-W5B93hxouET9lzMw",
    "report-WJRmOxo8GPEGkiZJ",
    "report-WS9XVhH5hrmfOtJS",
    "report-WoflnbjUdczWV2lA",
    "report-WpMe61lYrdTd0doV",
    "report-WtNGJncJd5dJfots",
    "report-XTDmcJKsXVA71RG8",
    "report-XTE5UzgaEMA0LjI3",
    "report-XZHr3C8afZMRNzdZ",
    "report-XmUk0xwijRcp70wr",
    "report-YEEV1IRVnOBI1AMM",
    "report-YMcWWdJZGqYM33LG",
    "report-YdblcvOwIeTB27cu",
    "report-YfGXyiyqNPLxI5OA",
    "report-YiPben2dA7qVux4U",
    "report-YqH0I3h2duVCCe5N",
    "report-YxuubDeDGHzEupWw",
    "report-Z7bOphnVM1r4jQTl",
    "report-Z7s3iVXIVIOI1JEe",
    "report-ZUNeHKqF0G8fRjwL",
    "report-ZZ9Qlzf0gWAWHWzD",
    "report-ZbRrnc3OiKd3FVHO",
    "report-a0ZbPJTGOMtrezay",
    "report-a6tS156TXTsXrGrO",
    "report-aDU2C0cHl35Is7Db",
    "report-aMXBoQYPOwR8MSII",
    "report-aiCTCNzFJWsF42OF",
    "report-bA0mmMy7nszywnJT",
    "report-bELGA86nBZdR8443",
    "report-bNpznyxweZ6YwBxz",
    "report-bOqOjh9leLi5O4r9",
    "report-bRypYjLJGeJaYATH",
    "report-bq8kQk7PjUuQ9G3G",
    "report-bvgfoMFqmW48CORY",
    "report-bvilcWbCieSZtPYD",
    "report-c47eIZCNC0FV1mUn",
    "report-cHvmaq85alGukOmY",
    "report-cJBUbCHDn2xqsdFX",
    "report-cLy1LmDP9oRbihcU",
    "report-cXAInZUUNiaQrHi3",
    "report-cffbCyy2FKTkaVF5",
    "report-ch0pyOPuewNjmPUT",
    "report-chLp9VMjfQ72a76K",
    "report-ciB6EKvuFl1nyjJ1",
    "report-ciUunXV5IQ3z0nzu",
    "report-cnqPDbH0i4NqaVQX",
    "report-cp74W78yBO03AJAw",
    "report-d62sCvqV7p7hBZMh",
    "report-dM2DyqRxFw8lMM3f",
    "report-dOnbHSbqi1Wpco4F",
    "report-dST6fl4NKBPmkCrx",
    "report-dUtenFtM6pDO6Nkm",
    "report-dgOaKJIrRelnvZi6",
    "report-dnvDmaVUXFt5N4ZJ",
    "report-dtu65Skvph7SOGMV",
    "report-dv7twXv4bDeclrTV",
    "report-dy6YBt6IcR3Dp8bS",
    "report-e0iuVnJbqV4xoUo5",
    "report-e6IIVwXArAieqo1R",
    "report-eIy4YWoJYS44gAf3",
    "report-eLdiFo07BpfbFcoF",
    "report-eYzT3bFdWL0cjypK",
    "report-eZCJpd5Z7RyNC7ww",
    "report-ebEd6KxeRf8EqWWL",
    "report-edRfnZ0cm4xfP7vZ",
    "report-ef4hmg0zJwZJDi2w",
    "report-evp1RHMtP7kWiyL9",
    "report-eyxwI5MsHW5pBw0e",
    "report-f5YazP77z5C7Urto",
    "report-fJd7KDIX67raRM6m",
    "report-fKrDN0SZZokcr6rx",
    "report-fPCrq8zz10tV0q4v",
    "report-fgGU7JtUdC1LckyN",
    "report-fxSOclIRTU683LRi",
    "report-fxSrVMtvq9NlyCIR",
    "report-fyoHzfcXsPFLYZnu",
    "report-fzA2AVhGtk9xjo9H",
    "report-g87fnPBB9F1JEfOd",
    "report-gBumuZ1bvkVDzIO5",
    "report-gSP5hSyf4UVfY9ZG",
    "report-gXkH7vPXbN3U1No2",
    "report-gszYQeECtaIXtmyy",
    "report-h5fNSvlRyleMft3K",
    "report-has7JrJVGDNSzPbH",
    "report-hicO7wX1GjQpguhJ",
    "report-hogbvRkN8Ctp7UD0",
    "report-hsfkDDH4Iw1Kfl9Z",
    "report-i4jo4KVME4jx2nx6",
    "report-iEn6LmqFJHTBUFQO",
    "report-iJDVwy3MOW8H3l8t",
    "report-iV304fa7ojz5Z7gO",
    "report-iaJlwLidh8G7FH1l",
    "report-iaXV1sJeCqyrCFW6",
    "report-ig8j78ju8n2l2d3o",
    "report-j0IQG0qI30ZZWbGE",
    "report-j0njCWKzIkitsQH4",
    "report-j4aW4jFhIwjKYdJY",
    "report-jCh7Eg7KBex9mjkd",
    "report-jE6IF2pkPGlN2v2d",
    "report-jKuc2m68IArKzq0t",
    "report-jMbBltPB32I0CMCb",
    "report-jP6wls2qHFheonvr",
    "report-jSxnAo3tUDNxKzdH",
    "report-jWMOCMsgPKDuwUPz",
    "report-ji0rGbHrPdVL4vjp",
    "report-jrqsTcQxraZpWrYi",
    "report-jxN7ZDUbzVt6KMrh",
    "report-kAP0NjviekruXzgl",
    "report-kOqYq4G23tSP0n6r",
    "report-kXjtxMhAeiPyykZR",
    "report-kXmFhY73ctDidFSw",
    "report-kx9mwMUQVlBamPKC",
    "report-kyxa7LsVsBRY8crK",
    "report-lOMjvvfRJ1znCKLl",
    "report-lgKSOxcQ8pkaIw9m",
    "report-lmozjOdaizHOT94L",
    "report-lmqxOlRdugJGbixe",
    "report-ltS2629UQyndPYrl",
    "report-mS2tONnKyQGI1IEQ",
    "report-mWujhqAOVVVzc4wh",
    "report-mu1k0RToQyZW1lYQ",
    "report-mzgi7ShXDDs84cGv",
    "report-n0igy4PijhPKnsIF",
    "report-n3ZlzplAztH4qEFe",
    "report-n6NbQLqKfiylKXEs",
    "report-nJT0Z2WinD3RjVSx",
    "report-nM059OeyEiopTrYI",
    "report-ncuaYT2mcXKxxRdd",
    "report-noCL0PToBiV4yiU8",
    "report-ntMbELYfqBgPj1e7",
    "report-nxC25NXo3fOkPSG3",
    "report-oCQtM7woxojqqtHO",
    "report-oCcjqXBIWHy3KSWK",
    "report-oCvIwaMbY3AkM3rz",
    "report-oSb1cpkvkB2w1GDc",
    "report-oYcgbv1seQVrp9tX",
    "report-ocpEEFGK4WGYbaB7",
    "report-olr58rqzAJGiy8o7",
    "report-omCU3goUJ2zDtjbO",
    "report-osDtLEuv40bG48JG",
    "report-p3ufgDXkGFzJ2s7N",
    "report-pMuIoxgVQUTXLcGa",
    "report-ph0cHJ4iwVA7T85N",
    "report-pq2I8OA5RgrnaQkZ",
    "report-pwbZf2sc9XK0z0qE",
    "report-pxnobLX5ReD3dQcR",
    "report-qMaSmeX6tU9KQazK",
    "report-qepmWWhWrw1X97PF",
    "report-qiAAqaGiwmthtqrj",
    "report-qixceEBYcpYqTCDM",
    "report-qrgIcVpyheC5OcAs",
    "report-qvOkjsXFQGG1qjU8",
    "report-rMDWmYBjORsOeLLy",
    "report-rRDulIpGxIDiNo9G",
    "report-rY5fYsZpmJFEYyJP",
    "report-rYgmKfdUALFPNLpH",
    "report-rdeQ9sV6KVvQXAm0",
    "report-s6TqIZNr392ei837",
    "report-sOIQDUOtbMZ0CPVT",
    "report-stmcllz3DAmjFOho",
    "report-tLlIyjyC6gj9G8WO",
    "report-tLlazxXSKkYGcjfr",
    "report-tM4OILzSqSvXmk06",
    "report-tNs9IIrc6Quo61yh",
    "report-tQN2Z2hlb3pFUHXb",
    "report-tauPTaW6WL8GJVpe",
    "report-tbDAQKWwlqkR5FSH",
    "report-tkDkkennACJyo947",
    "report-tkZCYZo2EFRvN4CQ",
    "report-tlvhUR7XnEIeWl5g",
    "report-tnOKge442rb7NsU3",
    "report-toXMAUq5hU4Vur08",
    "report-tomrQHgeEhawiQES",
    "report-tpsd0m7A0hj5wbti",
    "report-u6z31Y4IJvELnSLj",
    "report-u9fg024i17r0xdQR",
    "report-u9ocM6OwYB2G0LY2",
    "report-uF1bHH25VdfArhco",
    "report-uPg7m70RzvxYIyCb",
    "report-ufEN8CjKPMfO8LgV",
    "report-uknD6G2Ryi8r3st1",
    "report-urV2duY1cYNSkKNA",
    "report-uu2aZjKAVFFl5eiS",
    "report-uv1MakxlmH2o2hLO",
    "report-uxerNzS4DB5rdPCo",
    "report-vAguRu6AEdVKkSIk",
    "report-vByqiLBXq4SVZ8ka",
    "report-vStMy6lNdLhFpIQP",
    "report-vWopFcAfHagL7JeS",
    "report-vZ3odsbqWC8qmaHo",
    "report-vgfbgyx4XYCEhanh",
    "report-vsFjS1j7sKj9Laad",
    "report-vxrKwgkgZyQh2VCm",
    "report-w8DRpEhX3kWgaAQ6",
    "report-wS0zhF1QtjE85yeg",
    "report-wlhEcjoLMHAllcG8",
    "report-wmHAjleJinaIRSYe",
    "report-x8ojj9tNHOu9dp75",
    "report-xiW5xMAuxgIpGA7j",
    "report-xpzAaTTcNdkl5Unu",
    "report-xsVIjIsKCgd6wiaU",
    "report-xwQFCodDSiTDhGD5",
    "report-xyc0nJFcDsfKvSV7",
    "report-yAXlZy0I5WGmD1TV",
    "report-yIOqFlLpFxE5im0M",
    "report-yKLSWTooYgxo02rF",
    "report-yLlybNTKIYnku6KT",
    "report-yO6Kzy3KtcJ0I7fr",
    "report-yZz0ZTvWGSn0WlX2",
    "report-yfCv2903JMsRkyEi",
    "report-zFn3ydDJOyL8kJ96",
    "report-zPO5YApHRAVa3Rwl",
    "report-zwmfu2DoodFPZ4bY",
];

/// Well-formed `ReportId`s the catalog does not publish, each with the form it stands for.
///
/// The first group are the ids this emulator once minted itself, for compliance programmes
/// and evaluated products whose published identity it did not have; they satisfy
/// `ReportId`'s pattern and name no published report, which is exactly why no entry may be
/// keyed by them. The rest differ along the other forms an id can take while naming nothing.
const UNPUBLISHED_IDS: &[(&str, &str)] = &[
    ("a minted programme id", "report-9pQ2mT8xLbV4sZ1c"),
    ("a minted programme id", "report-Af3KdN7yRw2HqS5e"),
    ("a minted programme id", "report-Bq7WmF3xTk9ZpL2a"),
    ("a minted programme id", "report-C4tYhR8nJd6VxQ3b"),
    ("a minted programme id", "report-D9kPzX2mLb7TnR4c"),
    ("a minted programme id", "report-E2nVbK6yQw8MsZ5d"),
    ("a minted programme id", "report-F6sJdL9xRt3WqN7e"),
    ("a minted programme id", "report-G3mQfT7bXz5KpV8h"),
    ("a minted programme id", "report-H8wRnP4cYk2JsL6m"),
    ("a minted programme id", "report-J5zXkM9dVb3QtR7n"),
    ("a minted programme id", "report-K7bNqS2fWx8LmT4p"),
    ("a minted programme id", "report-L4dTvJ8hZn6RkQ9s"),
    ("a minted programme id", "report-T5xWnQ8dKb3VzL6p"),
    ("a minted per-product id", "report-M2hXsL5bQw9TnF4j"),
    ("a minted per-product id", "report-N7kDvR3mYt8ZpB6c"),
    ("a minted per-product id", "report-P5qZmJ8hXc2VtL9d"),
    ("a minted per-product id", "report-Q8tBnW4fKz6RmS3h"),
    ("a minted per-product id", "report-R3vYkT9pLd5XnQ7b"),
    ("a minted per-product id", "report-S6mFqH2xVb8JtZ4n"),
    ("one repeated digit", "report-0000000000000000"),
    ("one repeated letter", "report-zzzzzzzzzzzzzzzz"),
    ("a published id, one character changed", "report-073F0fUCdVVNKJrG"),
    ("a published id, case flipped", "report-073f0fucdvvnkjrf"),
];

/// The page sizes the enumeration is walked at: the unpaged call, the floor of
/// `MaxResultsAttribute`'s `@range(min: 1, max: 300)`, a size that cuts the catalog
/// mid-page, and its ceiling.
const PAGE_SIZES: &[Option<i32>] = &[None, Some(1), Some(2), Some(300)];

/// Whether `id` satisfies `ReportId`'s `^report-[a-zA-Z0-9]{16}$`
/// (`smithy_query(query="shape",shape="ReportId")`), so an id a case names reaches the
/// handler on the strength of its form rather than being refused for its spelling.
fn is_well_formed(id: &str) -> bool {
    id.strip_prefix("report-").is_some_and(|rest| {
        rest.chars().count() == 16 && rest.chars().all(|character| character.is_ascii_alphanumeric())
    })
}

/// The refusal every report operation answers for an id the catalog does not publish: the
/// catalog IS the account's entitlement, so an id naming no published report is refused by
/// the front door rather than reported as a resource of this account.
fn assert_unpublished(case: &str, operation: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 401,
        "case {case:?}: {operation} must refuse an id the catalog does not publish, got {} \
         with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        "UnauthorizedException",
        "case {case:?}: {operation} must answer UnauthorizedException, got {:?}",
        answer.body
    );
    assert!(
        answer.body["documentPresignedUrl"].is_null() && answer.body["reports"].is_null(),
        "case {case:?}: {operation} must report no report and announce no document, got {:?}",
        answer.body
    );
}

/// RULE half 1: every entry the enumeration reports is a published report, on whichever
/// page and at whichever page size, and every published report is reported exactly once.
#[tokio::test]
async fn the_enumeration_reports_published_reports_and_nothing_else() {
    let router = emulator();

    for size in PAGE_SIZES {
        let case = page_size_case(*size);
        let entries = walk_reports(&router, &case, *size).await;
        assert!(
            !entries.is_empty(),
            "case {case:?}: the enumeration must report entries for this rule to say anything"
        );

        let mut reported: Vec<String> = Vec::new();
        for (page, summary) in &entries {
            let id = summary["id"].as_str().unwrap_or_default().to_string();
            assert!(
                is_well_formed(&id),
                "case {case:?}: page {page} reported an id outside ReportId's own pattern, \
                 got {id:?}"
            );
            assert!(
                PUBLISHED_IDS.contains(&id.as_str()),
                "case {case:?}: page {page} reported {id:?}, which is no report this service \
                 publishes; the catalog may hold only published reports ({PUBLISHED_IDS:?})"
            );
            reported.push(id);
        }

        reported.sort_unstable();
        let mut expected: Vec<String> = PUBLISHED_IDS.iter().map(|id| (*id).to_string()).collect();
        expected.sort_unstable();
        assert_eq!(
            reported, expected,
            "case {case:?}: the enumeration reports every published report exactly once, got \
             {reported:?}"
        );
    }

    // The catalog the other suites assert the members of is the same set, so no suite can
    // hold a row for a report the enumeration does not publish.
    let mut named: Vec<&str> = CATALOG.iter().map(|row| row.id).collect();
    named.sort_unstable();
    let mut expected: Vec<&str> = PUBLISHED_IDS.to_vec();
    expected.sort_unstable();
    assert_eq!(
        named, expected,
        "the catalog table must name exactly the published reports, got {named:?}"
    );
}

/// RULE half 2: an id the catalog does not publish is served by no report operation — it is
/// absent from the listing and refused by every read that names it, whatever form the id
/// takes.
#[tokio::test]
async fn an_id_the_catalog_does_not_publish_is_served_by_no_report_operation() {
    let router = emulator();

    // Unpaged: a request naming no `maxResults` is answered with the whole inventory, which
    // holds more reports than `@range(max: 300)` admits in one page.
    let listed = list_reports(&router, "").await;
    assert_eq!(
        listed.status, 200,
        "the enumeration must be served, got {} with {:?}",
        listed.status, listed.body
    );
    let served: Vec<&str> = listed
        .reports()
        .iter()
        .map(|summary| summary["id"].as_str().unwrap_or_default())
        .collect();

    for (form, id) in UNPUBLISHED_IDS {
        let case = format!("{form}: {id}");
        assert!(
            is_well_formed(id),
            "case {case:?}: the row must satisfy ReportId's pattern, so it is refused for \
             naming no published report rather than for its spelling"
        );
        assert!(
            !served.contains(id),
            "case {case:?}: the enumeration must not report an unpublished id, got {served:?}"
        );

        assert_unpublished(
            &case,
            "GetReportMetadata",
            &get_report_metadata(&router, &format!("?reportId={id}")).await,
        );
        assert_unpublished(
            &case,
            "ListReportVersions",
            &list_report_versions(&router, &format!("?reportId={id}")).await,
        );
        assert_unpublished(
            &case,
            "GetTermForReport",
            &get_term_for_report(&router, &format!("?reportId={id}")).await,
        );
        assert_unpublished(
            &case,
            "GetReport",
            &get_report(&router, &format!("?reportId={id}&termToken=anything")).await,
        );
    }
}
