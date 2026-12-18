//! L1000 3-tier landmark index (`GSE92742_Broad_LINCS_gene_info.txt.gz`) and
//! SigCom LINCS (`https://maayanlab.cloud/sigcom-lincs`) client for Engine S.
//!
//! # The mandatory landmark check (`D-009`, `ARCHITECTURE.md` §4)
//!
//! L1000 directly measures 978 landmark genes (`pr_is_lm=1`), infers a wider
//! "best inferred" set (`pr_is_bing=1`), and weakly imputes the rest (`0/0`).
//! Before trusting any L1000 z-score for a target gene, Engine S must resolve
//! its [`L1000Tier`] via [`L1000Index`]. Lookup checks `Accession::NcbiGene`
//! first (so `ADSS2 [NCBIGene:159]` resolves cleanly even though the 2017 GEO
//! file uses its pre-2020 symbol `ADSS`, `D-008`), falling back to
//! `GeneRef::query_symbols()`.

use dr_core::gene::GeneRef;
use dr_core::ids::Accession;
use dr_core::provenance::L1000Tier;
use dr_core::tissue::Tissue;
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

pub const DEFAULT_GENE_INFO_GZ_PATH: &str = "tahoe_check/GSE92742_Broad_LINCS_gene_info.txt.gz";
pub const SIGCOM_METADATA_BASE: &str = "https://maayanlab.cloud/sigcom-lincs/metadata-api";
pub const SIGCOM_DATA_BASE: &str = "https://maayanlab.cloud/sigcom-lincs/data-api/api/v1";

#[derive(Debug, thiserror::Error)]
pub enum LincsError {
    #[error("reading L1000 gene_info file at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("malformed L1000 gene_info row on line {line}: {reason}")]
    MalformedTsv { line: usize, reason: String },
    #[error("malformed JSON from SigCom LINCS: {0}")]
    Json(#[from] serde_json::Error),
    /// `fetch/rank` returned fewer signatures than it was asked for. Measured
    /// 2026-11-07: a request for 4,452 returned 4,000 with a 200, so a short
    /// answer is a truncation and never a smaller dataset.
    #[error("SigCom fetch/rank returned {returned} of {requested} signatures")]
    FetchRankShort { requested: usize, returned: usize },
    /// `fetch/rank` returned the right number of rows, but not one rank for
    /// each signature asked for. Dropping such rows would shrink a drug's
    /// signature count and the correction's denominator without a word.
    #[error("SigCom fetch/rank reply does not match the request: {reason}")]
    FetchRankMismatch { reason: String },
}

/// One row from `GSE92742_Broad_LINCS_gene_info.txt.gz`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct L1000GeneRecord {
    pub pr_gene_id: u32,
    pub pr_gene_symbol: String,
    pub pr_gene_title: String,
    pub pr_is_lm: bool,
    pub pr_is_bing: bool,
}

impl L1000GeneRecord {
    pub fn tier(&self) -> L1000Tier {
        L1000Tier::from_flags(self.pr_is_lm, self.pr_is_bing)
    }
}

/// In-memory lookup table over `GSE92742_Broad_LINCS_gene_info.txt.gz`,
/// keyed by both NCBI Entrez Gene ID (`pr_gene_id`) and uppercase symbol.
#[derive(Debug, Clone, Default)]
pub struct L1000Index {
    by_ncbi_id: HashMap<u32, L1000GeneRecord>,
    by_symbol: HashMap<String, u32>,
}

const BUILT_IN_GENE_INFO: &[u8] =
    include_bytes!("../builtin/GSE92742_Broad_LINCS_gene_info.txt.gz");

impl L1000Index {
    /// Load and decompress `GSE92742_Broad_LINCS_gene_info.txt.gz` from disk.
    pub fn from_gzip_path(path: impl AsRef<Path>) -> Result<Self, LincsError> {
        let p = path.as_ref();
        let file = std::fs::File::open(p).map_err(|source| LincsError::Io {
            path: p.display().to_string(),
            source,
        })?;
        let mut decoder = GzDecoder::new(file);
        let mut tsv = String::new();
        decoder
            .read_to_string(&mut tsv)
            .map_err(|source| LincsError::Io {
                path: p.display().to_string(),
                source,
            })?;
        Self::from_tsv_str(&tsv)
    }

    /// GEO's `GSE92742_Broad_LINCS_gene_info.txt.gz`, carried in the program.
    pub fn built_in() -> Self {
        let mut tsv = String::new();
        GzDecoder::new(BUILT_IN_GENE_INFO)
            .read_to_string(&mut tsv)
            .expect("the built-in gene index decompresses");
        Self::from_tsv_str(&tsv).expect("the built-in gene index parses")
    }

    /// Parse the tab-separated `gene_info` table (`pr_gene_id`, `pr_gene_symbol`,
    /// `pr_gene_title`, `pr_is_lm`, `pr_is_bing`).
    pub fn from_tsv_str(tsv: &str) -> Result<Self, LincsError> {
        let mut by_ncbi_id = HashMap::new();
        let mut by_symbol = HashMap::new();

        for (idx, raw_line) in tsv.lines().enumerate() {
            let line_no = idx + 1;
            let line = raw_line.trim_end_matches('\r');
            if line.is_empty() || (line_no == 1 && line.starts_with("pr_gene_id")) {
                continue;
            }
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() < 5 {
                return Err(LincsError::MalformedTsv {
                    line: line_no,
                    reason: format!("expected 5 tab-separated columns, found {}", cols.len()),
                });
            }
            let pr_gene_id: u32 = cols[0].parse().map_err(|_| LincsError::MalformedTsv {
                line: line_no,
                reason: format!("invalid pr_gene_id {:?}", cols[0]),
            })?;
            let pr_gene_symbol = cols[1].trim().to_string();
            let pr_gene_title = cols[2].trim().to_string();
            let pr_is_lm = cols[3].trim() == "1";
            let pr_is_bing = cols[4].trim() == "1";

            let rec = L1000GeneRecord {
                pr_gene_id,
                pr_gene_symbol: pr_gene_symbol.clone(),
                pr_gene_title,
                pr_is_lm,
                pr_is_bing,
            };
            by_symbol.insert(pr_gene_symbol.to_ascii_uppercase(), pr_gene_id);
            by_ncbi_id.insert(pr_gene_id, rec);
        }

        Ok(Self {
            by_ncbi_id,
            by_symbol,
        })
    }

    pub fn len(&self) -> usize {
        self.by_ncbi_id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_ncbi_id.is_empty()
    }

    /// Resolve a [`GeneRef`] to its L1000 record and [`L1000Tier`].
    ///
    /// Checks `Accession::NcbiGene` first (immune to symbol renames like
    /// `ADSS` -> `ADSS2`), then iterates through `gene.query_symbols()`.
    /// If the gene is absent from the L1000 12,328-gene space (e.g. `ADSS1` /
    /// `ADSSL1`), returns `(L1000Tier::WeaklyImputed, None)`.
    pub fn lookup(&self, gene: &GeneRef) -> (L1000Tier, Option<&L1000GeneRecord>) {
        if let Accession::NcbiGene(id) = gene.accession()
            && let Some(rec) = self.by_ncbi_id.get(id)
        {
            return (rec.tier(), Some(rec));
        }
        for sym in gene.query_symbols() {
            if let Some(id) = self.by_symbol.get(&sym.to_ascii_uppercase())
                && let Some(rec) = self.by_ncbi_id.get(id)
            {
                return (rec.tier(), Some(rec));
            }
        }
        (L1000Tier::WeaklyImputed, None)
    }
}

/// One gene entity returned by SigCom LINCS `/metadata-api/entities`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct SigComEntity {
    pub id: String,
    pub meta: SigComEntityMeta,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct SigComEntityMeta {
    pub symbol: String,
    #[serde(default)]
    pub geneid: Option<String>,
    #[serde(default)]
    pub ensemblid: Option<String>,
    #[serde(default)]
    pub synonyms: Vec<String>,
}

/// Response from `POST /data-api/api/v1/enrich/rank`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct SigComRankResponse {
    #[serde(default)]
    pub results: Vec<SigComRankHit>,
}

/// The `zscore` returned by `POST /enrich/rank`.
///
/// **This is not a fold change and must never be used as one** (`D-033`). It is
/// a rank-based enrichment statistic over the posted query set, and
/// `url::enrich_rank_body` posts exactly one gene, so it is a function of where
/// that gene falls in the signature's ranking and carries no magnitude. Measured
/// on 348 cached hits: 74 distinct values, every one in a band near ±1.72–1.73
/// just under √3, with `±1.7319103045625566` recurring 42 times per sign,
/// identical to 16 decimal places. A continuous quantity does not repeat exactly
/// unless rank position alone determines it.
///
/// It is a distinct type precisely so that it cannot be passed where a
/// `log2_fold_change` is expected. It was an `f64` and it was, which is how
/// every L1000 candidate came to report the same ≈3.3x "effect size".
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Deserialize, Serialize)]
#[serde(transparent)]
pub struct EnrichmentZ(f64);

impl EnrichmentZ {
    /// Build one from the raw API value. Constructing *this* type from a float
    /// is fine; the defect was the other direction — using it as a fold change.
    pub const fn new(z: f64) -> Self {
        Self(z)
    }

    /// The raw statistic, for display and for its **sign** only.
    pub fn raw(&self) -> f64 {
        self.0
    }

    /// True when the gene was ranked up in the signature.
    ///
    /// The sign is the one part of this statistic that means what it appears to
    /// mean, and `SigComRankHit::direction` says the same thing independently.
    pub fn is_up(&self) -> bool {
        self.0 > 0.0
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct SigComRankHit {
    pub uuid: String,
    pub zscore: EnrichmentZ,
    #[serde(rename = "p-value")]
    pub p_value: Option<f64>,
    pub fdr: Option<f64>,
    pub direction: i32,
    #[serde(rename = "type")]
    pub hit_type: String,
}

impl SigComRankHit {
    /// The direction this hit reports, taken from the API's own `direction` /
    /// `type` fields rather than inferred from the sign of `zscore`.
    ///
    /// Reading direction off the z-score worked, but it worked by treating the
    /// statistic as a fold change, which is the habit `D-033` is removing.
    pub fn direction(&self) -> Option<dr_core::evidence::Direction> {
        use dr_core::evidence::Direction;
        match (self.direction, self.hit_type.as_str()) {
            (d, _) if d > 0 => Some(Direction::Up),
            (d, _) if d < 0 => Some(Direction::Down),
            (_, "up") => Some(Direction::Up),
            (_, "down") => Some(Direction::Down),
            _ => None,
        }
    }
}

/// Signature metadata from `GET /metadata-api/signatures/<uuid>`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct SigComSignature {
    pub id: String,
    pub meta: SigComSignatureMeta,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct SigComSignatureMeta {
    #[serde(default)]
    pub pert_name: Option<String>,
    #[serde(default)]
    pub pert_type: Option<String>,
    #[serde(default)]
    pub pert_dose: Option<String>,
    #[serde(default)]
    pub pert_time: Option<String>,
    #[serde(default)]
    pub cell_line: Option<String>,
    #[serde(default)]
    pub tissue: Option<String>,
    #[serde(default)]
    pub cmap_id: Option<String>,
    #[serde(default)]
    pub pubchem_id: Option<serde_json::Value>,
}

/// L1000 cell lines whose signatures speak to `tissue`. **Retrieval only** (`D-060`).
///
/// `POST /enrich/rank` ranks a gene's signatures over every cell type, and the
/// top few are nearly always cancer lines: CDKL2's best neuron signature ranks
/// 212th, so a limit of 3 never reaches it. This table says where else to look.
/// It decides nothing — Slot 3 is still decided by
/// `dr_core::tissue::match_evidence` on each returned signature's own tissue
/// label (invariant 6), so a cell line listed here that SigCom labelled
/// otherwise would still fail the gate.
///
/// Brain is neurons only: neural progenitors (`NPC`) wait on the calibration
/// `OQ-26` asks for, which is what can say whether a progenitor counts
/// (`D-059`). Skeletal muscle includes myoblasts (`SKB`) because they are
/// nearly all the muscle data L1000 holds — 2,450 compounds against 169 for
/// `SKL` — and carry the same progenitor question, so every hit names its
/// cell line in the report.
pub fn tissue_matched_cell_lines(tissue: Tissue) -> &'static [&'static str] {
    match tissue {
        Tissue::Brain => &["NEU"],
        Tissue::SkeletalMuscle => &["SKB", "SKL"],
        _ => &[],
    }
}

/// Ceiling on one cell line's signature list. A response this long may be
/// truncated, so reaching it is an error rather than a silently partial list.
/// The largest list in use is NEU at 4,452 (2026-11-06).
pub const SIGNATURE_LIST_LIMIT: usize = 20_000;

/// One row of `GET /metadata-api/signatures?filter={..."fields":["id","meta.pert_name"]}`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct SigComSignatureId {
    pub id: String,
    #[serde(default)]
    pub meta: SigComSignatureName,
}

/// The perturbagen a signature measured, as SigCom names it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SigComSignatureName {
    pub pert_name: Option<String>,
}

/// Signatures per `fetch/rank` request. The endpoint silently caps a reply
/// at 4,000 (`LincsError::FetchRankShort`).
pub const FETCH_RANK_BATCH: usize = 2_000;

/// `POST /data-api/api/v1/fetch/rank`: each requested entity's rank within
/// each requested signature.
///
/// **Rank 0 is the most decreased gene and `maxrank - 1` the most increased**,
/// verified 2026-11-07 against `enrich/rank` hits whose direction the API
/// states. It is the gene's position in one signature, which is the quantity
/// `enrich/rank`'s single-gene z-score is a rescaling of.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct SigComFetchRank {
    pub maxrank: u32,
    pub signatures: Vec<SigComSignatureRanks>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct SigComSignatureRanks {
    pub uid: String,
    /// One rank per requested entity, in request order.
    pub ranks: Vec<u32>,
}

/// Parse a `fetch/rank` reply for a single entity and refuse one that is
/// short, or that does not carry exactly one rank for each requested
/// signature.
pub fn parse_fetch_rank(body: &str, requested: &[String]) -> Result<SigComFetchRank, LincsError> {
    let parsed: SigComFetchRank = serde_json::from_str(body)?;
    if parsed.signatures.len() != requested.len() {
        return Err(LincsError::FetchRankShort {
            requested: requested.len(),
            returned: parsed.signatures.len(),
        });
    }
    let mut wanted: std::collections::BTreeSet<&str> =
        requested.iter().map(String::as_str).collect();
    for row in &parsed.signatures {
        if !wanted.remove(row.uid.as_str()) {
            return Err(LincsError::FetchRankMismatch {
                reason: format!("signature {} was not asked for, or came twice", row.uid),
            });
        }
        if row.ranks.len() != 1 {
            return Err(LincsError::FetchRankMismatch {
                reason: format!(
                    "signature {} carries {} ranks for one entity",
                    row.uid,
                    row.ranks.len()
                ),
            });
        }
    }
    Ok(parsed)
}

pub fn parse_signature_ids(body: &str) -> Result<Vec<SigComSignatureId>, LincsError> {
    Ok(serde_json::from_str(body)?)
}

pub mod urls {
    use super::{SIGCOM_DATA_BASE, SIGCOM_METADATA_BASE, SIGNATURE_LIST_LIMIT};

    /// `GET /metadata-api/signatures?filter=...`: the id and perturbagen name
    /// of every chemical perturbation signature in one cell line.
    pub fn chemical_signatures_in_cell_line(cell_line: &str) -> String {
        let filter = serde_json::json!({
            "where": { "meta.cell_line": cell_line, "meta.pert_type": "Chemical" },
            "fields": ["id", "meta.pert_name"],
            "limit": SIGNATURE_LIST_LIMIT,
        })
        .to_string();
        format!(
            "{SIGCOM_METADATA_BASE}/signatures?filter={}",
            urlencoding::encode(&filter)
        )
    }

    /// `POST /data-api/api/v1/fetch/rank`
    pub fn fetch_rank() -> String {
        format!("{SIGCOM_DATA_BASE}/fetch/rank")
    }

    /// Body asking for one entity's rank within each of `signatures`.
    pub fn fetch_rank_body(entity_uuid: &str, signatures: &[String], database: &str) -> String {
        serde_json::json!({
            "entities": [entity_uuid],
            "signatures": signatures,
            "database": database,
        })
        .to_string()
    }

    /// Cache key for one batch of a tissue's `fetch/rank`. It carries a
    /// digest of the batch's signature ids, so a reply is only ever served
    /// for the exact list it answered, even if the listing's order or
    /// contents change between two calls on one date.
    pub fn fetch_rank_cache_key(
        entity_uuid: &str,
        database: &str,
        cell_lines: &[&str],
        signatures: &[String],
    ) -> String {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        for id in signatures {
            h.update(id.as_bytes());
            h.update(b"\n");
        }
        let digest: String = h.finalize()[..8]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        format!(
            "{SIGCOM_DATA_BASE}/fetch/rank#entity={entity_uuid}&db={database}&within={}&n={}&ids={digest}",
            cell_lines.join(","),
            signatures.len()
        )
    }

    /// `GET /metadata-api/entities?filter={"where":{"meta.symbol":"<SYMBOL>"}}`
    pub fn entity_by_symbol(symbol: &str) -> String {
        let filter = serde_json::json!({
            "where": { "meta.symbol": symbol.trim().to_ascii_uppercase() }
        })
        .to_string();
        format!(
            "{SIGCOM_METADATA_BASE}/entities?filter={}",
            urlencoding::encode(&filter)
        )
    }

    /// `POST /data-api/api/v1/enrich/rank`
    pub fn enrich_rank() -> String {
        format!("{SIGCOM_DATA_BASE}/enrich/rank")
    }

    /// JSON body for single-gene rank enrichment against `l1000_cp` (chemical perturbations).
    pub fn enrich_rank_body(entity_uuid: &str, limit: usize, database: &str) -> String {
        serde_json::json!({
            "entities": [entity_uuid],
            "limit": limit,
            "database": database,
        })
        .to_string()
    }

    /// Deterministic cache key for a single-gene rank enrichment POST request.
    pub fn enrich_rank_cache_key(entity_uuid: &str, limit: usize, database: &str) -> String {
        format!("{SIGCOM_DATA_BASE}/enrich/rank#entity={entity_uuid}&limit={limit}&db={database}")
    }

    /// `GET /metadata-api/signatures/<uuid>`
    pub fn signature_by_id(uuid: &str) -> String {
        format!("{SIGCOM_METADATA_BASE}/signatures/{}", uuid.trim())
    }
}

pub fn parse_entities(body: &str) -> Result<Vec<SigComEntity>, LincsError> {
    Ok(serde_json::from_str(body)?)
}

pub fn parse_enrich_rank(body: &str) -> Result<SigComRankResponse, LincsError> {
    Ok(serde_json::from_str(body)?)
}

pub fn parse_signature(body: &str) -> Result<SigComSignature, LincsError> {
    Ok(serde_json::from_str(body)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dr_core::gene::known;

    const SAMPLE_TSV: &str = "\
pr_gene_id\tpr_gene_symbol\tpr_gene_title\tpr_is_lm\tpr_is_bing
780\tDDR1\tdiscoidin domain receptor tyrosine kinase 1\t1\t1
8999\tCDKL2\tcyclin-dependent kinase-like 2\t0\t1
159\tADSS\tadenylosuccinate synthase\t0\t1
6792\tCDKL5\tcyclin-dependent kinase-like 5\t0\t0
";

    #[test]
    fn parses_l1000_tsv_and_resolves_landmark_bing_and_alias_genes() {
        let idx = L1000Index::from_tsv_str(SAMPLE_TSV).unwrap();
        assert_eq!(idx.len(), 4);

        // CDKL2 -> Bing (0, 1)
        let cdkl2 = known::cdkl2().unwrap();
        let (tier, rec) = idx.lookup(&cdkl2);
        assert_eq!(tier, L1000Tier::Bing);
        assert_eq!(rec.unwrap().pr_gene_symbol, "CDKL2");

        // ADSS2 (NCBIGene:159, prev_symbol ADSS) -> Bing (0, 1) even though TSV says ADSS!
        let adss2 = known::adss2().unwrap();
        let (tier_adss2, rec_adss2) = idx.lookup(&adss2);
        assert_eq!(tier_adss2, L1000Tier::Bing);
        assert_eq!(rec_adss2.unwrap().pr_gene_symbol, "ADSS");

        // Also test symbol-based fallback when gene uses Ensembl accession + alias.
        let adss2_ens = GeneRef::new(Accession::ensembl("ENSG00000035687").unwrap(), "ADSS2")
            .with_prior_symbol("ADSS");
        assert_eq!(idx.lookup(&adss2_ens).0, L1000Tier::Bing);

        // CDKL5 -> WeaklyImputed (0, 0)
        let cdkl5 = known::cdkl5().unwrap();
        assert_eq!(idx.lookup(&cdkl5).0, L1000Tier::WeaklyImputed);

        // ADSS1 (absent from L1000) -> WeaklyImputed, None
        let adss1 = known::adss1().unwrap();
        let (tier_adss1, rec_adss1) = idx.lookup(&adss1);
        assert_eq!(tier_adss1, L1000Tier::WeaklyImputed);
        assert!(rec_adss1.is_none());

        // DDR1 -> Landmark (1, 1)
        let ddr1 = GeneRef::new(Accession::ncbi_gene(780).unwrap(), "DDR1");
        assert_eq!(idx.lookup(&ddr1).0, L1000Tier::Landmark);
    }

    #[test]
    fn loads_real_gse92742_gzip_file_on_disk() {
        let root_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join(DEFAULT_GENE_INFO_GZ_PATH);
        let idx = L1000Index::from_gzip_path(&root_path).unwrap();
        assert_eq!(idx.len(), 12328);
        assert_eq!(idx.lookup(&known::cdkl2().unwrap()).0, L1000Tier::Bing);
        assert_eq!(idx.lookup(&known::adss2().unwrap()).0, L1000Tier::Bing);
        assert_eq!(
            idx.lookup(&known::cdkl5().unwrap()).0,
            L1000Tier::WeaklyImputed
        );
    }

    #[test]
    fn rejects_malformed_tsv_rows() {
        assert!(matches!(
            L1000Index::from_tsv_str("bad_row_too_few_cols\tA"),
            Err(LincsError::MalformedTsv { .. })
        ));
        assert!(matches!(
            L1000Index::from_tsv_str("not_a_number\tSYM\ttitle\t0\t1"),
            Err(LincsError::MalformedTsv { .. })
        ));
    }

    #[test]
    fn parses_sigcom_lincs_entities_rank_and_signature() {
        let ent_json = r#"[{"id":"816ac3fa-0f85-4567-b975-a880f5c08eb5","meta":{"symbol":"CDKL2","geneid":"8999","ensemblid":"ENSG00000138769","synonyms":["KKIAMRE"]}}]"#;
        let ents = parse_entities(ent_json).unwrap();
        assert_eq!(ents[0].meta.symbol, "CDKL2");

        let rank_json = r#"{"queryTimeSec":1.65,"results":[{"uuid":"4a6034dd-93cd-5899-902b-197d6da9888a","zscore":1.607,"p-value":0.107,"fdr":0.99,"direction":1,"type":"up"}]}"#;
        let rank = parse_enrich_rank(rank_json).unwrap();
        assert_eq!(rank.results.len(), 1);
        assert_eq!(rank.results[0].direction, 1);

        let sig_json = r#"{"id":"4a6034dd-93cd-5899-902b-197d6da9888a","meta":{"pert_name":"pinitol","pert_dose":"0.125 uM","pert_time":"24 h","cell_line":"PC3","pert_type":"Chemical"}}"#;
        let sig = parse_signature(sig_json).unwrap();
        assert_eq!(sig.meta.pert_name.as_deref(), Some("pinitol"));

        assert!(urls::entity_by_symbol("cdkl2").contains("CDKL2"));
        assert!(urls::enrich_rank().ends_with("/enrich/rank"));
        assert!(urls::enrich_rank_body("u1", 5, "l1000_cp").contains("l1000_cp"));
        assert!(urls::enrich_rank_cache_key("u1", 5, "l1000_cp").contains("limit=5"));
        assert!(urls::signature_by_id("u1").ends_with("/signatures/u1"));
    }

    #[test]
    fn tissue_matched_retrieval_names_neurons_and_muscle_and_nothing_else() {
        // `D-060`: neurons only for brain; progenitors wait on `OQ-26`.
        assert_eq!(tissue_matched_cell_lines(Tissue::Brain), &["NEU"]);
        assert_eq!(
            tissue_matched_cell_lines(Tissue::SkeletalMuscle),
            &["SKB", "SKL"]
        );
        assert!(tissue_matched_cell_lines(Tissue::Kidney).is_empty());

        let url = urls::chemical_signatures_in_cell_line("NEU");
        let decoded = urlencoding::decode(&url).unwrap();
        assert!(decoded.contains(r#""meta.cell_line":"NEU""#));
        assert!(decoded.contains(r#""meta.pert_type":"Chemical""#));
        assert!(decoded.contains(&format!(r#""limit":{SIGNATURE_LIST_LIMIT}"#)));
        assert!(decoded.contains(r#""fields":["id","meta.pert_name"]"#));

        let body = urls::fetch_rank_body("u1", &["s1".into(), "s2".into()], "l1000_cp");
        assert!(body.contains(r#""signatures":["s1","s2"]"#));

        // A key is the exact list of ids: another batch, or the same ids in
        // another order, is another key.
        let ab: Vec<String> = vec!["a".into(), "b".into()];
        let ba: Vec<String> = vec!["b".into(), "a".into()];
        let cd: Vec<String> = vec!["c".into(), "d".into()];
        let k = |s: &[String]| urls::fetch_rank_cache_key("u1", "l1000_cp", &["SKB", "SKL"], s);
        assert_eq!(k(&ab), k(&ab));
        assert_ne!(k(&ab), k(&ba));
        assert_ne!(k(&ab), k(&cd));
        assert!(k(&ab).contains("&within=SKB,SKL&n=2&ids="));

        // Shape of a real reply (2026-11-07), and a row without a name.
        let ids = parse_signature_ids(
            r#"[{"id":"00639703-d25b-5f7f-b7d7-a6fa70b004f6","meta":{"pert_name":"spermidine"}},{"id":"b"}]"#,
        )
        .unwrap();
        assert_eq!(ids[0].meta.pert_name.as_deref(), Some("spermidine"));
        assert_eq!(ids[1].meta.pert_name, None);
    }

    /// `fetch/rank` caps a reply at 4,000 signatures with a 200, so a short
    /// reply is an error and not a smaller answer.
    #[test]
    fn a_short_fetch_rank_reply_is_an_error() {
        let body = r#"{"entities":["90ce97a1-aed4-43db-a9f5-c585287371ed"],"maxrank":12327,"signatures":[{"uid":"13c4388a-4812-5bac-a6a7-99269b2d3162","ranks":[1763]},{"uid":"b23a644c-89d9-503c-9c03-32558c96c7b5","ranks":[12099]}]}"#;
        let asked: Vec<String> = vec![
            "13c4388a-4812-5bac-a6a7-99269b2d3162".into(),
            "b23a644c-89d9-503c-9c03-32558c96c7b5".into(),
        ];
        let ok = parse_fetch_rank(body, &asked).unwrap();
        assert_eq!(ok.maxrank, 12327);
        assert_eq!(ok.signatures[1].ranks, vec![12099]);
        let three = [asked.clone(), vec!["c".into()]].concat();
        assert!(matches!(
            parse_fetch_rank(body, &three),
            Err(LincsError::FetchRankShort {
                requested: 3,
                returned: 2
            })
        ));
    }

    #[test]
    fn a_gene_table_that_cannot_be_read_is_an_io_error_naming_it() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        // Absent, and present but not gzip.
        for name in ["no-such-gene-info.txt.gz", "hgnc_fetch_utrn.json"] {
            let err = L1000Index::from_gzip_path(fixtures.join(name)).unwrap_err();
            assert!(matches!(err, LincsError::Io { .. }), "{name}: {err}");
            assert!(err.to_string().contains(name), "{err}");
        }
        assert!(L1000Index::default().is_empty());
        assert!(!L1000Index::from_tsv_str(SAMPLE_TSV).unwrap().is_empty());
    }

    #[test]
    fn an_enrichment_z_gives_a_sign_and_nothing_else() {
        // The recurring value from `D-033`'s 348 cached hits.
        let rank_json = r#"{"queryTimeSec":1.65,"results":[{"uuid":"4a6034dd-93cd-5899-902b-197d6da9888a","zscore":-1.7319103045625566,"p-value":0.083,"fdr":0.99,"direction":-1,"type":"down"}]}"#;
        let hit = &parse_enrich_rank(rank_json).unwrap().results[0];
        assert_eq!(hit.zscore.raw(), -1.7319103045625566);
        assert!(!hit.zscore.is_up());
        assert!(EnrichmentZ::new(1.607).is_up());
        assert_eq!(hit.direction(), Some(dr_core::evidence::Direction::Down));
    }

    #[test]
    fn direction_comes_from_the_api_fields_and_never_from_the_z() {
        use dr_core::evidence::Direction;
        let hit = |direction: i32, kind: &str, z: f64| SigComRankHit {
            uuid: "u".into(),
            zscore: EnrichmentZ::new(z),
            p_value: None,
            fdr: None,
            direction,
            hit_type: kind.into(),
        };
        assert_eq!(hit(1, "down", -1.7).direction(), Some(Direction::Up));
        assert_eq!(hit(-1, "up", 1.7).direction(), Some(Direction::Down));
        assert_eq!(hit(0, "up", -1.7).direction(), Some(Direction::Up));
        assert_eq!(hit(0, "down", 1.7).direction(), Some(Direction::Down));
        assert_eq!(
            hit(0, "", 1.7).direction(),
            None,
            "a positive z with no stated direction is not a direction"
        );
    }

    #[test]
    fn fetch_rank_posts_to_the_data_api() {
        assert_eq!(
            urls::fetch_rank(),
            "https://maayanlab.cloud/sigcom-lincs/data-api/api/v1/fetch/rank"
        );
    }

    /// The right row count is not enough: every row must be a signature that
    /// was asked for, once, with one rank.
    #[test]
    fn a_fetch_rank_reply_that_does_not_match_the_request_is_an_error() {
        let asked: Vec<String> = vec!["s1".into(), "s2".into()];
        for body in [
            r#"{"maxrank":10,"signatures":[{"uid":"s1","ranks":[1]},{"uid":"other","ranks":[2]}]}"#,
            r#"{"maxrank":10,"signatures":[{"uid":"s1","ranks":[1]},{"uid":"s1","ranks":[2]}]}"#,
            r#"{"maxrank":10,"signatures":[{"uid":"s1","ranks":[1]},{"uid":"s2","ranks":[]}]}"#,
        ] {
            assert!(
                matches!(
                    parse_fetch_rank(body, &asked),
                    Err(LincsError::FetchRankMismatch { .. })
                ),
                "{body}"
            );
        }
    }
}
