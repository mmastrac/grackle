# grackle 1.0: the list

The release checklist. The MERGE and IO build ledgers are closed and retired to
git history (`git show 58d574e:grackle/IO.md`, `.../MERGE.md`), and their
remaining Matt-only calls live here. This file is the only pending task list.
`DESIGN.md` section 11 is the authority for open *design* questions. Where a
question has 1.0 exposure it gets one line here and a pointer, never a copy.
`THEME.md` and `themes/DESIGN.md` are specs the checkboxes below point at, and
they carry no second list. The compressed prose the design docs gave up is retired to git
history (`git show 2efc521:grackle/GRAVEYARD.md`).

Ordering is rough priority within each group. It says nothing across groups.
Items marked *(from doc prose)* were harvested from documentation rather than
read out of the code, so check them before acting.

---

## Tooling

- [ ] `grackle explain <url> --parts`: the part map, which producer filled
      each part, which fragment placed it, and which parts nothing placed.
      The last is a partial answer to q50's forgotten-vs-deliberate hole that
      needs no settlement first.

## The manual

- [ ] Write the manual: `manual/OUTLINE.md` is the chapter spec, prose at
      release. `manual/ZOLA-PORTING.md` is draft prose for the migration
      chapter. The outline's own open questions live at its foot.

## Assembly (THEME.md)

The row-face / listing-as-concat model is built. What remains:

- [ ] Fold `light_html` into the chain: today it stays a separate map-shell
      path, and THEME.md section 1 names the gap.
- [ ] Collapse `variant` / `layout` to one face key, both name the member
      face. Keep both only while corpora need the override. (THEME.md section 2)

## Chrome parts (themes/DESIGN.md section 10)

The pull model: a widget is a fact's chrome. A route, an axis or a theme
declaration activates it, and nothing registers. Built for `axes`, `search`,
`feed` and `scheme` (the cluster in every root, the scheme boot script).
Remaining:

- [ ] `profile_notice` part: fills from a non-default active profile
      (serve only). The root already stamps `data-profile`, and this is its
      legible face.
- [ ] Capability-without-slot warning: a live capability whose resolved
      theme places neither its slot nor the cluster is a load warning naming
      the theme and the slot.

## The theme ladder and distribution

Rung 0 (`[site] theme`) and rung 1 (root `.style.scss`) are built.
Everything below is `themes/DESIGN.md` section 3-section 5, specced and unbuilt.

- [ ] `theme.toml` and `extends` chains: rung 3. `theme.rs` now parses
      `theme.toml` (`[subthemes]`, 2026-08-05) and *refuses* `extends` /
      `contract` as unbuilt, so the file exists and inheritance does not.
      Remaining: fragment union (child wins), CSS concatenation,
      cycle/unknown-parent errors naming the chain. (themes/DESIGN.md section 3)
- [ ] Nested `@layer` down the chain: `@layer theme.root, theme.mid,
      theme.leaf` so a child always outranks its parent by layer and
      `revert-layer` walks one step at a time. Plain concatenation recreates the
      specificity war `@layer` was introduced to settle. Build it this way from
      the first commit: the failure it prevents is silent and shows up only in
      someone else's theme.
- [ ] `theme derive <name>`: the distribution command that carries the weight. Because
      inheritance is file shadowing, "the files you edited" already are a valid
      derived theme, so this is nearly `mv` plus two lines of TOML. It converts
      the classic SSG failure mode (hacked vendor theme, updates now scary) into
      rung 3 mechanically, which is what makes rung 4 safe to allow.
- [ ] `theme add <url>[@ref]`: shallow-fetch to cache, copy in, write the
      lock, follow `extends = { git = ... }` recursively, and refuse on a
      `contract` mismatch naming both versions.
- [ ] `theme update [name]`: replace wholesale if every local hash matches
      the lock. Else refuse, list the edited files, point at `derive`.
- [ ] `theme check [name]`: validate fragments + CSS against the engine
      schemas standalone, and lint token names against the contract on the
      resolved chain rather than the leaf alone. Catches the three back-tested
      edges: split `kind`/`kind--variant` pairs, identity slots a child shell
      dropped, vars no ancestor defines.
- [ ] `theme list` / `theme new` / `theme try`, and `themes/.lock.toml`:
      chain and lock status, rung-3 scaffold, cache-only install loaded last,
      provenance and per-file hashes at install.
- [ ] `?theme=name[:tokens]` dev override: render any page through any
      loaded theme, gated to the dev profile. Both the experimentation loop and
      the standing test of guarantee 2.
- [ ] Child themes invalidate on ancestor edits: the chain is known at load,
      so invalidate by every chain member's key.
- [ ] `head.html` theme fragment: appended after the computed facts, for
      themes wanting their own head content (fonts). *(from doc prose)* (section 5g)
- [ ] Per-theme head-fact selection: the engine renders all head facts. section 4e
      moved the head into config (`[html.head.*]`), so the *shape* of this
      changed: it is now "can a theme override a config table" rather than
      "which facts does `theme.toml` list". Re-decide before building. (section 0, section 5a, section 4e)
- [ ] Forced-colors mode: claimed from spec for vanilla and the gallery,
      never tested.

## Policy

- [ ] Base-theme breaking-change policy: the base *config* has one ("base
      changes that mint URLs are breaking"). The base theme has the same
      exposure and no policy, and the favicon fix was the forcing case. (section 4d
      honest edges)

## Unbuilt, and carrying no q number

Everything here is specced somewhere and owned by nobody. *(all from doc prose)*

- [ ] Authored `.rewrite.toml` rules: the full rule table with selectors and
      wrapping. Stage A shipped the narrow HTML-source-link rewrite, and the general
      form waits for a second consumer. (section 6d)
- [ ] Routeless `{% view %}` embeds follow their embedding page's locale:
      landing self-embeds already render the route's own partition, but
      routeless members are computed once at the canonical locale
      (`views.rs` `insert_routeless`). (section 6f, section 5h)
- [ ] Orphaned translation warning: `index.fr.md` with no French rows should
      warn. (section 5h)
- [ ] Mode-B prose is structurally excluded from the search index: a
      landing's content route never reaches the searchable set. (section 5h)
- [ ] Explicit `parent =`, for the edge where URL nesting lies about parent
      structure. Unneeded so far, and named so the absence is deliberate. (section 5h)
- [ ] The md shell: markdown serialization of part maps. The forcing consumer
      is `/llms.txt` (today a script-shell experiment). (section 5g)
- [ ] Home and the manual lift to landings: home is still the queryless
      landing (`route = "/"`, `content = "index.html"`), and the manual waits for
      the section tree to be a landing's listing. The example search's `stem
      != "index"` filter survives until they do. (section 5h)
- [ ] `serve` walks the fanout: `Graph::fanout` / `Graph::pull` are built
      (section 5j), and serve still re-renders the whole map. The item that turns section 2's
      typed keys from a design into machinery. (section 7, section 9b)

## section 11 questions with 1.0 exposure

One line each. `DESIGN.md` section 11 carries the design. Everything else
there is a design question with no release consequence.

- [ ] q26: body-image dimensions. Post bodies still ship without them;
      layout shift site-wide until the section 6d rewrite stage reaches `{% image %}`.
- [ ] q28: redirects for restructured URL trees. No mechanism, and the
      migration story is a headline 1.0 feature.
- [ ] q50 / q45: the forgotten-hole warning. A variant fragment missing a
      hole drops that part silently, and a deliberate omission is byte-identical
      to a forgotten one. `explain --parts` above is the partial answer that
      needs no settlement.
- [ ] q14: `<style>` auto-scoping default. A decision rather than a build,
      cheap to settle, and it blocks per-post CSS. *(The retired MERGE ledger's q4 is the
      layering half.)*

## IO leftovers (Matt's calls)

Unowned or deliberately not taken when IO closed. Priority call before build.

- [ ] `robots_txt` emission: fold shell over output facts. The exact emission
      spec is still open.
- [ ] Rendition-address extension: parameterized image outputs beyond
      the citation-site demand already shipped.
- [ ] Claimed-row rendition scan: behaviour change under a byte gate.
- [ ] Eager srcset: deferred with the rendition work above.
- [ ] Description-page shape: a second output whose content is not the row's
      bytes. No item owns it.

## MERGE leftovers (Matt's calls)

Not work until decided. The retired MERGE ledger's section 7 holds the full text.

- [ ] Variant validation policy: silent degradation for row requests across
      themes, but a view `variant` naming a fragment no loaded theme provides is
      probably a typo. Warning? Error?
- [ ] Vocabulary pass remainder: `shell`/`tier`/`frame`, `kind`, row
      `layout`, `[[parts]]` spelling, `template`, tree `source`. Every rename
      touches documented surface.
- [ ] `--effective` struct-level defaults: nested defaults invisible when
      neither base nor site writes the table. Grow `--effective`, or a future
      `config --projected`?

## Surveys and audits worth re-running

Methods worth repeating. Several produced numbers now quoted in the docs that
nobody has re-measured since the base config, the flag move and the head fold.

- Cross-site render parity: grack.com, field-notes, minimal, raw, theme-preview,
  byte-identical under the base config. The measurement section 4d rests on.
  Re-measured 2026-08-08 across the url/embedding/search/expression/rank config
  folds: grack.com byte-identical build-over-build at every step, and the
  example parity tests stayed green throughout.
- URL-set parity (`grackle urls --against`): the half that protects 20 years
  of inbound links, and the gate for any redirect strategy.
- Minimal-site line count: the number `examples/minimal` exists to carry. 27 ->
  0 under the base config. Re-run whenever defaults change, and a rise wants a
  reason. Still 0 on 2026-08-08, after the url/embedding/search folds.
- The seams audit (section 9b): do the crate boundaries still hold after the base
  config, the flag move and the head fold? (Three separately-harvested seams
  audits collapse to this one.)
- The 36-site backtest (section 7b): re-run against the current model to catch
  structural gaps the last survey could not see.
- The markdown gap (section 8a): the 97-post blind spot is unresolved, and the
  90% figure is over an unrepresentative 230.
- The archetype audit (section 5e): walk document/sidenotes, gallery, masonry,
  full-bleed, timeline, dense index against the current part schema.
- The portability falsifier: every row through every gallery theme and no
  theme, asserting each row keeps its name. In place, and re-run per release.
- Namespace collisions: across `[collections]`, `[sets]`, `[routes]`,
  `[records]` after the base-config merge.
- Inspector feature audit: four lenses (tree, rows, views, diagnose);
  verify completeness per release.
- Fixture audits: mutation-checking coverage (only `minimal-blog` and
  `undeclared-field` are known-checked), and the fixture-to-function boundary
  (~17 tests once hand-built rows).
- Body-image dimension census: 442/468 (94.4%) at the time of measuring;
  track as content lands. Ties to q26.
- Marker scan cost: ~6ms with `.gitignore` pruning vs ~205ms without.
- Object name collisions: currently two (`screenshot5.png`/`screenshot6.png`).
- Locale-parallel partition validation: no locale should materialize an
  empty route set. Untested against a real multi-language corpus.
- Template-per-element rewrite cost: profile before rolling injected
  templates out over 327 posts times many elements.