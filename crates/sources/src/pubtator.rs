//! PubTator 3 client.
//!
//! Why this source leads Engine L: its extracted relations are *typed and
//! directional*. Most literature tooling gives you co-occurrence; PubTator
//! distinguishes STIMULATE from INHIBIT from CAUSE.
//!
//! # The limit that shapes the design
//!
//! The relations endpoint returns `publications` as a **count, not a list of
//! PMIDs**. Verified against the live API on 2026-10-17: a relation object is
//! `{type, source, target, publications}` where `publications` is a number.
//!
//! So a relation can establish *that* a directional claim is supported and by
//! roughly how much, but it cannot supply a citation. It is therefore a
//! [`dr_core::Provenance::Database`] claim and never a `Primary` one, and it
//! cannot on its own fill slot 2 of the candidate contract. Reaching a citation
//! requires a follow-up search for the supporting papers. [`Relation`] has no
//! method that produces a `Primary` provenance; that is deliberate.

use dr_core::evidence::Direction;
use dr_core::gene::GeneRef;
use dr_core::ids::{Accession, IdError};
use dr_core::provenance::DbSource;
use dr_core::{ClaimType, Provenance};
use serde::{Deserialize, Serialize};

pub const API_ROOT: &str = "https://www.ncbi.nlm.nih.gov/research/pubtator3-api";

#[derive(Debug, thiserror::Error)]
pub enum PubTatorError {
    #[error("malformed JSON from PubTator: {0}")]
    Json(#[from] serde_json::Error),
    #[error("entity handle {0:?} is not of the form @BIOTYPE_NAME")]
    MalformedHandle(String),
    #[error("entity is not an NCBI gene (db={db:?}), cannot become a GeneRef")]
    NotAnNcbiGene { db: String },
    #[error("bad accession: {0}")]
    Accession(#[from] IdError),
    /// A BioC annotation claims a span that is not inside its own passage.
    #[error(
        "PMID {pmid}: annotation {mention:?} reports offset {offset}, before its passage at {passage_offset}"
    )]
    OffsetOutsidePassage {
        pmid: u32,
        offset: usize,
        passage_offset: usize,
        mention: String,
    },
    /// The recorded mention text is not what sits at the recorded offset. Never
    /// repaired or skipped: see [`crate::bioc`] for why a silent mismatch is
    /// the worst available outcome.
    #[error("PMID {pmid}: annotation {mention:?} is not at offset {offset}; found {found:?}")]
    AnnotationOffsetMismatch {
        pmid: u32,
        mention: String,
        offset: usize,
        found: String,
    },
}

/// A PubTator entity handle, e.g. `@GENE_CDKL2`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityId(String);

impl EntityId {
    pub fn parse(raw: impl Into<String>) -> Result<Self, PubTatorError> {
        let raw = raw.into();
        if !raw.starts_with('@') || !raw[1..].contains('_') {
            return Err(PubTatorError::MalformedHandle(raw));
        }
        Ok(Self(raw))
    }

    /// Build the handle for a gene symbol, e.g. `gene("CDKL2")` -> `@GENE_CDKL2`.
    pub fn gene(symbol: &str) -> Self {
        Self(format!("@GENE_{}", symbol.to_ascii_uppercase()))
    }

    /// Build a chemical handle from a name **already in PubTator's own
    /// casing**, which in practice means one that came back from
    /// [`urls::autocomplete`].
    ///
    /// These handles are case-sensitive and PubTator's casing is not
    /// predictable from the name: `@CHEMICAL_Nabumetone` returns PMID 22028826
    /// and `@CHEMICAL_nabumetone` returns **nothing**, with a 200 and an empty
    /// result list. A guessed casing therefore fails exactly like a literature
    /// that reports nothing, which is the defect class in `D-023` — "I could
    /// not fetch it" is not evidence about what exists. This constructor used
    /// to lower-case its argument and so could not match any chemical at all.
    ///
    /// Prefer [`EntityHit::entity_id`]: resolve the name, then use the handle
    /// the API returned. Gene symbols are safe to construct because HGNC
    /// symbols are upper-case by definition, which is why [`Self::gene`] has
    /// no such warning.
    pub fn chemical_in_pubtator_casing(name: &str) -> Self {
        Self(format!("@CHEMICAL_{}", name.trim()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The biotype segment, e.g. `GENE`.
    pub fn biotype(&self) -> &str {
        let rest = &self.0[1..];
        rest.split_once('_').map(|(b, _)| b).unwrap_or(rest)
    }
}

/// One hit from `/entity/autocomplete/`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct EntityHit {
    #[serde(rename = "_id")]
    pub id: String,
    pub biotype: String,
    pub db_id: String,
    pub db: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub r#match: String,
}

impl EntityHit {
    /// This entity's handle, in PubTator's own casing, for use in a
    /// `relations:` query.
    ///
    /// The only safe way to obtain a chemical handle — see
    /// [`EntityId::chemical_in_pubtator_casing`].
    pub fn entity_id(&self) -> Result<EntityId, PubTatorError> {
        EntityId::parse(self.id.clone())
    }

    /// Bridge to the core gene type.
    ///
    /// Only succeeds for NCBI gene entities, because invariant 3 requires an
    /// accession and a PubTator name alone is a symbol, not identity.
    pub fn to_gene_ref(&self) -> Result<GeneRef, PubTatorError> {
        if self.db != "ncbi_gene" {
            return Err(PubTatorError::NotAnNcbiGene {
                db: self.db.clone(),
            });
        }
        let id: u32 = self
            .db_id
            .parse()
            .map_err(|_| PubTatorError::NotAnNcbiGene {
                db: self.db.clone(),
            })?;
        Ok(GeneRef::new(Accession::ncbi_gene(id)?, &self.name))
    }
}

/// PubTator's relation vocabulary.
///
/// Unknown values are preserved rather than dropped: the vocabulary can grow,
/// and silently discarding a relation type would look like absence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum RelationType {
    Associate,
    Cause,
    Compare,
    Cotreat,
    DrugInteract,
    Inhibit,
    Interact,
    NegativeCorrelate,
    PositiveCorrelate,
    Prevent,
    Stimulate,
    Treat,
    Other(String),
}

impl From<String> for RelationType {
    fn from(s: String) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "associate" => Self::Associate,
            "cause" => Self::Cause,
            "compare" => Self::Compare,
            "cotreat" => Self::Cotreat,
            "drug_interact" => Self::DrugInteract,
            "inhibit" => Self::Inhibit,
            "interact" => Self::Interact,
            "negative_correlate" => Self::NegativeCorrelate,
            "positive_correlate" => Self::PositiveCorrelate,
            "prevent" => Self::Prevent,
            "stimulate" => Self::Stimulate,
            "treat" => Self::Treat,
            _ => Self::Other(s),
        }
    }
}

impl From<RelationType> for String {
    fn from(r: RelationType) -> String {
        match r {
            RelationType::Associate => "associate".into(),
            RelationType::Cause => "cause".into(),
            RelationType::Compare => "compare".into(),
            RelationType::Cotreat => "cotreat".into(),
            RelationType::DrugInteract => "drug_interact".into(),
            RelationType::Interact => "interact".into(),
            RelationType::Inhibit => "inhibit".into(),
            RelationType::NegativeCorrelate => "negative_correlate".into(),
            RelationType::PositiveCorrelate => "positive_correlate".into(),
            RelationType::Prevent => "prevent".into(),
            RelationType::Stimulate => "stimulate".into(),
            RelationType::Treat => "treat".into(),
            RelationType::Other(s) => s,
        }
    }
}

impl RelationType {
    /// Which way this relation pushes, when it implies a direction at all.
    ///
    /// `Associate` and `Interact` deliberately return `None`: an undirected
    /// association is the exact failure mode that put clozapine at #1 for
    /// epilepsy. Direction has to be asserted, not assumed.
    pub fn direction(&self) -> Option<Direction> {
        match self {
            Self::Stimulate | Self::PositiveCorrelate => Some(Direction::Up),
            Self::Inhibit | Self::NegativeCorrelate => Some(Direction::Down),
            _ => None,
        }
    }

    pub fn claim_type(&self) -> ClaimType {
        match self {
            Self::Stimulate | Self::Inhibit | Self::PositiveCorrelate | Self::NegativeCorrelate => {
                ClaimType::RegulatesExpressionOf
            }
            Self::Cause => ClaimType::CausesPhenotype,
            Self::Treat | Self::Prevent => ClaimType::TreatsPhenotype,
            other => ClaimType::Other(String::from(other.clone())),
        }
    }
}

/// One object from `/relations`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Relation {
    #[serde(rename = "type")]
    pub relation: RelationType,
    pub source: String,
    pub target: String,
    /// **A count of supporting publications, not their identifiers.**
    ///
    /// The relations endpoint does not return PMIDs. Treat this as strength of
    /// support, never as a citation.
    pub publications: u32,
}

impl Relation {
    pub fn direction(&self) -> Option<Direction> {
        self.relation.direction()
    }

    pub fn claim_type(&self) -> ClaimType {
        self.relation.claim_type()
    }

    /// Provenance for this relation: a dated database read.
    ///
    /// There is deliberately no `to_primary` here. A relation carries a support
    /// count, not a citation, so promoting it to a cited claim requires
    /// actually retrieving the papers.
    pub fn provenance(
        &self,
        query_url: &str,
        queried: chrono::DateTime<chrono::Utc>,
    ) -> Provenance {
        Provenance::database(DbSource::PubTator, query_url, queried)
    }

    /// Whether this relation alone could fill slot 2. It cannot.
    pub fn can_fill_compound_to_target_slot(&self) -> bool {
        false
    }

    /// Whichever endpoint of `(source, target)` is not `queried`.
    ///
    /// In PubTator `/relations?e1=@GENE_X`, `@GENE_X` appears as `target` when
    /// a chemical acts on the gene and as `source` when the gene acts on
    /// something else. If both endpoints match (self-relation), returns `target`.
    pub fn other_endpoint<'a>(&'a self, queried: &EntityId) -> &'a str {
        if self.source.eq_ignore_ascii_case(queried.as_str()) {
            &self.target
        } else {
            &self.source
        }
    }
}

/// Page of results from `/search/` — Step 2 of Engine L.
///
/// Unlike `/relations`, which returns only a publication count (D-013),
/// `/search/` returns the actual supporting articles with real [`Pmid`]s and
/// highlighted sentences.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct SearchResponse {
    pub results: Vec<SearchHit>,
    #[serde(default)]
    pub count: u32,
    #[serde(default)]
    pub page_size: u32,
    #[serde(default)]
    pub current: u32,
    #[serde(default)]
    pub total_pages: u32,
}

fn null_to_default<'de, D, T>(de: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(de)?.unwrap_or_default())
}

/// One cited article returned by `/search/`.
///
/// `pmid` deserializes directly into [`dr_core::Pmid`], so a zero or missing
/// PMID fails deserialization rather than entering the pipeline.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct SearchHit {
    pub pmid: dr_core::Pmid,
    #[serde(default, deserialize_with = "null_to_default")]
    pub title: String,
    #[serde(default, deserialize_with = "null_to_default")]
    pub journal: String,
    #[serde(default, deserialize_with = "null_to_default")]
    pub authors: Vec<String>,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub doi: Option<String>,
    /// PubMed Central identifier, when the article is in PMC.
    ///
    /// This field was in every response and in none of our structs until
    /// 2026-10-30 (`D-041`), which is the same defect class as `D-038` with the
    /// sign reversed: there the struct named a key the API never sends, here the
    /// API sent a key the struct never named. It is the one field that says
    /// whether full text — and therefore any effect size at all — is reachable
    /// for this paper. Measured: 666 of 4,134 distinct cached PMIDs (16.1%).
    #[serde(default)]
    pub pmcid: Option<String>,
    /// Highlighted sentence(s) containing PubTator's inline entity tags, e.g.
    /// `@<m>CHEMICAL_Metformin</m> @CHEMICAL_MESH:D008687 @@@metformin@@@`.
    ///
    /// **This is one query-matched sentence, and when the paper is in PMC it is
    /// drawn from the full text rather than the abstract.** PMID 22028826's
    /// highlight is "Nabumetone treatment resulted in a 1.2-fold increase in
    /// utrophin protein", a sentence that appears nowhere in the abstract. So a
    /// magnitude found here is real but un-attributable: the surrounding
    /// clause, the measurand and the comparator are all outside the snippet,
    /// and the same paper reports 1.8-fold for mRNA and 3.5-fold for the
    /// promoter. Use [`crate::bioc`] to extract; use this only to rank.
    #[serde(default, deserialize_with = "null_to_default")]
    pub text_hl: String,
}

impl SearchHit {
    /// Construct [`Provenance::Primary`] bound to this paper's PMID.
    ///
    /// This is the bridge that [`Relation`] deliberately lacks: only after
    /// retrieving the actual paper via `/search/` do we hold a verified [`dr_core::Pmid`].
    pub fn primary_provenance(&self, locus: Option<String>) -> Provenance {
        Provenance::primary(self.pmid, locus)
    }

    /// Strip PubTator's inline `@<m>...</m> @ID @@@surface@@@` markup down to
    /// readable prose (`surface`).
    pub fn clean_snippet(&self) -> String {
        clean_pubtator_markup(&self.text_hl)
    }

    /// Extract `(surface_symbol, Accession::NcbiGene)` pairs embedded by
    /// PubTator in `text_hl`, e.g. `@<m>GENE_ADSS2</m> @GENE_159 @@@ADSS@@@`
    /// -> `("ADSS", NcbiGene(159))`.
    ///
    /// Useful for Layer 3 isoform checking: even when a paper's text writes
    /// `"ADSS"`, PubTator often tags the specific NCBI Gene ID alongside it.
    pub fn mentioned_ncbi_genes(&self) -> Vec<(String, Accession)> {
        extract_ncbi_genes(&self.text_hl)
    }
}

/// Convert PubTator inline markup (`@<m>TAG</m> @ID @@@text@@@` or
/// `@TAG @ID @@@text@@@`) into plain `text`.
fn clean_pubtator_markup(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(at_idx) = rest.find('@') {
        // Check whether this `@` starts an annotation span ending in `@@@...@@@`.
        let after_at = &rest[at_idx..];
        if let Some(open_triple) = after_at.find("@@@") {
            let prefix = &after_at[..open_triple];
            // A valid tag prefix before `@@@` only contains `@` tokens and spaces,
            // not sentence punctuation or long prose.
            let looks_like_tag = !prefix.is_empty()
                && prefix.len() < 120
                && prefix.split_whitespace().all(|tok| tok.starts_with('@'));
            if looks_like_tag {
                let after_open = &after_at[open_triple + 3..];
                if let Some(close_triple) = after_open.find("@@@") {
                    out.push_str(&rest[..at_idx]);
                    out.push_str(&after_open[..close_triple]);
                    rest = &after_open[close_triple + 3..];
                    continue;
                }
            }
        }
        // Not a well-formed annotation; emit the `@` and advance.
        out.push_str(&rest[..=at_idx]);
        rest = &rest[at_idx + 1..];
    }
    out.push_str(rest);
    out
}

/// Extract `(@GENE_<number> ... @@@<surface>@@@)` mentions from `text_hl`.
fn extract_ncbi_genes(input: &str) -> Vec<(String, Accession)> {
    let mut out = Vec::new();
    let mut rest = input;
    while let Some(pos) = rest.find("@GENE_") {
        let after = &rest[pos + "@GENE_".len()..];
        let digits_len = after.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits_len > 0 {
            if let Ok(id) = after[..digits_len].parse::<u32>() {
                if let Ok(acc) = Accession::ncbi_gene(id) {
                    let after_id = &after[digits_len..];
                    if let Some(open) = after_id.find("@@@") {
                        // Ensure no other `@GENE_` intervened before `@@@`.
                        if !after_id[..open].contains("@GENE_") {
                            let surface_part = &after_id[open + 3..];
                            if let Some(close) = surface_part.find("@@@") {
                                let surface = surface_part[..close].to_string();
                                let pair = (surface, acc);
                                if !out.contains(&pair) {
                                    out.push(pair);
                                }
                            }
                        }
                    }
                }
            }
        }
        rest = after;
    }
    out
}

/// URL construction. Kept separate from transport so it is testable offline.
pub mod urls {
    use super::{API_ROOT, EntityId, Relation};

    pub fn autocomplete(query: &str, limit: u32) -> String {
        format!(
            "{API_ROOT}/entity/autocomplete/?query={}&limit={limit}",
            urlencoding::encode(query)
        )
    }

    /// Relations where `e1` is one endpoint. `relation_type` and `e2` narrow it.
    pub fn relations(e1: &EntityId, relation_type: Option<&str>, e2: Option<&EntityId>) -> String {
        let mut u = format!(
            "{API_ROOT}/relations?e1={}",
            urlencoding::encode(e1.as_str())
        );
        if let Some(t) = relation_type {
            u.push_str(&format!("&type={}", urlencoding::encode(t)));
        }
        if let Some(e) = e2 {
            u.push_str(&format!("&e2={}", urlencoding::encode(e.as_str())));
        }
        u
    }

    /// Free-text or structured-syntax search returning cited [`super::SearchHit`]s.
    pub fn search(text: &str, page: Option<u32>) -> String {
        let mut u = format!("{API_ROOT}/search/?text={}", urlencoding::encode(text));
        if let Some(p) = page {
            u.push_str(&format!("&page={p}"));
        }
        u
    }

    /// Annotated article text for a set of PMIDs.
    ///
    /// `full` asks for the PMC body as well as the title and abstract. It is
    /// the difference between 60 candidate effect statements across 4,134
    /// papers and 72 across 101 of them (`D-041`), because an abstract states
    /// a direction and the body carries the number: PMID 22028826's abstract
    /// says nabumetone "is able to upregulate endogenous utrophin mRNA and
    /// protein" and never says by how much.
    ///
    /// `pmcids=` is **not** an accepted parameter — the API answers
    /// `["pmids is a mandatory parameter."]` with a 400. Address a PMC article
    /// by its PMID.
    pub fn export_biocjson(pmids: &[dr_core::Pmid], full: bool) -> String {
        let ids = pmids
            .iter()
            .map(|p| p.get().to_string())
            .collect::<Vec<_>>()
            .join(",");
        let mut u = format!("{API_ROOT}/publications/export/biocjson?pmids={ids}");
        if full {
            u.push_str("&full=true");
        }
        u
    }

    /// Step-2 URL that resolves a [`Relation`]'s publication count into actual
    /// [`super::SearchHit`] citations.
    pub fn search_relation(rel: &Relation, page: Option<u32>) -> String {
        let rel_type = String::from(rel.relation.clone());
        let expr = format!("relations:{rel_type}|{}|{}", rel.source, rel.target);
        search(&expr, page)
    }

    /// Search for papers supporting a relation between `e1` and `e2`.
    /// When `relation_type` is `None`, queries `ANY`.
    pub fn search_pair(
        e1: &EntityId,
        e2: &EntityId,
        relation_type: Option<&str>,
        page: Option<u32>,
    ) -> String {
        let kind = relation_type.unwrap_or("ANY");
        let expr = format!("relations:{kind}|{}|{}", e1.as_str(), e2.as_str());
        search(&expr, page)
    }
}

/// Parse an autocomplete response body.
pub fn parse_entities(body: &str) -> Result<Vec<EntityHit>, PubTatorError> {
    Ok(serde_json::from_str(body)?)
}

/// Parse a relations response body.
pub fn parse_relations(body: &str) -> Result<Vec<Relation>, PubTatorError> {
    Ok(serde_json::from_str(body)?)
}

/// Parse a `/search/` response body into cited [`SearchHit`]s.
pub fn parse_search(body: &str) -> Result<SearchResponse, PubTatorError> {
    Ok(serde_json::from_str(body)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dr_core::EvidenceTier;
    use dr_core::ids::{Accession, Pmid};

    /// Transcribed from the live API on 2026-10-17 (field names and values
    /// verified against `/entity/autocomplete/?query=CDKL2`).
    const AUTOCOMPLETE: &str = r#"[
      {"_id":"@GENE_CDKL2","biotype":"gene","db_id":"8999","db":"ncbi_gene",
       "name":"CDKL2","description":"All Species","match":"Matched on name <m>CDKL2</m>"}
    ]"#;

    /// Transcribed from the live API on 2026-10-17 (`/relations?e1=@GENE_CDKL2`).
    const RELATIONS: &str = r#"[
      {"type":"associate","source":"@GENE_CDKL2","target":"@GENE_CD4","publications":24}
    ]"#;

    /// Transcribed from the live API on 2026-10-18
    /// (`/search/?text=relations:positive_correlate|@CHEMICAL_Metformin|@GENE_ADSS`).
    const SEARCH_CHENG_2022: &str = r#"{
      "results": [{
        "_id": "36058289",
        "pmid": 36058289,
        "title": "Metformin alleviates long-term high-fructose diet-induced skeletal muscle insulin resistance in rats by regulating purine nucleotide cycle.",
        "journal": "Eur J Pharmacol",
        "authors": ["Cheng J", "Xu L", "Yu Q", "Lin G", "Ma X", "Li M", "Guan F", "Liu Y", "Huang X", "Xie J", "Chen J", "Su Z", "Li Y"],
        "date": "2022-10-15T00:00:00Z",
        "doi": "10.1016/j.ejphar.2022.175234",
        "text_hl": "Therefore, we proposed a novel mechanism that @<m>CHEMICAL_Metformin</m> @CHEMICAL_MESH:D008687 @@@metformin@@@ activated @GENE_PRKAA2 @GENE_78975 @@@AMPK@@@ via increasing @CHEMICAL_Adenosine_Monophosphate @CHEMICAL_MESH:D000249 @@@AMP@@@ by regulating the expression of @GENE_AMPD1 @GENE_25028 @@@AMPD1@@@ and @<m>GENE_ADSS</m> @GENE_289276 @@@ADSS@@@ in PNC pathway."
      }],
      "page_size": 10,
      "current": 1,
      "count": 1,
      "total_pages": 1
    }"#;

    /// Transcribed from the live API on 2026-10-18
    /// (`/search/?text=relations:ANY|@GENE_CDKL5|@GENE_CDKL2`).
    const SEARCH_SILVESTRE_2024: &str = r#"{
      "results": [{
        "_id": "38326557",
        "pmid": 38326557,
        "title": "Cell type-specific expression, regulation and compensation of CDKL5 activity in mouse brain.",
        "journal": "Mol Psychiatry",
        "authors": ["Silvestre M", "Dempster K", "Mihaylov SR", "Claxton S", "Ultanir SK"],
        "date": "2024-02-08T00:00:00Z",
        "doi": "10.1038/s41380-024-02434-7",
        "text_hl": "We then generated @<m>GENE_CDKL5</m> @GENE_382253 @@@Cdkl5@@@/@<m>GENE_CDKL2</m> @GENE_53886 @@@Cdkl2@@@ dual knockout @SPECIES_10090 @@@mice@@@ to directly test if @<m>GENE_CDKL2</m> @GENE_53886 @@@CDKL2@@@ phosphorylates EB2 in vivo and found that @<m>GENE_CDKL2</m> @GENE_53886 @@@CDKL2@@@ phosphorylates @<m>GENE_CDKL5</m> @GENE_382253 @@@CDKL5@@@ substrates in the brain. "
      }],
      "page_size": 10,
      "current": 1,
      "count": 1,
      "total_pages": 1
    }"#;

    #[test]
    fn autocomplete_parses_and_bridges_to_a_gene_ref() {
        let hits = parse_entities(AUTOCOMPLETE).unwrap();
        assert_eq!(hits.len(), 1);
        let g = hits[0].to_gene_ref().unwrap();
        assert_eq!(g.symbol(), "CDKL2");
        assert_eq!(g.accession(), &Accession::NcbiGene(8999));
    }

    #[test]
    fn a_non_gene_entity_cannot_become_a_gene_ref() {
        let body = r#"[{"_id":"@VARIANT_rs6821144","biotype":"variant","db_id":"rs6821144",
                        "db":"litvar","name":"rs6821144","description":"CDKL2 (human)"}]"#;
        let hits = parse_entities(body).unwrap();
        assert!(matches!(
            hits[0].to_gene_ref(),
            Err(PubTatorError::NotAnNcbiGene { .. })
        ));
    }

    #[test]
    fn relations_parse_with_publications_as_a_count() {
        let rels = parse_relations(RELATIONS).unwrap();
        assert_eq!(rels[0].publications, 24);
        assert_eq!(rels[0].relation, RelationType::Associate);
    }

    #[test]
    fn a_relation_can_never_fill_slot_two() {
        let rels = parse_relations(RELATIONS).unwrap();
        assert!(!rels[0].can_fill_compound_to_target_slot());
        let p = rels[0].provenance("https://example.invalid", chrono::Utc::now());
        assert_eq!(p.tier(), EvidenceTier::Database);
    }

    #[test]
    fn other_endpoint_returns_the_partner_entity() {
        let rel = Relation {
            relation: RelationType::PositiveCorrelate,
            source: "@CHEMICAL_Metformin".into(),
            target: "@GENE_ADSS".into(),
            publications: 1,
        };
        assert_eq!(
            rel.other_endpoint(&EntityId::gene("ADSS")),
            "@CHEMICAL_Metformin"
        );
        assert_eq!(
            rel.other_endpoint(&EntityId::parse("@CHEMICAL_Metformin").unwrap()),
            "@GENE_ADSS"
        );
    }

    #[test]
    fn search_resolves_metformin_adss_relation_to_cheng_2022_pmid() {
        let resp = parse_search(SEARCH_CHENG_2022).unwrap();
        assert_eq!(resp.count, 1);
        let hit = &resp.results[0];
        assert_eq!(hit.pmid, Pmid::new(36058289).unwrap());
        assert_eq!(hit.primary_provenance(None).tier(), EvidenceTier::Primary);
        assert_eq!(
            hit.clean_snippet(),
            "Therefore, we proposed a novel mechanism that metformin activated AMPK via increasing AMP by regulating the expression of AMPD1 and ADSS in PNC pathway."
        );
        let genes = hit.mentioned_ncbi_genes();
        assert_eq!(
            genes,
            vec![
                ("AMPK".into(), Accession::NcbiGene(78975)),
                ("AMPD1".into(), Accession::NcbiGene(25028)),
                ("ADSS".into(), Accession::NcbiGene(289276)),
            ]
        );
    }

    #[test]
    fn search_resolves_cdkl5_cdkl2_relation_to_silvestre_2024_pmid() {
        let resp = parse_search(SEARCH_SILVESTRE_2024).unwrap();
        let hit = &resp.results[0];
        assert_eq!(hit.pmid, Pmid::new(38326557).unwrap());
        assert!(
            hit.clean_snippet()
                .contains("CDKL2 phosphorylates CDKL5 substrates in the brain.")
        );
    }

    #[test]
    fn search_rejects_a_zero_pmid_at_parse_time() {
        let bad = r#"{"results":[{"pmid":0,"title":"fabricated"}]}"#;
        assert!(parse_search(bad).is_err());
    }

    #[test]
    fn search_relation_url_encodes_pipes_and_at_signs() {
        let rel = Relation {
            relation: RelationType::PositiveCorrelate,
            source: "@CHEMICAL_Metformin".into(),
            target: "@GENE_ADSS".into(),
            publications: 1,
        };
        let u = urls::search_relation(&rel, None);
        assert!(
            u.contains("relations%3Apositive_correlate%7C%40CHEMICAL_Metformin%7C%40GENE_ADSS"),
            "got {u}"
        );
    }

    #[test]
    fn undirected_relations_report_no_direction() {
        // The clozapine failure mode: association is not direction.
        assert_eq!(RelationType::Associate.direction(), None);
        assert_eq!(RelationType::Interact.direction(), None);
        assert_eq!(RelationType::Stimulate.direction(), Some(Direction::Up));
        assert_eq!(RelationType::Inhibit.direction(), Some(Direction::Down));
        assert_eq!(
            RelationType::PositiveCorrelate.direction(),
            Some(Direction::Up)
        );
    }

    #[test]
    fn unknown_relation_types_are_preserved_not_dropped() {
        let body = r#"[{"type":"brand_new_thing","source":"@GENE_A","target":"@GENE_B","publications":1}]"#;
        let rels = parse_relations(body).unwrap();
        assert_eq!(
            rels[0].relation,
            RelationType::Other("brand_new_thing".into())
        );
        assert_eq!(rels[0].direction(), None);
    }

    #[test]
    fn entity_handles_round_trip() {
        assert_eq!(EntityId::gene("cdkl2").as_str(), "@GENE_CDKL2");
        assert_eq!(EntityId::gene("CDKL2").biotype(), "GENE");
        assert!(EntityId::parse("GENE_CDKL2").is_err(), "needs the @");
        assert!(EntityId::parse("@GENECDKL2").is_err(), "needs the _");
        assert!(EntityId::parse("@GENE_CDKL2").is_ok());
    }

    #[test]
    fn urls_encode_the_at_sign() {
        let u = urls::relations(&EntityId::gene("CDKL2"), Some("stimulate"), None);
        assert!(u.contains("e1=%40GENE_CDKL2"), "got {u}");
        assert!(u.contains("type=stimulate"), "got {u}");
        assert!(!u.contains("e2="));
    }

    #[test]
    fn claim_types_map_regulation_and_causation_apart() {
        assert_eq!(
            RelationType::Stimulate.claim_type(),
            ClaimType::RegulatesExpressionOf
        );
        assert_eq!(RelationType::Cause.claim_type(), ClaimType::CausesPhenotype);
        assert_eq!(RelationType::Treat.claim_type(), ClaimType::TreatsPhenotype);
        assert_eq!(
            RelationType::Associate.claim_type(),
            ClaimType::Other("associate".into())
        );

        let all = [
            "associate",
            "cause",
            "compare",
            "cotreat",
            "drug_interact",
            "inhibit",
            "interact",
            "negative_correlate",
            "positive_correlate",
            "prevent",
            "stimulate",
            "treat",
            "custom_rel",
        ];
        for s in all {
            let rt = RelationType::from(s.to_string());
            assert_eq!(String::from(rt), s);
        }

        // The casing is carried through verbatim. It used to be lower-cased,
        // which made every chemical relation query return an empty 200:
        // `@CHEMICAL_Nabumetone` finds PMID 22028826 and
        // `@CHEMICAL_nabumetone` finds nothing.
        let chem = EntityId::chemical_in_pubtator_casing("Metformin");
        assert_eq!(chem.as_str(), "@CHEMICAL_Metformin");
        let u2 = urls::relations(
            &EntityId::gene("ADSS"),
            Some("positive_correlate"),
            Some(&chem),
        );
        assert!(u2.contains("e2=%40CHEMICAL_Metformin"));
    }

    #[test]
    fn a_resolved_entity_hands_back_its_own_handle() {
        // The only safe source of a chemical handle is the API's own answer.
        let body = r#"[{"_id":"@CHEMICAL_Nabumetone","biotype":"chemical",
            "db_id":"D000077430","db":"mesh","name":"Nabumetone"}]"#;
        let hits = parse_entities(body).expect("parses");
        assert_eq!(
            hits[0].entity_id().expect("a handle").as_str(),
            "@CHEMICAL_Nabumetone"
        );
    }

    #[test]
    fn a_gene_entity_whose_id_is_not_a_number_is_not_a_gene_ref() {
        // `ncbi_gene` with a non-numeric id cannot be an accession, so it is
        // refused rather than turned into a symbol-only gene (invariant 3).
        let body = AUTOCOMPLETE.replace(r#""db_id":"8999""#, r#""db_id":"CDKL2""#);
        let hit = &parse_entities(&body).unwrap()[0];
        match hit.to_gene_ref() {
            Err(PubTatorError::NotAnNcbiGene { db }) => assert_eq!(db, "ncbi_gene"),
            other => panic!("expected NotAnNcbiGene, got {other:?}"),
        }
    }

    #[test]
    fn a_relation_reports_its_types_claim() {
        let rel = &parse_relations(RELATIONS).unwrap()[0];
        assert_eq!(rel.claim_type(), rel.relation.claim_type());
    }

    /// `text_hl` highlights as the live search endpoint sent them (cached
    /// 2026-10-18 and 2026-10-22): one cut off inside a tag, one whose last
    /// annotation is never closed, and one that tags FOXA2's id twice in a
    /// row.
    const HL_CUT_IN_A_TAG: &str =
        "These findings suggest that @<m>CHEMICAL_Tunicamycin</m> @CHEMICAL_MESH:";
    const HL_UNCLOSED: &str = "@<m>GENE_CDKL2</m> @GENE_8999 @@@p56@@@/@GENE_LYN @GENE_4067 @@@p53lyn@@@ @GENE_TXK @GENE_7294 @@@tyrosine kinase@@@ activation in mammalian cells treated with @<m>CHEMICAL_Mitomycin</m> @CHEMICAL_MESH:D016685 @@@mitomycin C";
    const HL_REPEATED_ID: &str = "The protein expression of @GENE_NOD1 @GENE_781426 @@@NOD1@@@, p-@<m>GENE_NFKBIA</m> @GENE_282291 @@@IkappaBalpha@@@, p-NF-kappaB/p-@GENE_SYT1 @GENE_281511 @@@p65@@@, LC3-II, @GENE_ATG5 @GENE_532686 @@@ATG5@@@, and @GENE_BECN1 @GENE_527278 @@@beclin 1@@@ were significantly upregulated and that of @GENE_SQSTM1 @GENE_338045 @@@SQSTM1@@@/p62, p-@GENE_MTOR @GENE_100139219 @@@mTOR@@@, and @GENE_503580 @GENE_503580 @@@FOXA2@@@ were significantly downregulated in response to @<m>CHEMICAL_GGMDA</m> @CHEMICAL_MESH:C034331 @@@iE-DAP@@@. ";

    #[test]
    fn malformed_markup_is_kept_as_written_rather_than_dropped() {
        // A highlight cut off mid-tag has no annotation to resolve; every
        // character survives, so nothing is silently removed from a quote.
        assert_eq!(clean_pubtator_markup(HL_CUT_IN_A_TAG), HL_CUT_IN_A_TAG);
        let cleaned = clean_pubtator_markup(HL_UNCLOSED);
        assert!(
            cleaned.starts_with("p56/p53lyn tyrosine kinase activation in mammalian cells"),
            "{cleaned}"
        );
        assert!(cleaned.ends_with("@@@mitomycin C"), "{cleaned}");
        assert_eq!(clean_pubtator_markup("a@b.example"), "a@b.example");
    }

    #[test]
    fn a_gene_id_is_read_only_from_its_own_annotation() {
        let genes = extract_ncbi_genes(HL_REPEATED_ID);
        let ids: Vec<(&str, Accession)> =
            genes.iter().map(|(s, a)| (s.as_str(), a.clone())).collect();
        assert_eq!(
            ids,
            vec![
                ("NOD1", Accession::NcbiGene(781426)),
                ("IkappaBalpha", Accession::NcbiGene(282291)),
                ("p65", Accession::NcbiGene(281511)),
                ("ATG5", Accession::NcbiGene(532686)),
                ("beclin 1", Accession::NcbiGene(527278)),
                ("SQSTM1", Accession::NcbiGene(338045)),
                ("mTOR", Accession::NcbiGene(100139219)),
                ("FOXA2", Accession::NcbiGene(503580)),
            ],
            "FOXA2 once, though its id is tagged twice"
        );
        // An id with no annotation after it, and one too large for an id.
        assert!(extract_ncbi_genes("@GENE_8999 and nothing else").is_empty());
        assert!(extract_ncbi_genes("@GENE_99999999999 @@@X@@@").is_empty());
        assert!(extract_ncbi_genes("@GENE_8999 @@@unclosed").is_empty());
    }

    #[test]
    fn every_url_is_built_on_the_api_root() {
        assert_eq!(
            urls::autocomplete("CDKL2", 5),
            format!("{API_ROOT}/entity/autocomplete/?query=CDKL2&limit=5")
        );
        assert!(urls::search("x", Some(2)).ends_with("&page=2"));
        assert!(!urls::search("x", None).contains("page="));
        let pmids = [Pmid::new(22028826).unwrap(), Pmid::new(36058289).unwrap()];
        assert_eq!(
            urls::export_biocjson(&pmids, true),
            format!("{API_ROOT}/publications/export/biocjson?pmids=22028826,36058289&full=true")
        );
        assert!(!urls::export_biocjson(&pmids[..1], false).contains("full"));
        let pair = urls::search_pair(
            &EntityId::gene("CDKL5"),
            &EntityId::gene("CDKL2"),
            None,
            None,
        );
        assert_eq!(
            urlencoding::decode(&pair).unwrap(),
            format!("{API_ROOT}/search/?text=relations:ANY|@GENE_CDKL5|@GENE_CDKL2")
        );
        let typed = urls::search_pair(
            &EntityId::gene("CDKL5"),
            &EntityId::gene("CDKL2"),
            Some("associate"),
            Some(1),
        );
        assert!(
            urlencoding::decode(&typed)
                .unwrap()
                .contains("relations:associate|")
        );
    }
}
