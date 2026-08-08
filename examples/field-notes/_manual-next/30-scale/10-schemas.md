---
title: Typed fields
toc: true
---
A `.schema.toml` beside a subtree types its front matter.

## Declaring

`since = { type = "string" }` — one line per field. Governed directories
are strict: an unknown key is a load error, not a silent extra.

## What it buys

Validation at load, typed filters in `where`, and each field becomes a
part the theme can dress — the reference pages' `since:` badges are a
schema field wearing CSS.

## The two hierarchies

This page carries a heading outline (this list) *and* sits in the section
tree — the right rail and the left rail are the same recursive fragment
fed by two producers.
