# grackle design

The code is the design for everything built. This file holds the reasons that
code cannot show, the designs that are not built, and the questions that are
still open. An entry leaves this file when the code can speak for it.

## Decisions

- Themes are HTML files with named slots. There is no template language, so a
  theme can be checked against the site's schema before anything renders.
  Conditions belong in config expressions, which are checked at load.
- The base config is an ordinary site config. A site can print it, extend it
  or decline it, so a default is never a hidden behaviour of the engine.
- A contradiction in config or content stops the build. A 404 found by a
  reader costs more than an error found by the author.
- The database is read-only after load. A page can then render on demand in
  the dev server and match the build byte for byte.
- A route has no stored kind. The kind follows from its view and its row, and
  a stored copy could disagree with them.
- `url` is the canonical address everywhere in config, and `page_url` is the
  page's own. One word with two meanings would hide mistakes in neighbouring
  tables.
- A build replaces a folder only if grackle wrote it. Otherwise a mistyped
  `--out` path could delete source files.
- Stylesheet URLs are stable by default. A hash in the URL changes every page
  when one style changes, which slows publishing and hides real differences
  between two builds.

## Not built

### Page bundles

A post could own a directory that holds its text, images and styles. A bare
name such as `leak.jpeg` would then resolve from the post's directory upward,
and the nearest match would win. Two matches at one level would be an error.
Until then a reference is a path.

### Styles inside a post

The `post` cascade layer is declared and stays empty. A `<style>` block in a
post would compile as SCSS into that layer, scoped to the post. The open part
is the default: scoping fixes leaks into listings, but changes posts that
rely on them.

### Footnotes as notes

The Markdown parser moves footnotes to the end of the document, so a shortened
summary keeps links to notes that it no longer shows. Notes stored apart from
blocks would let a theme place them in the margin, at the end or nowhere.

### Redirects

Nothing can say that an old URL moved. A site that restructures loses its old
links, and the server has to be configured by hand.

## Open questions

- How does a theme say that it omits a part on purpose? Today that looks the
  same as a forgotten slot, so neither can be reported.
- What happens when the embedding model changes? Cached vectors are keyed by
  text alone, so vectors from two models would be compared.
- Can a view both paginate and subdivide? The two would share one URL space,
  and a page number could collide with a group.
- Should an imported HTML page donate its title and body to the theme? Today
  it is published as it is or rewritten by hand.
- Which facts should audio and video carry, and should feeds enclose them?
