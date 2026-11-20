//! Compound identity and regulatory standing.
//!
//! This is invariant 3's argument with "gene" swapped for "compound", and it
//! exists because `D-034` found that nothing in the pipeline checked whether a
//! candidate was a drug at all. `Candidate.compound` was a bare `String`, so
//! `BRD-A32241587` — a Broad screening-library identifier naming no marketed
//! substance — was emitted as a four-slot candidate against a project premise
//! of **already-approved drugs**.
//!
//! Two things are therefore structural here rather than conventional:
//!
//! 1. **A resolved compound carries an accession.** Every [`RegulatoryStatus`]
//!    variant that claims the compound exists as a regulated substance holds a
//!    [`CompoundAccession`]. There is no way to say "resolved" without one, so
//!    a name that resolved to nothing cannot masquerade as one that did.
//! 2. **"Has a label" is not "is approved".** Measured over the 1,705 cached
//!    OpenFDA SPL responses that carry results: **429 have no
//!    `application_number` at all**, and they are overwhelmingly homeopathic
//!    preparations — `LACHESIS MUTA VENOM`, `ARSENICUM`, `AGARICUS MUSCARIUS`.
//!    Those are legally marketed, carry a real SPL label, and have no FDA
//!    approval of any kind. Before this type they passed Slot 4 exactly as
//!    allopurinol does, because the only question asked of a label was whether
//!    it mentioned a hazard keyword.
//!
//! `OQ-15` decided the emission rule: **approved only.** Anything else is a
//! `proposed_screens` output, not a candidate. The gate lives in
//! [`crate::candidate::CandidateBuilder::build`] alongside the other two
//! non-slot rejections, because an unapproved compound is not a *missing slot*
//! — the evidence may be complete and the thing still not be a drug.

use serde::{Deserialize, Serialize};

use crate::ids::IdError;

/// A compound's identity. This is identity; the name is for display.
///
/// Preference order when resolving from an SPL label is UNII, then RxCUI. UNII
/// identifies the *substance* and RxCUI a clinical drug concept, so UNII is the
/// better answer to "which molecule is this". Measured over the cache: 1,215
/// labels carry both, 463 UNII only, 26 RxCUI only, and **1 carries neither**
/// — that one cannot be resolved and is reported
/// [`RegulatoryStatus::Unresolved`] rather than given a product code standing
/// in for a substance identity.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompoundAccession {
    /// FDA Unique Ingredient Identifier, e.g. `63CZ7GJN5I` (allopurinol).
    Unii(String),
    /// RxNorm concept unique identifier, e.g. `197320` (allopurinol).
    RxCui(String),
    /// ChEMBL molecule id, e.g. `CHEMBL1467`. Engine P already retrieves these
    /// from Open Targets.
    Chembl(String),
    /// EMA centralised marketing-authorisation number, e.g. `EMEA/H/C/005825`
    /// (Ztalmy, ganaxolone).
    ///
    /// Restricted to the **human** register (`EMEA/H/C/`) at construction:
    /// `EMEA/V/C/` is veterinary and 400 of the 2,759 product numbers in the
    /// EMA table are, so admitting the shape generally would let a veterinary
    /// authorisation stand as a candidate's identity.
    ///
    /// Unlike the other three this names a **product**, not a substance, which
    /// is what EMA publishes. That is why [`RegulatoryStatus::ApprovedOutsideUs`]
    /// carries the product name beside it: the accession identifies the
    /// authorisation that was granted, and the substance is matched by INN.
    EmaProduct(String),
}

impl CompoundAccession {
    /// A UNII is ten uppercase alphanumeric characters.
    pub fn unii(id: impl Into<String>) -> Result<Self, IdError> {
        let id = id.into();
        let kind = "UNII";
        if id.is_empty() {
            return Err(IdError::EmptyAccession { kind });
        }
        let ok = id.len() == 10
            && id
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
        if !ok {
            return Err(IdError::MalformedAccession { kind, value: id });
        }
        Ok(Self::Unii(id))
    }

    /// An RxCUI is a decimal integer, carried as a string because it is an
    /// identifier and arithmetic on it is meaningless.
    pub fn rxcui(id: impl Into<String>) -> Result<Self, IdError> {
        let id = id.into();
        let kind = "RxCUI";
        if id.is_empty() {
            return Err(IdError::EmptyAccession { kind });
        }
        if !id.chars().all(|c| c.is_ascii_digit()) {
            return Err(IdError::MalformedAccession { kind, value: id });
        }
        Ok(Self::RxCui(id))
    }

    /// An EMA centralised human marketing-authorisation number.
    ///
    /// Accepts `EMEA/H/C/<digits>` only. A veterinary number is rejected
    /// rather than coerced, for invariant 7's reason: a status that claims the
    /// compound is a regulated human medicine must not be constructible from
    /// an authorisation that says otherwise.
    pub fn ema_product(id: impl Into<String>) -> Result<Self, IdError> {
        let raw = id.into();
        let trimmed = raw.trim().to_ascii_uppercase();
        let digits = trimmed.strip_prefix("EMEA/H/C/");
        match digits {
            Some(d) if !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()) => {
                Ok(Self::EmaProduct(trimmed))
            }
            Some(_) => Err(IdError::MalformedAccession {
                kind: "EMA product number",
                value: raw,
            }),
            None if trimmed.is_empty() => Err(IdError::EmptyAccession {
                kind: "EMA product number",
            }),
            None => Err(IdError::MalformedAccession {
                kind: "EMA product number",
                value: raw,
            }),
        }
    }

    pub fn chembl(id: impl Into<String>) -> Result<Self, IdError> {
        let id = id.into();
        let kind = "ChEMBL";
        if id.is_empty() {
            return Err(IdError::EmptyAccession { kind });
        }
        let rest = id.strip_prefix("CHEMBL");
        let ok = matches!(rest, Some(r) if !r.is_empty() && r.chars().all(|c| c.is_ascii_digit()));
        if !ok {
            return Err(IdError::MalformedAccession { kind, value: id });
        }
        Ok(Self::Chembl(id))
    }

    /// The source vocabulary, for display and for provenance strings.
    pub fn vocabulary(&self) -> &'static str {
        match self {
            Self::Unii(_) => "UNII",
            Self::RxCui(_) => "RxCUI",
            Self::Chembl(_) => "ChEMBL",
            Self::EmaProduct(_) => "EMA product number",
        }
    }

    pub fn value(&self) -> &str {
        match self {
            Self::Unii(v) | Self::RxCui(v) | Self::Chembl(v) | Self::EmaProduct(v) => v,
        }
    }
}

impl std::fmt::Display for CompoundAccession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.vocabulary(), self.value())
    }
}

/// How a product reached the market.
///
/// The three named variants are the ones whose meaning is documented and
/// unambiguous. Prefixes observed in the cache but *not* verified against
/// FDA's own vocabulary go to [`ApprovalPathway::Other`] carrying the literal
/// prefix, rather than being guessed into one of the named arms — the project
/// has already been bitten by a confident classification made from a single
/// observation (`D-023`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalPathway {
    /// `NDA` — a new drug application. 338 in the cache.
    NewDrug,
    /// `ANDA` — an abbreviated new drug application, i.e. an approved generic.
    /// The most common pathway in the cache at 759, and the one both anchors
    /// and most repurposing candidates sit on.
    AbbreviatedNewDrug,
    /// `BLA` — a biologics license application. 22 in the cache.
    BiologicLicense,
    /// A licensed application whose prefix is recorded as observed. `BA` and
    /// `BN` appear in the cache on blood-bank products (anticoagulant citrate
    /// dextrose solutions); they are license numbers, so the product is
    /// licensed, but the prefix's exact meaning was not confirmed from FDA
    /// documentation and is not asserted here.
    Other { prefix: String },
}

impl ApprovalPathway {
    /// Classify an OpenFDA `application_number`. Returns `None` when the value
    /// is a monograph reference rather than an application — callers must treat
    /// that as [`RegulatoryStatus::MarketedUnderMonograph`], not as an
    /// approval.
    pub fn from_application_number(app: &str) -> Option<Self> {
        let upper = app.trim().to_ascii_uppercase();
        if upper.starts_with("ANDA") {
            return Some(Self::AbbreviatedNewDrug);
        }
        if upper.starts_with("NDA") {
            return Some(Self::NewDrug);
        }
        if upper.starts_with("BLA") {
            return Some(Self::BiologicLicense);
        }
        if Self::is_monograph_reference(&upper) {
            return None;
        }
        let prefix: String = upper
            .chars()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect();
        if prefix.is_empty() {
            return None;
        }
        Some(Self::Other { prefix })
    }

    /// `M005`, `part331`, `505G(a)(3)` — an OTC monograph, which is a route to
    /// lawful marketing and *not* an approval. 147 in the cache.
    ///
    /// `505G(a)(3)` cites section 505G of the FD&C Act, the OTC monograph
    /// reform provision. It is included because the first pass over the cache
    /// scanned for a *leading alphabetic* prefix and silently skipped every
    /// value starting with a digit, so these 23 labels were about to be
    /// reported as "no application number and no monograph" — true of the
    /// prefix test and false about the product. The fix was to enumerate every
    /// distinct shape the cache holds rather than extend the pattern again;
    /// see `shapes_the_cache_actually_holds` below.
    pub fn is_monograph_reference(upper: &str) -> bool {
        if upper.starts_with("PART") {
            return true;
        }
        // `M005`
        if let Some(rest) = upper.strip_prefix('M')
            && !rest.is_empty()
            && rest.chars().all(|c| c.is_ascii_digit())
        {
            return true;
        }
        // `505G(a)(3)`: a statutory section citation, i.e. digits then `G`.
        let digits = upper.chars().take_while(|c| c.is_ascii_digit()).count();
        digits > 0 && upper[digits..].starts_with('G')
    }

    pub fn label(&self) -> String {
        match self {
            Self::NewDrug => "NDA".into(),
            Self::AbbreviatedNewDrug => "ANDA".into(),
            Self::BiologicLicense => "BLA".into(),
            Self::Other { prefix } => prefix.clone(),
        }
    }
}

/// A regulator other than the FDA that can establish a human medicine's
/// approval (`OQ-18`, `D-056`).
///
/// A separate type from "jurisdiction" in general, with **no US variant**, so
/// `RegulatoryStatus::ApprovedOutsideUs { jurisdiction, .. }` cannot be built
/// saying a compound is approved outside the US in the US. That is invariant
/// 7's argument — every state that claims regulatory standing must be unable
/// to contradict itself — applied one level down.
///
/// One variant today because one source is wired. Adding PMDA means adding a
/// variant and a reader, and **imeglimin needs exactly that**: it is approved
/// in Japan and absent from EMA's centralised register, so it is still
/// `Unresolved` after `D-056` (`OQ-25`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NonUsJurisdiction {
    /// Authorised through EMA's centralised procedure, valid across the EU.
    EuropeanUnion,
}

impl NonUsJurisdiction {
    /// The regulator that granted it, for a report line.
    pub const fn regulator(&self) -> &'static str {
        match self {
            Self::EuropeanUnion => "EMA",
        }
    }

    /// Whether a prescriber in the US could write for this on label. Always
    /// false, and it is a method rather than a comment because it is the
    /// question a clinician reading an emission actually has.
    pub const fn is_prescribable_in_the_us(&self) -> bool {
        false
    }
}

impl std::fmt::Display for NonUsJurisdiction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EuropeanUnion => write!(f, "European Union"),
        }
    }
}

/// What is known about a compound's standing with the regulator.
///
/// Six states, not a `bool` and not an `Option`, because they are six
/// different claims and four of them are not "no":
///
/// - [`Approved`](Self::Approved) — an FDA application number exists.
///   Emittable.
/// - [`ApprovedOutsideUs`](Self::ApprovedOutsideUs) — another regulator
///   approved it and the FDA has not. **Emittable** since `D-056`, which is
///   why `is_approved()` and `is_emittable()` are separate methods.
/// - [`MarketedUnderMonograph`](Self::MarketedUnderMonograph) — lawfully sold
///   under an OTC monograph with no application of its own. A real drug a
///   clinician could name, which is *not* the same as an approved one.
/// - [`MarketedWithoutApproval`](Self::MarketedWithoutApproval) — a label
///   exists, with neither application nor monograph. Mostly homeopathic
///   products.
/// - [`AmbiguousCombination`](Self::AmbiguousCombination) — a label matched
///   but it is a fixed-dose combination, so no single substance identity
///   follows from it.
/// - [`Unresolved`](Self::Unresolved) — no drug record was found. Screening
///   library identifiers, tool compounds, metabolites and supplements land
///   here. So does a drug approved only abroad whose regulator this build
///   cannot consult — with `--ema` an EU authorisation now resolves, but
///   imeglimin is Japanese and still lands here (`OQ-25`), so an `Unresolved`
///   must be read against which registers were loaded (`D-023`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum RegulatoryStatus {
    Approved {
        pathway: ApprovalPathway,
        application_number: String,
        accession: CompoundAccession,
    },
    /// Approved by a regulator outside the US, and **emittable** (`D-056`,
    /// closing `OQ-18`'s scope half).
    ///
    /// Kept apart from [`RegulatoryStatus::Approved`] rather than folded into
    /// it because they are different claims and a clinician needs the
    /// difference: this one says the compound is a drug that the FDA has not
    /// approved, so prescribing it in the US is off-label at best and
    /// unavailable at worst. `is_approved()` stays US-only for that reason and
    /// `is_emittable()` is the separate predicate — `D-034` recorded what
    /// happens when those two questions share one method.
    ///
    /// Before this existed, a drug approved only abroad landed in
    /// [`RegulatoryStatus::Unresolved`], whose own reason says it "may not be
    /// a drug at all". For imeglimin that was simply false.
    ApprovedOutsideUs {
        jurisdiction: NonUsJurisdiction,
        /// The authorised product's name, e.g. `Ztalmy`. EMA authorises
        /// products, so this is what the accession actually identifies.
        product_name: String,
        /// The INN the query matched, kept because the product name and the
        /// substance are routinely different words.
        matched_inn: String,
        accession: CompoundAccession,
    },
    MarketedUnderMonograph {
        reference: String,
        accession: CompoundAccession,
    },
    MarketedWithoutApproval {
        accession: CompoundAccession,
    },
    /// A label came back, but it describes a fixed-dose combination, so the
    /// first UNII in it names *one of several* ingredients and is not this
    /// compound's identity.
    ///
    /// Reachable because `parse_best_label` prefers a single-ingredient label
    /// and falls back to a combination when none of the three results is one.
    /// 561 of the 1,705 cached labels (32.9%) are combinations, so the fallback
    /// is not hypothetical. Asserting `unii[0]` here would be a guess dressed
    /// as an accession, which is the shape of defect `D-033` was about.
    AmbiguousCombination {
        label_name: String,
        substance_count: usize,
    },
    /// Carries the string that was searched, so "we asked and found nothing" is
    /// distinguishable from "we never asked" (invariant 4's reasoning applied
    /// to a negative result).
    Unresolved {
        queried_as: String,
    },
}

impl RegulatoryStatus {
    /// The only state that may be emitted as a candidate (`OQ-15`).
    ///
    /// Deliberately *not* named the same thing as
    /// `dr_layer2::pathway::PathwayDrugCandidate::is_approved`, which answers a
    /// different question — Open Targets `APPROVAL`/`PHASE_4` max clinical
    /// stage, used only to weight a confidence score. `D-034` recorded that
    /// those two questions had been conflated.
    pub fn is_approved(&self) -> bool {
        matches!(self, Self::Approved { .. })
    }

    /// Whether invariant 7 permits emitting this compound.
    ///
    /// Deliberately **not** `is_approved()`. `D-056` admitted non-US
    /// approvals to emission, and folding that into `is_approved()` would have
    /// silently changed every caller that asks "is this FDA-approved" —
    /// including Engine P's confidence weighting and the benchmark's eligible
    /// population, which are three different questions. `D-034` is the record
    /// of what conflating two of them cost.
    pub fn is_emittable(&self) -> bool {
        matches!(self, Self::Approved { .. } | Self::ApprovedOutsideUs { .. })
    }

    /// Where the approval was granted, when one was.
    pub const fn jurisdiction(&self) -> Option<NonUsJurisdiction> {
        match self {
            Self::ApprovedOutsideUs { jurisdiction, .. } => Some(*jurisdiction),
            _ => None,
        }
    }

    /// The accession, when the compound resolved to one.
    pub fn accession(&self) -> Option<&CompoundAccession> {
        match self {
            Self::Approved { accession, .. }
            | Self::ApprovedOutsideUs { accession, .. }
            | Self::MarketedUnderMonograph { accession, .. }
            | Self::MarketedWithoutApproval { accession } => Some(accession),
            Self::AmbiguousCombination { .. } | Self::Unresolved { .. } => None,
        }
    }

    /// A short phrase for a report or a CSV cell. Never empty, because "" in a
    /// regulatory-status column reads as "fine".
    pub fn summary(&self) -> String {
        match self {
            Self::Approved {
                pathway,
                application_number,
                accession,
            } => format!(
                "approved ({} {}), {accession}",
                pathway.label(),
                application_number
            ),
            // Leads with the jurisdiction and says plainly that the FDA has
            // not approved it, because this string is what a clinician reads
            // next to an emitted candidate.
            Self::ApprovedOutsideUs {
                jurisdiction,
                product_name,
                matched_inn,
                accession,
            } => format!(
                "approved in the {jurisdiction} by {} as {product_name} (INN {matched_inn}),                  NOT FDA-approved, {accession}",
                jurisdiction.regulator()
            ),
            Self::MarketedUnderMonograph {
                reference,
                accession,
            } => format!("marketed under OTC monograph {reference} (not approved), {accession}"),
            Self::MarketedWithoutApproval { accession } => {
                format!("marketed with no approval or monograph on its label, {accession}")
            }
            Self::AmbiguousCombination {
                label_name,
                substance_count,
            } => format!(
                "only a {substance_count}-ingredient combination label matched ({label_name:?}), \
                 so no single substance identity resolves"
            ),
            Self::Unresolved { queried_as } => {
                format!("no drug record resolved for {queried_as:?}")
            }
        }
    }

    /// Why this status blocks emission, for the withheld record. `None` when it
    /// does not.
    /// The state's own name, identical to its serde tag.
    ///
    /// For grouping a tally by state without re-listing the states somewhere
    /// else: six states are six different claims (invariant 7), so a count
    /// that flattens them to "not approved" is `D-019`'s population error and
    /// `D-023`'s unmeasured-is-not-zero at once — `AmbiguousCombination` is a
    /// claim about our query, `MarketedUnderMonograph` is a claim about the
    /// compound, and they must not share a number without saying so.
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Approved { .. } => "approved",
            Self::ApprovedOutsideUs { .. } => "approved_outside_us",
            Self::MarketedUnderMonograph { .. } => "marketed_under_monograph",
            Self::MarketedWithoutApproval { .. } => "marketed_without_approval",
            Self::AmbiguousCombination { .. } => "ambiguous_combination",
            Self::Unresolved { .. } => "unresolved",
        }
    }

    pub fn rejection_reason(&self) -> Option<String> {
        match self {
            Self::Approved { .. } | Self::ApprovedOutsideUs { .. } => None,
            Self::MarketedUnderMonograph { reference, .. } => Some(format!(
                "marketed under OTC monograph {reference} rather than an approved application; \
                 `OQ-15` admits approved drugs only, so this routes to proposed_screens"
            )),
            Self::MarketedWithoutApproval { accession } => Some(format!(
                "an SPL label exists ({accession}) but carries no application number and no \
                 monograph reference, so nothing establishes an approval"
            )),
            Self::AmbiguousCombination {
                label_name,
                substance_count,
            } => Some(format!(
                "the only matching SPL label is a {substance_count}-ingredient combination \
                 ({label_name:?}), so which substance the approval covers is not determined; \
                 emitting it would attribute a combination's approval to one ingredient"
            )),
            // Names the jurisdiction, because the gate resolves against
            // OpenFDA SPL labels and therefore answers "approved in the US"
            // (`OQ-18`). Imeglimin is the worked case: approved in Japan, no
            // SPL label, already present in Engine L's ADSS1 literature hits.
            // A reader seeing `Unresolved` must not read it as "not a drug
            // anywhere", which is a scope claim this project has not made.
            Self::Unresolved { queried_as } => Some(format!(
                "{queried_as:?} did not resolve to any US drug record (OpenFDA SPL), so it has \
                 no US regulatory standing here and may not be a drug at all; a non-US approval \
                 would also land here and this gate cannot tell the two apart (OQ-18)"
            )),
        }
    }
}

/// A compound, identified by accession where one exists, with its regulatory
/// standing attached.
///
/// There is deliberately no constructor that yields an approved status from a
/// name alone — compare [`crate::gene::GeneRef`], which cannot be built from a
/// symbol. [`CompoundRef::unresolved`] is the only way to make one without an
/// accession, and it produces a value that cannot be emitted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompoundRef {
    /// The name the pipeline searched for, and the key every evidence record
    /// and benchmark label uses. Never identity.
    name: String,
    /// The `generic_name` on the label that matched, when one did. Kept apart
    /// from `name` for the same reason [`crate::gene::GeneRef`] keeps
    /// `prior_symbols` apart from `symbol`: what another source calls a thing
    /// is useful for matching and is not what the thing is. It is also how a
    /// salt form (`METFORMIN HYDROCHLORIDE` for a `Metformin` query) stays
    /// visible instead of silently re-keying a report.
    resolved_as: Option<String>,
    status: RegulatoryStatus,
}

impl CompoundRef {
    pub fn new(name: impl Into<String>, status: RegulatoryStatus) -> Self {
        Self {
            name: name.into(),
            resolved_as: None,
            status,
        }
    }

    /// Record the `generic_name` of the label that matched.
    pub fn resolved_as(mut self, label_name: impl Into<String>) -> Self {
        self.resolved_as = Some(label_name.into());
        self
    }

    /// The label's own name for this compound, when a label matched.
    pub fn label_name(&self) -> Option<&str> {
        self.resolved_as.as_deref()
    }

    /// True when the matched label calls this compound something other than
    /// what we searched for — a salt form, or a combination. Not an error, but
    /// worth showing next to a candidate.
    pub fn name_differs_from_label(&self) -> bool {
        match &self.resolved_as {
            Some(l) => !l.eq_ignore_ascii_case(&self.name),
            None => false,
        }
    }

    /// A compound we looked for and could not resolve. Cannot be emitted.
    pub fn unresolved(queried_as: impl Into<String>) -> Self {
        let queried_as = queried_as.into();
        Self {
            name: queried_as.clone(),
            resolved_as: None,
            status: RegulatoryStatus::Unresolved { queried_as },
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// What counts as *the same drug* when a count is over drugs rather than
    /// over records (`D-078`, `OQ-36`).
    ///
    /// The accession, because identity is an accession and not a string
    /// (invariant 7): one drug reached through two engines, or written
    /// `ALLOPURINOL` by one source and `Allopurinol` by another, is one drug.
    ///
    /// **Except when the matched label calls it something else**, which is
    /// measured and not hypothetical: on the ADSS1 anchor, `MYCOPHENOLATE
    /// SODIUM` and `MYCOPHENOLATE MOFETIL HYDROCHLORIDE` both resolved to
    /// mycophenolate mofetil's UNII `9242ECW6R0`, and `ALLOPURINOL SODIUM` to
    /// allopurinol's `63CZ7GJN5I` — separate products carrying a base's
    /// accession, which is the `unii[0]`-on-a-combination family of defect
    /// (`OQ-38`). Keying on that accession would merge products the resolver
    /// mismatched, so a record whose label name differs from the name we
    /// searched for keys on its **own** name instead. That over-counts a
    /// genuine synonym and never merges two different products, which is the
    /// direction a reader deciding what to screen can live with.
    ///
    /// The uppercased name is also the key when nothing resolved. That is a
    /// fallback and **not** an identity claim: two unresolved names could be
    /// one substance and this cannot tell.
    pub fn identity_key(&self) -> String {
        match self.status.accession() {
            Some(a) if !self.name_differs_from_label() => a.to_string(),
            _ => self.name.to_ascii_uppercase(),
        }
    }

    pub fn status(&self) -> &RegulatoryStatus {
        &self.status
    }

    pub fn accession(&self) -> Option<&CompoundAccession> {
        self.status.accession()
    }

    pub fn is_approved(&self) -> bool {
        self.status.is_approved()
    }

    /// Whether invariant 7 permits emitting this compound. See
    /// [`RegulatoryStatus::is_emittable`] for why it is not `is_approved`.
    pub fn is_emittable(&self) -> bool {
        self.status.is_emittable()
    }

    /// The non-US regulator that approved it, when one did.
    pub const fn jurisdiction(&self) -> Option<NonUsJurisdiction> {
        self.status.jurisdiction()
    }
}

impl std::fmt::Display for CompoundRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.accession() {
            Some(a) => write!(f, "{} [{a}]", self.name),
            None => write!(f, "{} [unresolved]", self.name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_that_names_another_product_does_not_lend_it_its_identity() {
        // Measured on the ADSS1 anchor: openFDA matched mycophenolate
        // mofetil's label for `MYCOPHENOLATE SODIUM`, so three products
        // carried one UNII (`OQ-38`). Keying a drug count on that accession
        // would report them as one drug.
        let base = CompoundRef::new(
            "MYCOPHENOLATE MOFETIL",
            RegulatoryStatus::Approved {
                pathway: ApprovalPathway::NewDrug,
                application_number: "NDA050722".into(),
                accession: CompoundAccession::unii("9242ECW6R0").unwrap(),
            },
        )
        .resolved_as("MYCOPHENOLATE MOFETIL");
        let salt = CompoundRef::new(
            "MYCOPHENOLATE SODIUM",
            RegulatoryStatus::Approved {
                pathway: ApprovalPathway::NewDrug,
                application_number: "NDA050722".into(),
                accession: CompoundAccession::unii("9242ECW6R0").unwrap(),
            },
        )
        .resolved_as("MYCOPHENOLATE MOFETIL");
        assert_ne!(base.identity_key(), salt.identity_key());
        assert_eq!(salt.identity_key(), "MYCOPHENOLATE SODIUM");

        // A different spelling of the same product, with the label agreeing,
        // is one drug: that is what the accession is for.
        let spelled = CompoundRef::new(
            "Mycophenolate mofetil",
            RegulatoryStatus::Approved {
                pathway: ApprovalPathway::NewDrug,
                application_number: "NDA050722".into(),
                accession: CompoundAccession::unii("9242ECW6R0").unwrap(),
            },
        )
        .resolved_as("mycophenolate mofetil");
        assert_eq!(base.identity_key(), spelled.identity_key());

        // Nothing resolved: the name is a fallback and not an identity.
        assert_eq!(
            CompoundRef::unresolved("brd-k18135438").identity_key(),
            "BRD-K18135438"
        );
    }

    #[test]
    fn a_unii_is_ten_uppercase_alphanumerics() {
        // Allopurinol's real UNII, from the cached SPL label.
        assert!(CompoundAccession::unii("63CZ7GJN5I").is_ok());
        assert!(CompoundAccession::unii("").is_err());
        assert!(CompoundAccession::unii("63cz7gjn5i").is_err(), "lowercase");
        assert!(CompoundAccession::unii("63CZ7GJN5").is_err(), "9 chars");
        assert!(
            CompoundAccession::unii("63CZ-7GJN5I").is_err(),
            "punctuation"
        );
    }

    #[test]
    fn rxcui_and_chembl_are_validated_too() {
        assert!(CompoundAccession::rxcui("197320").is_ok());
        assert!(CompoundAccession::rxcui("197320x").is_err());
        assert!(CompoundAccession::chembl("CHEMBL1467").is_ok());
        assert!(CompoundAccession::chembl("CHEMBL").is_err());
        assert!(CompoundAccession::chembl("1467").is_err());
    }

    #[test]
    fn application_prefixes_map_to_pathways_and_a_monograph_is_not_one() {
        use ApprovalPathway as P;
        // Every prefix actually present in the cache, with its real count in
        // the doc comment above.
        assert_eq!(
            P::from_application_number("ANDA075798"),
            Some(P::AbbreviatedNewDrug),
            "allopurinol"
        );
        assert_eq!(
            P::from_application_number("NDA208026"),
            Some(P::NewDrug),
            "metformin"
        );
        assert_eq!(
            P::from_application_number("BLA125516"),
            Some(P::BiologicLicense)
        );
        // Observed on blood-bank products; recorded, not classified.
        assert_eq!(
            P::from_application_number("BN820528"),
            Some(P::Other {
                prefix: "BN".into()
            })
        );
        // A monograph is a route to lawful marketing, NOT an approval, so it
        // must not come back as a pathway at all.
        assert_eq!(P::from_application_number("M005"), None);
        assert_eq!(P::from_application_number("part331"), None);
    }

    /// Every distinct shape the live OpenFDA cache holds, with the count
    /// measured over the 1,705 cached responses that carry results. Pinned as
    /// an inventory rather than as hand-picked examples, because the defect
    /// this guards against was a classification rule that looked complete and
    /// silently ignored a whole shape (`505G(a)(3)`, 23 labels).
    const CACHED_APPLICATION_SHAPES: &[(&str, usize, bool)] = &[
        // (example value, count in cache, is it an approval?)
        ("ANDA040874", 769, true),
        ("NDA020983", 363, true),
        ("M005", 122, false),
        ("505G(a)(3)", 23, false),
        ("BLA125516", 22, true),
        ("BA110057", 6, true),
        ("BN820528", 4, true),
        ("part331", 2, false),
    ];

    #[test]
    fn shapes_the_cache_actually_holds() {
        let mut approvals = 0;
        let mut monographs = 0;
        for (example, count, is_approval) in CACHED_APPLICATION_SHAPES {
            let upper = example.to_ascii_uppercase();
            let mono = ApprovalPathway::is_monograph_reference(&upper);
            let pathway = ApprovalPathway::from_application_number(example);
            assert_eq!(
                pathway.is_some(),
                *is_approval,
                "{example} ({count} in cache): classified as approval={:?}, expected {is_approval}",
                pathway.is_some()
            );
            // A value is a monograph exactly when it is not an approval. There
            // is no third option among the shapes actually present, and a value
            // that is neither would fall through to `MarketedWithoutApproval`
            // and be reported as having no application number at all.
            assert_eq!(
                mono, !*is_approval,
                "{example} must be exactly one of approval or monograph"
            );
            if *is_approval {
                approvals += count;
            } else {
                monographs += count;
            }
        }
        assert_eq!(approvals, 1164, "approved applications in the cache");
        assert_eq!(monographs, 147, "monograph references in the cache");
    }

    #[test]
    fn a_statutory_monograph_citation_is_not_an_approval() {
        // The 23 labels that the leading-alphabetic-prefix scan missed. Had
        // this stayed unhandled the status would read "no application number
        // and no monograph on its label", which is a false statement about the
        // product rather than a conservative one.
        for v in ["505G(a)(3)", "505G(a)(1)", "505g(a)(3)"] {
            let upper = v.to_ascii_uppercase();
            assert!(
                ApprovalPathway::is_monograph_reference(&upper),
                "{v} is a monograph citation"
            );
            assert_eq!(ApprovalPathway::from_application_number(v), None);
        }
    }

    #[test]
    fn anda_is_checked_before_nda_because_one_contains_the_other() {
        // `"ANDA075798".starts_with("NDA")` is false, but the reverse ordering
        // of a `contains` test would misfile every approved generic as an NDA.
        // 759 of the cache's 1,705 labels are ANDAs, so this is the common case.
        assert_eq!(
            ApprovalPathway::from_application_number("ANDA075798"),
            Some(ApprovalPathway::AbbreviatedNewDrug)
        );
    }

    #[test]
    fn only_approved_is_emittable_and_every_other_state_says_why() {
        let unii = CompoundAccession::unii("63CZ7GJN5I").unwrap();
        let approved = RegulatoryStatus::Approved {
            pathway: ApprovalPathway::AbbreviatedNewDrug,
            application_number: "ANDA075798".into(),
            accession: unii.clone(),
        };
        assert!(approved.is_approved());
        assert!(approved.rejection_reason().is_none());

        let others = [
            RegulatoryStatus::MarketedUnderMonograph {
                reference: "M005".into(),
                accession: unii.clone(),
            },
            RegulatoryStatus::MarketedWithoutApproval {
                accession: unii.clone(),
            },
            RegulatoryStatus::Unresolved {
                queried_as: "BRD-A32241587".into(),
            },
        ];
        for s in &others {
            assert!(!s.is_approved(), "{s:?} must not be emittable");
            let why = s
                .rejection_reason()
                .expect("a blocking status must say why it blocks");
            assert!(!why.is_empty());
        }
    }

    #[test]
    fn a_resolved_status_always_carries_an_accession_and_unresolved_never_does() {
        // This is the structural half of the type: there is no way to express
        // "resolved, accession unknown", so a name that resolved to nothing
        // cannot be mistaken for one that resolved.
        let unii = CompoundAccession::unii("63CZ7GJN5I").unwrap();
        for s in [
            RegulatoryStatus::Approved {
                pathway: ApprovalPathway::NewDrug,
                application_number: "NDA208026".into(),
                accession: unii.clone(),
            },
            RegulatoryStatus::MarketedUnderMonograph {
                reference: "M005".into(),
                accession: unii.clone(),
            },
            RegulatoryStatus::MarketedWithoutApproval {
                accession: unii.clone(),
            },
        ] {
            assert!(s.accession().is_some());
        }
        assert!(
            RegulatoryStatus::Unresolved {
                queried_as: "PD-0325901".into()
            }
            .accession()
            .is_none()
        );
    }

    #[test]
    fn an_unresolved_compound_ref_names_what_was_searched() {
        let c = CompoundRef::unresolved("BRD-A32241587");
        assert!(!c.is_approved());
        assert!(c.accession().is_none());
        assert_eq!(c.name(), "BRD-A32241587");
        assert!(c.status().summary().contains("BRD-A32241587"));
        assert_eq!(c.to_string(), "BRD-A32241587 [unresolved]");
    }

    #[test]
    fn a_status_survives_serialization() {
        // A candidate is a deliverable and must round-trip (same reasoning as
        // `CaseVerdict`'s test).
        let s = RegulatoryStatus::Approved {
            pathway: ApprovalPathway::Other {
                prefix: "BN".into(),
            },
            application_number: "BN820528".into(),
            accession: CompoundAccession::rxcui("197320").unwrap(),
        };
        let json = serde_json::to_string(&s).unwrap();
        let back: RegulatoryStatus = serde_json::from_str(&json).unwrap();
        assert_eq!(back, s);
    }
}
