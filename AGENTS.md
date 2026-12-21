# AGENTS.md

A static site generator for blogs, manuals and other static sites. The code is
the primary design doc.

## Comments

Lean on ASD-STE100. Passive voice. Prefer robotic facts.

Default is none. Write one only for what the code cannot say: a why, an outside
constraint, a hazard, a non-obvious cost. A better name beats a comment. No comment
is better than a bad comment.

Make comment claims concrete first, because vagueness hides redundancy. Then
delete it if the code already says it.

- ASCII only. No em dash, ellipsis, arrow, curly quote, checkmark, box drawing.
- Positive form. A required negation gets its own sentence but only if it can
  stand alone.
- Plainest exact verb. Read it aloud: if you hear it delivered rather than said,
  cut it. No novel, essay, aphorism, headline, sermons, history, philosophy, or
  management voice.
- Behaviour reads "If X, this returns Y". Name concrete values. Don't name
  categories/abstractions.
- No semicolons in prose. Write two sentences or parentheticals.
- Labels use colons, avoid incomplete/short sentences: "Stage 3: era-specific".
- No bold in headings, no bolded list lead-ins, no ALL CAPS emphasis.
- No internal references (`Q30`, "open question 30", "batch review 2"). State
  constraints or link an external tracker.
- No history ("previously", "now uses"). Regression tests may state the defect.
- Public items need a doc even when it restates the body, since rustdoc shows
  the signature alone. One summary sentence, errors/panics/complexity.
  optional (delegate to humans if unsure).
- Existing comments carry no authority. Fix them rather than matching them.
  Delete them unless they say something. Comments are cheap to rewrite and must
  constantly justify themselves.

Terms of art never vary. `GLOSSARY.md` is the dictionary. Do not invent words
and use plain English for everything else.

## Commits

Say why and how. The diff says what. No canned assurance that tests pass, no
asserted preservation of behaviour. Omit the Co-Authored-By trailer, but note
the responsible human in the loop.

## Mandatory Checks

`cargo test --workspace`, `cargo fmt --check`, `cargo clippy`, `stickler lint`.

`stickler lint` comes from
[tessera-stickler](https://github.com/kindlingai/tessera-stickler). `lint.toml`
holds its limits and the crate layers. A crate depends on its own layer or a
lower one. `warn_rules` lists the rules this repository still breaks. A rule
leaves that list once it is clean, and does not go back.
