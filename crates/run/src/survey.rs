//! Reading the literature at the end of a run (`D-084`, `D-092`).
//!
//! After the three layers, a run that reads the literature makes one list of
//! papers: those the publication indexes return for the case's own gene, and
//! those Engine L retrieved for a compound and a target. It fetches the
//! first gene papers PMC holds and every compound-and-target paper, has the
//! chosen model read them, then assesses every compound the readings name
//! against the disease-model route's four slots. The outcome is written to
//! `Layer3Report::literature`.
//!
//! A piece Engine L already had read is the same question, so its answer
//! comes from the cache. The paralog route reads nothing from here, so this
//! step cannot change what that route emits: an amount read in a gene paper
//! is reported and fills nothing.

use crate::inputs::SurveySpec;
use dr_core::compound::CompoundRef;
use dr_core::disease_model::{
    AmountRead, CompoundMention, DiseaseModelBuilder, LiteratureEvidence, LiteratureReport,
    PaperNotRead, Replication,
};
use dr_layer1::CaseInput;
use dr_layer2::Layer2Report;
use dr_layer3::Layer3Report;
use dr_layer3::direction::{OnSidesLibrary, run_direction_check};
use dr_sources::Fetcher;
use dr_sources::ema::EmaLookup;
use dr_sources::free_copy::FreeCopyRoute;
use dr_sources::reader::ReaderModel;
use dr_survey::store::SurveyStore;
use dr_survey::{PaperPage, PaperRow, fetch, read, route, search};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The model that reads, and where its signed-in tool is.
#[derive(Debug, Clone)]
pub struct SurveyReader<'a> {
    pub model: &'a ReaderModel,
    pub tool: Option<PathBuf>,
}

/// Survey the literature for `case` and assess what it names.
///
/// Never fails the run: a survey that could not be made is
/// [`LiteratureEvidence::Failed`], which says nothing about the literature.
#[allow(clippy::too_many_arguments)]
pub async fn survey_case(
    fetcher: &Fetcher,
    spec: &SurveySpec,
    workspace: &Path,
    replication: Replication,
    case: &CaseInput,
    layer2: &Layer2Report,
    layer3: &Layer3Report,
    reader: &SurveyReader<'_>,
    ema: &EmaLookup<'_>,
    free_copies: &FreeCopyRoute,
) -> LiteratureEvidence {
    match survey(
        fetcher,
        spec,
        workspace,
        replication,
        case,
        layer2,
        layer3,
        reader,
        ema,
        free_copies,
    )
    .await
    {
        Ok(report) => LiteratureEvidence::Ran(Box::new(report)),
        Err(why) => LiteratureEvidence::Failed { why },
    }
}

#[allow(clippy::too_many_arguments)]
async fn survey(
    fetcher: &Fetcher,
    spec: &SurveySpec,
    workspace: &Path,
    replication: Replication,
    case: &CaseInput,
    layer2: &Layer2Report,
    layer3: &Layer3Report,
    reader: &SurveyReader<'_>,
    ema: &EmaLookup<'_>,
    free_copies: &FreeCopyRoute,
) -> Result<LiteratureReport, String> {
    let dir = if spec.dir.is_absolute() {
        spec.dir.clone()
    } else {
        workspace.join(&spec.dir)
    };
    let store = SurveyStore::new(dir);
    // The same topic and genes Engine L read its papers about, so a piece
    // both read is one question and one answer.
    let (topic, genes) = search::asking(
        fetcher,
        &case.gene_symbol,
        &case.disease_name,
        layer2
            .target_reports
            .iter()
            .map(|t| t.target.symbol().to_string()),
    )
    .await;
    let slug = topic.slug();
    let earlier = store.load(&slug).map_err(|e| e.to_string())?;
    let mut survey = search::search(fetcher, &topic, spec.limit, earlier.as_ref(), &spec.indexes)
        .await
        .map_err(|e| e.to_string())?;
    survey.genes = genes.clone();

    // The gene's papers to fetch: those an earlier run or a person already
    // fetched come first, then the search's order, among those PMC holds.
    let mut rows: Vec<PaperRow> = survey
        .papers
        .iter()
        .filter(|r| r.pmcid.is_some())
        .cloned()
        .collect();
    rows.sort_by_key(|r| r.counts.is_none());
    rows.truncate(spec.fetch_top);
    // These are read whole. A paper only a compound-and-target search
    // retrieved has just the pieces naming its pair read.
    let gene_papers: BTreeSet<String> = rows.iter().map(|r| r.key.clone()).collect();

    // The papers Engine L fetched for a compound and a target join the list,
    // each with the pieces that name its pair.
    let mut pair_pieces: BTreeMap<u32, BTreeSet<String>> = BTreeMap::new();
    let listed_before = survey.papers.len();
    for report in &layer2.target_reports {
        for paper in &report.extraction.papers {
            pair_pieces
                .entry(paper.pmid)
                .or_default()
                .extend(paper.pieces.iter().cloned());
            search::merge(
                &mut survey.papers,
                PaperRow::of_pmid(
                    paper.pmid,
                    &paper.title,
                    paper.doi.as_deref(),
                    paper.pmcid.as_deref(),
                    vec![dr_survey::Pair {
                        compound: paper.compound.clone(),
                        gene: report.target.symbol().to_string(),
                    }],
                ),
            );
        }
    }
    let pair_papers = survey.papers.len() - listed_before;
    store.save(&survey).map_err(|e| e.to_string())?;
    for row in survey.papers.iter().filter(|r| !r.wanted_for.is_empty()) {
        let has_pieces = row
            .pmid
            .is_some_and(|p| pair_pieces.get(&p).is_some_and(|l| !l.is_empty()));
        if has_pieces && !rows.iter().any(|r| r.key == row.key) {
            rows.push(row.clone());
        }
    }
    let mut papers: Vec<(PaperRow, PaperPage)> = Vec::new();
    for row in rows {
        let page = match store.load_page(&slug, &row).map_err(|e| e.to_string())? {
            Some(page) => page,
            None => {
                let (page, _) = fetch::fetch_text(fetcher, &row, free_copies).await;
                store
                    .save_page(&slug, &row, &page)
                    .map_err(|e| e.to_string())?;
                page
            }
        };
        survey.absorb(&page);
        papers.push((row, page));
    }

    // Every fetched paper is read. A piece that could not be read stays
    // unread, is tried again by the next run, and is reported: it is not a
    // finding of nothing.
    let mut not_fully_read = Vec::new();
    for (row, page) in papers.iter_mut() {
        let readable = read::readable(page);
        if readable.is_empty() {
            not_fully_read.push(PaperNotRead {
                paper: row.key.clone(),
                pieces: 0,
                why: "nothing fetched for it can be shown to a model".into(),
            });
            continue;
        }
        let whole = gene_papers.contains(&row.key);
        let for_a_pair = row.pmid.and_then(|p| pair_pieces.get(&p));
        let unread: Vec<usize> = readable
            .into_iter()
            .filter(|i| page.pieces[*i].reading.is_none())
            .filter(|i| whole || for_a_pair.is_some_and(|l| l.contains(&page.pieces[*i].label)))
            .collect();
        let mut failed = 0;
        let mut why = None;
        for i in unread {
            match read::read_piece(
                fetcher,
                reader.model,
                reader.tool.clone(),
                &topic,
                &genes,
                page,
                i,
            )
            .await
            {
                Ok(()) => store
                    .save_page(&slug, row, page)
                    .map_err(|e| e.to_string())?,
                Err(e) => {
                    failed += 1;
                    why.get_or_insert_with(|| e.to_string());
                }
            }
        }
        if let Some(why) = why {
            not_fully_read.push(PaperNotRead {
                paper: row.key.clone(),
                pieces: failed,
                why,
            });
        }
        survey.absorb(page);
    }
    store.save(&survey).map_err(|e| e.to_string())?;

    let amounts = papers
        .iter()
        .flat_map(|(row, page)| page.amounts().map(move |(piece, a)| (row, piece, a)))
        .map(|(row, piece, a)| AmountRead {
            paper: row.key.clone(),
            piece: piece.label.clone(),
            compound: a.agent.clone(),
            gene: a.gene.clone(),
            amount: a.describe(),
            system: a.system.clone(),
            quote: a.quote.clone(),
        })
        .collect();

    let gathered = route::gather(&papers);
    let onsides = OnSidesLibrary::builtin();
    let mut emitted = Vec::new();
    let mut leads = Vec::new();
    for (name, results) in gathered.compounds.values() {
        let checked = run_direction_check(
            fetcher,
            name,
            layer3.disease_gene.symbol(),
            None,
            &layer3.hazard_keywords,
            &onsides,
            ema,
        )
        .await;
        let assessed = match checked {
            Ok((verdict, compound)) => DiseaseModelBuilder::new(
                compound,
                results.clone(),
                &case.target_tissues,
                replication,
            )
            .safety(verdict)
            .assess(),
            // The check could not be run: no verdict, and no identity either,
            // since both come from the one label (`D-034`).
            Err(_) => DiseaseModelBuilder::new(
                CompoundRef::unresolved(name),
                results.clone(),
                &case.target_tissues,
                replication,
            )
            .assess(),
        };
        match assessed {
            Ok(candidate) => emitted.push(candidate),
            Err(lead) => leads.push(*lead),
        }
    }
    // Drugs first, then by how many papers report an improvement.
    leads.sort_by(|a, b| {
        (
            a.not_an_approved_drug,
            std::cmp::Reverse(a.papers().len()),
            a.compound.name(),
        )
            .cmp(&(
                b.not_an_approved_drug,
                std::cmp::Reverse(b.papers().len()),
                b.compound.name(),
            ))
    });

    let considered: BTreeSet<String> = layer3
        .emitted_candidates
        .iter()
        .map(|c| c.candidate.compound().name().to_lowercase())
        .chain(
            layer3
                .withheld_candidates
                .iter()
                .map(|w| w.compound.to_lowercase()),
        )
        .collect();
    let also_named = gathered
        .compounds
        .iter()
        .filter(|(key, _)| considered.contains(*key))
        .map(|(_, (name, results))| CompoundMention {
            compound: name.clone(),
            papers: results
                .iter()
                .map(|r| r.paper.clone())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
        })
        .collect();

    Ok(LiteratureReport {
        survey: slug,
        query: survey.query.clone(),
        searched_on: survey.searched_on,
        papers_matching: survey.hit_count,
        papers_listed: survey.papers.len(),
        papers_fetched: papers.len(),
        papers_read: gathered.papers_read,
        not_fully_read,
        replication,
        emitted,
        leads,
        not_compounds: gathered.not_compounds,
        also_named,
        indexes: survey.indexes.iter().map(|i| i.describe()).collect(),
        pair_papers,
        amounts,
    })
}
