# Catalog inputs

The locally normalized records are the editable source for the two dictionaries. Each
JSON line holds one upstream record or headword. The first two hex digits of the
SHA-256 of its UTF-8 key select the shard. Numeric keys are hashed as decimal
strings. Rows within a shard sort by key. Adding one word therefore preserves
the placement of its neighbors in other shards.

The Romanian source is copyright © 2004-2026 [dexonline](https://dexonline.ro).
The definitions come from DEX '98 and DEX '96, Academia Română, Institutul de
Lingvistică, Editura Univers Enciclopedic. Contributor names accompany the
definitions. The normalized records derive from the public 2026-12-05 XML
snapshot and use the upstream GPL-2.0-or-later terms. Kindledex removes stress
notation from lookup keys, groups forms and links records by source ID.
[Upstream license](https://dexonline.ro/licenta) · [GPL text](COPYING) ·
[snapshot and checksums](../research/dexonline-2026-12-05-audit.json)

The English entries credit English Wiktionary contributors and the Kaikki /
Wiktextract extraction project. Kindledex groups Romanian entries by spelling
and retains English glosses, grammatical labels, forms, and variant targets.
Quotation examples, audio and images are omitted. Article histories are accessible
through each original article's history tab. Adapted Wiktionary text uses
CC BY-SA 4.0. [Wiktionary terms](https://en.wiktionary.org/wiki/Wiktionary:Copyrights) ·
[Kaikki Romanian extract](https://kaikki.org/dictionary/Romanian/) ·
[license text](CC-BY-SA-4.0.txt)

The initial English adapter uses the downloadable postprocessed Romanian subset.
Kaikki marks this feed deprecated. Future source refreshes should evaluate the
raw English-edition extraction, measure the differences and explicitly update
the pin. New sources can enter either edition when their provenance and coverage
are established.

To reproduce the upstream normalization with the original input bytes, place
the eight verified XML files in the audit cache and the
[compressed English input](https://kaikki.org/dictionary/Romanian/kaikki.org-dictionary-Romanian.jsonl.gz)
in `research/cache/kaikki-ro.jsonl.gz`. Its compressed SHA-256 is
`820a084160beef8856a268ebdc9488ba2a7f2c1aa62d18fb9484a006f0c0b652`.
The ordinary offline build reads the local normalized records.

```sh
python import_sources.py build/check-data > build/check-manifest.json
diff catalog/manifest.json build/check-manifest.json
```

Use a fresh output directory for each import. For a new snapshot, review the source changes, counts and manifest. Keep the dictionary records in your local catalog.

To fetch the pinned dexonline files into the audit cache, run

```sh
python research/audit_exports.py --date 2026-12-05
```

## Supplemental inputs

Place the following files in `research/cache/` to repeat source normalization.
The adapters check the SHA-256 of each upstream file before reading it. The
offline build uses the local JSON shards.

| Local filename | Upstream file | Adapter and data |
| --- | --- | --- |
| `rown-3.0.lmf` | [Romanian WordNet 3.0 XML](https://www.racai.ro/p/llod/resources/rown-3.0.lmf) | `import_lookup.py` groups Romanian headwords and definitions by synset ID |
| `WNdb-3.0.tar.gz` | [Princeton WordNet 3.0](https://wordnetcode.princeton.edu/3.0/WNdb-3.0.tar.gz) | `import_lookup.py` joins an aligned Romanian synset to English words and gloss by offset and part of speech |
| `rowiktionary-20261201.xml.bz2` | [Romanian Wiktionary, December 1](https://dumps.wikimedia.org/rowiktionary/20261201/rowiktionary-20261201-pages-articles-multistream.xml.bz2) | `import_rowikt.py` reads Romanian sections, explicit definitions, linked inflection targets and English translations |
| `kaikki-en.jsonl.gz` | [Kaikki English entries](https://kaikki.org/dictionary/English/kaikki.org-dictionary-English.jsonl.gz) | `import_sources.py` extracts explicit Romanian translations with their English source word and sense |
| `RRT-train.conllu` | [Romanian RRT training split](https://raw.githubusercontent.com/UniversalDependencies/UD_Romanian-RRT/r2.19/ro_rrt-ud-train.conllu) | `import_lookup.py` counts observed spelling and lemma pairs in standard Romanian |
| `Nonstandard-train.conllu` | [Romanian Nonstandard training split](https://raw.githubusercontent.com/UniversalDependencies/UD_Romanian-Nonstandard/r2.19/ro_nonstandard-ud-train.conllu) | Same count for historical and nonstandard text |
| `SiMoNERo-train.conllu` | [Romanian SiMoNERo training split](https://raw.githubusercontent.com/UniversalDependencies/UD_Romanian-SiMoNERo/r2.19/ro_simonero-ud-train.conllu) | Same count for contemporary medical text |

Romanian WordNet is the work of Dan Tufiș, Verginica Barbu Mititelu and the
Romanian Academy's Research Institute for Artificial Intelligence. Its XML names
CC BY 4.0. The publisher lists CC BY-SA 4.0, which Kindledex uses for its
adaptations. English WordNet senses require an explicit interlingual identifier
and a matching Princeton 3.0 synset. Local-only Romanian concepts retain their
Romanian gloss. The English MOBI includes the Princeton notice.
[Romanian WordNet](https://www.racai.ro/p/llod/) · [Princeton notice](WORDNET-LICENSE.txt)

Romanian Wiktionary contributors supply the supplemental Romanian definitions and
direct English translations. Each displayed entry links to the source revision.
The English Wiktionary translation tables give additional English equivalents
with their source sense. Each displayed equivalent links to its English article.
Wiktionary content is adapted under CC BY-SA 4.0. [License](CC-BY-SA-4.0.txt)

Credit the Romanian RRT contributors, the UAIC-RoDia treebank contributors, and
Maria Mitrofan and Verginica Barbu Mititelu for SiMoNERo. Kindledex distributes
aggregate counts from their UD 2.19 training files under CC BY-SA 4.0. The
counts keep each corpus separate. [RRT](https://universaldependencies.org/treebanks/ro_rrt/index.html) ·
[Nonstandard](https://universaldependencies.org/treebanks/ro_nonstandard/index.html) ·
[SiMoNERo](https://universaldependencies.org/treebanks/ro_simonero/index.html)
