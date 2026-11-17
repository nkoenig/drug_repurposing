# Phase 3 status, explained like you're five

*Written 2026-11-16. What Phase 3 asked for, what exists, and what is honestly
still open. The technical version is `D-072`; the plan is `ARCHITECTURE.md` §9.*

## The short version

Phase 3 was four things: **let the system learn its own scoring weights**, test
any learned weights on data they were not learned from, make it possible to
trace where every number came from, and work out who is allowed to see what.

Three of the four are built. The first is built **and then refused by the
system itself**, on purpose, because we measured whether we have enough
examples to learn from and the answer is **one**. We need twelve.

That is a good outcome, not a failure. The alternative was a scoring system
that had quietly fitted itself to a single example and looked exactly like one
a person had designed.

## What "learning the weights" actually means here

When the system picks a cousin gene, it scores each candidate seven different
ways — how similar the DNA is, how similar the 3D shape is, whether they are
switched on in the same tissue, and so on. Then it combines those seven scores
into one number. To combine them it needs to decide how much each one counts
for. Those are the **weights**, and today they are seven numbers a person chose
and argued for.

"Learning the weights" means: show the system a pile of cases where we already
know the right answer, and let it work out which of the seven scores actually
predicts it.

## Why we cannot do that yet

To learn from an example, the example has to be able to tell you that you were
wrong. That needs two things: a known right answer, **and at least one wrong
answer to prefer it over**.

We have two sets of labelled examples. Here is what they actually contain:

- **The big set (32 diseases).** It labels **drugs** — "this drug is approved
  for this disease". That is the right label for a different question. It says
  nothing at all about which cousin gene the system should have picked, so it
  cannot tell us whether a weight is too high or too low. **Zero usable
  examples.**
- **The anchor set (2 diseases).** We added the two cousin-gene answers this
  project is built on. One of them, ADSS1, has exactly **one** cousin gene in
  the whole human genome — so the system picks it right no matter what the
  weights are. It cannot be wrong, so it teaches nothing. **One usable
  example** (CDKL5, where there are 25 other cousins to get it wrong with).

Seven weights that must add up to one means six numbers to work out. The rule
we set is: at least six examples to learn from, and six more held back to check
the result on, because a number you have not tested on fresh data is not a
result. **Twelve. We have one.**

There is a second problem with that one. The paper that tells us CDKL2 is the
right answer is also one of the things the system reads when scoring CDKL2. So
learning from it would partly be learning its own answer. We have written that
down next to the example rather than hiding it, because dropping it would leave
us with nothing.

So the system now refuses to learn, and says why:

```
FIT REFUSED  [insufficient_labels]
  1 informative ranking(s) for 6 free parameters; a fit needs 12 (6 to train
  and 6 held out), so 11 more
```

There is no way to override that. A warning would leave behind a set of learned
weights that nothing afterwards could tell apart from the designed ones.

**What would fix it: eleven more cousin-gene answers, each read from a real
source, each for a disease gene that has more than one cousin.** There is no
database to download for this — nobody publishes "the gene that covers for gene
X" — so it is hand work. The system can now tell us at any point how close we
are.

## Something we found that changes how to read older results

The system reports some rankings as **decided** — meaning "this is first, and
no amount of missing information could change that". We had been treating
"decided" as a fact about the evidence.

It is partly a fact about the weights. If you pile most of the weight onto the
scores that *everyone* happens to have measured, the uncertainty shrinks and an
undecided ranking becomes decided — without anyone having measured anything
new. (The reassuring half: piling weight onto a score only the *leader* has
cannot do this. That part is safe.)

So from now on, any "decided" claim has to say which weights it was decided
under, exactly as every score already has to. The system now records that
automatically on every report.

## The other three things

**Testing on held-back data: built.** When learning does become possible, the
system physically cannot test itself on the same examples it learned from — the
two piles are different kinds of thing in the code, and there is no way to turn
one into the other.

**Tracing where a number came from: built.** Three gaps closed. Every report
now carries the seven weights it was scored with, instead of leaving them as a
constant buried in the code that no output mentioned. The results database now
records, as proper fields, whether a run was the honest "blinded" kind and
which weights it used — before, both were only findable by reading back the
command someone typed. And the throwaway analysis script that checks our
headline cousin-gene numbers used to keep its own hand-typed copy of the seven
weights, which could silently drift from the real ones; it now reads them off
the report.

**Who is allowed to see what: deliberately not built, and this one needs a
decision from people, not code.** Here is the thing we found. Our results
database is a single file containing every run's full report. A full report
contains the whole patient case — for our main case that is sex, age at first
seizure, nine clinical findings, and seven medications that did not work. That
file is exactly the kind of thing someone would hand to a collaborator.

Nothing had ever said so out loud. There is now a command that does:

```
case report 1   cdkl5_n1   9 HPO, 7 prior treatment(s), 0 medication(s)
                fields: sex, age_at_onset, variant_hgvs, zygosity, consequence
1 of 1 case report(s) hold personal detail about a patient.
```

It reports counts and field names and never the values themselves. It does
**not** block anything or remove anything.

That is on purpose. Deciding what may be shared, with whom, and in what form is
a question for the Foundation and for us, not a guess for the code to make —
and a half-measure that strips out some details would read as a promise that
the rest is safe. **The next step here is a conversation, not a commit:** what
will actually be sent to the Foundation, and what must not travel with it.

## So where does that leave us

**Built: three of four, plus the measurement that stops the fourth.**

- The system cannot learn its weights yet, and now says so with the arithmetic
  rather than just not doing it. Eleven more hand-curated cousin-gene answers
  unblocks it.
- Every number the system prints can now be traced to the scale it was measured
  on and the run that produced it.
- Who may see patient data is an open question with a name (`OQ-32`) and a
  measurement attached, waiting on the Foundation.

One temptation worth naming again, because this phase is where it would have
been easiest: it would have been trivial to let the system learn weights from
the one example it has, print a plausible-looking seven numbers, and call Phase
3 done. Every later number in this project would have been a share of a scale
fitted to a single data point, and nothing in the output would have shown it.
