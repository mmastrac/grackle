# grackle: unbuilt designs and open questions

The code is the design documentation for everything built, and
`manual/OUTLINE.md` is its user-facing map. This file keeps only what is not
in the code yet: unbuilt designs, open design questions, and the settled
ledger that keeps old `qNN` references resolvable. `TODO-1.0.md` is the only
pending task list. Theme specs live in `THEME.md` and `themes/DESIGN.md`.

Retired prose lives in git history: `git show 803e090:DESIGN.md` (the last
full model text, half-compressed), `git show bce8d04:DESIGN.md` (the full
text before that), `git show 2efc521:grackle/GRAVEYARD.md`,
`git show 58d574e:grackle/IO.md`, `.../MERGE.md`.

## Unbuilt designs

### Bare names: bubble and bucket

Deferred, and the `bucket` key is deleted: declaring it is a parse error.
The design is not withdrawn and none of it was found wrong: it waits for the
shape that makes bare names natural. **Reintroduction trigger: page
bundles**: `_posts/2022/coffee-part-1/` holding `index.md`, `.style.scss`
and `leak.jpeg` together, at which point a sibling reference is what an
author would write anyway and the branch gets built whole, bucket included.
Page bundles are also the point where per-subtree `.style.scss` and per-post
`<style>` become the same feature. Until then a reference is a path and a
bare name is an error.

The rule: a reference is a path if it contains `/` or `://`, otherwise a
name. Paths resolve from the site root. Names bubble from the referencing
row's directory to the root: siblings, then this level's bucket (a directory
matching the configured asset name, e.g. `assets/`), then ascend. Exhausting
the root is an error. Buckets are positional, not configured: `_posts/assets/`
is posts-only solely because only posts bubble through `_posts/`, and a
nearer bucket beats a farther one. Ambiguity is per-step: two hits within
one level error listing candidates; across levels nearer wins by
construction. The rewrite pass extends the same resolution to bare-name
`<img>`/`<iframe>` `src` attributes.

### Per-post `<style>` (SCSS)

The `post` cascade layer is declared and nothing emits into it. The design:
any `<style>` block in a row's body is extracted by the rewrite pass,
compiled as SCSS through grass (posts already write nested rules), cached by
hash, and hoisted under the one-artifact rule. Auto-scoped by default under
the post's unique selector, opt out with `style_scope: false`. Syntax errors
are build errors named to the post. The scoping default is q14, undecided,
and belongs to whoever builds this.

### Authored rewrites: the rule table

The rewrite stage exists narrowly (`rewrite.rs`, lol_html): link and
embed-src resolution for rows whose source is HTML. The general form is an
authored rule table, waiting for its second consumer:

```toml
# code/.rewrite.toml
[[rule]]
match = "table"
wrap  = "<div class='table-scroll'>"

[[rule]]
match    = "a[href^='http']"
template = ".hooks/external-link.html"
```

Blocks give position, selectors give type and attributes: neither can do the
other's job, and blocks remove the need for positional selectors in the
rewriter (lol_html supports only a CSS subset: verify before relying on
`:first-of-type` or `:has()`). Risks: truncation semantics must reproduce
exactly; a selector table that injects templates is a small language and
needs load-time validation like filters; per-element template calls need
profiling before rollout.

### Footnotes: the notes stream

comrak relocates footnote definitions to the end at parse time, so
`concat(blocks) == whole` fails only there. A footnote definition is an
annotation on a block, not a block. Model two streams:

```rust
pub struct Doc   { blocks: Vec<Block>, notes: Vec<Note> }
pub struct Block { html: String, tag: &'static str, notes: Vec<usize> }
pub struct Note  { name: String, num: u32, html: String }
```

Placement becomes a layout decision: sidenote (notes into a margin slot),
endnote (today's behaviour), summary (notes dropped, which also fixes dead
`#fn-0` anchors on listings and the latent duplicate-id collision).
Sidenotes need a theme grid change: the first case of a layout owning a slot
the document stream does not.

The third addressing mode: blocks address by position, rewrites by selector,
notes by **identity**. Association by identity exists only at the AST, which
is the concrete argument for AST-level access.

### The md shell

A markdown serialization of part maps. The forcing consumer is `/llms.txt`,
which today runs as a script-shell experiment (`shells/llms.py`).

### Incremental serve

`Graph::fanout` and `Graph::pull` are built and consistency-tested
(`io_graph.rs`); `serve` still re-renders the whole site per change. The
consumer walks backwards from a changed input instead of re-rendering the
map, and materializes on request instead of at startup. Non-row dependencies
(theme files, `.slots/` fills, config) stay typed invalidation keys: they
are not rows, so they are not graph nodes.

## Open questions

Only open *design* questions live here: not a task list. A settled question
moves its design into the code and leaves one line in the ledger below, so
`qNN` references always resolve. Numbers are never reused. Where a question
has 1.0 exposure it also has one line in `TODO-1.0.md`.

1. Dependency tracking: hand-rolled typed invalidation keys vs `salsa`.
   Leaning hand-rolled: at this scale precision bugs are cheaper than
   framework complexity.
2. Row version: content hash vs mtime+size vs mtime-then-hash pre-check
   (specced).
4. Highlighting fidelity: half-settled: wrapper/inline-code shape is done;
   only token spans remain. Gap is under-measured: 4 of 6 highlighted posts
   are liquid-skipped.
6. Drafts: replicate `_drafts` preview in `serve` from day one, or
   post-phase-3.
11. Iframe policy: bare-name `<iframe src>` resolves and rewrites but
    doesn't thumbnail. Do iframes need sandbox/loading attributes injected?
13. Embedding model pinning. Cache key includes model identifier. Silent
    re-embed on upgrade (friendly) or explicit `grackle reindex`
    (predictable)?
14. `<style>` auto-scoping default (per-post style, above). Scoping fixes a
    latent leak on index pages but changes behavior on 3 existing posts.
    Default-on with opt-out, or default-off with opt-in?
21. Tighten the liquid skip in parity measurement. 97 of 327 posts
    excluded, many falsely; 30% of corpus unmeasured.
22. `_site-prod` refresh. Jekyll fails on `{% view %}`; the reference can
    no longer be regenerated. Script refresh, or a flag that stashes
    automatically?
25. Per-block facts. A block-level directive surviving as a `data-`
    attribute so a theme can span it (full-bleed). Needs a decided
    authoring syntax: IALs are kramdown, not CommonMark.
26. Dimension facts: the remainder. Object rows carry width/height at load.
    Remains: post bodies: `{% image %}` gains dimensions at the rewrite
    stage.
28. Mindstorms restructure vs URL parity. The gallery restructure retires
    17 URLs carrying no `noindex`. Needs redirects or a parity exemption;
    fix accidental indexability before restructuring. The redirect
    mechanism has a second consumer now (q54's `redirect` mode), so
    building it once serves both.
30. Pagination with subdivision. A grouped view can subdivide; a paginated
    one cannot yet. Row-set semantics cohere but the namespace shares.
    Collision (hard error today) vs pattern-space overlap (warn or
    declare).
33. View-name policy in `build.rs`. Settled: (a) listing `noindex` is a
    view declaration; (c) dead layout names renamed; (f) row `layout:`
    dissolved. Remains: (b) the `"blog_index"` fallback dies when a view
    declares layout; (d) `template` no longer templates: it claims a legacy
    file; (e) the sitemap filter's second evaluation.
37. The `board` kind (specced, deliberately pending). A board is a query
    over queries; would retire the last hand-written arrangement on either
    homepage. Pending: member declaration; labels; routable or embed-only;
    boards-in-boards; board items vs opaque.
38. Transclusion. Render row X inline by reference. Backlinks half built;
    waits on a real consumer, under the no-control-flow rule.
39. Set-scoped computed fields. Fields derive from one row; the 36-site
    survey wants aggregates: `count()`, `sum(minutes)`, date spans. A
    natural expression-language extension but it changes the inheritance
    story.
40. Structured record fields. List-of-records for ingredient lists,
    chapters, cast lists, plus schema.org/JSON-LD emission. First slice
    built: `type = "records"` with nested scalar `fields`; field-notes
    dogfoods `ingredients`. JSON-LD Recipe emission still open.
42. Client-side faceted filtering. Combinable facets can't enumerate as
    static views. Generalize the search.bin architecture: a client-side
    view declared in config, materializing a typed facet index instead of
    routes.
43. Media beyond image. Audio/video schema field types (duration/player
    facts), podcast RSS enclosures, multi-format srcset renditions,
    externally-hosted originals.
47. The switcher covers listing views now; what remains is whether an axis
    belongs to the route at all.
48. `type:` as row data, not presentation. A row declares what it is
    (`type: recipe`), config maps it to presentation. Test: something other
    than the renderer consumes it. Held deliberately; neither site needs
    one.
49. Where a row's metadata comes from when the file can't carry front
    matter. The declare half is built (sidecars). Still open: the derive
    half (14 of 57 raw HTML carry a `<title>` the database ignores) and alt
    text for 838 images (a declared `alt` validates and lands; the consumer
    would be the embed policy). What this must not do: infer
    page-vs-component from absence. Reading what exists is derivation;
    concluding from absence is guessing.
50. Transplanting an imported page. Import raw HTML, lift the meat out and
    render through the theme. Two operations that must not fuse: extraction
    (body children or a selector-scoped region) and chrome (row `shell:`).
    Blocking question: a theme wanting less furniture can only omit a
    part-hole, and a deliberate omission is byte-identical to a forgotten
    one. **How does a theme say "I deliberately don't place this part"?**
    Must settle first. (`explain --parts` is the partial answer that needs
    no settlement: `TODO-1.0.md`.)
54. Engine asset URLs: the unbuilt modes. `stable` and `hashed` ship, plus
    the search.wasm firebreak. The rest is design:

    | | not immutable | immutable |
    |---|---|---|
    | no HTML churn | `stable`: `/css/main.css`, revalidate | `redirect`: stable link -> `/static/{hash}.css` |
    | churns every page | | `hashed`: hash in `<head>`. `buster`: `?v={hash}` |

    Every mode quarantines mutability somewhere: `stable` in the resource,
    `hashed` in the HTML, `redirect` in a dedicated tiny pointer (the most
    hoistable arrangement, needing an edge tier to pay), `buster` in a
    query key while the file still mutates underneath: the incoherent
    corner, alias-addressed, unable to hold two versions at once. Churn
    hits three grackle grains: the byte-diff oracle, the publish rsync, and
    incremental serve (q1).

    Churn is a property of reference topology. Every asset sorts onto one
    of four rows: **global** (URL in every page's chrome: the stylesheet,
    `search.js`: the row the knob governs), **local** (cited by specific
    pages: images, already owned by `route`/`embed` at the routing layer),
    **sub-asset** (referenced from another asset: fonts in CSS,
    `search.wasm`/`search.bin` in `search.js`: hashing churns one file, so
    it is nearly free), **pinned** (`atom.xml`, `sitemap.xml`,
    `favicon.ico`: the URL is a contract, `stable` is the only legal mode).
    Assets nest, and a hash propagates up to the first stable ancestor: the
    no-churn modes are firebreaks for their whole subtree.

    Immutability pays by volatility, orthogonal to position: `search.wasm`
    never changes (hash it), `search.bin` changes every build (keep it
    stable). Position sets the cost, volatility the benefit.

    Config: `[assets] addressing` at the site root (a deploy-topology
    decision a theme cannot make), `redirect_via` for the redirect emitter,
    `embed_below` a size threshold, `[assets.override]` the per-asset
    escape hatch. Everything below the global row is derived. Mechanism:
    one resolver, `asset(path)`: the citation rewrite promoted to a
    function, and the `@font-face url()` rewrite in compiled CSS is the
    same function applied to a sub-asset. `embed` is a prior question: it
    deletes the edge rather than labelling it, changes the referrer's
    markup, so it resolves one level up from the resolver. Never embed a
    volatile asset.

    Default: `stable`: it matches the byte-diff / rsync / incremental
    grain, and for a single-origin site the forgone caching is ~one 304 per
    visitor per cache-lifetime. Open: whether `redirect` waits on q28 or
    ships its own emitter first, what a non-Apache host does, and whether
    `embed_below` gates on byte count alone or also referrer count. All
    modes past `stable` gate on the CSS/JS `url()` rewrite.

### Settled ledger

One line per retired question. The code carries the design.

| q | settled as |
|---|---|
| 3 | fresh `grackle.toml`, no `_config.yml` migration |
| 5 | three explicit not-content layers |
| 51 | one row type, one route-token supplier, most-specific-source order |
| 7 | profiles gate materialization |
| 8 | hidden rows don't exist in the public profile |
| 9, 9a | buckets + bubbling resolve bare names; deferred (unbuilt designs, above) |
| 12 | derived assets move to `/static/{hash}`; parity exempt |
| 15 | no template language |
| 16 | no custom AST->HTML renderer |
| 17 | truncation is a `truncated` fact -> `data-truncated` |
| 18 | sidenotes are a theme decision: the notes stream (unbuilt designs, above) |
| 19 | route-level flags landed |
| 20 | themes are directories of fragments + SCSS |
| 24 | fragment variants: `{kind}--{variant}` -> base -> canonical |
| 23 | `fields.hero` fills a Url part generically |
| 27 | index-less dirs render as unlinked labels |
| 29 | `{% callout %}` widgets: registry, paired-tag expansion |
| 31 | expressions extend `filter.rs` as a strict CEL subset |
| 32 | producers take URLs |
| 34 | one shared `store::NotContent` is the only "not content" definition |
| 35 | `.section` is a bare marker file; `order:` is a page field |
| 36 | one preview kind, presence-driven |
| 41 | i18n: locale axis, `by_logical` pairing, locale-parallel default-on |
| 44 | shells: root shell engine-owned; folds built-in; script shells the bench |
| 10 | the drafts profile forces `noindex` site-wide |
| 45 | landings: a view owns the URL, a row may own the words |
| 52 | relations are declared queries in CEL |
| 46 | `collection.crumb`/`index` dissolved into the climb |
| 53 | axes: one row, N routes keyed by the member-tuple; reuse vs file axes |
