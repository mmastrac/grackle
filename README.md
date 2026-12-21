# Grackle: the ultimate static site generator

Grackle is a work in progress.

Grackle is the static site generator that powers [grack.com](https://grack.com).

## Getting started

Install the latest git version directly:

```sh
cargo install --git https://github.com/mmastrac/grackle/ grackle
```

## Configuration

Grackle is configured using a `grackle.toml` file. See examples in the `examples` directory.

An empty `grackle.toml` file will get you started. Drop some posts in the `_posts` folder and run `grackle serve` to start a development server.

Manual coming soon.

## How it works

Your site's files form a database. Grackle turns those rows into a site when you define routes. A file gets published to a row (or rolled up in a view with other files).

You can define schema for rows at the site level, or further down the tree. The schema ends up filling slots in your theme, and that makes a page.

Grackle is built on modern web technologies and works best with modern CSS features.

It supports more advanced features as well:

 - Need multilingual support? Add a locale axis and a file/directory pattern to identify translations. (example config coming soon)
 - Need to tweak a theme? Override just part of the base theme. (example config coming soon)
 - Want search? Add a search index and most themes will provide a search UI. (example config coming soon)
 - Have to hide some content from search? Drop an empty `.hidden` file in a path to quickly set that flag (example config coming soon)

## Crates

<!-- crate table -->
<table>
<tr><th>Folder</th><th>Crate</th><th>Description</th></tr>
<tr><td colspan="3"><a href="crates"><b>crates/</b></a></td></tr>
<tr><td>&emsp;<a href="crates/assemble">assemble/</a></td><td>grackle-assemble</td><td>Binds rows into theme fragments and page heads</td></tr>
<tr><td>&emsp;<a href="crates/cli">cli/</a></td><td>grackle</td><td>The grackle command line</td></tr>
<tr><td>&emsp;<a href="crates/config">config/</a></td><td>grackle-config</td><td>What a site declares: config, schemas and shells</td></tr>
<tr><td>&emsp;<a href="crates/core">core/</a></td><td>grackle-core</td><td>Renders a loaded site into output files</td></tr>
<tr><td>&emsp;<a href="crates/db">db/</a></td><td>grackle-db</td><td>Tables, indexes, views and the filter language</td></tr>
<tr><td>&emsp;<a href="crates/graph">graph/</a></td><td>grackle-graph</td><td>Links, trails, walks and related rows</td></tr>
<tr><td>&emsp;<a href="crates/inspect">inspect/</a></td><td>grackle-inspect</td><td>Facts, routes and URL sets of a loaded site</td></tr>
<tr><td>&emsp;<a href="crates/markup">markup/</a></td><td>grackle-markup</td><td>Markdown, highlighting and URL text</td></tr>
<tr><td>&emsp;<a href="crates/media">media/</a></td><td>grackle-media</td><td>Fonts and image thumbnails</td></tr>
<tr><td>&emsp;<a href="crates/model">model/</a></td><td>grackle-model</td><td>The row, route and graph types of a site</td></tr>
<tr><td>&emsp;<a href="crates/search-core">search-core/</a></td><td>grackle-search-core</td><td>Builds and queries the search index</td></tr>
<tr><td>&emsp;<a href="crates/search-wasm">search-wasm/</a></td><td>grackle-search-wasm</td><td>The search index for browsers</td></tr>
<tr><td>&emsp;<a href="crates/serve">serve/</a></td><td>grackle-serve</td><td>The development server</td></tr>
<tr><td>&emsp;<a href="crates/source">source/</a></td><td>grackle-source</td><td>Loads content into the site database</td></tr>
<tr><td>&emsp;<a href="crates/testkit">testkit/</a></td><td>grackle-testkit</td><td>Writes throwaway sites for tests</td></tr>
</table>
