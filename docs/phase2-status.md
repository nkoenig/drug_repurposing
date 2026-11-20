# Phase 2 status, explained like you're five

*Written 2026-11-16, corrected the same day after review. What Phase 2 asked for,
what exists, and what is honestly still open. The technical version is `D-071`;
the design is `ARCHITECTURE.md` §9.*

## The short version

Phase 2 was about picking the right **cousin gene** properly — scoring it seven
different ways with real data instead of guesses — and then showing the system
could get from a patient's broken gene all the way to allopurinol on its own.

**The machinery is built**, with two gaps named below.

**The test it set itself is not passed**, and for two different reasons. One of
them turns out to be a question that *no experiment can answer* — which we only
worked out properly on a second pass. The other is a real gap with a specific
cause. Neither is fixed by writing more code, and we should not pretend
otherwise.

## What Phase 2 asked for, and what is there

Most of the list exists and runs: the seven ways of scoring a cousin gene, the
3D shape comparison, tissue expression, the gene-pair knockout screen, the "how
much more of this gene could you even make" ceiling, and the pathway engine.

Two things on the list are **not** what the plan asked for, and both were
written down as "yes" in the first draft of this page. That was wrong:

- **The first score is not the tool the plan named.** The plan said run BLASTP,
  a program that compares two proteins' sequences. It is not installed and never
  runs. We use a published comparison from Ensembl instead — that part is a real
  measurement — **but we then add a flat bonus of 0.15 to any pair of genes in
  the same family**. For CDKL2, about a third of that score is the bonus, not
  the measurement. Both candidates get the bonus, so it does not change who
  wins; it does move the numbers everything else is compared against.
- **One of the two safety corrections asked for in the knowledge-graph engine
  does not exist.** There is a filter for "this drug is linked to everything, so
  the link means nothing", and there is a check for suspiciously identical
  scores. There is no "degree normalization", which is the second thing §9 asked
  for by name.

Switching the first score to the named tool would change that number for every
gene pair, so every figure we have recorded would have to be measured again
before anyone could quote it. That is why it is a decision for the team rather
than something to change quietly.

## The test it set itself, and why it is not passed

Phase 2 said success looks like two things.

### 1. "Pick the right cousin using computed evidence, not published claims"

The idea: strip away anything that rests on somebody having written a paper
about it, and see whether CDKL2 still comes out on top.

**This question cannot be answered, and — the part we got wrong the first time —
no experiment will change that.** When you remove the published claims, CDKL1
edges ahead of CDKL2 on the raw number, and the uncertainty around both is so
wide that the two overlap by about a third of the whole scale.

Here is the catch. In this test, a score that came from a paper is *thrown away
because* it came from a paper. The gap it leaves behind cannot be filled by
going and measuring something, because any measurement would just be a new
score — and the thing that was removed is still missing. CDKL2 has two such
holes and CDKL1 has one. Even if every remaining experiment came back as
favourably as physically possible, CDKL2 still would not clear CDKL1. It falls
short by about 0.10 on a 0-to-1 scale, and CDKL1 cannot win outright either.

**The first draft of this page said one experiment would settle this. That was
wrong**, and it was wrong in a specific way worth naming: the number quoted came
from a *different* ranking — the one we use day to day, which still includes the
published claims. We had two scoreboards and quoted the wrong one.

So what would settle it? Not a lab. We would need to find a way to compute the
two currently-paper-based scores from data instead — a retrieval and scoring
problem, not a bench problem.

### 2. "Get to allopurinol without being told which cousin to look at"

This splits into two claims, and they do not have the same answer.

**Not being told which cousin: genuinely passed.** The patient's case file names
only the broken gene. Nothing in the cousin-picking code makes a decision based
on CDKL2 — the only places that name it there are comments. (It *is* named
elsewhere in the codebase, in the compiled-in screen result; the honest claim is
about the cousin-picking step, not the whole program.) The system looks at 26
candidate cousins and puts CDKL2 first by itself, solidly against 24 of the 25
others.

**Getting to allopurinol through the cousin: only because we told it the
answer.** Normally the system finds allopurinol because a result from an
unpublished lab screen is typed into the program, and that entry names both the
drug and the cousin gene. Take that entry away, and **the cousin route does not
reach allopurinol**: none of the 19 compounds the system surfaces for CDKL2 is
it.

**A correction to the first draft of this page**, which said allopurinol "does
not appear at all". It does. With the typed-in entry removed, the system still
surfaces allopurinol — through a completely different route, as a drug that
blocks an enzyme downstream of the broken gene, which is in fact how allopurinol
actually works. What fails is specifically the **cousin** route, which is what
Phase 2 asked about. That is a narrower claim than the one first written, and
the narrower one is the true one.

We also found that a later safety-checking stage only ever examines two
compounds **by name** from that downstream route, and allopurinol is not one of
them. So part of why it disappears further down the pipeline is a hard-coded
list, not a lack of evidence. **That hard-coded list was removed on 2026-11-20
(`D-077`)**, and with it gone the blinded run does hold a record for
allopurinol — approved, safety check passed, missing the two pieces of evidence
nobody has. No emission changed, because that route never carries a
measurement.

## So where does that leave us

**Built: mostly, with two named gaps. Proven: no.**

- The cousin ranking cannot be settled by an experiment. It needs the two
  paper-based scores to come from data instead.
- Reaching allopurinol through the cousin needs the lab screen published.
  Re-reading our existing PDFs would **not** fix this — a hand-read number typed
  into the program *is* the thing we switched off to run the honest test. (The
  first draft of this page suggested otherwise; that was wrong.)

One temptation worth naming and refusing: it would be easy to adjust the scoring
weights until CDKL2 wins. That would be fitting the scoring system to the answer
we already believe, and it would destroy the only thing that makes the ranking
worth anything.

## Update, 2026-11-20: we re-ran the test and fixed two real things

We re-ran the whole CDKL5 case, twice: once normally, once with the typed-in lab
result switched off. **The result is the same one this page already describes,
now with the reason measured rather than assumed.**

**The bad news first, because it is the important part.** With the lab result
switched off, the system does not just fail to emit allopurinol for the cousin
gene — it never even *suggests* dosing it. We checked why, in the stored data
rather than from memory:

- Of the research papers the system can read, **none** mentions allopurinol and
  CDKL2 together. There is nothing to find.
- Of the **3,502 different compounds** in the big public drug-response dataset
  for the brain and muscle cell types we query, **allopurinol is not one of
  them**. It was never tested there. Febuxostat, metformin and sirolimus were.
- The pathway route does find it, correctly, as an enzyme blocker — and that
  route never produces a measured amount, which is what the evidence contract
  requires.

So **this is a gap in the world's published data, not a bug in our software.**
Every check in the pipeline could be perfect and the answer would be identical.
That is worth saying plainly because it is the opposite of the usual conclusion:
there is no code change that fixes it.

**The good news: two things that were genuinely wrong are now fixed.**

1. **The one measurement the whole result rests on was typed into the program's
   source code.** It is now a small file in the repository
   (`bench/screens/rarebase_cdkl5.yaml`) that says which document and which
   figure it came from, and the program reads it from there. A new option
   (`--screens`) loads such a file, so the honest blinded test can be handed
   this measurement *deliberately* instead of the program quietly having had it
   all along. We checked that the two are the same thing: run blinded with the
   file, and the report comes out identical to the normal run, line for line.
   The citation now appears in the result, naming the PDF and the figure.

   This does **not** mean the system found allopurinol. It is the same number,
   read from a file instead of baked in. What it buys is that anyone can check
   where it came from, and that no future measurement can be added without
   saying so.

2. **The experiment the system proposes now names the right drugs.** Blinded, it
   was proposing a CDKL2 screen and listing four cancer drugs as the ones the
   screen would unblock — while the same report had already identified
   allopurinol as acting in this patient's pathway. It now lists allopurinol
   and febuxostat too, in a clearly separate block that says plainly that
   nothing has measured them against the cousin gene, which is exactly what the
   screen would do. A proposal that cannot name the drug the team is actually
   screening was close to useless.

**Nothing in the scoreboard moved.** Every number this project has published is
unchanged — same abstention rate, same recall, same counts, same 466 drugs
waiting on a screen. We added one new count (36 pathway comparators across the
benchmark) and changed nothing that was already measured.

**One wart we created visibility into rather than fixing.** The new list shows
"ALLOPURINOL" and "ALLOPURINOL SODIUM" as two entries that share one official
identifier, and on the ADSS1 case four different mycophenolate products. Those
are not four drugs — it is our own drug-name lookup stripping the salt from the
name and then reading back the wrong product's label. It was already there; the
new list is where it becomes obvious. It is logged (`OQ-38`) and is on the list
to fix.
