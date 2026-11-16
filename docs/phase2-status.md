# Phase 2 status, explained like you're five

*Written 2026-11-16. What Phase 2 asked for, what exists, and what is honestly
still open. The technical version is `D-071`; the design is `ARCHITECTURE.md` §9.*

## The short version

Phase 2 was about picking the right **cousin gene** properly — scoring it seven
different ways with real data instead of guesses — and then showing the system
could get from a patient's broken gene all the way to allopurinol on its own.

**The machinery is all built.** All seven scores compute, from real data, and
the two engines Phase 2 asked for are in.

**The test it set itself is not passed**, and for two different reasons. One is
a question this system cannot currently answer at all. The other is a real gap
with a specific cause. Neither is fixed by writing more code, and we should not
pretend otherwise.

## What Phase 2 asked for, and what is there

Every item on the list exists and runs:

- all seven ways of scoring a cousin gene, computed from real data;
- 3D shape comparison, tissue expression, and the gene-pair knockout screen;
- the "how much more of this gene could you even make" ceiling;
- the knowledge-graph engine, with both of its required safety corrections;
- the pathway engine.

One wrinkle, stated plainly: the first score (how similar the two genes' protein
sequences are) uses a published alignment from Ensembl rather than running the
alignment tool on our own machine. The original plan named the tool. What
matters for correctness is that this is a **real measured alignment with a
source**, not a guess — and it is. Switching to our own tool would change that
number for every gene pair, and nearly every figure recorded in this project is
a share of a fixed total, so it would quietly invalidate past measurements
rather than add anything. That is a decision for the team, not something to
change quietly.

## The test it set itself, and why it is not passed

Phase 2 said success looks like two things.

### 1. "Pick the right cousin using computed evidence, not published claims"

The idea: strip away anything that rests on somebody having written a paper
about it, and see whether CDKL2 still comes out on top.

**This question cannot be answered on the current evidence.** When you remove
the published claims, so much of the picture goes missing that the scores stop
separating. CDKL1 edges ahead of CDKL2 on the raw number — but the uncertainty
bands around the two overlap by about a third of the whole scale, and the lead
is contested by 22 of the 25 rivals. That is not "CDKL1 wins". It is "we cannot
tell", which is a different and more honest answer.

**We now know exactly what would settle it**, and the tool prints it:

> Run the gene-pair buffering experiment on **both** CDKL2 and CDKL1, and
> CDKL2's first place becomes a real finding as long as CDKL2 scores **no more
> than 0.035 below** CDKL1.

So the open question is not "is CDKL2 good at covering for CDKL5" — it is "is
CDKL2 *at least about as good as CDKL1*". That is one experiment, covering two
genes. It is the single thing standing between this ranking and being a result.

### 2. "Get to allopurinol without being told which cousin to look at"

This splits into two claims, and they do not have the same answer.

**Not being told which cousin: genuinely passed.** The patient's case file names
only the broken gene. Nothing in the target-picking code mentions CDKL2 outside
of its own tests. The system looks at 26 candidate cousins and puts CDKL2 first
by itself — and that first place is solid against 24 of the 25 others.

**Getting to allopurinol: only because we told it the answer.** Normally, the
system finds allopurinol because a result from an unpublished lab screen is
typed into the program, and that entry names both the drug and the cousin gene.
Take that entry away, and allopurinol **does not appear at all** — not as a weak
candidate, not as a rejected one. It is simply not among the 19 compounds the
system surfaces for CDKL2.

This is worth being blunt about, because it is a sharper gap than Phase 1's. For
Phase 1 the system at least *found the papers* on its own. Here the drug is not
reachable, and we already know why: the allopurinol–CDKL2 link lives in a lab
screen nobody has published, and appears in no text the system can retrieve. No
amount of better reading fixes that.

## So where does that leave us

**Built: yes. Proven: no.** Both open items are about evidence that does not yet
exist in a form the system can reach:

- one wet-lab experiment on two genes would turn the cousin ranking into a
  finding;
- publishing the lab screen — or a person re-reading the source PDFs — is what
  would let the system reach allopurinol unaided.

One temptation worth naming and refusing: it would be easy to adjust the
scoring weights until CDKL2 wins. That would be fitting the scoring system to
the answer we already believe, and it would destroy the only thing that makes
the ranking worth anything.
