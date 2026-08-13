# Glossary

The approved dictionary for comments, doc comments, commit messages and prose
docs. Use the exact spelling every time, however often it repeats, and never
reach for a synonym.

Anything not listed here takes plain English. A verb that reads as house
vocabulary but has no entry is a coinage: replace it with the commonest exact
word. To add a term, add it here in the same change that introduces it.

## Content model

| Term         | Meaning                                                             |
| ------------ | ------------------------------------------------------------------- |
| row          | One content file in the site database.                              |
| member       | One row belonging to a collection, view or axis.                    |
| collection   | A named group of rows sharing a source directory.                   |
| pool         | Where a relation draws its candidates from.                         |
| field        | One named value on a row, from front matter or stamped during load. |
| key          | The value a row is indexed or grouped by.                           |
| name         | A row's own identifier, distinct from its title.                    |
| tag          | A free-form label a row declares.                                   |
| date         | The row's publication date, from front matter or filename.          |
| body         | The rendered content of a row, without its chrome.                  |
| content      | Source text before rendering, or the edge kind that carries it.     |
| block        | One HTML element in a content block sequence.                       |
| front matter | The declared header of a source file.                               |
| source       | The file a row was loaded from.                                     |
| file         | A path on disk, whether or not it becomes a row.                    |
| text         | Plain characters, with no markup implied.                           |
| image        | A row whose bytes are a picture.                                    |

## Routing

| Term  | Meaning                                                               |
| ----- | --------------------------------------------------------------------- |
| route | One published URL.                                                    |
| url   | The address a route publishes at.                                     |
| path  | A filesystem location or a URL's path portion.                        |
| view  | A query plus optional materialization into routes.                    |
| axis  | Alternative forms of one row. A route consumes one to fix a value.                   |
| trail | Where a row or route sits in the site, as breadcrumbs.                |
| crumb | One entry in a trail.                                                 |
| walk  | A view's ordered members as a forest, plus the adjacency read off it. |
| tree  | Nested structure over routes or headings.                             |
| root  | The topmost route, or the site's own base.                            |
| order | The sequence members take in a view or walk.                          |
| index | A lookup from key to rows.                                            |

## Assembly

| Term   | Meaning                                                    |
| ------ | ---------------------------------------------------------- |
| shell  | The wrapper a fold puts around assembled content.          |
| slot   | Where in the chain a row's body is spliced in.             |
| fold   | A built-in template that turns rows into an output.        |
| head   | The document head, and the entries parts contribute to it. |
| html   | Markup, as opposed to source text.                         |
| render | Turn source into markup.                                   |
| theme  | A set of templates and tokens a row can name.              |
| part   | One named fragment a binder places into a shell.           |

## Configuration

| Term     | Meaning                                                      |
| -------- | ------------------------------------------------------------ |
| config   | The resolved settings a build runs on.                       |
| base     | The engine's own defaults, before any site config.           |
| profile  | A named set of overrides selected at build time.             |
| overlay  | Values merged onto the config without becoming a config key. |
| cascade  | The order layers are merged in when they disagree.           |
| default  | A value used when the source declares none.                  |
| schema   | Declared field types, checked at validation.                 |
| rule     | One declared instruction the engine matches against rows.    |
| declared | Written by the site, as opposed to computed.                 |
| resolve  | Turn a declaration into the concrete thing it names.         |
| filter   | A predicate that narrows a row set.                          |
| rank     | The ordering a filter or relation applies.                   |
| shape    | The structure a query or output takes.                       |
| eval     | Evaluate an expression against a row.                        |
| table    | A TOML table, or a lookup keyed by name.                     |

## Assets

| Term      | Meaning                                                                                  |
| --------- | ---------------------------------------------------------------------------------------- |
| embed     | A link to a related post, computed rather than declared.                                 |
| rendition | Transform parameters for an image output, addressed by hash of input bytes plus variant. |
| sidecar   | A governed row carrying declared fields for the file beside it.                          |

## Build

| Term    | Meaning                                                      |
| ------- | ------------------------------------------------------------ |
| build   | One end-to-end run producing the output tree.                |
| load    | Read sources into rows.                                      |
| parse   | Turn bytes into a structured value.                          |
| pull    | Follow graph edges to collect what an output depends on.     |
| listing | An output that names other rows rather than carrying a body. |
| search  | The generated index and the queries run against it.          |
| merge   | Combine two values under the cascade.                        |
| expand  | Turn one declaration into the several things it implies.     |
| fill    | Supply a value the source left absent.                       |
| empty   | Present but with no members.                                 |
| unknown | Named by the site but matching nothing the engine knows.     |

## Verbs

Domain verbs with identifier backing. They belong inside their own subject area
and are out of place elsewhere.

| Verb    | Meaning                                                  |
| ------- | -------------------------------------------------------- |
| generate | Produce an output with no source file behind it.          |
| consume  | Use up a token or axis by fixing one of its values.      |
| stamp   | Write a computed field onto a row during load.           |
| fence   | Mark the boundary a shell puts around assembled content. |
| arrange | Place parts into a fragment.                             |

## Decide before use

Weak backing, which usually means prose invented the term and one identifier
followed. Promote each with real use or replace it with plain English.

| Term       | Current sense                                 |
| ---------- | --------------------------------------------- |
| digest     | The hash identifying content-addressed bytes. |
| projection | The subset of fields a query reads.           |
| probe      | A test route that exists to be observed.      |
| fanout     | The set of outputs one input reaches.         |
| corpus     | Every row in the site, taken together.        |

## Not vocabulary

These name nothing in the code. Use plain English.

| Word                                  | Instead                |
| ------------------------------------- | ---------------------- |
| forge, weave, conjure, birth, breathe | say what the code does |
| blast radius                          | scope                  |
| golden                                | reference              |
| load-bearing                          | say what depends on it |
