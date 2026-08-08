# grackle 1.0 — the list

The release checklist. The MERGE and IO build ledgers are closed and
retired to git history (`git show 58d574e:grackle/IO.md`, `…/MERGE.md`);
their remaining Matt-only calls live here. This file is the **only** pending task
list. `DESIGN.md` §11 is the authority for open *design* questions — where a
question has 1.0 exposure it gets one line here and a pointer, never a copy.
`THEME.md` and `themes/DESIGN.md` are specs the checkboxes below point at;
they carry no second list. The compressed prose the design docs gave up is
retired to git history (`git show 2efc521:grackle/GRAVEYARD.md`).

Ordering is rough priority within each group, not across groups. Items
marked *(from doc prose)* were harvested from documentation, not read out
of the code — check them before acting.

---

## Defects

- [x] **Audit the compressed docs for claims whose correction was deleted** —
      **Ran 2026-08-08** as a two-stage agent audit (13 finders confirming
      every checkable claim against the code, one adversarial verifier per
      section): 56 confirmed stale claims across DESIGN.md / THEME.md /
      themes/DESIGN.md, 1 refuted, 55 fixed + the q34 ledger paragraph fixed
      by hand. Dominant pattern was exactly the predicted one: the
      `[sets.*]`/`[routes.*]` → `[views.*]` rename left a dozen superseded
      spellings standing; the rest were retired keys (`kind`,
      `filename_formats`, `[cache]`), fictional structures (`post_ix`,
      `object_schema`, the four layout kinds), and drift from the 2026-08-08
      config folds. Method worth re-running after the next compression pass.
      Original charge follows. —
      the one failure mode of the compression pass. These documents state a
      claim in one section and correct it in another, and the correction usually
      lives in the dated ledger prose the criteria classify as build narration.
      Removing the narration can leave the superseded claim standing alone,
      looking authoritative, with the only thing that contradicted it gone — the
      doc comes out *more* wrong than it went in. Found twice: `themes/DESIGN.md`
      §7 said typography was opt-in while its correction (the `_type.scss` split)
      sat in the cut ledger; §4e's "a marker cannot set a declared field" claim
      survived one pass past the code that fixed it. Both now fixed. The check is
      mechanical: for each surviving rule, confirm it against the code, not the
      document. `git show dc96d5d^:grackle/DESIGN.md` and its `themes/` sibling
      hold the pre-compression text.

- [x] **A site-declared fold over every output** *(absent `from` under a
      fold shell)* — superseded by mechanism, no validator needed: hidden
      rows are stamped unqueryable (`queryable = '!hidden'`), drafts are
      unpublished (or stamped unqueryable under `--profile drafts`), and an
      all-outputs fold never sees an unqueryable route (`resolve_pool_folds`).
      A flag-less site fold is therefore safe as declared — the base's own
      sitemap is one. Pinned by the `hidden-out-of-folds` fixture: hidden
      rows publish at their URLs and reach no fold; drafts don't publish.
      The examples' restated `!draft && !hidden` are documentation, not
      load-bearing. (§5c)

## Tooling

- [ ] **`grackle explain <url> --parts`** — the part map, which producer filled
      each part, which fragment placed it, and **which parts nothing placed**.
      The last is a partial answer to q50's forgotten-vs-deliberate hole that
      needs no settlement first.

## Assembly (THEME.md)

The row-face / listing-as-concat model is built. What remains:

- [ ] **Fold `light_html` into the chain** — today it stays a separate map-shell
      path; THEME.md §1 names the gap.
- [ ] **Collapse `variant` / `layout` to one face key** — both name the member
      face; keep both only while corpora need the override. (THEME.md §2)

## Chrome parts (themes/DESIGN.md §10)

The pull model: a widget is a fact's chrome — a route, an axis, or a theme
declaration activates it; nothing registers. Specced 2026-08-05; the scar is
search shipping as a hand-pasted button (correct in 5 of 9 gallery roots,
silently absent after a switch to the other 3, and 404ing in both example
sites via the `SEARCH_VER` path coupling).

- [ ] **`profile_notice` part** — fills from a non-default active profile
      (serve only); the root already stamps `data-profile`, this is its
      legible face.
- [ ] **Capability-without-slot warning** — a live capability whose resolved
      theme places neither its slot nor the cluster is a load warning naming
      the theme and the slot.

## The theme ladder and distribution

Rung 0 (`[site] theme`) and rung 1 (root `.style.scss`) are built.
Everything below is `themes/DESIGN.md` §3–§5, specced and unbuilt.

- [ ] **`theme.toml` and `extends` chains** — rung 3. `theme.rs` now parses
      `theme.toml` (`[subthemes]`, 2026-08-05) and *refuses* `extends` /
      `contract` as unbuilt, so the file exists and inheritance does not.
      Remaining: fragment union (child wins), CSS concatenation,
      cycle/unknown-parent errors naming the chain. (themes/DESIGN.md §3)
- [ ] **Nested `@layer` down the chain** — `@layer theme.root, theme.mid,
      theme.leaf` so a child always outranks its parent by layer and
      `revert-layer` walks one step at a time. Plain concatenation recreates the
      specificity war `@layer` was introduced to settle. Build it this way from
      the first commit: the failure it prevents is silent and shows up only in
      someone else's theme.
- [ ] **`theme derive <name>`** — the load-bearing distribution command. Because
      inheritance is file shadowing, "the files you edited" already are a valid
      derived theme, so this is nearly `mv` plus two lines of TOML. It converts
      the classic SSG failure mode (hacked vendor theme, updates now scary) into
      rung 3 mechanically, which is what makes rung 4 safe to allow.
- [ ] **`theme add <url>[@ref]`** — shallow-fetch to cache, copy in, write lock;
      follow `extends = { git = … }` recursively; refuse on `contract` mismatch
      naming both versions.
- [ ] **`theme update [name]`** — replace wholesale if every local hash matches
      the lock; else refuse, list the edited files, point at `derive`.
- [ ] **`theme check [name]`** — validate fragments + CSS against the engine
      schemas standalone; lint token names against the contract on the
      **resolved chain**, never the leaf alone. Catches the three back-tested
      edges: split `kind`/`kind--variant` pairs, identity slots a child shell
      dropped, vars no ancestor defines.
- [ ] **`theme list` / `theme new` / `theme try`**, and **`themes/.lock.toml`** —
      chain and lock status; rung-3 scaffold; cache-only install loaded last;
      provenance and per-file hashes at install.
- [ ] **`?theme=name[:tokens]` dev override** — render any page through any
      loaded theme, gated to the dev profile. Both the experimentation loop and
      the standing test of guarantee 2.
- [ ] **Child themes invalidate on ancestor edits** — the chain is known at load;
      invalidate by every chain member's key.
- [ ] **`head.html` theme fragment** — appended after the computed facts, for
      themes wanting their own head content (fonts). *(from doc prose)* (§5g)
- [ ] **Per-theme head-fact selection** — the engine renders all head facts. §4e
      moved the head into config (`[html.head.*]`), so the *shape* of this
      changed: it is now "can a theme override a config table", not "which facts
      does `theme.toml` list". Re-decide before building. (§0, §5a, §4e)
- [ ] **Forced-colors mode** — claimed from spec for vanilla and the gallery,
      never tested.

## Policy

- [ ] **Base-theme breaking-change policy** — the base *config* has one ("base
      changes that mint URLs are breaking"). The base theme has the same
      exposure and no policy, and the favicon fix was the forcing case.
      (§4d honest edges)

## Unbuilt, and carrying no q number

Everything here is specced somewhere and owned by nobody. *(all from doc prose)*

- [ ] **Authored `.rewrite.toml` rules** — the full rule table with selectors and
      wrapping. Stage A shipped the narrow HTML-source-link rewrite; the general
      form waits for a second consumer. (§6d)
- [x] **Parenthesised expressions in rank** — `(a + b) > c` parses now: a
      leading `(` tries the operand shape first and falls back to the boolean
      group. `/` and `%` arrived in the same pass, and Text/Rank share the
      field-operand grammar (nested conditionals everywhere). **Not q13**
      (that is embedding model pinning) — this carries no number. (§6g)
- [ ] **Embedded views follow their embedding page's locale** — specced,
      pending. (§6f, §5h)
- [ ] **Orphaned translation warning** — `index.fr.md` with no French rows should
      warn. (§5h)
- [ ] **Mode-B prose is structurally excluded from the search index** — a
      landing's content route never reaches the searchable set. (§5h)
- [ ] **Explicit `parent =`** — for the edge where URL nesting lies about parent
      structure. Unneeded so far; named so the absence is deliberate. (§5h)
- [ ] **The md shell** — markdown serialization of part maps; forcing consumer
      is `/llms.txt` (today a script-shell experiment). (§5g)
- [ ] **Home and the manual lift to landings** — home is still the queryless
      landing (`route = "/"`, `content = "index.html"`); the manual waits for
      the section tree to be a landing's listing. The example search's
      `stem != "index"` filter survives until they do. (§5h)
- [ ] **`serve` walks the fanout** — `Graph::fanout` / `Graph::pull` are built
      (§5j); serve still re-renders the whole map. The item that turns §2's
      typed keys from a design into machinery. (§7, §9b)

## §11 questions with 1.0 exposure

One line each; `DESIGN.md` §11 carries the design. Everything else in §11 is a
design question without a release consequence and is not listed here.

- [ ] **q26 — body-image dimensions.** Post bodies still ship without them;
      layout shift site-wide until the §6d rewrite stage reaches `{% image %}`.
- [ ] **q28 — redirects for restructured URL trees.** No mechanism, and the
      migration story is a headline 1.0 feature.
- [ ] **q50 / q45 — the forgotten-hole warning.** A variant fragment missing a
      hole drops that part silently, and a deliberate omission is byte-identical
      to a forgotten one. `explain --parts` above is the partial answer that
      needs no settlement.
- [x] **q34 — three "not content" lists.** Paid by `fcc38fd`: one shared
      `store::NotContent` is the only definition (tree walk, declaration
      walks, slots, serve's watcher); `themes` is a separate positional fact
      named once (`store::THEMES`). The private skip lists are gone, so there
      is nothing left to drift. §11 item 34 rewritten to match.
- [ ] **q14 — `<style>` auto-scoping default.** A decision, not a build; cheap to
      settle and it blocks per-post CSS. *(The retired MERGE ledger's q4 is the layering half.)*

## IO leftovers (Matt's calls)

Unowned or deliberately not taken when IO closed. Priority call before build.

- [ ] **`robots_txt` emission** — fold shell over output facts; exact emission
      spec still open.
- [ ] **Rendition-address extension** — parameterized image outputs beyond
      the citation-site demand already shipped.
- [ ] **Claimed-row rendition scan** — behaviour change under a byte gate.
- [ ] **Eager srcset** — parked with the rendition work above.
- [ ] **Description-page shape** — second output whose content is not the
      bytes; no item owns it.

## MERGE leftovers (Matt's calls)

Not work until decided. The retired MERGE ledger's §7 holds the full text.

- [ ] **Variant validation policy** — silent degradation for row requests across
      themes, but a view `variant` naming a fragment no loaded theme provides is
      probably a typo. Warning? Error?
- [ ] **Vocabulary pass remainder** — `shell`/`tier`/`frame`, `kind`, row
      `layout`, `[[parts]]` spelling, `template`, tree `source`. Every rename
      touches documented surface.
- [ ] **`--effective` struct-level defaults** — nested defaults invisible when
      neither base nor site writes the table. Grow `--effective`, or a future
      `config --projected`?

## Known gaps: document, don't fix

Real, understood, and cheaper to write down than to close. All nine now have
their lines in the manual outline (ch. 35 "Documented limits", 2026-08-08);
the release-prose pass inherits them from there. *(from doc prose)*

- [x] **Same-day neighbours** — `earlier`/`later` compare day-granular with
      strict `<`, so two posts on one day are neither's neighbour. Zero pairs in
      the corpus today. (§6g)
- [x] **Cross-kind relation pools** — a pool spanning kinds may compare only
      fields every candidate carries; the rest is a load error where checkable.
      (§6g)
- [x] **A script shell's source is a content file** — it will be routed and
      published unless excluded. The example site shipped `shells/llms.py` this
      way. (§5g)
- [x] **Silent variant degradation is the design** — a row-requested variant the
      theme lacks falls back quietly; a fragment's own `data-fragment=` override
      naming a missing fragment IS a load error. The contrast is the teachable
      part. (§5e)
- [x] **Bare-name resolution is parked** — all 194 site invocations use paths,
      so §6a's bubble-and-bucket branch never had production coverage; it is
      specced-and-parked and the `bucket` key is deleted. §0's
      tour now writes the path form. Reintroduction trigger: page bundles
      (§5b). (§6a)
- [x] **Embedding text includes title and tags** — retitling re-embeds, so
      "Related changed" after a refactor does not indicate semantic drift. (§6b)
- [x] **Footnote duplicate `id` collision** — theoretical: one post has
      footnotes, and it only bites if two such posts ever list together. (§6d)
- [x] **The streaming rewriter cannot use `:first-of-type` or `:has()`** — verify
      the selector subset before relying on either. (§6d)
- [x] **Raw-HTML bodies cannot distinguish engine-derived from authored URLs** —
      one asymmetry in the rewrite stage, scoped to unavoidable cases. (§6d)

## Surveys and audits worth re-running

Methods worth repeating. Several produced numbers now quoted in the docs that
nobody has re-measured since the base config, the flag move and the head fold.

- **Cross-site render parity** — grack.com, field-notes, minimal, raw,
  theme-preview, byte-identical under the base config. The measurement §4d rests
  on. Re-measured 2026-08-08 across the url/embedding/search/expression/rank
  config folds: grack.com byte-identical build-over-build at every step, and
  the example parity tests stayed green throughout.
- **URL-set parity** (`grackle urls --against`) — the half that protects 20 years
  of inbound links, and the gate for any redirect strategy.
- **Minimal-site line count** — the number `examples/minimal` exists to carry.
  27 → **0** under the base config. Re-run whenever defaults change; a rise wants
  a reason. Still 0 on 2026-08-08, after the url/embedding/search folds.
- **The seams audit** (§9b) — do the crate boundaries still hold after the base
  config, the flag move and the head fold? (Three separately-harvested seams
  audits collapse to this one.)
- **The 36-site backtest** (§7b) — re-run against the current model to catch
  structural gaps the last survey could not see.
- **The markdown gap** (§8a) — with the 97-post blind spot unresolved, the 90%
  figure is over an unrepresentative 230.
- **The archetype audit** (§5e) — walk document/sidenotes, gallery, masonry,
  full-bleed, timeline, dense index against the current part schema.
- **The portability falsifier** — every row through every gallery theme and no
  theme, asserting each row keeps its name. In place; re-run per release.
- **Namespace collisions** — across `[collections]`, `[sets]`, `[routes]`,
  `[records]` after the base-config merge.
- **Inspector feature audit** — four lenses (tree, rows, views, diagnose);
  verify completeness per release.
- **Fixture audits** — mutation-checking coverage (only `minimal-blog` and
  `undeclared-field` are known-checked), and the fixture-to-function boundary
  (~17 tests once hand-built rows).
- **Body-image dimension census** — 442/468 (94.4%) at the time of measuring;
  track as content lands. Ties to q26.
- **Marker scan cost** — ~6ms with `.gitignore` pruning vs ~205ms without.
- **Object name collisions** — currently two (`screenshot5.png`/`screenshot6.png`).
- **Locale-parallel partition validation** — no locale should materialize an
  empty route set; untested against a real multi-language corpus.
- **Template-per-element rewrite cost** — profile before rolling injected
  templates out over 327 posts × many elements.
