# Phase 1 status, explained like you're five

*Updated 2026-11-19. What exists now, in plain words. The technical version is `ARCHITECTURE.md`; the decisions are `docs/decisions.md`.*

## The short version

Last time this file said we had built the rules but no detective. Now the detective exists, and it has worked twice. We also just built the scoreboard — and the first thing the scoreboard told us is that we had been grading ourselves against the wrong opponent.

## What the detective does now

You hand it a patient's gene and the exact spelling of what went wrong with it. It does three things in order.

**First it picks who to go after.** The broken gene usually can't be fixed, but genes have cousins that do nearly the same job. So it finds every cousin, ranks them seven different ways — how similar they look, whether they're switched on in the right part of the body, whether anyone has ever written about one covering for the other — and picks the most promising one. For our two patients it picked the cousins we hoped it would, without being told.

**Then it looks for something that turns that cousin up.** It reads the actual scientific literature and it reads measured experiments where someone dosed cells with a drug and counted what changed. It found the two papers we already knew about, cold, without being shown them. One of them was hiding under the gene's old name, which is exactly the trap we built the name-history machinery for.

**Then it tries to prove itself wrong.** This is the part that matters most. It checks whether the drug really hit the cousin and not the cousin's cousin. It reads the official FDA label to see whether the drug is known to *cause* the thing we're treating. It checks whether the drug can even reach the right part of the body. And it goes looking for papers that disagree with it.

It is strict about this. For our epilepsy patient, the best-known AI model's single top recommendation was a drug whose FDA label carries a boxed warning for causing seizures. Ours threw it out. It also threw out a long list of results that came from cancer cells in a dish, because a cancer cell is not a brain cell and we decided not to pretend otherwise.

Both patients came out with one candidate each, with all four stickers, a citation for every claim, and a little diagram of how the drug is supposed to work.

## The new part: the scoreboard

Working twice is not the same as working. If you build a machine around two cases, it will be good at those two cases. So we built the thing that scores it against a list of drug-disease pairs where somebody already knows the answer.

Three things we learned immediately, and two of them were unwelcome:

**The negatives we planned to use don't exist.** To score a machine you need examples of drugs that *don't* work, otherwise it can score well by saying yes to everything. We had a dataset picked out. We downloaded it. It turns out to be a list of pairs of *diseases* — there are no drugs in it at all. Our own notes had described it wrong for months. We found a proper replacement sitting inside a file we had already downloaded.

**The real competition is better than we thought.** We had been comparing ourselves to an AI model that ranks our allopurinol answer 7,077th out of 7,957 — it misses completely. But there's a second, better system, and it ranks the same answer **56th out of 1,748**. That's near the top. So "we find things the competition misses" is still true for one of them and *not* true for the other, and we have changed the scoreboard so it only counts a win when we beat *everybody* who was in the race. Otherwise we would just be quietly picking the weakest opponent and calling it a victory.

**Nobody has written down answers for our two patients.** The curated list of known drug-disease answers contains exactly one entry across all three names our two diseases go by. So the scoreboard genuinely cannot grade us on our own cases yet. We wrote that down instead of working around it.

## How we keep ourselves honest

A few rules are built into the scoreboard so they can't be forgotten.

**"We didn't try" is never counted as "we got it wrong."** If a disease has no variant written down, the machine can't run on it, and that pair is set aside and counted separately. Otherwise we'd look worse than we are — or, if we cheated the other way, better.

**An empty score prints as "n/a", never as zero.** Nothing measured and measured-as-zero look completely different now, because they mean completely different things and someone reading quickly would confuse them.

**The number from our own small trial cannot be used to tune anything.** Nine patients, no control group, no blinding, parents counting seizures at home. It's a real hint and it's in the scoreboard as a positive answer — but the actual figure is stored as a *sentence*, not a number, and there is deliberately no way to get the number back out. If it were a number, sooner or later somebody would fit the machine to it, and then the machine would be confidently promising an effect size that a real trial will almost certainly fall short of.

**Our own guess is not an answer key.** The metformin idea for the muscle patient is the thing we're trying to prove. It is deliberately left out of the list of known answers, because grading yourself against your own hypothesis tells you nothing.

## The scoreboard got twenty times bigger

The last version of this file ended by saying the scoreboard had two entries and
should have twenty to fifty, and that closing the gap meant either looking up a
real variant for twenty diseases by hand or scoring a simpler question that
measures less.

Neither turned out to be necessary. There is a public database — ClinVar — where
clinicians deposit the exact genetic spellings they have found in real patients,
along with how many independent labs agree about each one. Our machine needs to
know what *kind* of breakage a spelling represents, and for a large class of
them that is readable straight from the spelling itself. So every new entry now
gets a real, citable variant that somebody actually found, and the machine still
has to pass the test it would face with a real patient.

The scoreboard now has **32 entries**, of which 16 the machine can actually run.
More importantly it has **66 examples of drugs that don't work** — the first
ones this project has ever had. Before today we literally could not tell whether
the machine was being appropriately picky or just saying yes to everything.

Three things it refuses to do, and these are the interesting part:

**It won't use a spelling found in a different disease.** Most of these genes
cause several distinct illnesses, and the public database pools all their known
spellings together. For four diseases there was a well-documented spelling
available, but it had only ever been reported in a *different* illness caused by
the same gene. Catching this mattered: one disease was about to be paired with a
spelling that causes an unrelated muscle condition.

**It won't invent a spelling it can't read.** For four more, the only
disease-linked spellings are the kind where you cannot tell from the text
whether the gene is broken, half-working, or stuck in the "on" position — and
those three lead to opposite treatment strategies. Rather than guess, they are
listed with the reason and set aside.

**It won't pretend a disease happens in a tissue.** For five more, nothing in the
disease's own symptom list points at brain or muscle, which are the two places
this machine knows how to reason about. We found that an empty tissue field
would have made the machine's hardest check pass automatically — so every one of
those entries would have *looked* better. Tissue is now required.

**It won't build a case where its own strategy is wrong.** Three of these genes
are broken in the "stuck on" direction, and this machine's whole idea is turning
a backup gene *up*. Turning something up is exactly the wrong move there, so
those three are declined on principle rather than scored.

## What this does not yet prove

The headline question is still open, and the new scoreboard does not answer it
by itself. We want to show that we find real answers the best existing system
ranks badly. That is still zero.

The reason is worth being clear about. Almost every "known answer" on the public
list is a drug that treats *symptoms* — the kind of thing a specialist already
knows to prescribe. That was never the half of the problem this machine was
built for; we deliberately built it to chase the other half, the backup-gene
route. So scoring poorly on a list of symptomatic drugs is expected, and is not
the same thing as missing an answer we should have found. The honest summary is
that we now have a much better instrument and the same unanswered question.

One more thing worth saying plainly: the public list of known answers is not
perfect either. It records a drug for a rare enzyme disease as an approved
treatment for a bone-growth disorder, which it is not. We take the list as given
rather than quietly correcting it, but a surprising miss is worth checking
before believing it.

We ran the whole thing against the new scoreboard, live. All 16 runnable entries
completed, nothing crashed, and the machine **proposed nothing at all** — it
declined every one. That is the designed behaviour rather than a breakdown: it
only speaks when all four kinds of evidence are in hand, and for these diseases
they were not.

It does mean one number needs reading carefully. The machine got zero wrong
answers out of nineteen drugs we know don't work, which sounds like perfect
judgement and isn't: something that never speaks is never wrong. That figure
starts meaning something the day it proposes something.

## One thing we found by looking, and it was the safety check

While checking the output we asked the machine directly whether a common
anaesthetic was safe for a patient with malignant hyperthermia — a condition
where that exact class of drug is the known trigger. It answered that the drug
looked fine, low risk.

The cause was narrow and the fix is small. The safety step works by searching a
drug's official label for the specific harms that matter for *this* patient's
condition. It only knew how to generate that list of harms for the two
conditions we originally built around — seizures and muscle disease. For
anything else the list came out empty, the search for an empty list found
nothing, and finding nothing was being treated as finding it safe.

It now refuses to answer instead, which is the right behaviour: a check that
tested nothing has not passed. No result anywhere else changed — every entry on
the new scoreboard is a brain or muscle condition, so the list was never empty
there, and we added a test that keeps it that way. But it is worth stating
plainly that the error was in the direction we care most about, and that we
found it by poking at our own output rather than by any test catching it.


## A correction: our shape measure was broken, and I reported its answer

Yesterday's section here said the backup gene we have built this project around
"turns out to be the least shape-similar of its whole family". **That was
wrong, and the fault was in our measuring tool, not the biology.**

The tool compares two whole proteins and divides by how much of them lines up.
The broken gene is unusually long — most of it is a floppy tail with no
counterpart in its relatives — so the score was mostly reporting *how much
spare bulk the other protein was carrying*, not whether the business ends
match. Short tidy relatives looked like great matches; longer ones looked poor.

Comparing only the business end of each protein — the part that does the
chemistry — flips the answer completely. The three closest relatives are now
exactly the three you would expect from the family tree, and our backup gene is
among them.

I had written the caveat down as a possibility at the time. The right call
would have been to spend the hour testing it before writing the finding up,
rather than after.

## What actually survives

Something smaller and more useful. Once you compare the business ends, **every
relative scores between 0.89 and 0.98 out of 1** — they all have essentially
the same shape, because they are all the same kind of enzyme. So this measure
can tell us "yes, this is the same sort of machine", and it cannot tell us
which particular relative is the right stand-in. It is a sanity check, not a
decider.

For the muscle case it is still a strong signal: 0.99, near-identical, and a
separate switch-off experiment agrees. That pairing has independent support.
For the CDKL5 case, the honest statement is that this particular measure has
nothing to say either way, and the pairing still rests on one published paper
about what the protein actually does.

---

## 2026-11-16: the filing cabinet, and an honest scoring of our own homework

Two things closed out this week, and the second is the one worth reading.

### We built the filing cabinet

Until now every run printed a report and that was the end of it. If you asked
"which of our recommendations rested on that 2022 metformin paper?", there was
no way to find out except re-running everything and reading by eye.

Now there is a filing cabinet. Add `--store <file>` to a run and it keeps every
candidate it considered, what it decided, and every paper each decision leaned
on. Then you can ask it questions months later: show me everything that rested
on this paper, everything we ever considered for this gene, everything about
this drug.

Two small things in it that matter more than they sound:

- **It only ever writes.** The pipeline never reads from the cabinet while it
  is working, so having a cabinet cannot change what the system recommends.
- **It knows genes change names.** The gene we now call ADSS2 used to be called
  ADSS, and papers from before 2021 say ADSS. Ask the cabinet about "ADSS" and
  it finds the right gene and tells you that you used the old name. A filing
  system that only knew today's names would answer "nothing found" and look
  exactly like a gene nobody studied.

### We finally graded ourselves against the original test

When this project started we wrote down what success would look like: given the
two patients' genes and no hints, the system should find the two key papers by
itself, work out which of two confusingly-named genes is the right one, and
produce allopurinol and metformin with all four pieces of evidence — while
scoring on the scoreboard.

Nobody had ever checked those four things separately. We did, twice: once
normally, and once with the system's hand-entered notes taken away, so it has
to work everything out itself. The results split cleanly.

**What it does on its own (good):**

- **It finds both papers.** With every hand-entered note removed, it still goes
  out and retrieves the 2022 metformin paper and the 2024 CDKL5 paper. This is
  the thing the whole literature engine was built to do, and it does it cold.
- **It notices the gene-name trap.** It flags that it matched an old name and
  that somebody needs to confirm which gene is meant. It does not quietly guess.

**What it cannot do on its own (the honest part):**

- **It cannot finish the gene-name question.** It resolves that only from a
  note a human typed in — a detail traced back to one of our own internal
  documents, not to the published paper.
- **It cannot produce either recommendation.** Strip the hand-entered notes and
  both patients come back "no recommendation", every time. The missing piece is
  always the same one: a number saying how much the drug moved the gene.

That last point is not new and not a surprise — we measured earlier that those
numbers are simply not in any text we can retrieve. But it does mean something
specific about how to describe this project:

**The system is fully built. It passes its original test only while holding two
answers that a person typed into it.** Anyone quoting "it found allopurinol"
has to say which version they ran. The version that finds it is the version
that was told.

The way to change that is not more code. It is a person re-reading the two
original PDFs and writing down the numbers with the exact experiments they came
from. That is a human afternoon, and it is the single thing standing between
"built" and "works unaided".

## 2026-11-19: we tested the last idea for getting a result out of public data, and then fixed the thing we actually hand you

Two things happened, one of them unwelcome and one of them embarrassing.

**The unwelcome one.** The missing piece has always been the same: a number saying how much a drug moved a gene. Public data does not carry it for our genes. So the idea was to lower the bar — report a *direction* instead of an amount ("this drug raises the cousin"), and only when two independent sources agree on it. We wrote down the rule and the pass mark before looking at any data, which matters, because otherwise you choose the mark that gives you the answer you want.

It failed, and the reason is worth understanding, because it closes the idea off rather than just this attempt at it. We asked how often **one source agrees with itself** — the same drug, the same gene, the same kind of cells, measured on different plates. The answer is 65%. Two different sources cannot possibly agree more often than one source agrees with itself, and we needed 80%. In brain and muscle cells, the ones we care about most, a source agrees with itself 55% of the time, which is barely better than a coin.

So there is no cheaper result hiding in public data. **What changes a case is a new measurement**, and nothing else does. Every gate in the system could be perfect and the output would be identical.

**The embarrassing one.** If a new measurement is the only thing that moves a case, then the most important thing this system produces is the page that says *which measurement to run*. We had never looked at that page properly. It said:

> Shortlist compounds: aminolevulinic-acid, BRD-A47364545, oncrasin-1, vinorelbine, BRD-K18135438

Two of those five are catalogue numbers from a screening library — they are not drugs and have no names. One is a laboratory tool compound. One is a chemotherapy drug. On the other patient the list contained three tool compounds and the same drug **twice**. The code was taking the first five things in an internal list and printing them as drugs to screen. We had fixed exactly this bug three weeks ago in the part that produces recommendations, and left it standing in the part nobody had read.

The page also recommended the same experiment for every gene — measure how much of the gene product there is — without ever saying that for a gene like CDKL5's cousin, which is an enzyme that tags other proteins, measuring *how much* of it exists cannot tell you whether it is *doing its job*. We had built the machinery to say that in October and never connected it.

**What the page says now.** For each gene it names: which cells to use and which tissue decided that; what to measure, and how close that measurement gets to showing the gene actually working, plus the second experiment that would close the gap; which of the four evidence slots a result would fill, and the four things the result has to state before it counts; and then the real shortlist — the **approved drugs this run already looked at and could not recommend**, with exactly which slot is missing for each, and which of them this one experiment would unblock. Compounds that are not drugs are counted, not listed.

The honest numbers that came out of fixing it:

- **Epilepsy patient, second-choice cousin:** two approved drugs are waiting on this one experiment. One is a dye used to light up tumour tissue during brain surgery; the other is a chemotherapy drug. They passed our safety check correctly — it asks whether the label warns about seizures, and neither does — but "a chemotherapy drug cleared the safety check for a child's quality-of-life case" is a question nobody has decided, and it is now written down as one rather than buried in a list of catalogue numbers.
- **Muscle patient:** the number of drugs that experiment would unblock is **zero**. The drug the old list printed first, twice, also fails the safety check. The old page implied five drugs were waiting. One was, and it isn't.

**And across the 16-case practice set, which is the first time that page has ever been counted at all.** The system proposes **19 experiments** over the 11 cases where it found a gene and then could not recommend anything — two per case where it ranked two genes, one where it ranked one. Those 19 experiments have **466 approved drugs waiting on them**, and **288 of those (62%) are waiting on nothing else**: one experiment per case and they would have everything the system requires. The five cases where it found no gene to act on propose no experiment, which is right — there is nothing to measure.

Two cautions on that 62%, and they both matter. A drug "waiting" has passed two of our four checks and nothing more, so the figure counts drugs, not drugs worth paying for; the two on the epilepsy case above are the dye and the chemotherapy drug. And a drug waiting on two different patients is counted twice, because the count is per case — it is 466 drug-and-case pairs, not 466 different drugs. Also worth saying out loud: of everything the system looked at for those genes, **1,510 of 1,976 (76%) were not approved drugs at all** — library catalogue numbers and research chemicals. That ratio has been in this system since October; what is new is that it is now printed instead of hidden.

**And one more thing we found by looking: the system had been skipping compounds by name.** Layer 3 runs an adversarial audit on the "comparator" drugs — drugs that act on a neighbouring step of the same biochemistry rather than on the patient's own gene. That audit was written to run for two drugs, named in the code. Every other comparator was skipped before anything was read about it, so its absence from the report meant only that nobody had looked.

The one that matters: on the epilepsy case, when we blind the system to the hand-entered answers, the comparator it finds for the neighbouring enzyme is **allopurinol itself** — the drug this whole project exists to explain. The report contained no record of it. It now shows it, as an approved drug that passed the safety check and is missing two of the four pieces of evidence. **It still cannot be recommended that way, and nothing in the recommendations changed** — the audit cannot create evidence, only a record.

Good: we now count 530 eligible drug-candidates where we counted 481, and the conclusion that has driven the last month survives the bigger number — the two missing pieces of evidence block **all 530**, so fixing either one alone would still produce nothing. The cost was 240 extra lookups, all of them already in our own cache. Bad, and worth saying: of the 28 new records, **27 found nothing**, because the audit still only knows four hand-written contradictions. The silence is now written down instead of missing, which is the honest version of the same result.

Nothing about the recommendations changed — same cases, same output, the reports are identical apart from that page. Both runs of the 16-case set used the same day's saved data and made the same 7,618 requests, so the comparison is between two programs and not two days of the internet. What changed is that the page is now true.

**Last thing, and it is a counting correction we should own.** When we tell you "2,111 drug-candidates were considered", that number has always counted **records**, not drugs: the same drug reaches a gene through more than one route, and after the fix above, through more than one neighbouring enzyme. Counted properly it is **2,030 distinct drugs considered and 500 eligible**, against 2,111 and 530 records. The difference is small — 4 to 6 percent — and the conclusion is untouched: the two missing pieces of evidence still block **every** eligible drug, however you count them. Both numbers are now printed side by side, labelled, so nobody has to guess which one they are reading.

While doing that we found something worth telling you plainly, and the first version of this paragraph blamed the wrong party. We identify a drug by its regulatory code, read off the product label our search matched — and **our own search throws away the salt before it asks**: it strips "sodium", "hydrochloride" and four other endings, so asking about mycophenolate sodium fetches plain mycophenolate mofetil's label. The FDA's database answered exactly what we asked. Measured: three mycophenolate products came back sharing one code, and allopurinol sodium came back carrying allopurinol's; **13.5% of the drug labels we fetched that day are for a product whose ending we strip.**

For counting we worked around it — we trust the code only when the label's own name matches what we asked for. Three things we did **not** fix, all written down: the safety check reads that base product's label rather than the salt's own warnings; our record of "what we asked and when" cannot tell the two apart, because the question was already rewritten before we stored it; and the evidence archive looks drugs up by that code, so one drug's file can contain another's. **And the same mistake could put the wrong code, and another product's approval, on a drug we recommend.** It has not happened, because nothing is being recommended yet — every candidate is blocked earlier, which is the same luck this project has run on before. It is the next thing to decide, and the leading option is to make "the label we found names a different product" its own answer rather than silently accepting it.

**And then the uncomfortable thing that fell out of it, which is now settled.** The two drugs the epilepsy case's experiment would unblock are a dye used in brain-tumour surgery and a chemotherapy drug, and our safety check **passed both** — correctly, because it asks exactly one question: does this drug's label warn about the symptom we are treating? Neither warns about seizures. It has never asked whether a drug is too harsh for a goal like "fewer seizures, better sleep".

We decided **not** to teach it to ask that, and the reason is worth stating plainly: any rule we could write today would be guesswork. A list of "harsh drug" names is the kind of rule we have already measured failing twice — it clears the antidote for the very emergency it treats, because the antidote's label mentions the emergency. A principled version needs a drug-classification source we do not have. **A safety rule that guesses is worse than one that is honest about its limits.** So the page now prints, under those drugs, exactly what the safety check did and did not establish, and the judgement stays with the clinician — which is where this project always said it belongs.

One more thing the review of that change turned up, and it is now fixed too. Our safety check deliberately ignores a warning when the drug is *for* that very problem — the antidote for a crisis names the crisis on its own label. That is right, but when it happened, the page could not show you that the label had said anything at all, because the record we keep for a drug we did **not** recommend did not carry its safety details. It does now: every such record shows the risk tier and every warning the check saw, including the ones it decided not to count, and the page points you at it. The page still says only what the check **asked** — never that the label was silent — because those are different claims.

Good: nothing is hidden, and the decision is written down with what would reverse it. Bad, and said out loud: if a drug like that ever gets all the way to a *recommendation* rather than a proposed experiment, **the software will not flag it** — a chemotherapy drug and a gout drug look identical in our records. A person has to notice.
