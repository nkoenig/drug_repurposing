# Phase 3 status, explained like you're five

*Written 2026-11-16, corrected 2026-11-17 after two adversarial reviews of the
work found real problems in it. What Phase 3 asked for, what exists, and what is
honestly still open. The technical version is `D-072`; the plan is
`ARCHITECTURE.md` §9.*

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

Twelve is the point below which learning is *impossible*, not the point above
which it is *reliable*. Getting to twelve would make a fit arithmetically
possible; whether to trust one is a separate question and a later one.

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
new.

**The first version of this page said there was a reassuring half — that piling
weight onto a score only the *leader* has cannot do this, and "that part is
safe". That was wrong, and the review caught it.** It can. The reasoning behind
the claim was that the loser's best case stays exactly where it is, which is
true — and the *winner's worst case* climbs past it. Moving weight off the
scores nobody measured, where it counted for neither side, and onto one only the
winner measured, hands the winner credit the loser still carries as unknown. We
measured it flipping an undecided ranking to decided with nothing new measured.

What is actually true is narrower: to be decided at all, a winner has to be
ahead on a score *both* sides have. That much holds, and it is now tested both
ways round.

So from now on, any "decided" claim has to say which weights it was decided
under, exactly as every score already has to. **Done.** The machine-readable
report, the results database and — since this was caught as a gap and then
closed — the human-readable table all name the vector, and the table's verdict
line says in words that a different vector can withdraw the verdict without
anything being remeasured. The older write-ups that say "decided against 24 of
25" have been annotated to match.

## The other three things

**Testing on held-back data: built.** When learning does become possible, the
system cannot test itself on the same examples it learned from. The first
version of this claimed more than it had: the two piles are different kinds of
thing in the code and there is no way to *convert* one into the other, which the
review showed was not the same as keeping them apart — a caller could take one
pile's training half and another pile's held-back half and get a clean-looking
score over examples it had trained on. The two halves can now only be obtained
together, from the one function that splits them.

**Tracing where a number came from: built.** Four gaps closed. Every report
now carries the seven weights it was scored with — the machine-readable one, the
results database, and the table a person reads, which was missed in the first
version of this work and is the one that matters most — instead of leaving them
as a constant buried in the code that no output mentioned. The results database now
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
case report 1    run 1   adss1    3 HPO, 0 prior treatment(s), 0 medication(s)  fields: variant_hgvs
    diagnosis (present on every readable report): gene_symbol, disease_name, disease_id, consequence, zygosity
1 of 1 case report(s) hold personal detail beyond the diagnosis.
1 of 1 name a gene and a disease, which for a single rare-disease case is identifying on its own.
```

It reports counts and field names and never the values themselves. It does
**not** block anything or remove anything.

**The first version of this instrument did not work, and this was the worst
problem either review found** — because this is the line a person reads in the
moment before they send the file. It said "holds personal detail about a
patient" for *every* report it could read, whatever was in it. Two of the five
things it looked for are fields the system always fills in, so the answer was
always yes, and on a benchmark run it would have warned about sixteen patients
where there are none. It also left out the gene and the disease, which for one
patient with one rare disease are the most identifying things in the file.

It now separates what varies between cases from what every case has, and says
both — because "no personal detail" must not be read as "safe to send".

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
  on and the run that produced it, including in the table a person reads.
- Who may see patient data is an open question with a name (`OQ-32`) and a
  working measurement attached, waiting on the Foundation.
- Where the seven hand-set weights themselves came from is a new open question
  (`OQ-33`), and the honest answer today is: nowhere written down. The design
  document argues for the seven *things to measure* and never states how much
  each should count. That is not a reason to change them — changing one
  invalidates every published figure at once — it is a reason to write down the
  argument, or to record that there is none.

One temptation worth naming again, because this phase is where it would have
been easiest: it would have been trivial to let the system learn weights from
the one example it has, print a plausible-looking seven numbers, and call Phase
3 done. Every later number in this project would have been a share of a scale
fitted to a single data point, and nothing in the output would have shown it.

And a note on this page's own history, since the point of it is honesty. Two
reviews were run against this work specifically looking for things wrong with
it, and they found four that mattered: a claim about the maths that was simply
false, a paper cited for something it does not say, a patient-data warning that
warned about everything and so about nothing, and a count that could be inflated
by listing the same gene twice. All four are fixed and all four are written down
where they happened. The reviews cost real money and were worth it; a version of
this page that did not mention them would be the same kind of mistake it is
describing.
