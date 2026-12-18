//! EMA's centralised register of authorised human medicines (`D-056`).
//!
//! # Why this is a file and not a client
//!
//! EMA publishes no per-query API. What it publishes is one spreadsheet,
//! `medicines-output-medicines-report_en.xlsx`, regenerated daily, holding
//! every centrally assessed medicine with its authorisation status. A bulk
//! file fits invariant 4's `(source, query, date)` cache poorly for the reason
//! `OQ-16` already recorded about GCTx matrices: there is no query to key on.
//! So it is loaded from a path, like the AbbVie paralog screen (`--redundancy`)
//! and the MATRIX baseline, and the file's own generation date is what dates
//! the claim.
//!
//! # What it does and does not cover
//!
//! The centralised procedure is **not** "approved in the EU". It covers new
//! actives, biologics, orphan and advanced-therapy products; old generics are
//! authorised nationally by member states and are absent. Measured on the
//! 2026-11-06 file: 2,357 human rows, **1,564 authorised**, and of the
//! compounds this project cares about —
//!
//! | query | centralised register |
//! |---|---|
//! | ganaxolone | **authorised** (Ztalmy, `EMEA/H/C/005825`) |
//! | metformin | 24 rows, every one a fixed-dose **combination** |
//! | allopurinol | 1 row, a `Withdrawn` combination |
//! | nabumetone | absent |
//! | **imeglimin** | **absent** — approved in Japan, never filed centrally |
//!
//! So EMA is **complementary** to OpenFDA rather than a superset, and it is
//! well matched to a rare-disease project for exactly the reason it is poor
//! for generics. **It does not resolve imeglimin**, which was `OQ-18`'s worked
//! case; that needs PMDA (`OQ-25`).
//!
//! # Matching
//!
//! Whole-string, case-insensitive, against the INN and the active-substance
//! fields, both of which are `;`-separated lists on combination products.
//! Never a substring: invariant 6's rule, and the reason is the same one
//! `D-049` gives — "adenylosuccinate synthase" must not match
//! "adenylosuccinate".
//!
//! A combination product is recorded and **refused as an identity**, the same
//! call `D-036` made for a multi-ingredient SPL label: an authorisation
//! covering five substances does not establish that one of them is approved
//! alone.

use calamine::{Data, Reader, Xlsx, open_workbook};
use dr_core::compound::{CompoundAccession, NonUsJurisdiction, RegulatoryStatus};
use std::collections::BTreeMap;
use std::path::Path;

/// Why a name did not become an `ApprovedOutsideUs` status.
///
/// Three states, because they are three different claims about the register
/// and only the first is a claim about the compound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmaMiss {
    /// The register was read and holds no authorised human product whose INN
    /// or active substance is this name.
    NotInTheRegister,
    /// Matched, but every matching authorisation covers several substances, so
    /// which one it approves is not determined (`D-036`'s argument).
    OnlyCombinations { products: usize, substances: usize },
    /// Matched a product that is in the register and is not authorised —
    /// withdrawn, refused, lapsed, revoked, suspended or expired. A real claim
    /// about the compound and **not** the same as absence.
    PresentButNotAuthorised { product: String, status: String },
}

impl std::fmt::Display for EmaMiss {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotInTheRegister => write!(
                f,
                "no authorised centralised EMA product has this INN (nationally \
                 authorised medicines are not in the centralised register)"
            ),
            Self::OnlyCombinations {
                products,
                substances,
            } => write!(
                f,
                "matched {products} EMA authorisation(s) but each covers several \
                 substances ({substances} in the narrowest), so none establishes this \
                 substance's approval alone"
            ),
            Self::PresentButNotAuthorised { product, status } => write!(
                f,
                "EMA product {product} matches but its status is {status:?}, not Authorised"
            ),
        }
    }
}

/// One centrally authorised human medicine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmaProduct {
    pub product_name: String,
    pub product_number: String,
    pub status: String,
    /// INN or active substance entries, lower-cased, one per substance.
    pub substances: Vec<String>,
    pub atc_code: String,
}

impl EmaProduct {
    pub fn is_authorised(&self) -> bool {
        self.status.eq_ignore_ascii_case("authorised")
    }

    pub fn is_single_substance(&self) -> bool {
        self.substances.len() == 1
    }
}

/// The register, indexed by substance name.
#[derive(Debug, Clone, Default)]
pub struct EmaRegister {
    by_substance: BTreeMap<String, Vec<usize>>,
    products: Vec<EmaProduct>,
    generated_on: Option<String>,
}

/// Where EMA publishes the report, regenerated daily.
pub const REPORT_URL: &str =
    "https://www.ema.europa.eu/en/documents/report/medicines-output-medicines-report_en.xlsx";

/// The report is under 1 MB; anything far larger is not it.
const MAX_REPORT_BYTES: usize = 20 * 1024 * 1024;

pub fn download_source() -> dr_core::provenance::DbSource {
    dr_core::provenance::DbSource::Other("ema-medicines-report".into())
}

/// The report as downloaded for a run.
#[derive(Debug, Clone)]
pub struct Downloaded {
    pub register: EmaRegister,
    pub sha256: String,
    pub fetched_on: chrono::NaiveDate,
}

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error(transparent)]
    Fetch(#[from] crate::http::FetchError),
    #[error(transparent)]
    Read(#[from] EmaError),
}

/// Today's report: from the cache when it was already downloaded today, and
/// from EMA otherwise. Kept with its SHA-256 under `(source, url, date)`
/// (invariant 4), and only once it has been read as the report.
pub async fn download(fetcher: &crate::http::Fetcher) -> Result<Downloaded, DownloadError> {
    let key = crate::cache::CacheKey::today(download_source(), REPORT_URL);
    if let Some(kept) = crate::pmc_oa::file_in_cache(fetcher, &key) {
        return Ok(Downloaded {
            register: EmaRegister::from_xlsx_bytes(kept.bytes, REPORT_URL)?,
            sha256: kept.sha256,
            fetched_on: kept.fetched_on,
        });
    }
    let (bytes, _) = fetcher
        .get_bytes(&download_source(), REPORT_URL, "*/*", MAX_REPORT_BYTES)
        .await?;
    let register = EmaRegister::from_xlsx_bytes(bytes.clone(), REPORT_URL)?;
    fetcher.store(&key, &crate::pmc_oa::cached_file_body(&bytes))?;
    Ok(Downloaded {
        register,
        sha256: crate::figures::sha256_hex(&bytes),
        fetched_on: key.date,
    })
}

#[derive(Debug, thiserror::Error)]
pub enum EmaError {
    #[error("reading {path}: {source}")]
    Open {
        path: String,
        #[source]
        source: calamine::XlsxError,
    },
    #[error("{path} has no worksheet")]
    NoSheet { path: String },
    #[error("{path} has no `Category` header row; is this the medicines report?")]
    NoHeader { path: String },
}

/// Column positions, found from the header rather than assumed.
///
/// Every field is an `Option` because the header is matched by name: if EMA
/// renames a column the field goes `None` and the value reads empty, which is
/// the failure mode `D-038` warns about. `EmaError::NoHeader` catches the
/// whole header moving; the per-column tests catch one moving.
#[derive(Debug, Clone, Copy, Default)]
struct Columns {
    category: Option<usize>,
    product_name: Option<usize>,
    product_number: Option<usize>,
    status: Option<usize>,
    inn: Option<usize>,
    active_substance: Option<usize>,
    atc: Option<usize>,
}

fn cell(row: &[Data], i: Option<usize>) -> String {
    i.and_then(|i| row.get(i))
        .map(|c| c.to_string().trim().to_string())
        .unwrap_or_default()
}

impl EmaRegister {
    /// Load `medicines-output-medicines-report_en.xlsx`.
    pub fn from_xlsx(path: &Path) -> Result<Self, EmaError> {
        let p = path.display().to_string();
        let wb: Xlsx<_> = open_workbook(path).map_err(|source| EmaError::Open {
            path: p.clone(),
            source,
        })?;
        Self::from_workbook(wb, p)
    }

    /// Load the report from its bytes; `from` names where they came from.
    pub fn from_xlsx_bytes(bytes: Vec<u8>, from: &str) -> Result<Self, EmaError> {
        let wb = Xlsx::new(std::io::Cursor::new(bytes)).map_err(|source| EmaError::Open {
            path: from.to_string(),
            source,
        })?;
        Self::from_workbook(wb, from.to_string())
    }

    fn from_workbook<R: std::io::Read + std::io::Seek>(
        mut wb: Xlsx<R>,
        p: String,
    ) -> Result<Self, EmaError> {
        let name = wb
            .sheet_names()
            .first()
            .cloned()
            .ok_or_else(|| EmaError::NoSheet { path: p.clone() })?;
        let range = wb.worksheet_range(&name).map_err(|source| EmaError::Open {
            path: p.clone(),
            source,
        })?;

        // The file carries ~8 banner rows before the header, including the
        // generation timestamp, so the header is found rather than assumed.
        let mut generated_on = None;
        let mut header: Option<BTreeMap<String, usize>> = None;
        let mut products: Vec<EmaProduct> = Vec::new();
        let mut cols = Columns::default();

        for row in range.rows() {
            let first = row.first().map(|c| c.to_string()).unwrap_or_default();
            if generated_on.is_none()
                && first.starts_with("Content type:")
                && let Some(stamp) = row.get(3)
            {
                generated_on = Some(stamp.to_string());
            }
            if header.is_none() {
                if first.trim() == "Category" {
                    let map: BTreeMap<String, usize> = row
                        .iter()
                        .enumerate()
                        .map(|(i, c)| (c.to_string().trim().to_string(), i))
                        .collect();
                    let find = |needle: &str| {
                        map.iter()
                            .find(|(k, _)| k.starts_with(needle))
                            .map(|(_, v)| *v)
                    };
                    cols = Columns {
                        category: find("Category"),
                        product_name: find("Name of medicine"),
                        product_number: find("EMA product number"),
                        status: find("Medicine status"),
                        inn: find("International non-proprietary name"),
                        active_substance: find("Active substance"),
                        atc: find("ATC code (human)"),
                    };
                    header = Some(map);
                }
                continue;
            }

            if !cell(row, cols.category).eq_ignore_ascii_case("human") {
                continue;
            }
            let inn = cell(row, cols.inn);
            let active = cell(row, cols.active_substance);
            let mut substances: Vec<String> = Vec::new();
            for field in [&inn, &active] {
                for part in field.split(';') {
                    let s = part.trim().to_lowercase();
                    if !s.is_empty() && !substances.contains(&s) {
                        substances.push(s);
                    }
                }
            }
            if substances.is_empty() {
                continue;
            }
            products.push(EmaProduct {
                product_name: cell(row, cols.product_name),
                product_number: cell(row, cols.product_number),
                status: cell(row, cols.status),
                substances,
                atc_code: cell(row, cols.atc),
            });
        }

        if header.is_none() {
            return Err(EmaError::NoHeader { path: p });
        }

        let mut by_substance: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, prod) in products.iter().enumerate() {
            for s in &prod.substances {
                by_substance.entry(s.clone()).or_default().push(i);
            }
        }
        Ok(Self {
            by_substance,
            products,
            generated_on,
        })
    }

    pub fn len(&self) -> usize {
        self.products.len()
    }

    pub fn is_empty(&self) -> bool {
        self.products.is_empty()
    }

    pub fn authorised_count(&self) -> usize {
        self.products.iter().filter(|p| p.is_authorised()).count()
    }

    /// When EMA generated the file. The claim is only as current as this.
    pub fn generated_on(&self) -> Option<&str> {
        self.generated_on.as_deref()
    }

    /// Resolve a compound name to an EU authorisation, or say why not.
    ///
    /// Whole-string match on a lower-cased name (invariant 6). Prefers a
    /// single-substance authorised product; a combination never yields an
    /// identity.
    pub fn resolve(&self, name: &str) -> Result<RegulatoryStatus, EmaMiss> {
        let key = name.trim().to_lowercase();
        let Some(idx) = self.by_substance.get(&key) else {
            return Err(EmaMiss::NotInTheRegister);
        };
        let matched: Vec<&EmaProduct> = idx.iter().map(|i| &self.products[*i]).collect();

        if let Some(p) = matched
            .iter()
            .find(|p| p.is_authorised() && p.is_single_substance())
            && let Ok(accession) = CompoundAccession::ema_product(&p.product_number)
        {
            return Ok(RegulatoryStatus::ApprovedOutsideUs {
                jurisdiction: NonUsJurisdiction::EuropeanUnion,
                product_name: p.product_name.clone(),
                matched_inn: key,
                accession,
            });
        }

        // Authorised, but only as part of a combination.
        let combos: Vec<&&EmaProduct> = matched.iter().filter(|p| p.is_authorised()).collect();
        if !combos.is_empty() {
            let substances = combos.iter().map(|p| p.substances.len()).min().unwrap_or(0);
            return Err(EmaMiss::OnlyCombinations {
                products: combos.len(),
                substances,
            });
        }

        // Present and not authorised is a claim about the compound, and a
        // different one from absence (`D-023`'s rule).
        let p = matched[0];
        Err(EmaMiss::PresentButNotAuthorised {
            product: p.product_number.clone(),
            status: p.status.clone(),
        })
    }
}

/// Whether a non-US register is available to consult, as a state rather than
/// an `Option`.
///
/// `D-028`'s lesson: `--structures` and `--redundancy` were read in one arm and
/// defaulted away by an inner layer, so three commands scored every case with
/// two dimensions `Unscored` and said nothing. A required argument of this
/// type cannot be defaulted away, and `NotConfigured` is a distinguishable
/// state rather than an absent one.
///
/// It matters for `D-023`'s reason too: "no non-US approval was found" and "no
/// non-US register was loaded" are different claims, and a report that
/// conflates them asserts something about the world from a check that never
/// ran.
#[derive(Debug, Clone, Copy, Default)]
pub enum EmaLookup<'a> {
    /// No `--ema` file was given. Nothing may be concluded about non-US
    /// approval from this run.
    #[default]
    NotConfigured,
    Register(&'a EmaRegister),
}

impl<'a> EmaLookup<'a> {
    pub const fn was_consulted(&self) -> bool {
        matches!(self, Self::Register(_))
    }

    /// Resolve a name, or `None` when the register was not loaded or holds no
    /// single-substance authorisation for it.
    ///
    /// The [`EmaMiss`] is returned alongside so a caller can report *why*
    /// rather than only that nothing came back.
    pub fn resolve(&self, name: &str) -> Option<Result<RegulatoryStatus, EmaMiss>> {
        match self {
            Self::NotConfigured => None,
            Self::Register(r) => Some(r.resolve(name)),
        }
    }

    /// A one-line provenance note for the top of a report, so an `Unresolved`
    /// is read against what was actually consulted.
    pub fn provenance(&self) -> String {
        match self {
            Self::NotConfigured => "ema: not configured (no --ema file); a compound with no US \
                 label is NOT evidence of no approval anywhere"
                .to_string(),
            Self::Register(r) => format!(
                "ema: {} human product(s), {} authorised, generated {}",
                r.len(),
                r.authorised_count(),
                r.generated_on().unwrap_or("date not stated")
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    //! Workbooks in EMA's layout (`bench/ema/make_fixture.py`), each missing
    //! one thing the loader depends on: `ema_no_header.xlsx` has the banner
    //! and no `Category` row, `ema_missing_sheet.xlsx` names a sheet whose
    //! part is absent, and `ema_blank_substance.xlsx` has no banner, a human
    //! row naming no substance, and one single-substance authorisation.

    use super::*;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    #[test]
    fn a_file_that_is_not_a_workbook_is_an_open_error_naming_it() {
        for name in ["no-such-register.xlsx", "unpaywall_404.html"] {
            let err = EmaRegister::from_xlsx(&fixture(name)).unwrap_err();
            assert!(matches!(err, EmaError::Open { .. }), "{name}: {err}");
            assert!(err.to_string().contains(name), "{err}");
        }
    }

    #[test]
    fn a_workbook_whose_sheet_cannot_be_read_is_an_open_error() {
        let err = EmaRegister::from_xlsx(&fixture("ema_missing_sheet.xlsx")).unwrap_err();
        assert!(matches!(err, EmaError::Open { .. }), "{err}");
    }

    #[test]
    fn a_workbook_with_no_header_row_is_not_an_empty_register() {
        // An empty register would resolve every name to "not in the register",
        // a claim about the compounds from a file that was never read.
        let err = EmaRegister::from_xlsx(&fixture("ema_no_header.xlsx")).unwrap_err();
        assert!(matches!(err, EmaError::NoHeader { .. }), "{err}");
        assert!(
            err.to_string().contains("no `Category` header row"),
            "{err}"
        );
    }

    #[test]
    fn a_row_naming_no_substance_is_not_loaded_and_an_undated_file_says_so() {
        let r = EmaRegister::from_xlsx(&fixture("ema_blank_substance.xlsx")).unwrap();
        assert_eq!(r.len(), 1, "only Fixtamol names a substance");
        assert!(!r.is_empty());
        assert_eq!(r.generated_on(), None);
        let lookup = EmaLookup::Register(&r);
        assert!(
            lookup.provenance().ends_with("generated date not stated"),
            "{}",
            lookup.provenance()
        );
    }

    #[test]
    fn a_lookup_with_no_register_concludes_nothing() {
        let none = EmaLookup::default();
        assert!(!none.was_consulted());
        assert_eq!(none.resolve("fixtamol"), None);
        assert!(none.provenance().contains("NOT evidence of no approval"));
    }

    #[test]
    fn a_loaded_register_is_consulted_and_dates_its_answers() {
        let r = EmaRegister::from_xlsx(&fixture("ema_fixture.xlsx")).unwrap();
        let lookup = EmaLookup::Register(&r);
        assert!(lookup.was_consulted());
        assert!(matches!(lookup.resolve("fixtamol"), Some(Ok(_))));
        assert_eq!(
            lookup.resolve("imeglimin"),
            Some(Err(EmaMiss::NotInTheRegister))
        );
        assert_eq!(
            lookup.provenance(),
            "ema: 4 human product(s), 2 authorised, generated 06/11/2026 - 18:00"
        );
    }

    #[test]
    fn each_miss_says_which_claim_it_is() {
        let absent = EmaMiss::NotInTheRegister.to_string();
        assert!(absent.contains("nationally"), "{absent}");
        let combo = EmaMiss::OnlyCombinations {
            products: 2,
            substances: 3,
        }
        .to_string();
        assert!(combo.contains("matched 2 EMA authorisation(s)"), "{combo}");
        assert!(combo.contains("(3 in the narrowest)"), "{combo}");
        let gone = EmaMiss::PresentButNotAuthorised {
            product: "EMEA/H/C/000003".into(),
            status: "Withdrawn".into(),
        }
        .to_string();
        assert!(gone.contains("EMEA/H/C/000003"), "{gone}");
        assert!(gone.contains("\"Withdrawn\", not Authorised"), "{gone}");
    }

    /// A report already downloaded today is read from the cache, with the
    /// hash it was kept with, and nothing is asked of EMA.
    #[tokio::test]
    async fn todays_report_is_read_from_the_cache_without_a_request() {
        let dir = tempfile::tempdir().unwrap();
        let fetcher = crate::http::Fetcher::with_retry_policy(
            crate::cache::Cache::new(dir.path()),
            crate::http::RetryPolicy::none(),
        )
        .unwrap();
        let bytes = std::fs::read(fixture("ema_fixture.xlsx")).unwrap();
        fetcher
            .store(
                &crate::cache::CacheKey::today(download_source(), REPORT_URL),
                &crate::pmc_oa::cached_file_body(&bytes),
            )
            .unwrap();
        let d = download(&fetcher).await.unwrap();
        assert_eq!(d.sha256, crate::figures::sha256_hex(&bytes));
        assert_eq!(
            d.register.len(),
            EmaRegister::from_xlsx(&fixture("ema_fixture.xlsx"))
                .unwrap()
                .len()
        );
        assert_eq!(fetcher.traffic().live_fetches, 0);
    }
}
