//! PubTator 3 BioC JSON: annotated **full text**, not a query snippet.
//!
//! # Why this module exists
//!
//! Engine L could establish that a compound regulates a target and never an
//! effect size (`OQ-13`). `D-040` read that as a failure of *extraction method*
//! and measured a deterministic parser at roughly 2 usable attributions in 10.
//! That measurement was taken over the wrong text.
//!
//! The `/search/` endpoint this crate already speaks returns `text_hl`: **one
//! query-matched highlight sentence per paper**, and nothing else. Measured on
//! the live cache 2026-10-30: of 21,086 cached result records — **4,134
//! distinct PMIDs**, the rest the same papers re-returned by other queries —
//! **0 carry an abstract**. So the corpus the ceiling probe parsed was 4,134
//! single sentences, each chosen by the search engine for matching the *query*
//! rather than for containing a number. A funnel that starts at "21,086
//! documents" and ends at 60 sentences is not measuring extraction; it is
//! measuring how often a relevance highlight happens to hold a magnitude.
//!
//! `publications/export/biocjson?pmids=…&full=true` returns the whole annotated
//! article. Measured on the same corpus: 101 papers yield **27,779 sentences**
//! and **72 candidate effect statements** — against 60 from all 4,134 papers by
//! the old route. The text was never the limit; the retrieval was.
//!
//! # What the format gives that a snippet cannot
//!
//! Every mention carries its **identifier and its character span**: an NCBI
//! gene id, a MeSH chemical id. So "is there a gene in this sentence" is
//! answered by PubTator's own NER at an offset, never by a regex over prose —
//! invariant 3 for genes and invariant 7 for compounds, at the point of
//! extraction. The markup in `text_hl` cannot do this; it has no offsets.
//!
//! Offsets are also the reason this module verifies rather than trusts. Across
//! 68,385 annotations in 120 cached articles, the recorded text matched the
//! slice at the recorded offset in **100%** of cases, and **0** passages held a
//! non-ASCII byte (PubTator normalises `μM` to `muM` and `±` to `+-`), so
//! character and byte offsets coincide for this source. That is a measured
//! property of today's responses, not a guarantee, and a silent drift in it
//! would attach the wrong accession to the right words — so [`parse_biocjson`]
//! checks each annotation against its own span and fails loudly instead.

use crate::pubtator::PubTatorError;
use dr_core::gene::GeneRef;
use dr_core::ids::Accession;
use serde::{Deserialize, Serialize};

/// Which part of an article a passage came from.
///
/// This is a category and not a string for the same reason [`dr_core::tissue`]
/// is (invariant 6): the decision that hangs off it is whether a number in the
/// text is a **result of this paper's own experiment**. Two sections carrying
/// numbers that are not that:
///
/// - `INTRO` / `DISCUSS` quote magnitudes from *other* papers. Measured in this
///   corpus: PMID 22028826's discussion says an "increase of approximately
///   2-fold in utrophin protein in muscle is sufficient for correction", which
///   is a threshold borrowed from earlier work, not a measurement of anything
///   the paper did.
/// - `METHODS` carries protocol quantities — concentrations, dilutions,
///   centrifuge speeds. It is the single largest source of magnitudes in the
///   corpus (522 of 1,141 in the first 101 articles) and none of them is an
///   effect.
///
/// `REF` is worse than useless: it is 42% of all passages and every cited title
/// that happens to contain "3-fold" reads as a finding of the citing paper.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Section {
    Title,
    Abstract,
    Introduction,
    Methods,
    Results,
    /// A figure caption. Captions report the paper's own measurements and are
    /// kept, but see [`Section::reports_a_measured_result`] — a caption also
    /// carries axis and normalisation references ("100% indicated by the dotted
    /// line"), which are not effects.
    FigureCaption,
    TableCaption,
    Discussion,
    Conclusion,
    Supplementary,
    /// The bibliography. Never a source of this paper's results.
    Reference,
    /// Abbreviation lists, competing interests, author contributions, funding.
    FrontOrBackMatter,
    /// A figure or table legend found in a free copy's text by
    /// [`crate::free_copy::sections`], not by a publisher's markup.
    ///
    /// **Labelled and not admitted.** `D-058` makes figure-derived numbers a
    /// lower trust tier whose weight needs its own gold set first, and a PDF
    /// legend's boundaries are guessed from layout, so a number here cannot
    /// yet count as this paper's measured result. A PubTator caption is
    /// [`Section::FigureCaption`] and is unaffected.
    FreeCopyLegend,
    /// A section type this table does not know. A claim about our vocabulary,
    /// not about the article — the same distinction `TissueMatch::UnknownTerm`
    /// draws, and the reason this is not silently folded into `Other`-as-false.
    Unknown(String),
}

impl Section {
    /// Resolve from BioC `infons`. `section_type` is present on full-text
    /// responses; the abstract-only response carries only `type`.
    pub fn parse(section_type: Option<&str>, infon_type: Option<&str>) -> Self {
        if let Some(s) = section_type {
            return match s.trim().to_ascii_uppercase().as_str() {
                "TITLE" => Self::Title,
                "ABSTRACT" => Self::Abstract,
                "INTRO" => Self::Introduction,
                "METHODS" => Self::Methods,
                "RESULTS" => Self::Results,
                "FIG" => Self::FigureCaption,
                "TABLE" => Self::TableCaption,
                "DISCUSS" => Self::Discussion,
                "CONCL" => Self::Conclusion,
                "SUPPL" => Self::Supplementary,
                "REF" => Self::Reference,
                "ABBR" | "COMP_INT" | "AUTH_CONT" | "ACK_FUND" | "FRONT" | "KEYWORD" => {
                    Self::FrontOrBackMatter
                }
                other => Self::Unknown(other.to_string()),
            };
        }
        match infon_type.map(str::trim) {
            Some("title") | Some("front") => Self::Title,
            Some("abstract") => Self::Abstract,
            Some(other) => Self::Unknown(other.to_string()),
            None => Self::Unknown(String::new()),
        }
    }

    /// Whether a magnitude in this section can be *this paper's own* measured
    /// result. An unknown section type answers `false`: failing closed is the
    /// preferred error for the same reason `D-020` gives.
    pub fn reports_a_measured_result(&self) -> bool {
        matches!(
            self,
            Self::Abstract
                | Self::Results
                | Self::FigureCaption
                | Self::TableCaption
                | Self::Supplementary
        )
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Title => "title",
            Self::Abstract => "abstract",
            Self::Introduction => "introduction",
            Self::Methods => "methods",
            Self::Results => "results",
            Self::FigureCaption => "figure_caption",
            Self::TableCaption => "table_caption",
            Self::Discussion => "discussion",
            Self::Conclusion => "conclusion",
            Self::Supplementary => "supplementary",
            Self::Reference => "reference",
            Self::FrontOrBackMatter => "front_or_back_matter",
            Self::FreeCopyLegend => "free_copy_legend",
            Self::Unknown(s) => s,
        }
    }
}

/// What kind of entity a mention is. PubTator 3 emits exactly these six across
/// the cached corpus (68,385 annotations): Gene 8,004, Chemical 6,269, Species
/// 2,071, Disease 2,062, CellLine 719, Variant 17 in the first 40 articles.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AnnotationKind {
    Gene,
    Chemical,
    Disease,
    Species,
    CellLine,
    Variant,
    Unknown(String),
}

impl AnnotationKind {
    pub fn parse(s: &str) -> Self {
        match s.trim() {
            "Gene" => Self::Gene,
            "Chemical" => Self::Chemical,
            "Disease" => Self::Disease,
            "Species" => Self::Species,
            "CellLine" => Self::CellLine,
            "Variant" | "Mutation" | "DNAMutation" | "ProteinMutation" => Self::Variant,
            other => Self::Unknown(other.to_string()),
        }
    }
}

/// A single entity mention, with the identifier PubTator resolved it to and the
/// span it occupies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BiocAnnotation {
    pub kind: AnnotationKind,
    /// `22288` for a gene, `MESH:D000077430` for a chemical. `None` when
    /// PubTator recognised the mention but could not normalise it — which is a
    /// statement about the mention, not a licence to fall back to the surface
    /// string.
    pub identifier: Option<String>,
    pub text: String,
    /// Byte offset into the owning passage's `text`, already converted from the
    /// document-absolute offset the API reports and checked against `text`.
    pub offset_in_passage: usize,
    /// Document-absolute offset, as reported. Carried for provenance.
    pub document_offset: usize,
    /// Who found this mention. Absent from PubTator's JSON, so a parsed
    /// annotation is [`MentionSource::Tagger`].
    #[serde(default)]
    pub source: MentionSource,
}

/// Who located a mention, which decides the [`Grounding`] it can report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MentionSource {
    /// PubTator's tagger, at this offset.
    #[default]
    Tagger,
    /// A whole-word match of a name this pipeline supplied, in text no tagger
    /// read (a free copy's PDF text). Its identifier, where it has one, is the
    /// one that name was resolved to, never one read off this occurrence.
    NameMatch,
}

impl BiocAnnotation {
    pub fn end_in_passage(&self) -> usize {
        self.offset_in_passage + self.text.len()
    }

    /// The NCBI gene accession, for a gene mention.
    ///
    /// Note what this does **not** do: resolve orthology. PMID 22028826
    /// annotates `utrophin` as NCBI **22288**, which is *mouse* Utrn, not human
    /// `UTRN` (7402) — the paper's experiments are in mouse C2C12 cells. An
    /// extraction route that treats the two as the same gene would claim human
    /// evidence from a mouse assay, so the species belongs in the candidate's
    /// context and the accession stays exactly what the source said
    /// (invariant 3).
    pub fn to_gene_ref(&self) -> Result<GeneRef, PubTatorError> {
        if self.kind != AnnotationKind::Gene {
            return Err(PubTatorError::NotAnNcbiGene {
                db: format!("{:?}", self.kind),
            });
        }
        let id = self
            .identifier
            .as_deref()
            .ok_or_else(|| PubTatorError::NotAnNcbiGene {
                db: "unnormalised gene mention".to_string(),
            })?;
        // PubTator reports a bare NCBI gene id. A mention it could not
        // normalise has no accession, and there is no fallback to the surface
        // symbol: invariant 3 makes the accession the identity.
        let numeric: u32 = id
            .trim()
            .parse()
            .map_err(|_| PubTatorError::NotAnNcbiGene { db: id.to_string() })?;
        let acc = Accession::ncbi_gene(numeric)?;
        Ok(GeneRef::new(acc, self.text.clone()))
    }

    /// The MeSH identifier, for a chemical mention.
    pub fn mesh_id(&self) -> Option<&str> {
        if self.kind != AnnotationKind::Chemical {
            return None;
        }
        self.identifier.as_deref()
    }

    /// Whether this chemical is a vehicle or buffer rather than a candidate
    /// agent. Measured: DMSO is the third most frequent chemical in candidate
    /// sentences in this corpus and it is always the *comparator*, so counting
    /// it as an agent inflates the "one unambiguous chemical" population.
    ///
    /// Note this keys on the **MeSH identifier**, not the name — a vehicle is
    /// recognised by what it resolved to, which is invariant 7's argument
    /// against name-shape rules.
    pub fn is_vehicle(&self) -> bool {
        matches!(
            self.mesh_id(),
            Some("MESH:D004121")      // dimethyl sulfoxide
                | Some("MESH:D000431") // ethanol
                | Some("MESH:D014867") // water
                | Some("MESH:D012965") // sodium chloride
                | Some("MESH:D002713") // chloroform
        )
    }
}

/// A sentence, with its span inside the owning passage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sentence {
    pub text: String,
    pub start_in_passage: usize,
    pub end_in_passage: usize,
}

/// One passage of an article: a paragraph, a caption, a reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BiocPassage {
    pub section: Section,
    /// Document-absolute offset of `text`.
    pub document_offset: usize,
    pub text: String,
    pub annotations: Vec<BiocAnnotation>,
    /// The image a figure caption describes, from BioC's `id` and `file`
    /// infons. `None` on every other passage, and on a caption whose export
    /// names no file (`D-068`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub figure: Option<FigureFile>,
}

/// The figure a BioC caption belongs to: its id in the article (`fig3`) and
/// the image file PMC stores it under (`pone.0026169.g003.jpg`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FigureFile {
    pub id: Option<String>,
    pub file: String,
}

impl BiocPassage {
    /// Split into sentences, keeping byte spans so annotations can be located.
    ///
    /// Deliberately crude — a sentence splitter that is clever about `et al.`
    /// and `Fig. 5B` would be a project of its own, and the consumer of this is
    /// an extractor that reads the text, not a parser that trusts the split.
    /// The spans are what matter.
    pub fn sentences(&self) -> Vec<Sentence> {
        let bytes = self.text.as_bytes();
        let mut out = Vec::new();
        let mut start = 0usize;
        let mut i = 0usize;
        while i < bytes.len() {
            if matches!(bytes[i], b'.' | b';' | b'?' | b'!') {
                let mut j = i + 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j > i + 1 || j == bytes.len() {
                    if self.text.is_char_boundary(start) && self.text.is_char_boundary(i + 1) {
                        let text = self.text[start..i + 1].trim().to_string();
                        if !text.is_empty() {
                            out.push(Sentence {
                                text,
                                start_in_passage: start,
                                end_in_passage: i + 1,
                            });
                        }
                    }
                    start = j;
                    i = j;
                    continue;
                }
            }
            i += 1;
        }
        if start < bytes.len() && self.text.is_char_boundary(start) {
            let text = self.text[start..].trim().to_string();
            if !text.is_empty() {
                out.push(Sentence {
                    text,
                    start_in_passage: start,
                    end_in_passage: self.text.len(),
                });
            }
        }
        out
    }

    /// The mentions whose span begins inside this sentence.
    ///
    /// This is the whole point of using BioC over `text_hl`: membership is an
    /// offset comparison against PubTator's own NER, so "a gene is named here"
    /// is not a regex result.
    pub fn annotations_in(&self, sentence: &Sentence) -> Vec<&BiocAnnotation> {
        self.annotations
            .iter()
            .filter(|a| {
                a.offset_in_passage >= sentence.start_in_passage
                    && a.offset_in_passage < sentence.end_in_passage
            })
            .collect()
    }

    /// Mentions of `kind` in this sentence, including occurrences the tagger
    /// missed whose surface form it normalised elsewhere in this passage.
    ///
    /// See [`Grounding`] for why the second tier exists and what it does not
    /// relax. Results are ordered by position in the sentence, and an
    /// occurrence annotated here is never reported as the weaker tier.
    pub fn resolve_in_sentence<'a>(
        &'a self,
        sentence: &Sentence,
        kind: &AnnotationKind,
    ) -> Vec<ResolvedMention<'a>> {
        let mut out: Vec<ResolvedMention<'a>> = self
            .annotations_in(sentence)
            .into_iter()
            .filter(|a| &a.kind == kind)
            .map(|a| ResolvedMention {
                annotation: a,
                grounding: match a.source {
                    MentionSource::Tagger => Grounding::AnnotatedHere,
                    MentionSource::NameMatch => Grounding::NameMatchOnly,
                },
                offset_in_sentence: a.offset_in_passage - sentence.start_in_passage,
            })
            .collect();

        // Distinct normalised surface forms of this kind anywhere in the
        // passage. Longest first, so `utrophin A` would win over `utrophin`.
        // Only the tagger's: a name match already found every occurrence of
        // its name, and borrowing its identifier here would report it as a
        // form the tagger normalised.
        let mut forms: Vec<&BiocAnnotation> = self
            .annotations
            .iter()
            .filter(|a| {
                &a.kind == kind && a.identifier.is_some() && a.source == MentionSource::Tagger
            })
            .collect();
        forms.sort_by_key(|a| std::cmp::Reverse(a.text.len()));

        let lower = sentence.text.to_ascii_lowercase();
        for form in forms {
            if form.text.is_empty() {
                continue;
            }
            let needle = form.text.to_ascii_lowercase();
            for pos in whole_word_occurrences(&lower, &needle) {
                let already = out.iter().any(|m| {
                    m.offset_in_sentence <= pos
                        && pos < m.offset_in_sentence + m.annotation.text.len()
                });
                if already {
                    continue;
                }
                out.push(ResolvedMention {
                    annotation: form,
                    grounding: Grounding::SameFormInPassage,
                    offset_in_sentence: pos,
                });
            }
        }
        out.sort_by_key(|m| m.offset_in_sentence);
        out
    }
}

/// How a mention in a sentence came by its accession.
///
/// Two tiers because they are two different claims, and the weaker one must not
/// pass for the stronger (invariant 2's argument, one layer down).
///
/// The weaker tier exists because of a measured miss. In PMID 22028826's figure
/// caption, `utrophin` occurs at passage offsets 154, 441, 586 and 733, and
/// PubTator annotated **441, 586 and 733 — not 154**, which is the one inside
/// "1.8-fold increase in utrophin A mRNA": the single most important gene
/// mention in the paper, in the sentence that carries the effect size, in the
/// known-answer case for `OQ-13`. Every chemical mention in the same caption
/// was annotated. So a gate that requires an annotated gene *in the sentence*
/// discards the one case this work exists to recover — the project's recurring
/// defect class (information present, dropped on the way to a decision) with a
/// new cause: the upstream tagger's recall, not our code.
///
/// Resolving it is not a keyword list and not a symbol lookup. The accession
/// still comes from PubTator, from a mention PubTator itself normalised, in the
/// **same passage**, with the **same surface form**. What is relaxed is only
/// the requirement that the tagger marked this particular occurrence.
///
/// A third tier exists for text no tagger has read: a free copy's PDF
/// (`D-058`). There the only evidence that a sentence names a gene is that a
/// name from its HGNC record occurs as a whole word, which is weaker than
/// either tagger tier and must say so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Grounding {
    /// PubTator annotated this occurrence, at this offset.
    AnnotatedHere,
    /// This occurrence is unannotated, but the identical surface form is
    /// annotated elsewhere in the same passage.
    SameFormInPassage,
    /// No tagger read this text. The occurrence is a whole-word match of a
    /// name this pipeline supplied: a gene's HGNC names, or the names a
    /// compound was resolved under.
    NameMatchOnly,
}

impl Grounding {
    /// Whether the tagger marked this exact occurrence.
    pub const fn is_annotated_here(self) -> bool {
        matches!(self, Self::AnnotatedHere)
    }
}

/// A mention located in a sentence, with how it was grounded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedMention<'a> {
    pub annotation: &'a BiocAnnotation,
    pub grounding: Grounding,
    /// Byte offset of this occurrence within the sentence.
    pub offset_in_sentence: usize,
}

/// Where a verbatim quote was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuoteLocation {
    pub section: Section,
    pub passage_index: usize,
    pub offset_in_passage: usize,
}

/// One article: title, abstract, and body when PMC carries the full text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BiocDocument {
    pub pmid: dr_core::Pmid,
    pub pmcid: Option<String>,
    pub passages: Vec<BiocPassage>,
    /// Where the text came from. PubTator's JSON does not carry this, so a
    /// parsed document is [`TextOrigin::PubTator`].
    #[serde(default)]
    pub origin: TextOrigin,
}

/// Which text a document is, so a reading from it can name its source.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "origin", rename_all = "snake_case")]
pub enum TextOrigin {
    /// PubTator's annotated export of the indexed article.
    #[default]
    PubTator,
    /// A free copy found outside PubMed Central and converted from PDF
    /// (`D-058`). Names the copy, because a preprint or an accepted
    /// manuscript is not the published paper.
    FreeCopy(crate::free_copy::FreeCopyCitation),
    /// The article's own text from PMC's open-access store (`D-092`).
    PmcOpenAccess,
}

impl TextOrigin {
    /// The copy, when this text is one.
    pub fn free_copy(&self) -> Option<&crate::free_copy::FreeCopyCitation> {
        match self {
            Self::FreeCopy(c) => Some(c),
            Self::PubTator | Self::PmcOpenAccess => None,
        }
    }
}

impl BiocDocument {
    /// Locate a quote that must appear **verbatim** in the retrieved text.
    ///
    /// This is the structural half of `CLAUDE.md`'s "never fabricate a
    /// citation". Invariant 5 lets a model propose a claim only by citing a
    /// retrieved source; a citation nobody checked is indistinguishable from an
    /// invented one, and every defect in this project's history has been of
    /// that shape. So an extracted claim carries the sentence it came from, and
    /// deterministic code answers whether those exact characters are in the
    /// article. Whitespace is normalised because a JSON round-trip through a
    /// model reflows it; nothing else is.
    ///
    /// Returns the **first** passage the quote occurs in, which is enough to
    /// establish that the article says it. A claim often appears twice — PMID
    /// 22028826 states its 1.2-fold result in both the Figure 5 caption and the
    /// results paragraph — and in that case the caption comes first.
    pub fn locate_verbatim(&self, quote: &str) -> Option<QuoteLocation> {
        let needle = normalize_whitespace(quote);
        if needle.is_empty() {
            return None;
        }
        for (i, p) in self.passages.iter().enumerate() {
            let hay = normalize_whitespace(&p.text);
            if let Some(pos) = hay.find(&needle) {
                return Some(QuoteLocation {
                    section: p.section.clone(),
                    passage_index: i,
                    offset_in_passage: pos,
                });
            }
        }
        None
    }

    /// Whether this document carries body text, as opposed to title plus
    /// abstract. Measured: of 4,134 distinct cached PMIDs only **666 (16.1%)**
    /// have a PMCID at all, so the addressable corpus for a magnitude is a
    /// sixth of the corpus for a relation.
    pub fn has_body_text(&self) -> bool {
        self.passages.iter().any(|p| {
            !matches!(
                p.section,
                Section::Title | Section::Abstract | Section::FrontOrBackMatter
            )
        })
    }

    pub fn passages_reporting_results(&self) -> impl Iterator<Item = &BiocPassage> {
        self.passages
            .iter()
            .filter(|p| p.section.reports_a_measured_result())
    }

    /// Every sentence that states a magnitude, with its grounded gene and
    /// chemical mentions.
    ///
    /// This is the funnel stage between "we retrieved the paper" and "we asked
    /// a model to read it": the set of sentences that could carry an effect
    /// size for *some* pair. `all_sections` keeps methods, introduction and
    /// discussion, which `Section::reports_a_measured_result` otherwise drops
    /// because a number there is a protocol quantity or another paper's result
    /// (`D-041`: `METHODS` alone holds 4,307 of 8,028 magnitudes and none is an
    /// effect).
    ///
    /// Selecting a sentence is not identifying anything. The mentions carry
    /// whatever PubTator normalised them to, 20% of chemicals are unnormalised
    /// (`identifier()` is `None`), and no accession, compound or measurand is
    /// established here — that is `verify`'s and invariants 3 and 7's work.
    pub fn candidate_statements(&self, all_sections: bool) -> Vec<CandidateStatement<'_>> {
        let mut out = Vec::new();
        for (i, p) in self.passages.iter().enumerate() {
            if matches!(p.section, Section::Reference)
                || (!all_sections && !p.section.reports_a_measured_result())
            {
                continue;
            }
            for sentence in p.sentences() {
                if !states_a_magnitude(&sentence.text) {
                    continue;
                }
                let genes = p.resolve_in_sentence(&sentence, &AnnotationKind::Gene);
                let chemicals = p
                    .resolve_in_sentence(&sentence, &AnnotationKind::Chemical)
                    .into_iter()
                    .filter(|m| !m.annotation.is_vehicle())
                    .collect();
                out.push(CandidateStatement {
                    passage_index: i,
                    section: p.section.clone(),
                    sentence,
                    genes,
                    chemicals,
                });
            }
        }
        out
    }
}

/// A sentence that states a magnitude, with the entities named in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateStatement<'a> {
    pub passage_index: usize,
    pub section: Section,
    pub sentence: Sentence,
    pub genes: Vec<ResolvedMention<'a>>,
    pub chemicals: Vec<ResolvedMention<'a>>,
}

/// How a gene mention was matched to the gene being asked about.
///
/// Two tiers for the same reason [`Grounding`] has two: the strong one is an
/// identifier comparison, the weak one is a surface form that HGNC sanctions
/// for this gene, and a caller that must not confuse them can tell them apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeneMatch {
    /// The mention's NCBI gene id is the one asked for.
    Accession,
    /// A different accession — usually a non-human ortholog — or none, under a
    /// name HGNC lists for this gene. Selects candidate text and asserts no
    /// identity: the accession is still whatever PubTator tagged.
    HgncName,
}

/// The accession and the names a gene may legitimately appear under.
///
/// Built from one HGNC record: the approved symbol, the approved **name**,
/// previous symbols (`D-008`) and aliases, plus the human NCBI gene id.
///
/// Both halves are load-bearing and each fails alone. Matching only the
/// accession misses the result sentence outright — PMID 22028826 writes
/// "utrophin" and never "UTRN", and the mention PubTator tagged there is
/// *mouse* utrophin (22288), not human UTRN (7402), because the experiment is
/// in C2C12 cells and mdx mice. Matching only names is invariant 3's error.
/// So the accession is the strong tier, an HGNC-sanctioned name is the weak
/// one, and [`GeneMatch`] says which applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneVocabulary {
    ncbi_gene: Option<u32>,
    names: Vec<String>,
    /// The same names as HGNC writes them, for matching text no tagger read.
    written: Vec<String>,
}

impl GeneVocabulary {
    /// `names` are compared case-insensitively against the whole mention.
    pub fn new(ncbi_gene: Option<u32>, names: impl IntoIterator<Item = String>) -> Self {
        let mut written: Vec<String> = names
            .into_iter()
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .collect();
        written.sort();
        written.dedup();
        let mut names: Vec<String> = written.iter().map(|n| n.to_ascii_lowercase()).collect();
        names.sort();
        names.dedup();
        Self {
            ncbi_gene,
            names,
            written,
        }
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// The names as given, with their case.
    ///
    /// A symbol is a name with no space and a capital or a digit in it
    /// (`UTRN`, `REST`, `DRP1`); [`crate::free_copy::ground`] matches those
    /// exactly as written, because `REST`, `CLOCK`, `MAX` and `SET` are also
    /// English words. Anything else (`utrophin`, `adenylosuccinate synthase
    /// 2`) is a name and is matched in any case.
    pub fn names_as_written(&self) -> &[String] {
        &self.written
    }

    pub const fn ncbi_gene(&self) -> Option<u32> {
        self.ncbi_gene
    }

    /// How this annotation matches, or `None` if it does not.
    pub fn match_of(&self, a: &BiocAnnotation) -> Option<GeneMatch> {
        if let (Some(want), Ok(g)) = (self.ncbi_gene, a.to_gene_ref())
            && dr_core::ids::Accession::ncbi_gene(want).is_ok_and(|w| *g.accession() == w)
        {
            return Some(GeneMatch::Accession);
        }
        let text = a.text.trim().to_ascii_lowercase();
        // Slice membership — whole-string equality against a closed list, not
        // the substring test invariant 6 bans. "drp1" must not match "drp10".
        self.names.contains(&text).then_some(GeneMatch::HgncName)
    }
}

impl CandidateStatement<'_> {
    /// Whether this sentence names both the chemical with this MeSH id and this
    /// gene, and on what basis the gene matched.
    ///
    /// The chemical is matched on its MeSH identifier only — never on the
    /// word, which is invariant 7's rule that a compound is not recognised by
    /// the shape of its name.
    pub fn is_about(&self, mesh: &str, gene: &GeneVocabulary) -> Option<GeneMatch> {
        let chem = self
            .chemicals
            .iter()
            .any(|m| m.annotation.mesh_id().is_some_and(|id| id == mesh));
        if !chem {
            return None;
        }
        // The strongest basis any mention in the sentence offers.
        self.genes
            .iter()
            .filter_map(|m| gene.match_of(m.annotation))
            .min_by_key(|m| match m {
                GeneMatch::Accession => 0,
                GeneMatch::HgncName => 1,
            })
    }
}

/// Whether a sentence states a magnitude of change: an `N-fold` or an `N%`.
///
/// Deliberately permissive — it is a funnel stage, not a judgement. A rank, a
/// p-value, a dose and a residual level all pass here and are rejected later
/// by `dr_layer2::extract::verify`, which is the only place that decides
/// whether a number is an effect size.
pub fn states_a_magnitude(s: &str) -> bool {
    let fold = s.split_whitespace().any(|tok| {
        tok.trim_end_matches([',', ';', ')', '.'])
            .strip_suffix("-fold")
            .and_then(|n| n.parse::<f64>().ok())
            .is_some()
    });
    let percent = s.char_indices().any(|(i, c)| {
        c == '%'
            && s[..i]
                .chars()
                .next_back()
                .is_some_and(|p| p.is_ascii_digit())
    });
    fold || percent
}

fn normalize_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Byte offsets where `needle` occurs in `haystack` as a whole word: the bytes
/// on either side, where there are any, are not ASCII letters or digits.
///
/// Both arguments are expected lower-cased with `to_ascii_lowercase`, which
/// leaves byte offsets unchanged. This is the one comparison a name may be
/// matched by. It is never a substring test: `ADSS` does not match inside
/// `ADSS2`, and `utrophin` does not match inside `utrophins`.
pub fn whole_word_occurrences(haystack: &str, needle: &str) -> Vec<usize> {
    let mut out = Vec::new();
    if needle.is_empty() {
        return out;
    }
    let bytes = haystack.as_bytes();
    let mut from = 0usize;
    while let Some(rel) = haystack.get(from..).and_then(|h| h.find(needle)) {
        let pos = from + rel;
        from = pos + needle.len();
        let before_ok = pos == 0 || !bytes[pos - 1].is_ascii_alphanumeric();
        let after = pos + needle.len();
        let after_ok = after >= bytes.len() || !bytes[after].is_ascii_alphanumeric();
        if before_ok && after_ok {
            out.push(pos);
        }
    }
    out
}

/// `None` for a mention PubTator recognised but could not normalise.
///
/// The API writes that as the **string `"-"`**, not as a missing key or a JSON
/// null, and 148 of 741 chemical mentions in candidate sentences (20.0%) are in
/// that state. Passing `"-"` through as an identifier would hand downstream code
/// a value that looks resolved and is not — which is how a tagged phrase like
/// `ss-adrenergic`, which is not a compound at all, acquires an accession.
/// Invariant 7 is explicit that a compound either resolves or does not, so this
/// collapses every spelling of "it did not" into `None`.
fn normalised_identifier(s: String) -> Option<String> {
    let t = s.trim();
    if t.is_empty() || t == "-" || t.eq_ignore_ascii_case("none") || t.eq_ignore_ascii_case("null")
    {
        return None;
    }
    Some(t.to_string())
}

// ---------------------------------------------------------------------------
// Deserialization
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct RawEnvelope {
    #[serde(rename = "PubTator3", default)]
    docs: Vec<RawDoc>,
}

#[derive(Deserialize)]
struct RawDoc {
    #[serde(default)]
    pmid: Option<serde_json::Value>,
    #[serde(default)]
    pmcid: Option<String>,
    #[serde(default)]
    passages: Vec<RawPassage>,
}

#[derive(Deserialize)]
struct RawPassage {
    #[serde(default)]
    infons: RawInfons,
    #[serde(default)]
    offset: usize,
    #[serde(default)]
    text: String,
    #[serde(default)]
    annotations: Vec<RawAnnotation>,
}

#[derive(Deserialize, Default)]
struct RawInfons {
    #[serde(default)]
    section_type: Option<String>,
    #[serde(rename = "type", default)]
    infon_type: Option<String>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    file: Option<String>,
}

#[derive(Deserialize)]
struct RawAnnotation {
    #[serde(default)]
    infons: RawAnnInfons,
    #[serde(default)]
    text: String,
    #[serde(default)]
    locations: Vec<RawLocation>,
}

#[derive(Deserialize, Default)]
struct RawAnnInfons {
    #[serde(rename = "type", default)]
    kind: Option<String>,
    #[serde(default)]
    identifier: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct RawLocation {
    offset: usize,
    #[serde(default)]
    length: usize,
}

/// Parse a `publications/export/biocjson` response.
///
/// Fails rather than degrades when an annotation's recorded text does not match
/// the span it claims. A mismatch means the offsets moved — and the failure
/// would otherwise be silent and attach a resolved accession to whatever words
/// happen to sit at that index, which is the most dangerous shape of bug this
/// project has: a confident claim built from a correct source read wrongly.
pub fn parse_biocjson(body: &str) -> Result<Vec<BiocDocument>, PubTatorError> {
    let env: RawEnvelope = serde_json::from_str(body)?;
    let mut out = Vec::with_capacity(env.docs.len());
    for d in env.docs {
        let pmid_raw = d
            .pmid
            .as_ref()
            .map(|v| match v {
                serde_json::Value::Number(n) => n.to_string(),
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .unwrap_or_default();
        let pmid = dr_core::Pmid::new(pmid_raw.trim().parse::<u32>().unwrap_or(0))?;

        let mut passages = Vec::with_capacity(d.passages.len());
        for p in d.passages {
            let section = Section::parse(
                p.infons.section_type.as_deref(),
                p.infons.infon_type.as_deref(),
            );
            let mut annotations = Vec::with_capacity(p.annotations.len());
            for a in p.annotations {
                let Some(loc) = a.locations.first() else {
                    continue;
                };
                let rel = loc.offset.checked_sub(p.offset).ok_or_else(|| {
                    PubTatorError::OffsetOutsidePassage {
                        pmid: pmid.get(),
                        offset: loc.offset,
                        passage_offset: p.offset,
                        mention: a.text.clone(),
                    }
                })?;
                // The verification the module docs promise: the recorded text
                // must be exactly what sits at the recorded span, and the
                // reported length must agree with it. The second half is the
                // non-ASCII guard — `length` is a character count, `text.len()`
                // is bytes, and they coincide only because PubTator normalises
                // `μM` to `muM`. If that ever stops being true this fails
                // instead of sliding every later offset in the passage.
                if loc.length != a.text.len() {
                    return Err(PubTatorError::AnnotationOffsetMismatch {
                        pmid: pmid.get(),
                        mention: a.text.clone(),
                        offset: rel,
                        found: format!(
                            "reported length {} but the mention is {} bytes",
                            loc.length,
                            a.text.len()
                        ),
                    });
                }
                let end = rel + a.text.len();
                let slice_matches = end <= p.text.len()
                    && p.text.is_char_boundary(rel)
                    && p.text.is_char_boundary(end)
                    && p.text[rel..end] == a.text;
                if !slice_matches {
                    return Err(PubTatorError::AnnotationOffsetMismatch {
                        pmid: pmid.get(),
                        mention: a.text.clone(),
                        offset: rel,
                        found: p
                            .text
                            .get(rel..end.min(p.text.len()))
                            .unwrap_or("<out of range>")
                            .to_string(),
                    });
                }
                let identifier = a.infons.identifier.and_then(|v| match v {
                    serde_json::Value::String(s) => normalised_identifier(s),
                    serde_json::Value::Number(n) => Some(n.to_string()),
                    _ => None,
                });
                annotations.push(BiocAnnotation {
                    kind: AnnotationKind::parse(a.infons.kind.as_deref().unwrap_or_default()),
                    identifier,
                    text: a.text,
                    offset_in_passage: rel,
                    document_offset: loc.offset,
                    source: MentionSource::Tagger,
                });
            }
            let figure = match (&section, p.infons.file) {
                (Section::FigureCaption, Some(file)) if !file.trim().is_empty() => {
                    Some(FigureFile {
                        id: p.infons.id.filter(|i| !i.trim().is_empty()),
                        file: file.trim().to_string(),
                    })
                }
                _ => None,
            };
            passages.push(BiocPassage {
                section,
                document_offset: p.offset,
                text: p.text,
                annotations,
                figure,
            });
        }
        out.push(BiocDocument {
            pmid,
            pmcid: d.pmcid.filter(|s| !s.trim().is_empty()),
            passages,
            origin: TextOrigin::PubTator,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    //! Edge states of the BioC parser and the sentence funnel, built on the
    //! captured `publications/export/biocjson?pmids=22028826&full=true`
    //! response. Where a test needs a shape that response does not carry, it
    //! edits one field of it and says so.

    use super::*;
    use crate::test_support::fixture;
    use serde_json::{Value, json};

    fn real() -> Value {
        serde_json::from_str(&fixture("pubtator_biocjson_22028826.json")).unwrap()
    }

    fn doc() -> BiocDocument {
        parse_biocjson(&fixture("pubtator_biocjson_22028826.json"))
            .unwrap()
            .remove(0)
    }

    /// The first annotation of the title passage: `Utrophin`, NCBI 7402.
    fn first_annotation(v: &mut Value) -> &mut Value {
        &mut v["PubTator3"][0]["passages"][0]["annotations"][0]
    }

    #[test]
    fn every_section_type_resolves_and_reports_its_own_name() {
        let table = [
            ("TITLE", Section::Title, "title"),
            ("ABSTRACT", Section::Abstract, "abstract"),
            ("INTRO", Section::Introduction, "introduction"),
            ("METHODS", Section::Methods, "methods"),
            ("RESULTS", Section::Results, "results"),
            ("FIG", Section::FigureCaption, "figure_caption"),
            ("TABLE", Section::TableCaption, "table_caption"),
            ("DISCUSS", Section::Discussion, "discussion"),
            ("CONCL", Section::Conclusion, "conclusion"),
            ("SUPPL", Section::Supplementary, "supplementary"),
            ("REF", Section::Reference, "reference"),
            (
                "ACK_FUND",
                Section::FrontOrBackMatter,
                "front_or_back_matter",
            ),
        ];
        for (raw, section, name) in table {
            assert_eq!(Section::parse(Some(raw), None), section, "{raw}");
            assert_eq!(section.as_str(), name);
        }
        for raw in ["ABBR", "COMP_INT", "AUTH_CONT", "FRONT", "KEYWORD"] {
            assert_eq!(
                Section::parse(Some(raw), None),
                Section::FrontOrBackMatter,
                "{raw}"
            );
        }
        assert_eq!(Section::FreeCopyLegend.as_str(), "free_copy_legend");
        let unknown = Section::parse(Some("APPENDIX"), None);
        assert_eq!(unknown, Section::Unknown("APPENDIX".into()));
        assert_eq!(unknown.as_str(), "APPENDIX");
        assert!(!unknown.reports_a_measured_result(), "fails closed");

        // The abstract-only response carries `type` and no `section_type`.
        assert_eq!(Section::parse(None, Some("front")), Section::Title);
        assert_eq!(Section::parse(None, Some(" abstract ")), Section::Abstract);
        assert_eq!(
            Section::parse(None, Some("paragraph")),
            Section::Unknown("paragraph".into())
        );
        assert_eq!(Section::parse(None, None), Section::Unknown(String::new()));
    }

    #[test]
    fn every_annotation_type_resolves_and_an_unknown_one_is_kept() {
        for raw in ["Variant", "Mutation", "DNAMutation", "ProteinMutation"] {
            assert_eq!(AnnotationKind::parse(raw), AnnotationKind::Variant);
        }
        assert_eq!(AnnotationKind::parse("CellLine"), AnnotationKind::CellLine);
        assert_eq!(
            AnnotationKind::parse("Chromosome"),
            AnnotationKind::Unknown("Chromosome".into())
        );
    }

    #[test]
    fn the_real_title_annotation_is_read_at_its_span() {
        let d = doc();
        assert_eq!(d.origin.free_copy(), None, "PubTator's own text");
        let a = &d.passages[0].annotations[0];
        assert_eq!(a.text, "Utrophin");
        assert_eq!(a.identifier.as_deref(), Some("7402"));
        assert_eq!(
            &d.passages[0].text[a.offset_in_passage..a.end_in_passage()],
            "Utrophin"
        );
        assert!(
            d.passages_reporting_results()
                .all(|p| p.section.reports_a_measured_result())
        );
        assert!(
            d.passages_reporting_results()
                .any(|p| p.section == Section::Results)
        );
        assert!(
            d.passages_reporting_results()
                .all(|p| p.section != Section::Title)
        );
    }

    #[test]
    fn a_pmid_sent_as_a_string_is_read_and_one_sent_as_anything_else_is_refused() {
        let mut v = real();
        v["PubTator3"][0]["pmid"] = json!("22028826");
        let d = parse_biocjson(&v.to_string()).unwrap();
        assert_eq!(d[0].pmid.get(), 22028826);

        v["PubTator3"][0]["pmid"] = json!(true);
        assert!(
            parse_biocjson(&v.to_string()).is_err(),
            "no PMID, no document"
        );
    }

    #[test]
    fn an_identifier_sent_as_a_number_is_kept_and_any_other_shape_is_none() {
        let mut v = real();
        first_annotation(&mut v)["infons"]["identifier"] = json!(7402);
        let d = parse_biocjson(&v.to_string()).unwrap().remove(0);
        assert_eq!(
            d.passages[0].annotations[0].identifier.as_deref(),
            Some("7402")
        );

        first_annotation(&mut v)["infons"]["identifier"] = json!([7402]);
        let d = parse_biocjson(&v.to_string()).unwrap().remove(0);
        assert_eq!(d.passages[0].annotations[0].identifier, None);
    }

    #[test]
    fn an_annotation_with_no_location_is_skipped() {
        let mut v = real();
        first_annotation(&mut v)["locations"] = json!([]);
        let d = parse_biocjson(&v.to_string()).unwrap().remove(0);
        assert!(
            d.passages[0]
                .annotations
                .iter()
                .all(|a| a.document_offset != 51 || a.text != "Utrophin")
        );
    }

    #[test]
    fn an_annotation_placed_before_its_passage_is_refused() {
        let mut v = real();
        let abstract_ = &mut v["PubTator3"][0]["passages"][1];
        let start = abstract_["offset"].as_u64().unwrap();
        abstract_["annotations"][0]["locations"][0]["offset"] = json!(start - 1);
        match parse_biocjson(&v.to_string()) {
            Err(PubTatorError::OffsetOutsidePassage {
                pmid,
                passage_offset,
                ..
            }) => {
                assert_eq!(pmid, 22028826);
                assert_eq!(passage_offset as u64, start);
            }
            other => panic!("expected OffsetOutsidePassage, got {other:?}"),
        }
    }

    #[test]
    fn a_reported_length_that_disagrees_with_the_mention_is_refused() {
        // The non-ASCII guard: a length in characters that is not the byte
        // length would slide every later offset in the passage.
        let mut v = real();
        first_annotation(&mut v)["locations"][0]["length"] = json!(9);
        match parse_biocjson(&v.to_string()) {
            Err(PubTatorError::AnnotationOffsetMismatch { mention, found, .. }) => {
                assert_eq!(mention, "Utrophin");
                assert!(found.contains("reported length 9"), "{found}");
            }
            other => panic!("expected AnnotationOffsetMismatch, got {other:?}"),
        }
    }

    #[test]
    fn an_empty_name_matches_nowhere() {
        assert!(whole_word_occurrences("utrophin", "").is_empty());
    }

    #[test]
    fn a_tagged_form_with_no_text_cannot_resolve_a_mention() {
        // A normalised gene form with no surface text, outside the sentence:
        // it must not be matched everywhere as the empty string.
        let mut d = doc();
        let p = &mut d.passages[0];
        let mut blank = p.annotations[0].clone();
        blank.text = String::new();
        blank.offset_in_passage = p.text.len();
        p.annotations.insert(0, blank);
        let sentence = p.sentences().remove(0);
        let found = p.resolve_in_sentence(&sentence, &AnnotationKind::Gene);
        assert!(found.iter().all(|m| !m.annotation.text.is_empty()));
        assert!(found.iter().any(|m| m.annotation.text == "Utrophin"));
    }

    #[test]
    fn an_accession_match_outranks_a_name_match() {
        // The body tags mouse Utrn (NCBI 22288). Asked about that accession
        // with "utrophin" also in the vocabulary, the stronger basis wins.
        let d = doc();
        let vocab = GeneVocabulary::new(Some(22288), ["utrophin".to_string()]);
        assert_eq!(vocab.ncbi_gene(), Some(22288));
        let bases: Vec<GeneMatch> = d
            .candidate_statements(false)
            .iter()
            .filter_map(|c| c.is_about("MESH:D000077430", &vocab))
            .collect();
        assert!(!bases.is_empty());
        assert!(bases.contains(&GeneMatch::Accession), "{bases:?}");

        let by_name = GeneVocabulary::new(None, ["utrophin".to_string()]);
        assert!(
            d.candidate_statements(false)
                .iter()
                .filter_map(|c| c.is_about("MESH:D000077430", &by_name))
                .all(|m| m == GeneMatch::HgncName)
        );
    }
}
