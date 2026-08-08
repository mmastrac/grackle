# \_manual-next — a paper stress test

**Nothing in this directory is loaded.** The underscore prefix keeps it out of
the walk, so the live example builds exactly as before. This tree is the
field-notes `manual/` section as it would look after the ordering + tree
design lands, written out in full to see where the design creaks.

The mapping: this directory *is* the future `manual/`. Globs in the config
delta say `manual/**` as they would in the real `grackle.toml`; the theme
under `themes/manual/` would move to the site's `themes/`.

`★` in any file marks vocabulary that does not exist in the engine today.

**Partially real since 2026-08-08:** the walk family (`next`/`prev`/
`next_sibling`/`prev_sibling`/`first_child`/`last_child`) is built —
derived names in the relation env, walked over a set's declared order or a
collection's path order, with URL containment giving the tree shape and
the `parent:`/`prev_sibling:` front-matter overrides (cycle-checked)
reshaping it. The base's `earlier`/`later` are adjacency now, which
retired the same-day-posts documented limit. The `{order}` token and `[files] dirs`
are built too (2026-08-08): file prefixes fill `order` as an int (FM
wins), directory components map through `dirs = ["{order}-{stem}"]` —
logical names reach routes, pairing and schema scopes; the index row
wears its directory's captured order; two dirs sharing a logical name
is a load error. Note `dirs` landed SITE-LEVEL (`[files]`), not
per-collection as this mock's `grackle.toml` guessed — directory naming
is a property of the tree. `layout = "tree"`, the protocol keys, and
`index_of` are built too (2026-08-08): a tree listing renders as the
recursive outline_entry stream on all three surfaces (mode-B landing,
standalone route, `{% view %}` embed), the `first_child`/`next_sibling`
keys are value expressions over `self`/`children`/`siblings`/`parent`
(sibling lists INCLUDE self in that env — position arithmetic needs your
own place; the relation env still excludes it), `index_of` + total list
indexing make boundary hops Null instead of errors, and an edge to a
non-member is refused ("the walk may not escape the query"). Still
paper: walking a *route's* members (`from = "manual_index"` below) — a
relation pool resolves routeless sets today, so a walked manual set
stays routeless (`chapters`) until route pools land — and breadcrumbs
consulting `parent:`.

## What it exercises

| design piece | where |
|---|---|
| `{order}-{stem}` extraction, identity excludes the prefix | every chapter filename; `file =` in `grackle.toml` |
| order prefixes on **directories** | `10-start/`, `20-shape/`, … (finding 1) |
| order composes with the locale suffix in one pattern | `20-shape/20-themes.fr.md`; the `file =` list |
| claimed landing places the view | `index.md` + `[views.manual_index]` |
| tree face via the two-edge protocol | `first_child` / `next_sibling` on the view |
| prev/next chapter as config, no engine feature | `[collections.relations.next_page]` / `prev_page` |
| the protocol's derived name family (`next_depth`, `parent`, …) | the relations' `where` clauses |
| Null at the boundaries deletes the nav | first chapter has no prev; theme adds nothing |
| `index_of` for "Chapter N" | `[views.chapters.fields] chapter_no` |
| typed per-subtree schema on reference pages | `90-reference/.schema.toml`, `since:` / `status:` |
| chapter numbering as pure CSS | `themes/manual/theme.scss` counters |
| the search `stem != "index"` filter dying | `[views.search]` delta |

## Findings — where the paper tore

Writing it out surfaced these. Each is a real design item, not a nit.

1. **Directory components need the extractor too.** `file =` patterns match
   the *stem*; nothing strips a prefix from a directory name. Without that,
   `10-start/10-install.md` routes as `/manual/10-start/install/` — the part
   directory leaks its prefix into every URL under it, and renaming a part
   renumbers a whole subtree of URLs. The mock assumes a sibling key,
   `dirs = ["{order}-{stem}"]`, applied per path component. Alternatives
   considered and rejected: ordering parts by their index row's `order:`
   front matter (works, but then files and directories order by different
   mechanisms and the file panel stops being WYSIWYG); leaving directories
   unprefixed (gives up ordering parts against loose chapters). This is the
   biggest gap between the design as discussed and a shippable manual.
   *Scoped 2026-08-08 (the file-level `{order}` token is built; this
   remains):* `{dir}`/routes read `logical_rel`, so URLs are one choke
   point — but positional declarations (`.schema.toml`, `.section`,
   markers, `.slots/`) register at PHYSICAL directory paths, so dir
   logicalization must apply one mapping in both the declaration walk and
   the content walk, the way the i18n selector already promises ("schema
   governance and theme rules see the logical path"). Also to settle: a
   directory's captured order attaches to its index row (file's own
   capture and front matter both beat it).

2. **Extractor composition costs nothing.** The worry that order-stripping
   and the locale suffix would need a defined composition order dissolves:
   both live in one pattern string — `"{order}-{stem}.{axis:locale}"` — and
   the pattern list already expresses every combination by enumeration,
   exactly as the notes collection's date patterns do today.

3. **`order` is sibling-local, and that's a feature.** `10-start/10-install.md`
   and `20-shape/10-queries.md` both carry order 10. No collision: order only
   ranks siblings; the fundamental path order breaks equal-order ties. The
   design should say "sibling-local" out loud so nobody reaches for globally
   unique numbers.

4. **Sparse translations make a threadbare French tree.** Only one chapter
   here has a `.fr.md`. Locale partitioning is honest — the `/fr/manual/`
   tree shows the translated rows only — but a one-entry French manual looks
   broken, and French prev/next hops over every untranslated chapter. The
   honest options: render the French tree with default-locale fallback
   entries (new mechanism), or document that a partially translated manual
   should not route a French tree at all. Unresolved; the mock ships the
   honest-but-threadbare behavior.

5. **Site-defined relations render alphabetically after the fixed four**, so
   `next_page` renders before `prev_page`. Not a blocker — the theme places
   them by `data-relation` — but "render order is name order" deserves a
   sentence in the relations doc, and prev-before-next is what every reader
   expects.

6. **"Chapter N of M" needs views readable by name in the field env.**
   `chapter_no` is position in the walk, and the walk order is the tree
   view's member order — so the expression wants `index_of(manual_index,
   self)`, which means a view's members as a named list in the field env.
   Computed fields see only the row today. Standing stretch item; this is
   its first concrete consumer.

7. **The search filter only half-dies here.** Claiming `manual/index.md`
   removes it structurally, but `stem != "index"` also guards the *home*
   page, which is the sibling lift. The filter's true removal needs both;
   the config delta below keeps a narrowed comment saying exactly that.

8. **Reading order walks through part indexes — say so.** `section_pages`
   comes from the tree, and the tree hoists each directory's index, so
   "Next" from Part I's last chapter lands on Part II's *opening page*,
   not its first chapter — correct book behavior, but it took writing the
   chapter bodies to notice. Corollary: the page with no **Previous** is
   the first part's index, not the first chapter, because the claimed
   manual root sits outside the member set entirely.

9. **The protocol generates a derived name family for free.** The walk is
   materialized anyway (coverage, cycles, rendering), so once
   `first_child`/`next_sibling` are declared, `parent`, `children`,
   `last_child`, `prev_sibling`, and the depth-first `next_depth` /
   `prev_depth` (the DOM's nextNode/previousNode) are table lookups over
   the finished walk. Two rules keep it sound: only the generating pair
   is declarable (a declared derived name is a load error — otherwise two
   keys could describe two different trees), and scoping resolves through
   `from` — a relation whose `from` names a tree route reads that view's
   family, so a row in two tree views never sees an ambiguous name. This
   retired both `section_pages` and the `index_of` arithmetic from the
   chapter-nav relations; `index_of` survives as the general positional
   tool (`chapter_no`), not the nav mechanism.

10. **A flat view is the degenerate forest, and earlier/later fall to it.**
    No `first_child` anywhere means `next_sibling` is just the view's own
    order — so every view, flat or tree, carries the adjacency family
    without declaring a protocol, and `next`/`prev` mean "adjacent in the
    reading order of the view `from` names" everywhere. The base's
    `earlier`/`later` relations for posts become two one-clause relations
    over `published` (with the name-flip: newest-first order means next
    in list = earlier post), and the documented limit "same-day posts are
    neither's neighbour" dies with the strict-`<` date comparison that
    caused it — the fundamental order tiebreaks equal dates, so adjacency
    is total. Existing `!(candidate in earlier)` references keep working;
    only the definition under the name changes.

11. **The engine already believes half the fundamental rule.** The live config
   states "the engine orders by path unless a set says otherwise." The
   ordering design mostly *promotes* existing behavior to a stated contract
   (NFC, code-point, depth-first, index hoist at the tree layer) rather than
   changing it — worth saying when it lands, because it means the blast
   radius on existing sites is near zero.
