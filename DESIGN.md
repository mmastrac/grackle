# grackle: a virtual database over the site, with a renderer attached

Rust replacement for the Jekyll build of grack.com. Live in production since
2026-08-03. Code is the primary design documentation: this file keeps the
model, the contracts, and the unbuilt designs. Section 11 is the only home for
open design questions. `TODO-1.0.md` is the only pending task list.

Three compression passes (2026-07-25, 2026-08-06, 2026-08-20) cut build
narration, audit stories and retired measurements. The last full text before
this pass is `git show bce8d04:DESIGN.md`. Earlier retired prose:
`git show 2efc521:grackle/GRAVEYARD.md`, `git show 58d574e:grackle/IO.md`,
`.../MERGE.md`.

## 0. The tour: one post, end to end

The one-sentence model: the site is a database that happens to live in git,
and a theme is a stylesheet with opinions about where things go. Everything
between is a pipeline of typed, checkable steps:

```
file → row → query → doc model → part map → slots → CSS → URL
```

1. You write a file: `_posts/2026/2026-07-17-espresso-grinder.md`, with
`title` and `tags` in the front matter, and
`{% image assets/2026/07/burrs.jpg %}`. Every file belongs to exactly one
table, and the first rule that claims it in one ordered sequence over every
scope decides which one (section 3). The post lands in `blog` at
`/blog/2026/07/17/espresso-grinder/`.

2. Views query it. A query is declared once, in config:

```toml
[views.published]
from  = "posts"
where = "!draft && !hidden"

[views.blog_index]
from     = "published"
paths    = ["/blog/", "/blog/page/{n}/"]
```

A view is a query. A `path`/`paths` is where it lands. The new post enters
`published` and appears in `/blog/`, the feed, tag pages, archives, and home.

3. Rendering produces structure: blocks (addressable by position), notes
(footnotes), rewrites (CSS selectors), and facts (typed truths:
`data-truncated`, image dimensions).

4. A layout emits a part map. The kind is `row`, one presence-driven shape
for every row: `title`, `crumbs`, `tags`, `content`, `notes`, each flat,
semantic HTML.

5. The theme places parts in slots. A fragment is straight-line HTML with
holes: `data-slot="title"`, `data-slot-href="url"`. An empty part deletes its
element, which covers every `{% if %}`. A stream maps a fragment over items,
which covers every `{% for %}`.

6. CSS does the geometry. Modern CSS (nesting, `:has()`, `@layer`) arranges
parts. A margin column is four lines of CSS.

7. Build, serve and query are clients of one database:

```
$ grackle build     # materialize every route
$ grackle serve     # resident db, save → invalidate → browser reload
$ grackle query posts --has tags=rust
$ grackle explain /blog/2026/07/17/espresso-grinder/
```

The rule: want an `if` and you are missing a fact. Want a `for` and you are
missing a view. Both are design bugs, caught at load time.

## 1. Core idea

grackle is a virtual, on-disk database: the filesystem is the storage layer,
and grackle maintains a live, queryable view over it.

- Tables are directories. Rows are files.
- Rows are virtual, hydrated lazily in stages (stat, front matter, body,
  rendered HTML), each stage cached.
- File watchers are the replication stream: fs events become row
  upserts/deletes that advance the database revision.
- Queries and views are demand-driven, memoized against the current revision.
- `build` = materialize one consistent snapshot to disk (AOT).
- `serve` = keep the database resident; render on demand.

## 2. Storage engine

Row identity is the source path (section 3; `(date, slug)` is an index). Row
version is mtime XOR size. Hydration stages per row, each pull-through cached:
`stat`, `head` (front matter, enough for indexes and routing), `body`,
`rendered`. Index and list queries force stage 2 only.

Revisions and snapshots (MVCC-ish): each debounced event batch produces a new
revision, readers pin an immutable snapshot, so mid-render edits never tear
output.

Invalidation is tracked per derived value as a set of typed keys:
`Row(path)`, `Index(...)`, `Template(name)`, `Config`. The row-level half of
that edge set is the graph (section 5j): `Graph::fanout(input)` is the set a
`Row(path)` key was curating by hand, read off `Route.inputs` and
`route_members` rather than derived twice. The typed keys are still a design:
no incremental machinery consumes them today, since `serve` rebuilds the world
(section 7). Non-row dependencies (`Template`, `Config`, a `.slots/` fill, a
theme file) stay keys: they are not rows, so they are not nodes.

A consistency test guards the equivalence meanwhile (`io_graph.rs`): edit one
input, rebuild the whole site, and every output whose bytes moved must lie
inside that input's graph fanout. A missing edge is exactly the stale page an
incremental rebuild would ship.

## 3. Tables

One store, one constructor, three key lists. One walk offers every file to
one ordered rule sequence, and one constructor builds every row it claims:
rule defaults, marker defaults, schema validation, rung 0, the rendering law,
routing. Indexes key off facts rather than off which loader made the row:

| key list | what puts a row in it | what it buys |
|---|---|---|
| `by_key`, `by_date_keys`, `by_multi_key`, adjacency | a collection whose `source` names a dated subtree | the dated index (`(date, slug)` unique), per-declared-field lookups, adjacency |
| `by_name` | the extension fact: an objects scope's globs claim the path | non-unique name lookup, the header read that fills `width`/`height` |
| *(none)* | neither | `ancestors`/`children` computed live off the URL |

Membership is a filter: an object view's base is `collection == "<name>"`,
ANDed onto the view's own predicate, type-checked against the same site-wide
`row_filter_schema()`.

### Membership is disjoint: one walk, first rule wins

A file belongs to exactly one scope. One ordered sequence of rules answers
which, over one walk of the site root. The first rule past both its gates
(its `match` glob and its `front_matter =` selector) claims the file, and that
rule's scope is the row's collection.

The order is the most-specific-source law, derived rather than declared:

1. scopes with a proper source, deepest first (`_posts` before `.`);
2. sourceless scopes (objects), whose rules select by shape;
3. the root scope (`source = "."`) last;
4. ties: the site's own scopes before the base's, then the table name.

A scope owns its source: when the owning scope claims nothing, the file is
not content and leaves the walk rather than falling through. At the root
scope, "claimed nothing" is the load error *no rule supplies a route*.
`grackle explain` prints `collection` (the scope) and `rule` (the glob) to
make the answer checkable.

The walk keeps the dot/underscore skip, and a declared `source` punches
through it (`_posts`, `_drafts`). A tree `exclude` naming a scope's source is
a load error naming both keys (section 4c).

## 4. Schema: rules (defaults + routing)

One mechanism covers both "everything in this folder is a draft" and "this
path shape gets this URL": an ordered list of rules per collection. Each rule
is `match` (glob) plus `defaults` (front-matter values) and/or `route`. Rules
supply column values like a `DEFAULT` clause scoped by a predicate.

```toml
[[collections]]
name   = "posts"
source = "_posts"
file = ["{date.year}-{date.month}-{date.day}-{slug}"]

  [[collections.rules]]
  match    = "drafts/**"
  defaults = { draft = true }
  route    = "/drafts/{slug}/"

  [[collections.rules]]
  match    = "**"
  route    = "/blog/{year}/{month:02}/{day:02}/{slug}/"
```

An objects scope has no extension list: the list is a `match` glob (compiled
case-insensitively). It takes no `exclude`/`include` (those are `[files]`'s
global keys, section 4c) and no `front_matter` gate: which rows are pictures
is the extension fact, read off the path alone.

### The gate is a fact, and the rule key selects on it

A rule may carry `front_matter = true|false` and matches only rows that
agree. The gate is a selector over one fact, and a law over two facts decides
whether the row is a document:

> A row renders iff `front_mattered || shell in {html, light_html}`.

Both clauses do work no other clause can. A front-mattered file wearing
`shell = "raw"` is a document the pipeline renders and `raw` emits verbatim
(section 5g). An identity-less file sent through a document shell is the
degenerate row: it renders with a title implied from its slug
(`slug.replace('-', " ")`, pinned by test because it is live) and the build
warns.

Identity is wider than the block: a sidecar (section 4b) grants identity to a
file that cannot carry one, so a sidecar'd `.png` is `front_mattered true /
rendered false`, and a sidecar'd row wearing `html` renders without the
degeneracy warning. `grackle explain` prints `rendered` beneath
`front_mattered` and `shell`, with provenance on the identity line
(`true (block)` or `true (sidecar)`).

### Route tokens: one supplier

A rule's `route` spends tokens, and every rule offers the same table:

| token | comes from | available |
|---|---|---|
| `{path}` `{dir}` `{stem}` `{name}` `{ext}` | the file's path, relative to what the rule's `match` matches | always |
| `{slug}` | the extractor's capture, else the stem | always |
| `{year}` `{month}` `{day}` | the row's date: front matter first, then the extractor | where the row has a date |
| a declared axis (`{theme}`, `{axis:locale}`) | handed back for the member materializer to spend (q53) | where the axis is declared |

The extractor is the rule key `file`: formats tried in order, first match
supplies what it names, partial formats legal. A collection's own `file` is
the default its rules inherit. A rule declaring its own list overrides it for
the rows it governs.

### Named object routes

The base declares no route for objects (section 5k): its objects rule says
`embed = true`, so an unrouted image is reached by embedded citations at its
content address under `/static/`. A site that wants literal asset paths
writes one rule (`route = "/{path}"`) above the base's line. The one image
the base routes is `favicon.{svg,png,webp,gif,ico}` at the site root, because
`[html.head.link] icon` cites it.

### Resolution order

First writer wins, per key. Rules are evaluated top to bottom, and a rule may
only set keys nobody above it set. Front matter in the file always beats
every rule, and an explicit `permalink:` wins outright.

### Constraints (checked at transaction time)

- Route collisions: error naming both rows.
- One row, two routes: error. A row renders at exactly one route. Legal
  counts: 0 (claimed by a landing, on-demand and unreferenced, or
  embed-addressed and unembedded), 1, and N only along an axis (q53).
- A template spending a token the supplier cannot fill for that row: error
  naming the file and rule (the dated case keeps its own diagnosis).
- A rule decides an address once: `route` and `embed` together is a config
  error. A rule declaring neither is *no rule supplies a route*.
- An unrouted asset the embed policy will not address: load error naming it.
- An authored link to an unrouted asset: error naming the target and the fix.
- Dead rule (matches zero rows): warning, scoped to rules the site declared
  in a collection that produced rows.
- Degenerate row: warning naming the file, the shell and the implied title.
- URL-set parity with reference builds, via `grackle urls`.

### Several collections, one table

A collection is a *source* rather than a table: `_posts` and `_drafts` are
two sources of one corpus, indexed once. Posts only: a tree collection's
`source` is decorative (the walk always takes the site root) and an objects
collection has none, so a second collection of either kind is a load error
naming both entries. Drafts ride this: `_drafts` is a source whose rule sets
`draft = true`, and the `!draft` filters the views carry keep them out.

## 4a. Profiles: a projection over one database

A profile is a fenced config overlay plus a veto block. Its body is a partial
config merged by the same laws as everything else. The fence keeps it a
projection: it may write what the output *says* and what the queries *select*
(`site`, `html`, `views`, `i18n`, `records`, `widgets`, `shells`, `axes`,
`media_types`, `assets`). It may never write what *loads* (`collections`,
`embeds`, `schema`, `markers`, `root`, `files`, `metadata`, `extends`,
`links`, `profiles`). The database is identical under every profile.

```toml
[profiles.drafts.force]
noindex = true             # rung 0: forced on every row AND every route

[profiles.drafts.views.published]   # a definition REPLACES entire
from = ["posts", "drafts"]
where = "!hidden"
order_by = "-date"
```

The shape decides how each entry merges: a bag patches per key, a definition
is an atom and must be restated whole. `build` uses the default projection,
`serve` defaults to `dev`. Any other name must be declared.

`force` is rung 0, the projection's veto: schema-declared fields written
above front matter, markers and rules, onto every row and every route's
`fields`, before any view materializes, so a `where` that reads one filters
by the forced value. Every declared profile is projected and validated at
every load, including the ones not being built.

Presentation costs no engine code: the root shell stamps `data-profile`, so a
dev banner is a theme CSS rule.

`draft` and `hidden` carry onto every `Route`, exposed in `route_schema()`,
so folds filter them: a routed row is routed whatever its flags say, and
every fold must restate them.

## 4b. Marker files: defaults declared by the tree

A marker file sets defaults for its directory and everything below it. The
config says only *what* a marker means. The tree says *where* it applies.

```toml
[markers]
".noindex" = { noindex = true }
".hidden"  = { hidden = true }
".draft"   = { draft = true }
```

Resolution walks up from the row's directory, first-writer-wins per key, so
the nearest marker shadows a shallower one. Full precedence: front matter,
then markers (nearest ancestor), then rules (first-writer). A marker file is
never routed and exempt from dotfile skips. The marker scan carries
`.gitignore` globs itself.

Markers own per-subtree defaults. Rules keep what they are better at: routes
and patterns that cut across the tree.

### Sidecars: identity for a file that cannot carry a block

`X.toml` beside `X` is X's sidecar: a front-matter block in TOML,
deserializing into the same `FrontMatter` struct, validated by the governing
schema. A `.toml` naming no file beside it is ordinary content, which keeps
`Cargo.toml` and `.schema.toml` out of the mechanism with no exception list.

A sidecar grants exactly block-identity and nothing about the bytes: the row
is `front_mattered`, governed, titled and in the link graph, and does not
become a document. An image with a sidecar wearing `html` (the description
page) is refused until the outputs half of the model is built. Two identity
sources on one file is a load error. A sidecar is read on the declaration
walk (so a file-shaped `exclude` cannot unspeak it), never routed, and its
change stamp folds into the row's `version`.

## 4c. What counts as content: four layers

`gitignore = true` (default). Each layer does what only it can:

| Layer | Covers |
|---|---|
| `.gitignore` | build artifacts |
| dot/underscore skip | everything no scope declared as its `source` |
| `exclude` | tracked non-content (`scripts/`, `*.sh`, ...) |
| position | what the engine reads by where it sits: `grackle.toml`, `themes/` |

A declared `source` punches through the dot/underscore skip. A tree `exclude`
naming a scope's `source` is a load error naming the scope, the source and
the key to delete.

The positional layer: the config file (matched by identity) and a site-root
`themes/` are whole inputs to the build and excluded from content by that
fact. The `themes/` rule reaches the declaration walks too (a theme's
`.schema.toml` must not type-check into its host's `where` clauses), pruned
at `themes` itself. `include` is the escape hatch and has first say, opening
content and declaration walks by the same key. `serve` still watches
`themes/`: theme sources are build input, so they drive rebuilds and stay
unpublished. `exclude`/`include` are keys of the tree collection alone.

## 4d. The base config: `extends`, and the empty file

`crates/source/assets/base.toml` is compiled in, and every config inherits it
unless it says `extends = "none"`. Same word as `theme.toml`'s, same
operation: union merge, child wins.

### Three shapes, three rules

| shape | rule | already the law for |
|---|---|---|
| `[[collections]]` | merge by source, site's rules prepend | section 4 first-writer-wins |
| registries of definitions (`[views.*]`, `[axes.*]`, `[markers]`, `[widgets]`, `[shells]`, `[profiles]`, `[records.*.*]`, `[i18n.strings.*]`) | shadow by name, whole entry | a theme fragment shadowing the base's |
| settings bags (`[site]`, `[i18n]`, `[links]`, scalars) | per key, child wins | front matter over rule defaults |

Law 2 reads each key's law off the config's own types
(`crates/source/src/shape.rs`): a definition under a user-chosen name is a
registry entry, a struct under an engine-chosen name is a bag, by
construction. Your `[views.feed]` replaces the base's entire, so you never
inherit half a definition. Collections key on source rather than name,
because source is the physical thing and a name-keyed merge would leave two
collections reading one directory.

### What may live in the base

1. What a site would otherwise re-derive. If a site would have to *undo* it,
   it is the site's.
2. It may not mint a URL the author did not ask for, unless the absence of
   that URL would be a bug on any site (`/atom.xml`, `/sitemap.xml`, the
   favicon). Tag pages and `/search.*` do not qualify.

An inherited route with no members does not materialize. A route the site
declared still materializes empty: declaring it is asking.

### `/` is offered: `default_content`

The base's `[views.home]` carries `default_content = "index.{md,html}"`:

| the tree says | `/` is |
|---|---|
| no `index.*` | the route: the ten newest posts |
| `index.md` placing `{% view home %}` | the row, owning the arrangement (q45 mode B) |
| `index.md` without the embed | the row, by its own tree route. The offer stands down |

An explicit `content` is a promise the engine holds you to. A defaulted one
is an offer the row may decline. Both outcomes are declared in `base.toml`;
which applies is a fact about the tree.

### The site icon is a URL

`site.icon` is the first of `/favicon.{svg,png,ico,webp,gif}` any row
occupies, and the base declares what to do with it (`[html.head.link] icon`,
plus the legacy `"shortcut icon"` alias, a deletable config line). Dropping
`favicon.svg` at the root is the whole interface. An icon living elsewhere is
pinned by a named object route. No icon means no tag: empty deletes.

### Absent `layout:` means a document

`layout: default` remains the escape hatch (chrome only, `slot: root`). The
base ships no `layout` default.

### `extends = "none"`, and what it does not turn off

Three floors on three substrates: the part vocabulary, the base theme, the
base config. `none` drops only the third. Two live users keep the hatch real:
`examples/raw` (the base config printed, held to `minimal`'s URL set by test)
and `examples/theme-preview` (a shape the base did not anticipate).

### Honest edges

- The base config is a compatibility surface. Policy: **base-config changes
  that mint URLs are breaking changes.** The base theme has the same exposure
  and no policy yet (`TODO-1.0.md`).
- `grackle config --effective` prints the merged config with provenance per
  key, `--profile NAME` the projected one.

## 4e. The flag family is not engine vocabulary

`draft`, `hidden` and `noindex` are ordinary declared bools that `base.toml`
ships in `[schema]`. `extends = "none"` genuinely removes them, and
`where = "!draft"` on such a site is a load error naming the knowns.

Every row is governed: `Schemas::resolve` returns a map, possibly empty, and
an undeclared front-matter key is a load error naming the knowns. A site that
declares nothing is governed by an empty schema.

Schema has three axes, resolved by nearest wins: positional `.schema.toml`
beats `[collections.<name>.schema]` beats site-wide `[schema]`.

Declared fields are filterable: `Schemas::row_filter_schema` is the one
definition shared by `where`, `order_by`, `group_by` and a relation's `rank`.
Markers and rule defaults can set declared fields, through
`schema::apply_defaults`. The flag types are the engine's: declaring one at
another type is a load error. The shell column is total over rows and routes,
so `shell == ...` never reads Null.

### The head is config: `[html.head.meta]`

`noindex` is an output concern, so the binding is a config expression:

```toml
[html.head.meta]
robots = 'noindex ? "noindex" : ""'      # empty ⇒ the meta is not emitted
description = 'description'
```

A conditional belongs here: section 5d's no-control-flow rule governs
templates, and this is the expression surface (section 5f), spelled as CEL's
own ternary. Empty means absent: rule 2 one layer up.

Three tables for three elements: `[html.head.meta]` is `<meta name>`,
`[html.head.property]` is `<meta property>`, `[html.head.link]` is
`<link rel>` (a link entry may be a bare expression or a table with
`sizes`/`type`). One compiled set, evaluated against one row+site
environment: `site.*` answers four names (`site.url`, `site.title`,
`site.author`, `site.icon`), string `+` concatenates, and a listing reads
Null for `description` and emits no tag. In this environment `url` binds the
absolute published URL (`relative(url)` recovers the path). Filters and
fields keep the route path: a `where` clause must not change meaning with the
deploy domain.

What the engine still emits: `<title>`, `charset`, the stylesheet link, the
hreflang list, and JSON-LD. A view's `noindex = true` becomes a route field.
A profile's `force` writes the field at rung 0 and the declaration evaluates
it wherever declared.

The escape hatch: `[html.head] include` is a list of verbatim fragments
emitted into every page's head, trusted and unescaped, for what the tables
cannot express (analytics tags). Empty by default.
## 5. Views (the generators, declaratively)

Everything Jekyll plugins generated is a declared view over a table.

> Vocabulary. This document says **view** for the shared concept, as SQL
> does: a query, materialized or not. Config keeps one namespace,
> `[views.*]`: a view with a `path`/`paths` lands, a query-only view does
> not. A collection rule keeps `route`: one URL per row, not per query.

### Route fields

`view` `collection` `url` `ext` `key` (string); `dir` `front_mattered`
(bool); `page` `rows` (int). `collection` is the scope that admitted the
backing row, absent on view routes. `kind` is deleted: the enum was a
flattened product of independent facts, and every reader asks its fact
directly ("is this a view route" is the `view` column; the render split is
the backing row's `rendered` bit; scope membership is `collection == ...`).

`front_mattered` is identity, not `rendered`: `false` for a byte copy and for
a view route, so the predicate is total over the route pool. The degenerate
row is `rendered` without `front_mattered`; the sidecar'd row is the mirror.
`noindex` is deliberately absent from the route schema: a field that cannot
be populated correctly is worse than no field.

A fold shell with no `from` reads the finished route set, so those views run
in a second pass. Views iterate in name order.

### The filter language

The grammar is deliberately a CEL subset (section 5f pins the contract):
`||`, `&&`, `!`, comparisons, `in`, arithmetic, unary minus, parens. A bare
field is a truthiness test: bool itself, string/list non-empty, int
non-zero, absent false. `date` is ISO-8601, so string ordering is date
ordering.

The join (section 5i) adds `output` (bool), `output.url` (string) and
`alternates` (list). The arrangement fields (`viewed_by`, `inputs`) are
deliberately absent: selection may not read arrangement.

Expressions parse and type-check once per view at load, against a schema.
An unknown field is a load error with did-you-mean and the known-field list.

Curated indexes are content, not views. A rule's `match` compiles to
`glob(path, ...)` conjoined with `where`.

## 5a. Presentation, from first principles

> Superseded in the build by section 5e, which carries the model as shipped.
> What stays is the layer cut section 5e rests on.

Four layers, each changing for its own reason: **schema** (what fields a row
has) / **rendering** (body markdown to semantic HTML) / **physical layout**
(arranging rows and fields into `main`) / **visual theme** (the shell around
`main`). A class is a contract, never a CSS implementation detail. Bodies
are verified by machine, chrome by eye.

## 5b. Tree overlays: styles, slots and schema declared by position

All three legs are built. `.schema.toml` declares typed fields for its
subtree, nearest-wins like markers, and a governed row's extra front matter
is validated. The root `.style.scss` is rung 1 of the ladder
(themes/DESIGN.md section 2): compiled into `@layer overlay`, above every
theme's CSS, appended to every theme's stylesheet, so a knob set there
survives a theme switch. A subtree's `.style.scss` compiles inside
`[data-scope~="dir"]`, outermost first then lexical, and every rendered row
stamps its scope chain from its source path. The `.slots/` leg was absorbed
by section 5e.

This is the marker pattern again: the tree declares *where*, the config
declares only the vocabulary.

Constraints:

1. Scoped SCSS cannot declare `:root` custom properties (they would silently
   not apply): a stylesheet error, refused by a publishing build.
2. Every rendered row must emit `data-scope`, summaries included.
3. Order must be deterministic: outermost-first, then lexical.

Two lessons from building it: select on the slot, never the tree around it
(a site sheet reaching across themes may assume only the slot name), and
`serve` has to watch it.

Per-subtree styles get interesting for posts once posts are page bundles
(section 6a's reintroduction trigger), at which point section 6c's per-post
`<style>` and this become the same feature.

## 5c. A view is a query. A route is where it lands

One named set, and everything composes over it: five hand-written
`{% unless %}` clauses had drifted into three different answers to "what is
a post list?" before `published` was named.

```toml
[views.published]          # query only: no route, no layout
from  = "posts"
where = "!draft && !hidden"

[views.blog_index]  from = "published"  paginate = 5  paths = [...]
[views.latest]      from = "published"  limit = 3
```

Three shapes, one concept: named query (no route, no layout), embeddable
(layout only), materialized (both). `path` presence is what tells them
apart. `from` may name a collection, a query-only view, or a grouped route
(subdivision). Cycles, unknown names, and composing over a materialized
view are load errors.

`from` may be absent only under a fold shell (a fold sits on a query over
outputs). A listing has to say what it lists: absent `from` there is a load
error naming the fold shells. A script shell must name a `from` (it eats the
view's member rows, which a pool fold never fills). A query-only view may
not wear a `shell` or `theme`: a key that can never apply where it was
written is an error.

Each route carries `members`, decided once by the declared query. Routeless
views' row sets live in `db.views`. Composition runs over views, never over
routes: routes are outputs, and querying one inverts the dependency graph.

Two deliberate refusals: `{% include %}` rejects parameters, and
`{% view %}` dispatches to a layout kind rather than handing rows to a
template.

Grouping is one operation: group by a typed schema field. A `List` field
multi-keys, scalars single-key, `Null` is absent. One materializer
(`build_view`) serves rows and objects alike: grouping, pagination,
subdivision and routeless embedding are uniform parameters. A grouped view
paginates inside each partition.

`from` scopes to the collections it names. A union is spelled as a list, may
name only collections, and they must share a kind.

Subdivision: a grouped view whose `from` is a grouped route is a finer
partition of the parent's groups. Group keys accumulate down the chain,
provenance is structural (breadcrumbs are a provenance walk), and naming is
config (`title`/`crumb` templates over group params). Pagination with
subdivision is deferred (q30).

URLs are derived values all the way down: producers take URLs and never
construct them.

## 5d. Templating: there is almost none, so don't build for it

> A template may not contain control flow.
> Needs a loop: it is a view. Needs a conditional: it is a schema fact, or a
> different layout kind.

A tripwire, not an aesthetic: every `{% if %}` is a missing schema field,
every `{% for %}` an unnamed query. The ethos is load-time errors, not 404s.
`tags.rs` is a targeted expander (`{% image %}`, `{% view %}`,
parameterless `{% include %}`), not a liquid implementation. Anything
unrecognised is emitted verbatim.

Custom widgets: a `[widgets]` registry (`name -> wrapper template` with a
`{body}` hole, validated at load), paired-tag expansion. Named arguments
evaluate as filter expressions over the row and fill `{name}` holes. Still
no control flow: a conditional widget is the tripwire that says you want a
template, and you don't.

## 5e. The presentation synthesis: parts fill slots, CSS does the geometry

Layout kinds emit part maps: named, typed parts in canonical order. The
fragment binder is a strict parser plus the hole algebra plus complete
load-time validation. `parts::canonical()` renders any part map with no
fragments at all, so themes are partial by construction.

A single row kind emits the part map, presence-driven. A member face
(`row--card`, `row--link`, `row--figure`, ...) is selected per view/embed. A
listing's content is the HTML concatenation of member faces. `THEME.md`
carries the assembly spec.

A theme is a directory of data, not code. A fragment is straight-line HTML
with holes. The hole algebra is four rules:

1. A hole is `data-slot="name"`: the element's content is replaced by the
   part. Scalar parts are escaped text, fragment parts trusted HTML.
2. An empty part deletes its element. This replaces every
   presence-conditional.
3. A stream maps a fragment over its items. The loop lives in the engine.
4. An attribute hole is `data-slot-attr="name"`: an absent part omits the
   attribute. A placeholder link is the spec's inert `<a>` without `href`.

Every name is load-time checked against the part schema of the kind.

CSS does the geometry: parts emit in canonical semantic order, slot names
are the styling contract (`[data-slot=...]`, `[data-kind=...]`,
`data-<fact>`), and themes place markup with grid keyed on slot names. The
modern CSS baseline (nesting, `:has()`, container queries, `@layer`,
subgrid, `aspect-ratio`) is a declared floor: each feature retires machinery
the contract would otherwise carry.

The archetype test: any layout is theme CSS plus a fragment choice, so "can
it do layout X" decomposes into a browser question and "does the part schema
carry what X's CSS needs". The gaps that audit found all resolved to "add a
part or fact", never control flow. Still open: per-block facts (q25). The
one honest limit is native masonry, a browser question.

Fields reach display: a declared part with no engine producer is filled from
the row's schema field of the same name. An image field is a reference to a
row, checked at load, with header-read pixel dimensions.

Fragment variants: a fragment file's stem before `--` is its kind. A view
declares `variant`; rendering tries `{kind}--{variant}`, falls back to base,
then canonical. `data-fragment` selects a variant for stream children and
must resolve at load.

### The precedence law, stated once

The same resolution order governs rules, markers, buckets, and slots:

> Nearest wins; first writer per key.
> front matter > tree overlay (`.slots/`) > layout kind > theme default.

### Tree-filled slots: `.slots/` is a table

A directory may carry `.slots/`: filename = slot name, content = fill,
resolution positional, nearest wins. `.md` renders, `.html` is a binder
fragment validated at load. The block-arity rule checks fills against the
slot element's content model.

### The base theme is in the binary

Embedded with `include_str!`, inherited by every theme. Three lines:

- The base is structure, never decoration. A rule belongs there if a theme
  would have to re-derive it, and does not if a theme would have to undo it.
- Ship a root, own the frame: the base's page geometry keys on
  `[data-frame]`, stamped by its own root, so a theme's own root inherits
  none of it.
- An arrangement may decline a part; `canonical()` may not.

### Tripwires

- A layout kind wants to emit a wrapper div: that div belongs in a theme
  fragment.
- A rule in the base makes a theme write an override: it was decoration.
- A theme fragment wants a conditional: there is a missing fact.
- The binder grows an expression syntax: stop.

## 5f. One expression language: CEL, subsetted

The expression language is a subset of CEL (cel.dev). Not "CEL-like": every
expression in `grackle.toml` must be grammatically valid CEL, and anything
the evaluator doesn't support is a load-time "valid CEL, not supported yet",
never a grackle-only dialect.

Why CEL: the filter language landed inside CEL's grammar by convergent
evolution, the grammar is specified by someone else, and the escape hatch is
real: a Rust CEL crate can swap in without breaking a config file.

### The surfaces

| config key | expression type |
|---|---|
| `where =` | `bool` over the row schema |
| `fields.NAME =` | a typed value over the row, type inferred |
| `[html.head.*]` entries | text over row + `site.*` |
| relation `where =` (section 6g) | `bool` over the two-row environment |
| relation `rank =` (section 6g) | `double`, bigger wins |

Route/`title`/`crumb`/`content` templates stay the `{token}` placeholder
language: string interpolation, not computation. A token may name a
namespace (`{axis:theme}`, `{group:year}`); a bare token is a load error
where two namespaces have it. A trailing `:<digits>` is the zero-pad.

### Typing: the schema is the CEL environment

`row_schema()`/`route_schema()` are the variable declarations, the function
registry is the overload set. Parse once at load, check against the
environment, error with known names and did-you-mean. Checked mode is not
optional.

### Functions: registered in Rust

```toml
[views.published.fields]
summary = 'truncate_chars(truncate_blocks(content, 4), 700)'
outline = 'toc ? outline(content, 3) : outline(content, 0)'
hero = 'cover ? cover : image ? image : images(content)[0]'
```

The registry declares name, argument types, return type. `Content` has three
kinds (`html`/`markdown`/`text`) with constructors, `kind`, `as_*`, and
`word_count`; `truncate_*`/`outline` are HTML-only. `links`/`images` yield
string lists, indexable (out of range is null). Values carry facts: each
truncate wrapper returns content bearing the `truncated` fact, stamped as
`data-truncated`. `fields.NAME` is an untagged Expr | Value: a TOML string
is a CEL expression, and a bare literal is a load error naming the field.
The standard library is what we register, nothing more.

### The divergence ledger

- `*` (match-all) sits outside CEL grammar: a whole-string sentinel,
  recognised before the parser runs.
- Bare-field truthiness is not CEL semantics: a semantic superset whose
  failure direction is right (a swapped-in engine errors loudly at load).

### Take / refuse

Take: the grammar, operator semantics, the environment/checker shape.
Refuse: macros (a comprehension over rows is a view), the protobuf type
system, dynamic binding, evaluating any expression not written by the site's
author.

### Tripwires

- A function wants to return different parts on a condition: that is a
  layout-kind decision.
- A function wants to read other rows: that is view composition. The one
  sanctioned exception is relation expressions (two rows plus finished
  lists).
- The subset grows until the hand-rolled parser strains: swap in a CEL
  crate, don't keep growing.

## 5g. Shells: the outermost serialization

Shell is its own axis, distinct from layout (which parts a row emits) and
theme (which fragments arrange them): the shell is what the arranged parts
are serialized into. One axis, split by arity: a **map** shell
(`raw`/`html`/`light_html`) consumes one output and emits one file per
output; a **fold** shell (`atom`/`sitemap`/`search`, script shells) consumes
a collection of outputs and emits one artifact. Arity is a checked contract
in both directions.

### The root HTML shell: themes inherit the skeleton

The engine owns `root_shell`: doctype, `<html lang data-kind="root">`,
`<head>` from computed facts, `<body>` around theme chrome. The theme file
is `root.html`. Three shapes load: a bare fragment (the body chrome, what
every theme writes), a document (`<head>` and/or `<body>` at top level,
engine still writes `<html>` and computes the head), or head-only
(inheriting the base's chrome). A top-level `<html>` or doctype is refused
with the reason, and authored text beside the two halves is named and
refused.

The head fence: a theme root's `<head>` may hold `<style>` and nothing else,
because the head is computed. A fenced `<style>` compiles as SCSS into the
theme layer of the theme's own sheet, after `theme.scss`, so a page keeps
exactly one stylesheet link. The per-theme sheets are the megacss: one CSS
artifact per page, chunked per theme as pure optimization.

### The search shell: the searchable set is a query

A view declares it: a fold shell, `where` over the route schema. The rows
that pass are the searchable set, serialized as the postcard index. The
js/wasm consumers are emitted only when a search view exists.

### Script shells: the experimental bench

`[shells.name] command = "..."` registers a serialization the engine doesn't
speak; a view opts in with `shell = "name"` and must name a `from`. The
engine pipes member rows to stdin as JSON (`"schema": "grackle-shell/0"`,
TEMP by declaration) and writes stdout at the view's route. Non-zero exit
fails the build carrying stderr. This is the promotion path for shells:
prototype as a script, and a shell that earns keeping becomes a built-in.
First occupant: `/llms.txt` via `shells/llms.py`, the md shell's forcing
consumer. Gotcha with a scar: a script shell's source is a content file,
routed and published unless excluded.

### The md shell

Specced, not built (`TODO-1.0.md`): a markdown serialization of part maps;
forcing consumer is `/llms.txt`.

### Row shells

A row declares `shell:`: **`raw`** (body is output: no skeleton, no theme),
**`light_html`** (engine skeleton, canonical parts, no theme chrome) or
**`html`** (the theme). Closed vocabulary, checked at load. `raw` lets an
imported artifact carry front matter and emit itself verbatim: pair with
`hidden: true` to keep it linkable but out of the sitemap. Which shell a row
wears is declared in the base config's rules, never defaulted in Rust, and
front matter beats the rule.

The tiers are exit points on one pipeline: `object` (bytes off disk, never
rendered), `raw`, `light_html` (minimal head), `html` (full head, theme). An
object is the `raw` exit taken by a row that never rendered. `raw` rows
enter the full pipeline (tag expansion, object resolution, thumbnailing)
and emit verbatim at the last step. `light_html` bypasses the theme
registry: there is no `themes/light/` directory.

The guarantee ladder: each tier is what the engine promises about bytes.
`shell: raw` is the shell layer's escape hatch, with the tripwire: if a
meaningful share of front-mattered rows need `raw` for authored documents,
the vocabulary is wrong.

## 5h. Landings: a view owns the URL, a row may own the words

The rule: the engine never guesses the arrangement. Three tiers:

- Bare: query + route + listing.
- Declared text: the view declares `intro`, a `LocalizedStr` rendered
  through the locale-aware link resolver, filling an `intro` slot.
- Referenced content: the view declares `content = "path.md"` (mutually
  exclusive with `intro`). The row becomes the body and must place
  `{% view <owner> %}` itself: a load error otherwise. The self-embed is
  route-aware (page 2 renders page 2's rows). `content` may be a template
  (`content = "{group:key}/index.md"`), resolving per route, so a grouped
  view gives each route its own words. A templated `content` stays a
  promise (missing file is a load error); a templated `default_content`
  stays the offer.

Claiming: a referenced content row has no standalone route and is out of
every query structurally, by ownership. A claimed row is exactly `!output`
(section 5i), queryable and printed by `explain` with its reason. The row
keeps everything rows have: front matter, theme, directory, localization.
Claiming is declared, never discovered. Load checks: the path names a row,
one owner per row, intro XOR content, materialized views only, must-place.
Claimed rows leave the backlink scan: membership is not citation. A literal
claim settles at load; a templated claim settles after materialization,
before the collision check.

The chain: `ancestors()` answers "what's above this URL": a rendered page
row at the parent URL (mode-B landings match here, row title winning), else
a materialized landing route (crumb-else-title at the locale).
Locale-prefix homes are skipped. Listing trails climb the same chain, and
theme rides the same logic (a tree-backed listing whose members wear one
theme name wears it too; subtheme tokens never lift).

`collection.crumb`/`index` are gone (q46): the climb is the sole source of a
landing crumb, `trail_root` is Home.

Honest edges are tracked in `TODO-1.0.md`: explicit `parent =`, orphaned
translation warnings, mode-B prose excluded from search, the silent
forgotten-hole (q50), and home/manual not yet lifted to landings.

## 5i. The join: two databases, three fields

Inputs and outputs are two tables, joined on explicit fields, each filled
once at the earliest point its answer is complete:

| side | field | holds | cardinality |
|---|---|---|---|
| input | `output` | the row's canonical output: `None` when it lands nowhere | 0..1 |
| input | `alternates` | its non-canonical outputs (q53) | 0..N |
| input | `viewed_by` | every output that carries the row as a member | 0..N |
| output | `inputs` | every input row that fed the output | 0..N |

`output`/`alternates` fill at route minting (before views build, so a
`where` can read them), `viewed_by`/`inputs` at the end of the load,
`inputs` again after the write pass (what the finished bytes cite), and
`output` once more in `materialize_referenced` (an on-demand row's `output`
is truthy iff something referenced it).

`output` and `alternates` are filter columns. `viewed_by` and `inputs` are
not: at the moment a `where` runs they would be empty for every row.
**Selection may not read arrangement.** `grackle explain` prints all four.

A claimed row is visibly `!output`. `viewed_by` is arrangement, a query's
list; `linked_from` is citation, a human's link. `inputs` is the full
row-level closure: the rendered row, a landing's claimed content row, view
members, rows behind a pool fold's routes, and everything the finished
output cites. Non-row dependencies stay the typed keys of section 2.

## 5j. The graph: one graph, two edge kinds

The join read as a graph, constructed at planning, adding no fact. Nodes are
every row (`Input`) and every route (`Output`). Edges:

| edge | from the column | means |
|---|---|---|
| `Demand::Content` | `Route.inputs` | the dependent's bytes read the dependency |
| `Demand::Facts` | `Route.route_members` | the dependent reads only planning facts |

One graph, labelled edges, and the label is the law: *facts at planning;
content at materialization*. Content edges run input to output, so the
content subgraph is bipartite and cannot cycle. The facts half can loop
legally (a pool fold selecting its own route). A content cycle is refused at
load, and the armed detector is a transform that derives an output from
another output's bytes: nothing is one yet, measured rather than assumed.
The hashing law (section 5k) is what keeps a rendition's citing edge a
facts edge.

Four features are views of it: invalidation (`Graph::fanout`, no consumer
yet: the guard is the rebuild-and-diff test), `materialize_referenced`
(built as a pull), serve (entry point `Graph::pull` exists, serve does not
call it: `TODO-1.0.md`), and relation/fold ordering (unchanged, no
topological sort needed).

Rung 0 rides the minting seam: forced values are typed once at load and
applied wherever an output is minted (`force_route_fields`,
`materialize_referenced`, `build::join_renditions`).

## 5k. Two address slots: the embed policy and strong URLs

An output has two address slots, and the citation's form decides which one
it takes:

| slot | is | who takes it |
|---|---|---|
| `url` | the canonical address a rule minted | authored links, `rel=canonical`, the link checker |
| `strong_url` | the hash address, `/static/{hash}.{ext}` | embeds (`![](x)`, `<img>`, `<iframe>`) and generated affordances |

A rule decides which: `route = "..."` mints a canonical address, `embed =
true` hands the row to the policy. Declaring both is a config error. The
base declines to route images (favicon aside). `[embeds]` is the policy's
config surface: `enabled` and `match`, not projectable (an address is a load
fact).

### The hashing law

> A content-hashed URL hashes the **inputs plus the transform parameters,
> never the output bytes.**

`grackle_source::strong::address(bytes, variant, ext)` is the one place it
is spent, shared with the thumbnail cache. It keeps *facts at planning* true
of an output whose address is a hash. One measured exception: a rendition's
extension is decided by the transform's size contest, so `at(digest, ext)`
takes them separately and `at(digest, "")` is the address a planner can
name.

Untransformed twins fall out: `strong::IDENTITY` makes an untransformed
embed's address a pure function of the input bytes, so identical bytes land
at one address, one store entry, one output with two inputs: dedupe with no
dedupe pass. `{hash}` is also a route token: two identical files routed by
`{hash}` are a route collision (a canonical address belongs to one row),
while the same two under the policy are dedupe.

Citation resolution reads both indexes: `db.by_url` (canonical) and
`db.by_strong` (multi: sharing is what identical bytes do), through
`build::resolve_citation`, used by `materialize_referenced` and
`join_citations` alike.

The worked example's third leg (a download link beside thumbnail and
expansion) is a byte change on every post that shows a picture: Matt's call,
tracked in `TODO-1.0.md` (IO leftovers).
## 6a. Object references: paths and names

Bare names are deferred and the `bucket` key is deleted. What ships is the
path branch, which is every reference the corpus has ever written. The
design is not withdrawn and none of it was found wrong: it waits for the
shape that makes bare names natural. **Reintroduction trigger: page
bundles** (section 5b): `_posts/2022/coffee-part-1/` holding `index.md`,
`.style.scss` and `leak.jpeg` together, at which point a sibling reference
is what an author would write anyway and the branch gets built whole,
bucket included. Until then a reference is a path and a bare name is an
error.

The rule: a reference is a path if it contains `/` or `://`, otherwise a
name. Paths resolve from the site root. Names bubble from the referencing
row's directory to the root: siblings, then this level's bucket (a
directory matching the configured asset name, e.g. `assets/`), then ascend.
Exhausting the root is an error. Buckets are positional, not configured:
`_posts/assets/` is posts-only solely because only posts bubble through
`_posts/`, and a nearer bucket beats a farther one. Ambiguity is per-step:
two hits within one level error listing candidates; across levels nearer
wins by construction.

### `{% image %}` vs `<img>`/`<iframe>`

- `{% image %}` stays: it carries the `left`/`right`/`inline` mode and the
  rendition ask (`width=N`). Its `<a>` is an affordance, not an authored
  link, which is why it may take a strong address.
- A post-render pass offers `img`/`iframe`/`video`/`audio`/`source` `src`
  attributes to the resolver as embeds, in raw HTML and markdown alike, and
  rewrites exactly one case: a target no rule routed. (The bare-name half
  is deferred with the rest.)

### Row links and view links

Authored links reference what the database owns:

1. A link to a row references its source file (`carbonara.md`,
   `/recipes/carbonara.md`) and the engine renders the URL. Unknown source
   is a build error.
2. A link to a view uses `view:` syntax (`view:gallery`,
   `view:recipes_by_course/dinner`), rendered through the owning view's
   route template, locale-aware, verified against the route set.
3. `[links] policy` grades enforcement: `strict` (the default) errors on
   raw internal URLs, answering with the correct form; `loose` resolves the
   new forms and leaves both alone, for importing unconverted corpus.

Resolution is an AST pass over Link and Image nodes against a `LinkSpace`
built once per build, each destination tagged with which citation form is
asking. The byte-oracle rule: the engine rewrites only where the browser
would get it wrong. Raw HTML bodies go through a narrow `lol_html` pass for
the same job. `.slots/` fills render through the resolver per consuming
page, so one `nav.md` serves every locale. Pending: the closest-match
suggester is stem-exact, not fuzzy.

## 6b. `_cache/`: one content-addressed store for every derived artifact

Everything expensive is a pure function of bytes, cached by the hash of
those bytes: entries are self-invalidating and never stale. The hash is
over inputs plus parameters, never output bytes (section 5k). `_cache/`
(thumbs, embeddings, models) is a hardcoded engine constant, gitignored,
always safe to delete. `/static/` is the published location for
hash-addressed artifacts, one directory the engine owns, with two mints
publishing under it: the thumbnail cache and the embed policy. Cache keys
on content, not path: a renamed post keeps its embedding.

### Renditions: demand-driven outputs

A rendition (a resize, a re-encode) is another output of the same input,
transform-bearing, and the parameters come from **demand**: the citing edge
carries the ask (`{% image cover.png width=256 %}`), the pre-pass collects
every ask a build's citations make, and an image's rendition set is the
union of its consumers' asks. An image nothing cites gets no rendition. No
rendition surface exists anywhere else: `width=N` is the only ask, and a
misspelt one is a load-time refusal. The parameters live on the output
(`Route.rendition`): `inputs` + `rendition` is the reproduction recipe.
Input to rendition is a content edge; rendition to citing output is a facts
edge, because the hashing law makes the address knowable at planning.
`join_renditions` gives a citing output content edges to the rows behind
the rendition, so `fanout` reaches it.

`/static/{hash}.{ext}` buys: self-describing extensions, immutability by
construction (`Cache-Control: immutable` is correct), and new encoders as
one more contestant in the smallest-variant contest.

### Embeddings

Vectors cached content-addressed (1.5 KB each), model beside them,
brute-force ranking (327 vectors needs no index). A post never matches
itself, pinned by test. This retired Jekyll's LSI, deliberately better than
equivalent. Caveat: the embedded body is raw markdown, so a link-spelling
change can reshuffle Related with no rendered change: do not read "Related
changed" as semantic drift (`TODO-1.0.md` tracks the fix).

### TF-IDF search: the searcher is the same code, compiled to wasm

One crate (`search-core`) used by both ends: `build` ships `/search.bin`
(postcard, private format), and the identical code compiles to
`search-wasm`. Symmetry by construction: the browser stems queries with the
same compiled function that stemmed the corpus. The page ships an icon;
clicking injects the loader, which fetches blob and index and answers per
keystroke, last token as live prefix. The wasm blob and loader are engine
assets (they must version with the index format); a theme owns only the
trigger and overlay CSS. Embeddings answer "what is this like", TF-IDF
answers "where does this word appear". The site ships zero JS by default.

## 6c. Per-post `<style>` (SCSS)

Unbuilt: the `post` cascade layer is declared and nothing emits into it.
Where older prose said the block is hoisted "not a `<link>`", the
one-artifact rule now governs. The design: any `<style>` block in a row's
body is extracted by the rewrite pass, compiled as SCSS through grass
(posts already write nested rules), cached by hash, and hoisted. Auto-
scoped by default under the post's unique selector, opt out with
`style_scope: false`. Syntax errors are build errors named to the post. The
scoping default is q14, undecided, and belongs to whoever builds this.

## 6d. Blocks and rewrites: two ways into the rendered markdown

`markdown::render_doc` parses once and yields the whole render and the
top-level block sequence. A summary is a computed field
(`truncate_chars(truncate_blocks(content, 4), 700)`), flowing with rows
through `from` composition, nearest wins. The value's `truncated` fact
rides into `data-truncated`. No summary field means rows ship whole.

Blocks: markdown renders to a sequence of top-level blocks
(`Block { tag, html }`), text chunking on blank lines, raw HTML drilling
through wrapper divs. A layout kind takes what it needs: `document` all,
`summary` a prefix (provably a literal prefix of the document), `lede` the
first paragraph. Blocks stay internal to layout kinds.

### Rewrites: one selector-driven stage *(authored rules unbuilt)*

The rewrite stage exists narrowly (`rewrite.rs`, lol_html): `a[href]` and
embed-src resolution for rows whose source is HTML, the one job the AST
pass cannot do. The general form is an authored rule table:

```toml
# code/.rewrite.toml
[[rule]]
match = "table"
wrap  = "<div class='table-scroll'>"

[[rule]]
match    = "a[href^='http']"
template = ".hooks/external-link.html"
```

It waits for its second consumer (`TODO-1.0.md`). Blocks give position,
selectors give type and attributes: neither can do the other's job, and
blocks remove the need for positional selectors in the rewriter (lol_html
supports only a CSS subset: verify before relying on `:first-of-type` or
`:has()`). Pipeline order: tag expansion, comrak to blocks, rewrite each
block, layout picks blocks, theme shell.

One asymmetry the narrow stage carries: a raw-HTML body has `{% view %}`
expanded into it, so the rewriter cannot tell engine-derived URLs from
authored ones and leaves a URL already naming a materialized route alone.

Risks for the authored table: truncation semantics must reproduce exactly;
a selector table that injects templates is a small language and needs
load-time validation like filters; per-element template calls need
profiling before rollout (`TODO-1.0.md`).

### Footnotes are a second stream *(specced, unbuilt)*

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
Sidenotes need a theme grid change: the first genuine case of a layout
owning a slot the document stream does not.

The third addressing mode: blocks address by position, rewrites by
selector, notes by **identity**. Association by identity exists only at the
AST, which is the concrete argument for AST-level access.

## 6e. Hierarchy: the page's tree and the tree's tree

Both axes built (`outline.rs`). Headings nest by level, pages nest by path,
both derived from position. Breadcrumbs are the upward walk; the ToCs are
the downward one. Both are one recursive part kind:

```
"outline_entry" => [("label", Text), ("url", Url),
                    ("current", Text), ("children", Stream("outline_entry"))]
```

`outline` (document headings) and `section` (enclosing section's page tree)
share it: the first self-referential schema, terminating on finite data.
Derived, not authored, so parts, not slot fills. Not relations: relations
are flat row-to-row groups, outlines are recursive containment.

Heading axis: `Content::headings` scans shipped block HTML for
`<h# id="...">` (comrak's `auto_ids`), so link and target cannot desync.
Opt-in is `toc: true`, cascaded by markers/rules; depth is
`fields.toc = 'outline(content, 3)'`, min 2.

Path axis: a `.section` marker makes its directory a section root; every
rendered row beneath carries the root's subtree with the current row
marked (`aria-current` via the attribute hole). Rendered rows only;
index-less directories are unlinked labels (q27); `order:` front matter,
else lexical; derivation once per section per build.

## 6f. i18n: a declared file axis

The engine never requires the spelling `"locale"`: `[i18n] axis` names any
declared file axis. The selector splits every row's path into (logical
path, i18n member) at load: rules, globs, route tokens, schema governance
and theme rules all see the logical path, so `dal.fr.md` rides the same
rule and lands at `/fr/recipes/dal/`. Axis undeclared, the selector never
fires.

- A translation is a row, not a copy of the site. Rows sharing a logical
  path pair through `by_logical`, the only index that sees translations:
  other indexes admit the canonical member only, making every listing
  single-locale in one place each.
- The language switcher is the axis slot (chrome), for listing views too:
  the engine computes a view's members from its own routes in other
  locales. A hand-written pivot is `.?locale=fr`. The head's `hreflang` is
  a config expand over `axis.<i18n>`.
- Enum records (`[records.<field>.<id>]`): the value domain of any grouped
  field, with `slug` (route-facing, locale-independent), `name` (string or
  per-locale map) and `intro`. `{key}` in grouped titles renders through
  the record's name at the route's locale.
- Filters see the axis field as an ordinary row/route field.
- Locale is a file axis in the q53 vocabulary: each member owns a content
  file, and a member with no file does not materialize. `?locale=fr`
  selects a member the way `?theme=ledger` does, and locale composes with
  other axes as a positionable `{axis:locale}` token, defaulting to the
  outer prefix.

Display names resolve through one hierarchy: inline (`LocalizedStr`: bare
string or per-locale map) beats the global map (`[i18n.strings]`:
engine-vocabulary overrides and `@ref` shared strings, `@@` escapes) beats
engine built-ins (closed vocabulary: `home`, `drafts`, `related`, `later`,
`earlier`, `linked_from`, `translations`, `page`). Load rules keep typos
loud: a per-locale map may only name declared locales and must include the
default, a `@reference` must resolve, and a non-engine global key nobody
references is an error.

Locale-parallel views are default-on: every materializing row-query view
partitions per declared locale, a locale with no rows materializes nothing,
opt-out `locales = "default"`. All-outputs folds never multiply, object
views carry no locale. Embedded views: landing self-embeds follow the
route's locale; routeless `{% view %}` embeds still render the default
locale (`TODO-1.0.md`). Trails are complete and existence-checked ("Home"
links the locale's own homepage when a translated index exists). `.slots/`
fills localize by suffix (`nav.fr.md`). The markers walk uses physical
paths: a known caveat for prefix selectors.

## 6g. Relations: every neighbour list is a declared query

Each list is a small query: "Related" is published posts ranked by
similarity, "Later/Earlier" the date-order neighbours, "Linked from" rows
whose links land here. A relation is the set pipeline with a row-relative
sort:

```toml
[collections.relations.related]
from     = "published"    # candidate pool: a set, or a derived relation
where    = "!(candidate in earlier) && !(candidate in later)"
rank     = "embedding_similarity(self, candidate)"   # double, bigger wins
limit    = 4
# also: scope (glob, scopes self), min_rank, label ("@ref")
```

Pipeline per row: `from`, `where`, `rank` (+ `min_rank`), `limit`. Drops
happen before the window, so an exclusion never shortens the list.

The grammar is section 5f's CEL, so `not in` is spelled `!(... in ...)`.
The environment binds exactly two rows, `self` and `candidate` (field
access always qualified), plus every relation name as a value: `x in name`
means membership in that relation's finished, limited list. Functions are
registered in Rust (`embedding_similarity`, `year_gap`, `levenshtein`),
bigger always wins, distance functions wear a minus sign.

Graph and path families are derived names the engine always provides
(`links_to`, `linked_from`, `parent`, `children`, `ancestors`, `siblings`,
`descendants`), usable in `where` or as the pool: only declared relations
emit a group.

Defaults ship the fixes (found by eyeballing real pages): `earlier`/`later`
(date neighbours, limit 1), `related` (excluding earlier/later/links_to),
`linked_from` (excluding ancestors). An explicit `from` is taken verbatim:
only the defaults' fallback carries the filter.

Evaluation: dependency order, reference cycles a load error. Self is never
a candidate. `min_rank` thresholds the rank value. Ties break by
`(rank, date desc, source path)`. Render order is canonical, not
evaluation order: the four defaults, then site-defined names by name.
Names stamp `data-relation`.

`scope` is a glob that scopes which rows carry the relation *and* names the
schema to type-check against, both jobs, which is why it is not `match`.

Arrangement vs citation: a `{% view %}` splice carries marker comments the
backlink scan skips (a listing's link is arrangement, not citation), while
the on-demand publisher and the `inputs` closure keep seeing arrangement
links. `viewed_by` (section 5i) answers "which listings carry this row"
without asking the link graph.

Locale: a pool is default-locale by construction, so a translated page's
candidates pivot through `by_logical` to the row's locale, dropping members
with no variant. Cross-kind pools may compare only fields every candidate
carries.

## 7. Clients of the database

`build` and `serve` share one render path: `build::render_site` produces
`URL -> bytes` in memory.

- `grackle build`: AOT materialization.
- `grackle serve`: resident render map via raw hyper, `keepcalm` RCU
  snapshot, watcher rebuild, poll reload. v1 re-renders everything: the
  fanout/pull consumer is the pending item in `TODO-1.0.md`.
- `grackle query` / `grackle explain <url>`: CLI over the live DB, doubles
  as migration validator.
- `grackle urls --against <dir>`: URL-set parity. A missing URL exits
  non-zero, an extra is reported only, derived assets exempt.
- `grackle diff`: retired. `urls` gates the URL set, whole-page byte parity
  replaced it as the oracle.

## 7a. The example sites

`examples/field-notes/` is the kitchen-sink falsifier: it never gets
special-cased engine code, and it has no byte oracle on purpose (verified
by invariants). `examples/minimal/` is the yardstick: smallest config,
measured in non-blank lines (currently 0 under the base config), and a rise
wants a reason. `examples/raw` is the base config printed.
`examples/theme-preview` renders one corpus across the theme axis.

## 7b. The backtest: 36 real sites against the model

35/36 backtest cleanly: collections + routes + views + part maps cover them
without strain, and the paywall/comments/ratings cluster is a confirmed
non-goal. The gap clusters that remain open: the link graph
(backlinks/transclusion, q38), set-scoped computed fields (q39), structured
record fields (q40), client-side faceted filtering (q42), media beyond
image (q43), per-row scoped assets (section 5b).

## 7c. The inspector: the database explaining itself

`grackle serve` reserves `/__debug` from the binary: serve-only, closed
namespace. Four lenses: tree (source and URL side by side: the difference
is the route template), rows (a table per table), views (every query and
its fan-out), diagnose (anomaly first, and a finding must be able to be
wrong). The provenance strip (source, route, the views that picked it up)
is what a generic database viewer cannot show.

## 7d. Fixture tests: a directory in, a directory out

A test testing a site belongs in a fixture; a test testing a function does
not. `crates/core/tests/fixtures/<name>/` is `site/` plus `out/` or
`expected-error`. One test walks all, collects every problem, panics once.
`UPDATE_EXPECT=1` re-blesses, and the diff must be read before committing.

## 8. Known-inexact from day one

| Area | State |
|---|---|
| Code highlighting spans | wrappers + inline classes done; Rouge's pygments spans for real languages still missing |
| kramdown edge syntax | comrak `smart` + extensions; residuals triaged per post |
| Related posts | superseded by embeddings, deliberately better |
| Feed body HTML | regex port, byte-verified; markdown gap remains (section 8a), feed-only |

Heading anchors are kept deliberately: a heading affordance the Jekyll site
never had.

## 8a. The markdown gap

The kramdown-to-comrak gap is a ~90% usable ceiling over 230 posts, parser-
side. Three measurement rules earned here: a reference build is an input
with a version, rebuild before quoting numbers from it; agreement is not
evidence unless it can disagree; read deltas, not tallies. Still open: the
97-post blind spot (q21), and `_site-prod` can no longer be regenerated
(q22): the loss of a refreshable reference is the live methodological risk.
Two SCSS quirks: `grass` rejects nested `@import` (expand textually first);
`grass` and `sassc` agree in practice.

## 9. Crate layout

A cargo workspace under `crates/`: `db` (filter language, Key, Table,
index: nothing site-specific), `model` (Row/Route, schemas, `SiteDb`,
graph), `source` (config + loader), `core` (build/serve/render/assemble),
`cli`, `search-core`, `search-wasm`. Dependency direction: `model -> db`,
`source -> model, db`, `core -> all`. Nothing points back. `grackle-db`
cannot name a domain `Row`, so a filter feature cannot quietly become a
blog feature.

The ordering rule: `path` ascending unless the view names a column, `path`
the last tiebreak either way. Adjacency is the exception: `neighbors_in`
reads position in a sequence.

## 9a. Dependencies: the inventory is `Cargo.toml`, this doc keeps decisions

- No template engine (section 5d). No expression engine: hand-rolled
  against the CEL contract (section 5f).
- comrak over pulldown-cmark: the mutable AST carries the code-block shapes
  and the block split.
- No vector index, no libtorch: brute force over ONNX embeddings.
- Raw hyper, no axum, `keepcalm` RCU for the snapshot. Live reload is a
  poll.
- `ignore` earns its place (the marker scan). `lol_html` taken narrowly.
- `salsa` declined: hand-rolled typed keys suffice at this scale (q1).

No AST-to-HTML renderer of our own: mutate the AST per node type. Tripwire:
if the escape-hatch list exceeds ~1/3 of node types, we have written the
renderer accidentally and should write it deliberately.

## 9b. Seams audit

Verdict: the boundaries that carry weight hold. The predictor: everything
declared is load-checked, so a responsibility placed in config stays there.
The one recurring disease is section 5c's (the config declared what the
renderer ignored), and its last instance (three definitions of "not
content", q34) closed onto one shared `store::NotContent`. Live surveys and
audits belong in `TODO-1.0.md`, not here.
## 11. Open questions (to iterate on)

Only open *design* questions live here: not a task list; `TODO-1.0.md` is
the release checklist. A settled question moves its design into the section
that carries it and leaves one line in the ledger below, so `qNN` references
always resolve. Numbers are never reused. Where a question has 1.0 exposure
it also has one line in `TODO-1.0.md`.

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
14. `<style>` auto-scoping default (section 6c). Scoping fixes a latent
    leak on index pages but changes behavior on 3 existing posts.
    Default-on with opt-out, or default-off with opt-in?
21. Tighten `diff`'s liquid skip (section 8a). 97 of 327 posts excluded,
    many falsely; 30% of corpus unmeasured.
22. `_site-prod` refresh (section 8a). Jekyll fails on `{% view %}`; the
    reference can no longer be regenerated. Script refresh, or a flag that
    stashes automatically?
25. Per-block facts (section 5e). A block-level directive surviving as a
    `data-` attribute so a theme can span it (full-bleed). Needs a decided
    authoring syntax: IALs are kramdown, not CommonMark.
26. Dimension facts: the remainder. Object rows carry width/height at load.
    Remains: post bodies: `{% image %}` gains dimensions at the section 6d
    rewrite stage.
28. Mindstorms restructure vs URL parity. The gallery restructure retires
    17 URLs carrying no `noindex`. Needs redirects or a parity exemption;
    fix accidental indexability before restructuring. The redirect
    mechanism has a second consumer now (q54's `redirect` mode), so
    building it once serves both.
30. Pagination with subdivision (section 5c). A grouped view can
    subdivide; a paginated one cannot yet. Row-set semantics cohere but the
    namespace shares. Collision (hard error today) vs pattern-space overlap
    (warn or declare).
33. View-name policy in `build.rs`. Settled: (a) listing `noindex` is a
    view declaration; (c) dead layout names renamed; (f) row `layout:`
    dissolved. Remains: (b) the `"blog_index"` fallback dies when a view
    declares layout; (d) `template` no longer templates: it claims a legacy
    file; (e) the sitemap filter's second evaluation.
37. The `board` kind (specced, deliberately pending). A board is a query
    over queries; would retire the last hand-written arrangement on either
    homepage. Pending: member declaration; labels; routable or embed-only;
    boards-in-boards; board items vs opaque.
38. Transclusion (section 7b). Render row X inline by reference. Backlinks
    half built; waits on a real consumer, under section 5d's
    no-control-flow rule.
39. Set-scoped computed fields (section 7b). Fields derive from one row;
    the survey wants aggregates: `count()`, `sum(minutes)`, date spans. A
    natural section 5f extension but it changes the inheritance story.
40. Structured record fields (section 7b). List-of-records for ingredient
    lists, chapters, cast lists, plus schema.org/JSON-LD emission. First
    slice built: `type = "records"` with nested scalar `fields`;
    field-notes dogfoods `ingredients`. JSON-LD Recipe emission still open.
42. Client-side faceted filtering (section 7b). Combinable facets can't
    enumerate as static views. Generalize the search.bin architecture: a
    client-side view declared in config, materializing a typed facet index
    instead of routes.
43. Media beyond image (section 7b). Audio/video schema field types
    (duration/player facts), podcast RSS enclosures, multi-format srcset
    renditions, externally-hosted originals.
47. Listing views render no language switcher: superseded in the built
    switcher (axis slot covers listing views), kept for the residual
    question of whether an axis belongs to the route at all.
48. `type:` as row data, not presentation. A row declares what it is
    (`type: recipe`), config maps it to presentation. Test: something other
    than the renderer consumes it. Held deliberately; neither site needs
    one.
49. Where a row's metadata comes from when the file can't carry front
    matter. The declare half is built (sidecars, section 4b). Still open:
    the derive half (14 of 57 raw HTML carry a `<title>` the database
    ignores) and alt text for 838 images (a declared `alt` validates and
    lands; the consumer would be the embed policy). What this must not do:
    infer page-vs-component from absence. Reading what exists is
    derivation; concluding from absence is guessing.
50. Transplanting an imported page. Import raw HTML, lift the meat out and
    render through the theme. Two operations that must not fuse:
    extraction (body children or a selector-scoped region) and chrome (row
    `shell:`). Blocking question: a theme wanting less furniture can only
    omit a part-hole, and a deliberate omission is byte-identical to a
    forgotten one. **How does a theme say "I deliberately don't place this
    part"?** Must settle first. (`explain --parts` is the partial answer
    that needs no settlement: `TODO-1.0.md`.)
53. Axes: alternative forms of a row *(built)*. The design summary the
    build follows:

    | | relation (q52) | axis |
    |---|---|---|
    | points at | other rows | other forms of this row |
    | renders as | labelled group in body | `rel="alternate"` in head, plus inline affordance |
    | needs a reach? | yes: which set it ranges over | no: the row determines its members |

    An axis declares `values` (first is canonical) and `field`. A route
    template spends it (`{theme}`, `{axis:locale}`): the rule that spends
    an axis is the rule that opts its rows in. A template list
    (`route = ["/{theme}/", "/"]`) lets the canonical member drop its
    segment: the engine picks the shortest template that still spends
    every non-canonical axis. Axes compose as the cartesian product, the
    one-route constraint keys on the member-tuple, and an all-outputs fold
    sees a route only when every member of its tuple is canonical.

    A reuse axis (theme) renders one row N ways from shared content. A
    file axis (locale) gives each member its own file, and a member with
    no file does not materialize. One materializer: partition, slice,
    emit, dimensions outermost first: axis, locale, group, page. `limit`
    truncates only an unpaginated, ungrouped view.

    A member stamps `data-axis-<name>` (for selecting) and a pre-quoted
    `--axis-<name>` custom property (for reading via `content: var()`,
    since `attr()` cannot cross elements): an axis declared purely for CSS
    is legitimate with no engine wiring. Members emit `rel="alternate"`
    (`hreflang` for locale, `type` for a different format, neither for a
    restyle). Member links: `path.md?axis=value` and
    `view:name?axis=value`, undeclared values a load error, only declared
    axis names read this way. A landing view on an axis claims one row:
    the claim keys on the view.

54. Engine asset URLs: stable / hashed / buster / redirect / embed
    *(the global row's `stable` and `hashed` are built, plus the
    search.wasm firebreak; the rest is the design)*.

    The tension: a content address changes the day the bytes do, a link is
    a promise it will not, and the volatile token has to live somewhere:

    | | not immutable | immutable |
    |---|---|---|
    | no HTML churn | `stable`: `/css/main.css`, revalidate | `redirect`: stable link -> `/static/{hash}.css` |
    | churns every page | | `hashed`: hash in `<head>`. `buster`: `?v={hash}` |

    Every mode quarantines mutability somewhere: `stable` in the resource,
    `hashed` in the HTML, `redirect` in a dedicated tiny pointer (the most
    hoistable arrangement, needing an edge tier to pay), `buster` in a
    query key while the file still mutates underneath: the incoherent
    corner, alias-addressed, unable to hold two versions at once. Churn
    hits three grackle grains: the byte-diff oracle, the publish rsync,
    and incremental serve (q1).

    Churn is a property of reference topology. Every asset sorts onto one
    of four rows: **global** (URL in every page's chrome: the stylesheet,
    `search.js`: the row the knob governs), **local** (cited by specific
    pages: images, already owned by `route`/`embed` at the routing layer),
    **sub-asset** (referenced from another asset: fonts in CSS,
    `search.wasm`/`search.bin` in `search.js`: hashing churns one file, so
    it is nearly free), **pinned** (`atom.xml`, `sitemap.xml`,
    `favicon.ico`: the URL is a contract, `stable` is the only legal
    mode). Assets nest, and a hash propagates up to the first stable
    ancestor: the no-churn modes are firebreaks for their whole subtree.

    Immutability pays by volatility, orthogonal to position: `search.wasm`
    never changes (hash it), `search.bin` changes every build (keep it
    stable). Position sets the cost, volatility the benefit.

    Config: `[assets] addressing` at the site root (a deploy-topology
    decision a theme cannot make), `redirect_via` for the redirect
    emitter, `embed_below` a size threshold, `[assets.override]` the
    per-asset escape hatch. Everything below the global row is derived.
    Mechanism: one resolver, `asset(path)`, the section 6a rewrite
    promoted to a function: the `@font-face url()` rewrite in compiled CSS
    is the same function applied to a sub-asset. `embed` is a prior
    question: it deletes the edge rather than labelling it, changes the
    referrer's markup, so it resolves one level up from the resolver.
    Never embed a volatile asset.

    Default: `stable`: it matches the byte-diff / rsync / incremental
    grain, and for a single-origin site the forgone caching is ~one 304
    per visitor per cache-lifetime. Open: whether `redirect` waits on q28
    or ships its own emitter first, what a non-Apache host does, and
    whether `embed_below` gates on byte count alone or also referrer
    count. All modes past `stable` gate on the CSS/JS `url()` rewrite.

### Settled ledger

One line per retired question. The named section carries the design.

| q | settled as | carried in |
|---|---|---|
| 3 | fresh `grackle.toml`, no `_config.yml` migration | section 4 |
| 5 | three explicit not-content layers | section 4c |
| 51 | one row type, one route-token supplier, most-specific-source order | section 3, section 4 |
| 7 | profiles gate materialization | section 4a |
| 8 | hidden rows don't exist in the public profile | section 4a |
| 9, 9a | buckets + bubbling resolve bare names; deferred with section 6a | section 6a |
| 12 | derived assets move to `/static/{hash}`; parity exempt | section 6b |
| 15 | no template language | section 5d |
| 16 | no custom AST->HTML renderer | section 9a |
| 17 | truncation is a `truncated` fact -> `data-truncated` | section 6d |
| 18 | sidenotes are a theme decision: the notes stream | section 5e, section 6d |
| 19 | route-level flags landed | section 4a |
| 20 | themes are directories of fragments + SCSS | section 5e |
| 24 | fragment variants: `{kind}--{variant}` -> base -> canonical | section 5e |
| 23 | `fields.hero` fills a Url part generically | section 5e, section 5f |
| 27 | index-less dirs render as unlinked labels | section 6e, section 5h |
| 29 | `{% callout %}` widgets: registry, paired-tag expansion | section 5d |
| 31 | expressions extend `filter.rs` as a strict CEL subset | section 5f |
| 32 | producers take URLs | section 5c |
| 35 | `.section` is a bare marker file; `order:` is a page field | section 6e |
| 36 | one preview kind, presence-driven | section 5e |
| 5b->5e | declared parts with no engine producer fill from the row field | section 5e |
| image ref | an image field names a row, checked at load | section 5b, section 6a |
| 41 | i18n: locale axis, `by_logical` pairing, locale-parallel default-on | section 6f |
| 44 | shells: root shell engine-owned; folds built-in; script shells the bench | section 5g |
| 10 | the drafts profile forces `noindex` site-wide | section 4a |
| 34 | one shared `store::NotContent` is the only "not content" definition | section 9b |
| 45 | landings: a view owns the URL, a row may own the words | section 5h |
| 52 | relations are declared queries in section 5f CEL | section 6g |
| 46 | `collection.crumb`/`index` dissolved into the climb | section 5h |
