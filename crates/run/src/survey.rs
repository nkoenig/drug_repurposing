//! The literature survey a run makes, and its disease-model route (`D-084`).
//!
//! After the three layers, a run that asks for it surveys the literature on
//! the case's own gene: search, fetch the first papers PMC holds, have the
//! chosen model read them if a tool is given, then assess every compound the
//! readings name against the disease-model route's four slots. The outcome
//! is written to `Layer3Report::literature`.
//!
//! The paralog route never reads any of this, so it cannot change what that
//! route emits.

use crate::inputs::SurveySpec;
use dr_core::compound::CompoundRef;
use dr_core::disease_model::{
    CompoundMention, DiseaseModelBuilder, LiteratureEvidence, LiteratureReport, PaperNotRead,
    Replication,
};
use dr_layer1::CaseInput;
use dr_layer3::Layer3Report;
use dr_layer3::direction::{OnSidesLibrary, run_direction_check};
use dr_sources::Fetcher;
use dr_sources::ema::EmaLookup;
use dr_sources::reader::ReaderModel;
use dr_survey::store::SurveyStore;
use dr_survey::{PaperPage, PaperRow, Scope, fetch, read, route, search};
use std::collections::BTreeSet;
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
    layer3: &Layer3Report,
    reader: &SurveyReader<'_>,
    ema: &EmaLookup<'_>,
) -> LiteratureEvidence {
    match survey(
        fetcher,
        spec,
        workspace,
        replication,
        case,
        layer3,
        reader,
        ema,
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
    layer3: &Layer3Report,
    reader: &SurveyReader<'_>,
    ema: &EmaLookup<'_>,
) -> Result<LiteratureReport, String> {
    let dir = if spec.dir.is_absolute() {
        spec.dir.clone()
    } else {
        workspace.join(&spec.dir)
    };
    let store = SurveyStore::new(dir);
    let disease = Some(case.disease_name.trim().to_string()).filter(|d| !d.is_empty());
    let topic =
        search::topic_from_hgnc(fetcher, &case.gene_symbol, disease, Scope::TitleOrAbstract)
            .await
            .map_err(|e| e.to_string())?;
    let slug = topic.slug();
    let earlier = store.load(&slug).map_err(|e| e.to_string())?;
    let mut survey = search::search(fetcher, &topic, spec.limit, earlier.as_ref())
        .await
        .map_err(|e| e.to_string())?;
    store.save(&survey).map_err(|e| e.to_string())?;

    // Papers an earlier run or a person already fetched come first, then the
    // search's order, among those PMC holds. One already fetched is reused
    // as it was.
    let mut rows: Vec<PaperRow> = survey
        .papers
        .iter()
        .filter(|r| r.pmcid.is_some())
        .cloned()
        .collect();
    rows.sort_by_key(|r| r.counts.is_none());
    rows.truncate(spec.fetch_top);
    let mut papers: Vec<(PaperRow, PaperPage)> = Vec::new();
    for row in rows {
        let page = match store.load_page(&slug, &row).map_err(|e| e.to_string())? {
            Some(page) => page,
            None => {
                let page = fetch::fetch_page(fetcher, &row).await;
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
        let unread: Vec<usize> = readable
            .into_iter()
            .filter(|i| page.pieces[*i].reading.is_none())
            .collect();
        let mut failed = 0;
        let mut why = None;
        for i in unread {
            match read::read_piece(fetcher, reader.model, reader.tool.clone(), &topic, page, i)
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
    })
}
