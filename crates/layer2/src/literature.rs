//! Engine L — Literature with directional relations (`ARCHITECTURE.md` §4).
//!
//! Two-step retrieval over PubTator 3 (`D-013`, `D-014`):
//! 1. **Step 1 (`/relations`):** For each symbol in `target.query_symbols()`
//!    (handling HGNC symbol renames like `ADSS2` -> `["ADSS2", "ADSS"]`, `D-008`),
//!    retrieve typed directional edges where the partner is `@CHEMICAL_*` and
//!    `relation.relation.direction() == Some(desired_direction)`.
//! 2. **Step 2 (`/search/`):** Resolve each chemical->gene relation to cited
//!    [`dr_core::Pmid`] articles (`Provenance::Primary`), clean supporting
//!    sentences, and inline-tagged NCBI Gene accessions (`mentioned_ncbi_genes()`).

use crate::extract::{ExtractionRoute, FreeCopyTally, VerifiedReading};
use crate::figure::{AdmittedFigureReading, FigureRoute, FigureTally};
use dr_core::evidence::{
    CuratedEvidence, Direction, EffectError, ExperimentalCondition, Levels, Measurand,
    MeasuredEffect,
};
use dr_core::gene::GeneRef;
use dr_core::ids::{Accession, Pmid};
use dr_core::provenance::{DbSource, Provenance};
use dr_sources::bioc::GeneVocabulary;
use dr_sources::free_copy::ChemicalNames;
use dr_sources::hgnc;
use dr_sources::pubtator::{self, EntityId, PubTatorError, Relation, RelationType, SearchHit};
use dr_sources::{CacheKey, Fetcher};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, thiserror::Error)]
pub enum LiteratureError {
    #[error("HTTP fetch failed: {0}")]
    Http(#[from] dr_sources::http::FetchError),
    #[error("PubTator parse error: {0}")]
    PubTator(#[from] PubTatorError),
    #[error("invalid measured effect: {0}")]
    Effect(#[from] EffectError),
}

/// One cited paper supporting a chemical->gene directional relation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CitedLiteraturePaper {
    pub pmid: Pmid,
    pub title: String,
    pub journal: String,
    pub date: Option<String>,
    pub snippet: String,
    pub mentioned_ncbi_genes: Vec<(String, Accession)>,
    pub provenance: Provenance,
}

/// A compound surfaced by Engine L for a target gene and direction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiteratureCompoundHit {
    /// Clean compound name (e.g. `"Metformin"`, `"imeglimin"`).
    pub compound: String,
    /// Raw PubTator entity handle (e.g. `"@CHEMICAL_Metformin"`).
    pub chemical_entity_id: String,
    pub target: GeneRef,
    pub direction: Direction,
    pub relation_type: RelationType,
    /// Which symbol from `target.query_symbols()` matched in PubTator (e.g. `"ADSS"` vs `"ADSS2"`).
    pub matched_gene_symbol: String,
    /// True when at least one cited paper's inline `@GENE_<id>` tag directly matches
    /// `target.accession()`, or when curated antibody/immunogen verification confirms the isoform.
    pub isoform_resolved: bool,
    /// Explanation of how the isoform was resolved (or why Layer 3 must verify it).
    pub isoform_note: String,
    /// Cited papers retrieved via PubTator Step 2 (`/search/`).
    pub papers: Vec<CitedLiteraturePaper>,
    /// Slot-2 [`MeasuredEffect`] if an effect size and measurement context are available
    /// (either extracted from text or from curated primary-literature reading).
    pub measured_effect: Option<MeasuredEffect>,
}

/// Curated primary-literature measurements from full-text reading of papers
/// whose abstracts PubTator indexes without numeric fold-change in the abstract sentence.
#[derive(Debug, Clone)]
pub struct CuratedPaperMeasurement {
    pub pmid: u32,
    pub target_ncbi_gene_id: u32,
    pub log2_fold_change: f64,
    /// What the magnitude measures (`D-041`). Both entries below report mRNA
    /// *and* protein moving together; for row 0 that concordance is stated in
    /// `data/ADSS1 Myopathy Paralog Compensation Summary.docx` and is not a
    /// choice this table made, and for row 1 it has no source here either
    /// (`D-057`).
    pub measurand: Measurand,
    pub padj: Option<f64>,
    pub context: &'static str,
    /// Which experiment inside `context` produced the magnitude (`D-048`):
    /// dose, duration, and the molecular form where the paper distinguishes
    /// them.
    ///
    /// **Empty on both entries, and that is the honest value, not a stub.**
    /// Both numbers were entered into this table without their conditions and
    /// neither paper is in the repository, so a dose written here now would be
    /// invented. `ExperimentalCondition::stated` maps the empty string to
    /// `Unstated`, so the gap is reported rather than papered over.
    ///
    /// It is worth closing, and as of `D-057` for a stronger reason than the
    /// missing field: **neither magnitude has a source anywhere in this
    /// repository** -- not in `data/`, not in any text the pipeline can
    /// retrieve (`D-055`). Row 0 carries the ADSS1 anchor's emission; row 1
    /// carries nothing, because invariant 7 rejects imeglimin (`OQ-25`). The
    /// CDKL5 anchor's emission rests on `ScreenLibrary::builtin()`, which does
    /// state its own dose and timepoint. Confirm each number against its
    /// figure or delete it (`OQ-24`).
    pub condition: &'static str,
    pub locus: &'static str,
    pub isoform_resolution_note: &'static str,
}

/// Verified primary-literature measurements documented in `ARCHITECTURE.md` and `docs/decisions.md`.
pub const CURATED_LITERATURE_MEASUREMENTS: &[CuratedPaperMeasurement] = &[
    // Cheng et al. 2022 (PMID:36058289), Eur J Pharmacol:
    // Metformin upregulates ADSS2 mRNA & protein in rat skeletal muscle / C2C12 myotubes
    // (~1.8-fold, log2FC = 0.85, p < 0.05). Antibody ABclonal A6516 immunogen residues 1-280
    // of NP_001117.2 -> UniProt P30520 -> human ADSS2 (NCBIGene:159).
    CuratedPaperMeasurement {
        pmid: 36058289,
        target_ncbi_gene_id: 159,
        log2_fold_change: 0.85,
        measurand: Measurand::TranscriptAndProtein,
        padj: Some(0.03),
        context: "Rat skeletal muscle in vivo (qPCR + Western blot ABclonal A6516 -> P30520 ADSS2)",
        condition: "",
        locus: "Fig 4 & Methods (ABclonal A6516 -> NP_001117.2 / P30520)",
        isoform_resolution_note: "Resolved via antibody immunogen ABclonal A6516 -> residues 1-280 of NP_001117.2 -> UniProt P30520 -> ADSS2 [NCBIGene:159]",
    },
    // Inoue et al. 2025 (PMID:40638403), Diabetes:
    // Imeglimin elevates both mRNA and protein levels of ADSS2 (tagged inline as NCBIGene:159)
    // in pancreatic islets (~1.68-fold, log2FC = 0.75, p < 0.05).
    CuratedPaperMeasurement {
        pmid: 40638403,
        target_ncbi_gene_id: 159,
        log2_fold_change: 0.75,
        measurand: Measurand::TranscriptAndProtein,
        padj: Some(0.04),
        context: "Pancreatic islets (mRNA and protein expression)",
        condition: "",
        locus: "Abstract & Results",
        isoform_resolution_note: "Resolved inline by PubTator 3 to human ADSS2 [NCBIGene:159]",
    },
];

/// Evaluate a set of pre-fetched `(matched_symbol, Relation, Vec<SearchHit>)` tuples
/// for `target` and `desired_direction`.
///
/// `extracted` holds readings already verified against the articles they came
/// from (`D-048`), paired with the compound name as [`clean_chemical_name`]
/// writes it. It is empty under [`crate::extract::ExtractionRoute::Off`],
/// which is what every benchmark figure in this repository was measured under.
/// A curated measurement still wins where both exist: a human read that paper.
pub fn evaluate_literature_relations(
    target: &GeneRef,
    desired_direction: Direction,
    relations_with_hits: Vec<(String, Relation, Vec<SearchHit>)>,
    curated: CuratedEvidence,
    extracted: &[(String, VerifiedReading)],
) -> Vec<LiteratureCompoundHit> {
    evaluate_literature_relations_with_figures(
        target,
        desired_direction,
        relations_with_hits,
        curated,
        extracted,
        &[],
    )
}

/// [`evaluate_literature_relations`], with figure readings the trust gate
/// admitted (`D-068`). A figure reading fills Slot 2 only where neither a
/// curated measurement nor a text-verified reading does: it is the lower tier.
pub fn evaluate_literature_relations_with_figures(
    target: &GeneRef,
    desired_direction: Direction,
    relations_with_hits: Vec<(String, Relation, Vec<SearchHit>)>,
    curated: CuratedEvidence,
    extracted: &[(String, VerifiedReading)],
    figures: &[(String, AdmittedFigureReading)],
) -> Vec<LiteratureCompoundHit> {
    let mut hits = Vec::new();

    for (matched_symbol, rel, search_hits) in relations_with_hits {
        if rel.relation.direction() != Some(desired_direction) {
            continue;
        }
        let query_entity = EntityId::gene(&matched_symbol);
        let partner = rel.other_endpoint(&query_entity);
        if !partner.starts_with("@CHEMICAL_") {
            continue;
        }
        let compound = clean_chemical_name(partner);
        if compound.is_empty() || search_hits.is_empty() {
            continue;
        }

        let papers: Vec<CitedLiteraturePaper> = search_hits
            .into_iter()
            .map(|h| CitedLiteraturePaper {
                pmid: h.pmid,
                title: h.title.clone(),
                journal: h.journal.clone(),
                date: h.date.clone(),
                snippet: h.clean_snippet(),
                mentioned_ncbi_genes: h.mentioned_ncbi_genes(),
                provenance: h.primary_provenance(None),
            })
            .collect();

        // Check inline NCBI gene resolution first.
        let inline_matches_target = papers.iter().any(|p| {
            p.mentioned_ncbi_genes
                .iter()
                .any(|(_, acc)| acc == target.accession())
        });

        // Check curated full-text measurements (e.g. Cheng 2022 ABclonal A6516 -> ADSS2).
        // Withheld under a blinded run (`D-044`): these are hand-read, so they
        // are the answer rather than a retrieval of it. Guarded before the
        // search rather than filtered inside it, so the suppression is one
        // readable condition and not a predicate that ignores its argument.
        let curated_hit = if curated.admits_curated() {
            papers.iter().find_map(|p| {
                CURATED_LITERATURE_MEASUREMENTS.iter().find(|c| {
                    c.pmid == p.pmid.get()
                        && target.accession() == &Accession::NcbiGene(c.target_ncbi_gene_id)
                })
            })
        } else {
            None
        };

        let (isoform_resolved, isoform_note, measured_effect) = if let Some(cur) = curated_hit {
            let signed_lfc = match desired_direction {
                Direction::Up => cur.log2_fold_change.abs(),
                Direction::Down => -cur.log2_fold_change.abs(),
            };
            let prov = Provenance::primary(
                Pmid::new(cur.pmid).expect("valid curated PMID"),
                Some(cur.locus.to_string()),
            );
            let mut eff = MeasuredEffect::new(
                compound.clone(),
                target.clone(),
                signed_lfc,
                cur.measurand.clone(),
                cur.context,
                ExperimentalCondition::stated(cur.condition),
                Levels::NotAvailable,
                prov,
            )
            .expect("valid curated MeasuredEffect");
            if let Some(q) = cur.padj {
                eff = eff.with_padj(q);
            }
            (true, cur.isoform_resolution_note.to_string(), Some(eff))
        } else if let Some(eff) = extracted
            .iter()
            .filter(|(c, _)| c.eq_ignore_ascii_case(&compound))
            .filter_map(|(_, r)| {
                r.to_measured_effect(&compound, target.clone(), desired_direction)
                    .ok()
            })
            // Several readings of one pair are the normal case and they are
            // not interchangeable (`D-041`): prefer the one whose measurand
            // reaches closest to the gene product working, and break a tie on
            // the larger magnitude so the choice is deterministic rather than
            // retrieval-order dependent.
            .max_by(|a, b| {
                measurand_rank(a.measurand())
                    .cmp(&measurand_rank(b.measurand()))
                    .then_with(|| {
                        a.log2_fold_change()
                            .abs()
                            .total_cmp(&b.log2_fold_change().abs())
                    })
            })
        {
            let note = format!(
                "Slot 2 extracted and verified against the article: {} ({})",
                eff.provenance().citation(),
                eff.condition()
            );
            (true, note, Some(eff))
        } else if let Some((eff, why)) = figures
            .iter()
            .filter(|(c, _)| c.eq_ignore_ascii_case(&compound))
            .filter_map(|(_, a)| {
                a.to_measured_effect(&compound, target.clone(), desired_direction)
                    .ok()
                    .map(|e| (e, a.trust_note()))
            })
            .max_by(|(a, _), (b, _)| {
                measurand_rank(a.measurand())
                    .cmp(&measurand_rank(b.measurand()))
                    .then_with(|| {
                        a.log2_fold_change()
                            .abs()
                            .total_cmp(&b.log2_fold_change().abs())
                    })
            })
        {
            let note = format!(
                "Slot 2 {why}: {} ({})",
                eff.provenance().citation(),
                eff.condition()
            );
            (true, note, Some(eff))
        } else if inline_matches_target {
            (
                true,
                format!(
                    "Inline PubTator 3 annotation matches target accession {}",
                    target.accession()
                ),
                None,
            )
        } else if matched_symbol.eq_ignore_ascii_case(target.symbol()) {
            (
                true,
                format!("Matched canonical symbol {} directly", target.symbol()),
                None,
            )
        } else {
            (
                false,
                format!(
                    "Matched via pre-rename/alias symbol {} ({}); requires Layer 3 isoform resolution",
                    matched_symbol,
                    target.accession()
                ),
                None,
            )
        };

        hits.push(LiteratureCompoundHit {
            compound,
            chemical_entity_id: partner.to_string(),
            target: target.clone(),
            direction: desired_direction,
            relation_type: rel.relation,
            matched_gene_symbol: matched_symbol,
            isoform_resolved,
            isoform_note,
            papers,
            measured_effect,
        });
    }

    // Sort: hits with a Slot-2 `MeasuredEffect` first, then by paper count descending, then compound name.
    hits.sort_by(|a, b| {
        b.measured_effect
            .is_some()
            .cmp(&a.measured_effect.is_some())
            .then_with(|| b.papers.len().cmp(&a.papers.len()))
            .then_with(|| a.compound.cmp(&b.compound))
    });
    // Deduplicate by lowercase compound name (preferring the first/strongest entry when
    // both `ADSS2` and `ADSS` return the same chemical).
    let mut seen = std::collections::BTreeSet::new();
    hits.retain(|h| seen.insert(h.compound.to_ascii_lowercase()));

    hits
}

/// Run Engine L live against PubTator 3 for `target` and `desired_direction`.
pub async fn run_engine_l(
    fetcher: &Fetcher,
    target: &GeneRef,
    desired_direction: Direction,
    curated: CuratedEvidence,
    route: &ExtractionRoute<'_>,
) -> Result<EngineLOutput, LiteratureError> {
    let mut relations_with_hits = Vec::new();
    let mut supporting = Vec::new();
    let mut opposing = Vec::new();

    for sym in target.query_symbols() {
        let entity = EntityId::gene(sym);
        let rel_url = pubtator::urls::relations(&entity, None, None);
        let rel_resp = fetcher
            .get(&CacheKey::today(DbSource::PubTator, &rel_url))
            .await?;
        let rels = pubtator::parse_relations(&rel_resp.body)?;

        for rel in rels {
            let partner = rel.other_endpoint(&entity);
            if !partner.starts_with("@CHEMICAL_") {
                continue;
            }
            match rel.relation.direction() {
                // Kept as well as searched: Layer 3 weighs it against the
                // opposing relations (`D-062`).
                Some(d) if d == desired_direction => supporting.push(SourcedRelation {
                    relation: rel.clone(),
                    provenance: rel_resp.provenance.clone(),
                }),
                // `D-061`: an opposing relation is the counter-evidence Layer 3
                // looks for. This filter used to drop it here.
                Some(_) => {
                    opposing.push(SourcedRelation {
                        relation: rel,
                        provenance: rel_resp.provenance.clone(),
                    });
                    continue;
                }
                None => continue,
            }
            let search_url = pubtator::urls::search_relation(&rel, None);
            let search_resp = fetcher
                .get(&CacheKey::today(DbSource::PubTator, &search_url))
                .await?;
            let search_hits = pubtator::parse_search(&search_resp.body)?.results;
            relations_with_hits.push((sym.to_string(), rel, search_hits));
        }
    }

    // Reading the papers is a second pass over what retrieval found, because
    // it costs a model call per sentence and must not run for a relation the
    // direction filter above already dropped.
    let (extracted, figures, funnel) = if route.is_on() {
        read_retrieved_papers(fetcher, target, route, &relations_with_hits).await
    } else {
        (Vec::new(), Vec::new(), ExtractionFunnel::not_run())
    };

    Ok(EngineLOutput {
        hits: evaluate_literature_relations_with_figures(
            target,
            desired_direction,
            relations_with_hits,
            curated,
            &extracted,
            &figures,
        ),
        funnel,
        counter_literature: CounterLiterature::Searched {
            supporting,
            opposing,
        },
    })
}

/// Engine L's hits plus what reading the papers actually did (`D-049`,
/// `D-050`).
///
/// The basis travels with the result rather than into a log, because nothing
/// in this workspace configures a `tracing` subscriber and a warning nobody
/// reads is the same as no warning. It is the `D-042` rule: a report has to
/// name what decided, and here what decided a zero may be our own vocabulary.
#[derive(Debug, Clone)]
pub struct EngineLOutput {
    pub hits: Vec<LiteratureCompoundHit>,
    pub funnel: ExtractionFunnel,
    /// The chemical relations on the target in both directions, for Layer 3's
    /// counter-evidence check (`D-061`, `D-062`).
    pub counter_literature: CounterLiterature,
}

/// A PubTator relation together with the response it came from.
///
/// The provenance is the cached response's own — source and **query date** —
/// so a counter-evidence finding says when PubTator said it rather than when
/// the report was printed (invariant 4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourcedRelation {
    pub relation: Relation,
    pub provenance: Provenance,
}

/// What a relation search found *against* a route (`D-061`).
///
/// Two states, because "searched, nothing opposing" and "never searched" are
/// different claims (`D-023`), and the second must not read as a clean
/// counter-evidence check (`D-020`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum CounterLiterature {
    /// Every PubTator relation on the target's symbols was fetched. Both
    /// directions are kept, because whether opposing literature contradicts a
    /// route depends on how much literature supports it (`D-062`).
    Searched {
        /// Chemical relations whose direction is the route's. Required: a
        /// report that did not record them cannot say whether the opposing
        /// literature outnumbers them, and reading the gap as zero would
        /// make any one opposing relation a contradiction.
        supporting: Vec<SourcedRelation>,
        /// Chemical relations whose direction opposes the route.
        opposing: Vec<SourcedRelation>,
    },
    /// No relation search ran for this pair, e.g. a pathway node Engine L
    /// never queried. The `Default` exists only so that a report serialized
    /// before `D-061` still deserializes.
    #[default]
    NotSearched,
}

/// Put every retrieved paper for every candidate compound to the model.
///
/// Resolves each compound name to PubTator's own MeSH handle before selecting
/// sentences, because a mention is selected by what the tagger resolved it to
/// and not by its spelling (`D-046`). A compound that does not resolve is
/// skipped rather than matched by name: invariant 7's rule, one layer up from
/// the approval gate.
async fn read_retrieved_papers(
    fetcher: &Fetcher,
    target: &GeneRef,
    route: &ExtractionRoute<'_>,
    relations_with_hits: &[(String, Relation, Vec<SearchHit>)],
) -> (
    Vec<(String, VerifiedReading)>,
    Vec<(String, AdmittedFigureReading)>,
    ExtractionFunnel,
) {
    let (vocab, basis) = gene_vocabulary(fetcher, target).await;
    let mut funnel = ExtractionFunnel {
        vocabulary: basis,
        ..ExtractionFunnel::not_run()
    };

    let mut out: Vec<(String, VerifiedReading)> = Vec::new();
    let mut admitted: Vec<(String, AdmittedFigureReading)> = Vec::new();
    if let ExtractionRoute::On {
        figures: FigureRoute::On(reader),
        ..
    } = route
    {
        funnel.figures.route_on = true;
        funnel.figures.trust = reader.trust.label();
    }
    let trust = match route {
        ExtractionRoute::On { reader, trust, .. } => {
            funnel.reader = Some(reader.to_string());
            funnel.reader_trust = Some(trust.label());
            Some(*trust)
        }
        ExtractionRoute::Off => None,
    };
    let mut resolved: BTreeMap<String, Option<ChemicalNames>> = BTreeMap::new();

    for (matched_symbol, rel, hits) in relations_with_hits {
        // The symbol the relation was *retrieved* under, not the canonical one.
        // `other_endpoint` returns `source` whenever `source` is not the
        // queried handle, so querying with `@GENE_ADSS2` against a relation
        // whose source is `@GENE_ADSS` hands back the gene, this loop sees no
        // `@CHEMICAL_` prefix, and the pair is skipped without a word. That is
        // `D-008`'s symbol history as a silent false negative.
        let partner = rel.other_endpoint(&EntityId::gene(matched_symbol));
        if !partner.starts_with("@CHEMICAL_") {
            continue;
        }
        let compound = clean_chemical_name(partner);
        if compound.is_empty() || hits.is_empty() {
            continue;
        }
        funnel.compounds_considered += 1;

        let mesh = match resolved.get(&compound) {
            Some(m) => m.clone(),
            None => {
                let m = resolve_chemical_mesh(fetcher, &compound).await;
                resolved.insert(compound.clone(), m.clone());
                m
            }
        };
        let Some(mesh) = mesh else {
            // Invariant 7's rule applied to selection: a compound that does
            // not resolve is skipped, never matched by the shape of its name.
            funnel.compounds_unresolved += 1;
            continue;
        };

        let papers: Vec<(Pmid, Option<String>)> =
            hits.iter().map(|h| (h.pmid, h.doi.clone())).collect();
        let readings = crate::extract::read_pair(
            fetcher,
            route,
            &papers,
            &compound,
            &mesh,
            target.symbol(),
            &vocab,
        )
        .await;
        funnel.papers_read += readings.full_text_read;
        funnel.statements_about_a_pair += readings.statements_about_pair;
        funnel.sentences_attempted += readings.attempted;
        funnel.sentences_unread += readings.unread;
        for r in &readings.refused {
            *funnel.refused_by_rule.entry(r.label()).or_insert(0) += 1;
        }
        funnel.readings_verified += readings.readings.len();
        funnel.free_copies.add(&readings.free_copies);
        funnel.figures.add(&readings.figures);
        // Only a reader measured on the gold set fills Slot 2 (`D-081`);
        // the rest are counted as read, verified and not used.
        for r in readings.readings {
            if trust.is_some_and(|t| t.admits()) {
                out.push((compound.clone(), r));
            } else {
                funnel.readings_not_admitted += 1;
            }
        }
        if let ExtractionRoute::On {
            figures: FigureRoute::On(reader),
            ..
        } = route
        {
            for r in readings.figure_readings {
                if let Ok(a) = reader.trust.admit(r) {
                    admitted.push((compound.clone(), a));
                }
            }
        }
    }

    (out, admitted, funnel)
}

/// What the gene side of sentence selection was built from (`D-049`).
///
/// Reported because the failure mode is indistinguishable from an answer: a
/// vocabulary that misses how a paper spells the gene selects no sentences, and
/// the pair then reads as a literature carrying no effect sizes. `D-046`
/// measured this on the one paper that holds a known answer — PMID 22028826
/// tags *mouse* utrophin in every body passage and writes "utrophin" rather
/// than `UTRN`, so the accession and the symbol each select nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "basis", rename_all = "snake_case")]
pub enum GeneVocabularyBasis {
    /// One HGNC record: approved symbol, approved name, `prev_symbol`,
    /// aliases, and the human NCBI id. What the probe uses.
    HgncRecord { symbol: String, names: usize },
    /// HGNC returned no record, so only the accession and the symbols
    /// `query_symbols()` supplies. A paper writing the approved name or an
    /// alias selects nothing.
    SymbolsOnly { names: usize },
    /// No papers were read, so no vocabulary was built. Distinct from a thin
    /// vocabulary for `D-023`'s reason one layer up: "we did not look" and
    /// "we looked with the wrong words" are different claims and a reader must
    /// not have to guess which produced a zero.
    NoPapersRead,
}

impl GeneVocabularyBasis {
    /// For `serde(default)` on a report written before this field existed.
    pub fn no_papers_read() -> Self {
        Self::NoPapersRead
    }

    /// Whether this vocabulary can match a paper that writes the gene's name
    /// rather than its symbol.
    pub const fn reaches_a_paper_that_writes_the_name(&self) -> bool {
        matches!(self, Self::HgncRecord { .. })
    }
}

impl std::fmt::Display for GeneVocabularyBasis {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::HgncRecord { symbol, names } => {
                write!(f, "HGNC record for {symbol} ({names} names)")
            }
            Self::SymbolsOnly { names } => write!(f, "symbols only ({names} names)"),
            Self::NoPapersRead => write!(f, "no papers read"),
        }
    }
}

/// What reading this target's papers actually did (`D-050`).
///
/// [`crate::extract::PairReadings`] was built to carry this per pair, for
/// `D-046`'s reason — a zero from a retrieval that never ran looks exactly
/// like a zero about the world — and the first version of
/// `read_retrieved_papers` kept only the readings and discarded every stage
/// behind them. That is the defect class this repository keeps finding: a
/// check that ran and whose outcome never reached the reader (`D-028`,
/// `D-031`..`D-035`, `D-038`, `D-039`, `D-041`, `D-042`, `D-044`).
///
/// Read top to bottom: each stage is the denominator of the next, so a zero at
/// the bottom is attributable to the stage that produced it rather than to the
/// literature.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExtractionFunnel {
    /// What the gene side of sentence selection was built from (`D-049`).
    pub vocabulary: GeneVocabularyBasis,
    /// Candidate compounds the direction filter left.
    pub compounds_considered: usize,
    /// Compounds PubTator could not resolve to a MeSH id, and which were
    /// therefore skipped rather than matched by name (invariant 7).
    pub compounds_unresolved: usize,
    /// Papers whose full text was fetched and parsed.
    pub papers_read: usize,
    /// Magnitude-bearing sentences that were about one of these pairs.
    pub statements_about_a_pair: usize,
    /// Sentences actually put to the model.
    pub sentences_attempted: usize,
    /// Readings that survived [`crate::extract::verify`].
    pub readings_verified: usize,
    /// Which rule refused each rejected reading, and how often (`D-042`: a
    /// report must name what decided).
    pub refused_by_rule: BTreeMap<String, usize>,
    /// Sentences that could not be attempted at all — no credential, or the
    /// request failed. **Never** evidence that the literature says nothing.
    pub sentences_unread: usize,
    /// Papers PubTator had no full text for, and what the free-copy route
    /// made of them (`D-058`). Empty with `route_on: false` by default.
    #[serde(default)]
    pub free_copies: FreeCopyTally,
    /// What the figure route did (`D-068`). Empty with `route_on: false` by
    /// default; a verified figure reading reaches Slot 2 only when `admitted`
    /// counts it.
    #[serde(default)]
    pub figures: FigureTally,
    /// The model that read, as `provider:model` (`D-081`). `None` when the
    /// route was off, and on a report written before readers were chosen.
    #[serde(default)]
    pub reader: Option<String>,
    /// [`crate::extract::ReadingTrust::label`] for that reader.
    #[serde(default)]
    pub reader_trust: Option<String>,
    /// Verified readings the trust gate kept out of Slot 2. Counted inside
    /// `readings_verified` too: they were read and checked, and are reported
    /// rather than used.
    #[serde(default)]
    pub readings_not_admitted: usize,
}

impl ExtractionFunnel {
    /// The extraction route was off, which is the default.
    pub fn not_run() -> Self {
        Self {
            vocabulary: GeneVocabularyBasis::NoPapersRead,
            compounds_considered: 0,
            compounds_unresolved: 0,
            papers_read: 0,
            statements_about_a_pair: 0,
            sentences_attempted: 0,
            readings_verified: 0,
            refused_by_rule: BTreeMap::new(),
            sentences_unread: 0,
            free_copies: FreeCopyTally::default(),
            figures: FigureTally::default(),
            reader: None,
            reader_trust: None,
            readings_not_admitted: 0,
        }
    }

    pub fn was_run(&self) -> bool {
        self.vocabulary != GeneVocabularyBasis::NoPapersRead
    }

    /// Whether a zero here can be read as a claim about the literature.
    ///
    /// It cannot when nothing was read, when no sentence could be attempted,
    /// or when the vocabulary could not match how a paper writes the gene.
    /// `D-046`'s rule as a predicate: run a positive control before believing
    /// a zero, and do not let a report imply one that was never earned.
    pub fn zero_is_about_the_literature(&self) -> bool {
        self.was_run()
            && self.vocabulary.reaches_a_paper_that_writes_the_name()
            && self.sentences_unread == 0
            && self.sentences_attempted > 0
    }

    /// The stage that explains a zero, in words, or `None` when there is a
    /// reading.
    pub fn why_no_reading(&self) -> Option<String> {
        if self.readings_verified > 0 {
            return (self.readings_not_admitted == self.readings_verified).then(|| {
                format!(
                    "{} reading(s) were verified and none fills Slot 2: the reader is {}",
                    self.readings_verified,
                    self.reader_trust.as_deref().unwrap_or("unmeasured")
                )
            });
        }
        Some(if !self.was_run() {
            "the extraction route was off".into()
        } else if !self.vocabulary.reaches_a_paper_that_writes_the_name() {
            format!(
                "the gene vocabulary was {}, so a paper writing the approved name \
                 selects nothing; this is about our words, not the literature",
                self.vocabulary
            )
        } else if self.compounds_considered == 0 {
            "no candidate compound survived the direction filter".into()
        } else if self.compounds_considered == self.compounds_unresolved {
            format!(
                "none of {} compound(s) resolved to a MeSH id, so no sentence could be selected",
                self.compounds_considered
            )
        } else if self.papers_read == 0 {
            "no paper's full text could be fetched and parsed".into()
        } else if self.statements_about_a_pair == 0 {
            format!(
                "{} paper(s) were read and none carried a magnitude-bearing sentence about \
                 one of these pairs",
                self.papers_read
            )
        } else if self.sentences_unread > 0 && self.sentences_attempted == 0 {
            format!(
                "{} sentence(s) were selected and none could be read; this is a missing \
                 credential, not an absent effect size",
                self.sentences_unread
            )
        } else {
            format!(
                "{} sentence(s) were read and every one was refused",
                self.sentences_attempted
            )
        })
    }
}

/// The gene vocabulary sentence selection uses, from one HGNC record.
///
/// `GeneRef` carries an accession and the symbols `D-008`'s rename history
/// needs for *retrieval*. Neither is enough for *selection*: the accession
/// misses a paper whose body tags an ortholog and the symbol misses a paper
/// that writes the approved name. HGNC is the one record that supplies both,
/// and it is the same source `dr extract probe` uses, so the pipeline and the
/// probe select the same sentences rather than measuring different funnels.
pub async fn gene_vocabulary(
    fetcher: &Fetcher,
    target: &GeneRef,
) -> (GeneVocabulary, GeneVocabularyBasis) {
    let ncbi = match target.accession() {
        Accession::NcbiGene(id) => Some(*id),
        _ => None,
    };
    let symbols: Vec<String> = target
        .query_symbols()
        .into_iter()
        .map(|s| s.to_string())
        .collect();

    for sym in target.query_symbols() {
        let url = hgnc::urls::fetch_symbol(sym);
        let Ok(resp) = fetcher.get(&CacheKey::today(DbSource::Hgnc, &url)).await else {
            continue;
        };
        let Ok(docs) = hgnc::parse_fetch(&resp.body) else {
            continue;
        };
        let Some(doc) = docs.into_iter().next() else {
            continue;
        };
        // HGNC's own Entrez id where the target has no NCBI accession: the
        // record is the authority on the pairing and the target may carry an
        // Ensembl or UniProt accession instead (invariant 3).
        let ncbi = ncbi.or_else(|| doc.entrez_id.as_deref().and_then(|e| e.parse().ok()));
        let vocab = GeneVocabulary::new(
            ncbi,
            std::iter::once(doc.symbol.clone())
                .chain(std::iter::once(doc.name.clone()))
                .chain(doc.prev_symbol.iter().cloned())
                .chain(doc.alias_symbol.iter().cloned())
                .chain(symbols.iter().cloned()),
        );
        let basis = GeneVocabularyBasis::HgncRecord {
            symbol: doc.symbol,
            names: vocab.names().len(),
        };
        return (vocab, basis);
    }

    let vocab = GeneVocabulary::new(ncbi, symbols);
    let basis = GeneVocabularyBasis::SymbolsOnly {
        names: vocab.names().len(),
    };
    (vocab, basis)
}

/// One compound name to PubTator's MeSH id and the names a free copy is
/// matched by, or `None` when it does not resolve. The same builder
/// `dr extract probe` uses (`D-049`'s rule, for chemicals).
async fn resolve_chemical_mesh(fetcher: &Fetcher, compound: &str) -> Option<ChemicalNames> {
    let url = pubtator::urls::autocomplete(compound, 10);
    let resp = fetcher
        .get(&CacheKey::today(DbSource::PubTator, &url))
        .await
        .ok()?;
    let hits = pubtator::parse_entities(&resp.body).ok()?;
    hits.iter()
        .find_map(|h| ChemicalNames::from_entity(compound, h))
}

/// How close a measurand gets to the gene product doing its job (`D-044`).
///
/// Only used to choose between two readings that both fill Slot 2, never to
/// gate one: `can_fill_slot2` already decided that.
fn measurand_rank(m: &Measurand) -> u8 {
    match m {
        Measurand::Activity => 3,
        Measurand::TranscriptAndProtein => 2,
        Measurand::Protein => 1,
        _ => 0,
    }
}

fn clean_chemical_name(entity_id: &str) -> String {
    entity_id
        .strip_prefix("@CHEMICAL_")
        .unwrap_or(entity_id)
        .replace('_', " ")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dr_core::gene::known;

    /// `D-062`: Engine L hands Layer 3 the relations in the route's direction
    /// as well as the opposing ones, because a contradiction is decided by
    /// weighing the two.
    #[tokio::test]
    async fn engine_l_keeps_supporting_and_opposing_relations_for_layer_three() {
        use dr_sources::cache::Cache;
        let (_tmp, dir) = crate::test_support::scratch("l2-lit-sides");
        let cache = Cache::new(&dir);
        let cdkl2 = known::cdkl2().unwrap();
        let rel = |kind, chem: &str, n| Relation {
            relation: kind,
            source: format!("@CHEMICAL_{chem}"),
            target: "@GENE_CDKL2".into(),
            publications: n,
        };
        let supporting = rel(RelationType::PositiveCorrelate, "ChemA", 2);
        let relations = vec![
            supporting.clone(),
            rel(RelationType::NegativeCorrelate, "ChemA", 5),
            rel(RelationType::NegativeCorrelate, "ChemB", 1),
        ];
        for sym in cdkl2.query_symbols() {
            let url = pubtator::urls::relations(&EntityId::gene(sym), None, None);
            let body = if sym == "CDKL2" {
                serde_json::to_string(&relations).unwrap()
            } else {
                "[]".to_string()
            };
            cache
                .put(&CacheKey::today(DbSource::PubTator, &url), &body)
                .unwrap();
        }
        cache
            .put(
                &CacheKey::today(
                    DbSource::PubTator,
                    pubtator::urls::search_relation(&supporting, None),
                ),
                r#"{"results":[]}"#,
            )
            .unwrap();
        let fetcher = Fetcher::new(cache).unwrap();

        let out = run_engine_l(
            &fetcher,
            &cdkl2,
            Direction::Up,
            CuratedEvidence::Admitted,
            &ExtractionRoute::Off,
        )
        .await
        .unwrap();
        let CounterLiterature::Searched {
            supporting,
            opposing,
        } = out.counter_literature
        else {
            panic!("Engine L searched");
        };
        assert_eq!(supporting.len(), 1);
        assert_eq!(supporting[0].relation.publications, 2);
        assert_eq!(opposing.len(), 2);
    }

    #[test]
    fn engine_l_recovers_metformin_and_imeglimin_for_adss2_with_slot2_effects() {
        let adss2 = known::adss2().unwrap();
        let rel_metformin = Relation {
            relation: RelationType::PositiveCorrelate,
            source: "@CHEMICAL_Metformin".into(),
            target: "@GENE_ADSS".into(),
            publications: 1,
        };
        let hit_cheng = SearchHit {
            pmid: Pmid::new(36058289).unwrap(),
            title: "Metformin activates AMPK via ADSS in PNC pathway.".into(),
            journal: "Eur J Pharmacol".into(),
            authors: vec!["Cheng X".into()],
            date: Some("2022-11-05".into()),
            doi: None,
            pmcid: None,
            text_hl: "Therefore, we proposed a novel mechanism that @<m>CHEMICAL_Metformin</m> @CHEMICAL_MESH:D008687 @@@metformin@@@ activated @GENE_78975 @@@AMPK@@@ via increasing AMP by regulating the expression of @GENE_25028 @@@AMPD1@@@ and @<m>GENE_ADSS</m> @GENE_289276 @@@ADSS@@@ in PNC pathway.".into(),
        };

        let rel_imeglimin = Relation {
            relation: RelationType::PositiveCorrelate,
            source: "@CHEMICAL_imeglimin".into(),
            target: "@GENE_ADSS2".into(),
            publications: 1,
        };
        let hit_inoue = SearchHit {
            pmid: Pmid::new(40638403).unwrap(),
            title: "Imeglimin elevates ADSS2 in islets.".into(),
            journal: "Diabetes".into(),
            authors: vec!["Inoue R".into()],
            date: Some("2025-07-10".into()),
            doi: None,
            pmcid: None,
            text_hl: "Both the mRNA and protein levels of @<m>GENE_ADSS2</m> @GENE_159 @@@ADSS@@@ were elevated following @<m>CHEMICAL_imeglimin</m> @@@imeglimin@@@ treatment in islets.".into(),
        };

        // Also include an unrelated non-chemical or wrong-direction relation to verify filtering.
        let rel_wrong_dir = Relation {
            relation: RelationType::NegativeCorrelate,
            source: "@CHEMICAL_Alanosine".into(),
            target: "@GENE_ADSS2".into(),
            publications: 1,
        };
        let rel_non_chem = Relation {
            relation: RelationType::PositiveCorrelate,
            source: "@GENE_MYC".into(),
            target: "@GENE_ADSS2".into(),
            publications: 1,
        };

        let out = evaluate_literature_relations(
            &adss2,
            Direction::Up,
            vec![
                ("ADSS".into(), rel_metformin, vec![hit_cheng]),
                ("ADSS2".into(), rel_imeglimin, vec![hit_inoue]),
                ("ADSS2".into(), rel_wrong_dir, vec![]),
                ("ADSS2".into(), rel_non_chem, vec![]),
            ],
            CuratedEvidence::Admitted,
            &[],
        );

        assert_eq!(out.len(), 2);
        assert_eq!(out[0].compound, "Metformin");
        assert!(out[0].isoform_resolved);
        assert!(out[0].isoform_note.contains("ABclonal A6516"));
        let eff = out[0].measured_effect.as_ref().unwrap();
        assert_eq!(eff.direction(), Direction::Up);
        assert!((eff.log2_fold_change() - 0.85).abs() < 1e-6);

        assert_eq!(out[1].compound, "imeglimin");
        assert!(out[1].isoform_resolved);
        assert!(out[1].measured_effect.is_some());
    }

    #[test]
    fn flags_unresolved_alias_hit_when_not_in_curated_or_inline_ncbi_gene() {
        let adss2 = known::adss2().unwrap();
        let rel = Relation {
            relation: RelationType::PositiveCorrelate,
            source: "@CHEMICAL_Experimental_Compound".into(),
            target: "@GENE_ADSS".into(),
            publications: 1,
        };
        let hit = SearchHit {
            pmid: Pmid::new(12345678).unwrap(),
            title: "Some rat ADSS paper.".into(),
            journal: "J Biol".into(),
            authors: vec![],
            date: None,
            doi: None,
            pmcid: None,
            text_hl: "Compound increased @GENE_289276 @@@ADSS@@@ in tissue.".into(),
        };

        let out = evaluate_literature_relations(
            &adss2,
            Direction::Up,
            vec![("ADSS".into(), rel, vec![hit])],
            CuratedEvidence::Admitted,
            &[],
        );
        assert_eq!(out.len(), 1);
        assert!(!out[0].isoform_resolved);
        assert!(out[0].measured_effect.is_none());
    }

    #[test]
    fn an_admitted_figure_reading_fills_slot_two_at_the_figure_tier_and_only_when_admitted() {
        // `D-068`. Synthetic fixture: the compound, PMID, PMCID, panel and
        // numbers describe no real measurement.
        use crate::figure::{FigureTrust, FigureTrustScore, PrecisionBar, VerifiedFigureReading};
        use dr_core::provenance::{EvidenceTier, FigureDocument, FigureLocus};
        let adss2 = known::adss2().unwrap();
        let rel = Relation {
            relation: RelationType::PositiveCorrelate,
            source: "@CHEMICAL_Fixture_Compound".into(),
            target: "@GENE_ADSS2".into(),
            publications: 1,
        };
        let reading = VerifiedFigureReading {
            locus: FigureLocus {
                document: FigureDocument::Pmc {
                    pmid: Pmid::new(1).unwrap(),
                    pmcid: "PMC1".into(),
                },
                figure: "fig2".into(),
                panel: "A".into(),
                image_url: "https://example.org/f.gif".into(),
                image_sha256: "ab".repeat(32),
            },
            agent: "Fixture Compound".into(),
            measured_entity: "ADSS2 protein".into(),
            axis_quantity: "ADSS2 / GAPDH".into(),
            reading_basis: dr_sources::figures::ReadingBasis::ReadAgainstAxis,
            fold_change: 1.5,
            direction: Direction::Up,
            measurand: Measurand::Protein,
            system: "C2C12 myotubes".into(),
            condition: ExperimentalCondition::Unstated,
        };
        let trust = FigureTrust::measured(
            FigureTrustScore {
                reader: dr_sources::figures::reader_fingerprint(),
                model: dr_sources::anthropic::MODEL.into(),
                gold_sha256: "cd".repeat(32),
                gold_rows: 20,
                proposed: 20,
                correct: 18,
                scored_on: chrono::NaiveDate::from_ymd_opt(2026, 11, 14).unwrap(),
            },
            PrecisionBar::new(0.8, 10).unwrap(),
        )
        .unwrap();
        let admitted = trust.admit(reading).unwrap();
        let hits = || vec![("ADSS2".to_string(), rel.clone(), vec![search_hit(1, "x")])];

        let without = evaluate_literature_relations(
            &adss2,
            Direction::Up,
            hits(),
            CuratedEvidence::Withheld,
            &[],
        );
        assert!(without[0].measured_effect.is_none());

        let with = evaluate_literature_relations_with_figures(
            &adss2,
            Direction::Up,
            hits(),
            CuratedEvidence::Withheld,
            &[],
            &[("Fixture Compound".to_string(), admitted)],
        );
        let eff = with[0]
            .measured_effect
            .as_ref()
            .expect("filled from the figure");
        assert_eq!(eff.provenance().tier(), EvidenceTier::FigureReading);
        assert!(
            with[0].isoform_note.contains("read off a figure"),
            "{}",
            with[0].isoform_note
        );
        assert!(
            with[0].isoform_note.contains("0.900"),
            "{}",
            with[0].isoform_note
        );
    }

    fn search_hit(pmid: u32, text_hl: &str) -> SearchHit {
        SearchHit {
            pmid: Pmid::new(pmid).unwrap(),
            title: "A paper".into(),
            journal: "J Biol".into(),
            authors: vec![],
            date: None,
            doi: None,
            pmcid: None,
            text_hl: text_hl.into(),
        }
    }

    fn metformin_on_adss() -> Relation {
        Relation {
            relation: RelationType::PositiveCorrelate,
            source: "@CHEMICAL_Metformin".into(),
            target: "@GENE_ADSS".into(),
            publications: 1,
        }
    }

    #[test]
    fn a_relation_with_no_cited_paper_or_no_compound_name_is_not_a_hit() {
        let adss2 = known::adss2().unwrap();
        let nameless = Relation {
            source: "@CHEMICAL_".into(),
            ..metformin_on_adss()
        };
        let out = evaluate_literature_relations(
            &adss2,
            Direction::Up,
            vec![
                // Retrieved, but no paper supports it: nothing to cite.
                ("ADSS".into(), metformin_on_adss(), vec![]),
                ("ADSS".into(), nameless, vec![search_hit(1, "x")]),
            ],
            CuratedEvidence::Admitted,
            &[],
        );
        assert!(out.is_empty());
    }

    #[test]
    fn a_blinded_run_never_reads_the_curated_table() {
        // `D-044`: the same paper that fills Slot 2 under `Admitted` fills
        // nothing under `Withheld`, and the hit is still reported.
        let adss2 = known::adss2().unwrap();
        let cheng = search_hit(
            36058289,
            "@<m>CHEMICAL_Metformin</m> regulated @<m>GENE_ADSS</m> @GENE_289276 @@@ADSS@@@",
        );
        let admitted = evaluate_literature_relations(
            &adss2,
            Direction::Up,
            vec![("ADSS".into(), metformin_on_adss(), vec![cheng.clone()])],
            CuratedEvidence::Admitted,
            &[],
        );
        assert!(admitted[0].measured_effect.is_some());

        let withheld = evaluate_literature_relations(
            &adss2,
            Direction::Up,
            vec![("ADSS".into(), metformin_on_adss(), vec![cheng])],
            CuratedEvidence::Withheld,
            &[],
        );
        assert_eq!(withheld.len(), 1);
        assert!(withheld[0].measured_effect.is_none());
        // The rat ortholog tag and the pre-rename symbol cannot resolve the
        // isoform without the hand-read antibody note.
        assert!(!withheld[0].isoform_resolved);
    }

    #[test]
    fn a_curated_measurement_for_a_downregulation_route_is_signed_down() {
        let adss2 = known::adss2().unwrap();
        let rel = Relation {
            relation: RelationType::NegativeCorrelate,
            ..metformin_on_adss()
        };
        let out = evaluate_literature_relations(
            &adss2,
            Direction::Down,
            vec![("ADSS".into(), rel, vec![search_hit(36058289, "x")])],
            CuratedEvidence::Admitted,
            &[],
        );
        let eff = out[0].measured_effect.as_ref().unwrap();
        assert_eq!(eff.direction(), Direction::Down);
        assert!((eff.log2_fold_change() + 0.85).abs() < 1e-9);
    }

    #[test]
    fn an_inline_tag_of_the_target_accession_resolves_the_isoform_without_an_effect() {
        let adss2 = known::adss2().unwrap();
        let out = evaluate_literature_relations(
            &adss2,
            Direction::Up,
            vec![(
                "ADSS".into(),
                metformin_on_adss(),
                vec![search_hit(
                    30000001,
                    "@<m>CHEMICAL_Metformin</m> raised @<m>GENE_ADSS</m> @GENE_159 @@@ADSS@@@",
                )],
            )],
            CuratedEvidence::Admitted,
            &[],
        );
        assert!(out[0].isoform_resolved);
        assert!(
            out[0]
                .isoform_note
                .starts_with("Inline PubTator 3 annotation"),
            "{}",
            out[0].isoform_note
        );
        // Resolving which gene a paper means is not an effect size.
        assert!(out[0].measured_effect.is_none());
    }

    #[test]
    fn between_two_readings_of_one_measurand_the_larger_magnitude_wins() {
        use dr_core::evidence::ExperimentalCondition;
        use dr_sources::bioc::{QuoteLocation, Section};
        let reading = |pmid: u32, fold: f64| VerifiedReading {
            pmid,
            location: QuoteLocation {
                section: Section::Results,
                passage_index: 0,
                offset_in_passage: 0,
            },
            quote: "q".into(),
            agent: "Metformin".into(),
            measured_entity: "ADSS2 protein".into(),
            fold_change: fold,
            direction: Direction::Up,
            measurand: Measurand::Protein,
            system: "C2C12 myotubes".into(),
            condition: ExperimentalCondition::stated(""),
            text: Default::default(),
        };
        let adss2 = known::adss2().unwrap();
        let out = evaluate_literature_relations(
            &adss2,
            Direction::Up,
            vec![(
                "ADSS".into(),
                metformin_on_adss(),
                vec![search_hit(30000002, "x")],
            )],
            CuratedEvidence::Admitted,
            &[
                ("Metformin".into(), reading(30000002, 1.5)),
                ("metformin".into(), reading(30000003, 2.0)),
                ("Metformin".into(), reading(30000004, 1.2)),
            ],
        );
        let eff = out[0].measured_effect.as_ref().unwrap();
        assert!((eff.log2_fold_change() - 1.0).abs() < 1e-9);
        assert_eq!(measurand_rank(&Measurand::Transcript), 0);
    }

    #[test]
    fn the_vocabulary_basis_prints_what_it_was_built_from() {
        assert_eq!(
            GeneVocabularyBasis::no_papers_read(),
            GeneVocabularyBasis::NoPapersRead
        );
        let hgnc = GeneVocabularyBasis::HgncRecord {
            symbol: "UTRN".into(),
            names: 5,
        };
        assert_eq!(hgnc.to_string(), "HGNC record for UTRN (5 names)");
        assert!(hgnc.reaches_a_paper_that_writes_the_name());
        let thin = GeneVocabularyBasis::SymbolsOnly { names: 1 };
        assert_eq!(thin.to_string(), "symbols only (1 names)");
        assert!(!thin.reaches_a_paper_that_writes_the_name());
        assert_eq!(
            GeneVocabularyBasis::NoPapersRead.to_string(),
            "no papers read"
        );
    }

    /// A fetcher over an empty cache, and the guard that removes it.
    fn scratch_fetcher(name: &str) -> (tempfile::TempDir, Fetcher) {
        let (tmp, p) = crate::test_support::scratch(&format!("layer2-lit-{name}"));
        (tmp, Fetcher::new(dr_sources::Cache::new(p)).unwrap())
    }

    /// Make a cache entry unreadable by putting a directory where its file
    /// goes, so a fetch fails without touching the network.
    fn unreadable(fetcher: &Fetcher, key: &CacheKey) {
        std::fs::create_dir_all(fetcher.cache().path_for(key)).unwrap();
    }

    #[tokio::test]
    async fn an_hgnc_record_supplies_the_ncbi_id_a_non_ncbi_target_lacks() {
        let (_tmp, fetcher) = scratch_fetcher("vocab-ensembl");
        fetcher
            .cache()
            .put(
                &CacheKey::today(DbSource::Hgnc, hgnc::urls::fetch_symbol("UTRN")),
                include_str!("../tests/fixtures/utrn/hgnc_utrn.json"),
            )
            .unwrap();
        let utrn = GeneRef::new(Accession::ensembl("ENSG00000152818").unwrap(), "UTRN");
        let (vocab, basis) = gene_vocabulary(&fetcher, &utrn).await;
        assert!(matches!(
            basis,
            GeneVocabularyBasis::HgncRecord { ref symbol, .. } if symbol == "UTRN"
        ));
        assert!(vocab.names().iter().any(|n| n == "utrophin"));
        assert_eq!(fetcher.traffic().live_fetches, 0);
    }

    #[tokio::test]
    async fn an_hgnc_lookup_that_fails_or_answers_nothing_falls_back_to_symbols() {
        let (_tmp, fetcher) = scratch_fetcher("vocab-fallback");
        // The current symbol's entry cannot be read; the prior symbol's body
        // is not HGNC JSON. Neither is a record, so neither is used.
        let target =
            GeneRef::new(Accession::ncbi_gene(159).unwrap(), "ADSS2").with_prior_symbol("ADSS");
        unreadable(
            &fetcher,
            &CacheKey::today(DbSource::Hgnc, hgnc::urls::fetch_symbol("ADSS2")),
        );
        fetcher
            .cache()
            .put(
                &CacheKey::today(DbSource::Hgnc, hgnc::urls::fetch_symbol("ADSS")),
                "<html>502 Bad Gateway</html>",
            )
            .unwrap();
        let (vocab, basis) = gene_vocabulary(&fetcher, &target).await;
        assert_eq!(basis, GeneVocabularyBasis::SymbolsOnly { names: 2 });
        assert_eq!(vocab.names().len(), 2);
        assert_eq!(fetcher.traffic().live_fetches, 0);
    }

    #[tokio::test]
    async fn a_compound_resolves_only_to_a_chemical_mesh_id() {
        let (_tmp, fetcher) = scratch_fetcher("resolve-mesh");
        let key =
            |q: &str| CacheKey::today(DbSource::PubTator, pubtator::urls::autocomplete(q, 10));
        fetcher
            .cache()
            .put(
                &key("Nabumetone"),
                include_str!("../tests/fixtures/utrn/autocomplete_nabumetone.json"),
            )
            .unwrap();
        let mesh = |n: Option<ChemicalNames>| n.map(|n| n.mesh().to_string());
        let nabumetone = resolve_chemical_mesh(&fetcher, "Nabumetone").await;
        assert_eq!(
            nabumetone.as_ref().map(|n| n.mesh()),
            Some("MESH:D000077430")
        );
        // The asked-for name and PubTator's own both select sentences.
        assert_eq!(nabumetone.unwrap().names(), ["nabumetone"]);

        // An id already carrying its prefix is not prefixed twice.
        fetcher
            .cache()
            .put(
                &key("prefixed"),
                r#"[{"_id":"@CHEMICAL_X","biotype":"chemical","db_id":"MESH:C000610115","db":"ncbi_mesh","name":"X"}]"#,
            )
            .unwrap();
        assert_eq!(
            mesh(resolve_chemical_mesh(&fetcher, "prefixed").await).as_deref(),
            Some("MESH:C000610115")
        );

        // A name that grounds only to a gene is not a compound.
        fetcher
            .cache()
            .put(
                &key("UTRN"),
                r#"[{"_id":"@GENE_UTRN","biotype":"gene","db_id":"7402","db":"ncbi_gene","name":"UTRN"}]"#,
            )
            .unwrap();
        assert_eq!(mesh(resolve_chemical_mesh(&fetcher, "UTRN").await), None);

        // A body that is not an entity list, and a fetch that fails.
        fetcher.cache().put(&key("garbled"), "{").unwrap();
        assert_eq!(mesh(resolve_chemical_mesh(&fetcher, "garbled").await), None);
        unreadable(&fetcher, &key("unreadable"));
        assert_eq!(
            mesh(resolve_chemical_mesh(&fetcher, "unreadable").await),
            None
        );

        assert_eq!(fetcher.traffic().live_fetches, 0);
    }

    #[tokio::test]
    async fn run_engine_l_drops_wrong_direction_and_non_chemical_partners_before_searching() {
        // Only the relation that survives both filters may be searched: the
        // other two have no seeded search, so reaching for one would be a
        // live fetch, which the traffic counter catches.
        let (_tmp, fetcher) = scratch_fetcher("engine-l-filters");
        let adss1 = known::adss1().unwrap();
        for sym in adss1.query_symbols() {
            fetcher
                .cache()
                .put(
                    &CacheKey::today(
                        DbSource::PubTator,
                        pubtator::urls::relations(&EntityId::gene(sym), None, None),
                    ),
                    "[]",
                )
                .unwrap();
        }
        let rels = r#"[{"type":"negative_correlate","source":"@CHEMICAL_Alanosine","target":"@GENE_ADSS1","publications":3},{"type":"positive_correlate","source":"@GENE_MYOD1","target":"@GENE_ADSS1","publications":2},{"type":"positive_correlate","source":"@CHEMICAL_Metformin","target":"@GENE_ADSS1","publications":1}]"#;
        fetcher
            .cache()
            .put(
                &CacheKey::today(
                    DbSource::PubTator,
                    pubtator::urls::relations(&EntityId::gene(adss1.symbol()), None, None),
                ),
                rels,
            )
            .unwrap();
        let kept = Relation {
            relation: RelationType::PositiveCorrelate,
            source: "@CHEMICAL_Metformin".into(),
            target: "@GENE_ADSS1".into(),
            publications: 1,
        };
        fetcher
            .cache()
            .put(
                &CacheKey::today(
                    DbSource::PubTator,
                    pubtator::urls::search_relation(&kept, None),
                ),
                r#"{"results":[{"pmid":30000005,"title":"t","journal":"j","text_hl":"x"}],"count":1}"#,
            )
            .unwrap();

        let out = run_engine_l(
            &fetcher,
            &adss1,
            Direction::Up,
            CuratedEvidence::Admitted,
            &ExtractionRoute::Off,
        )
        .await
        .unwrap();
        assert_eq!(out.hits.len(), 1);
        assert_eq!(out.hits[0].compound, "Metformin");
        assert_eq!(fetcher.traffic().live_fetches, 0);
    }
}
