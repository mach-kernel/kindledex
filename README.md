# Kindledex

Two Romanian lookup dictionaries for Kindle. Select *copiii* in a book and
both editions open *copil*. RO–RO gives the Romanian definitions. RO–EN gives
the English readings, including both *lake* and *varnish* for *lac*.

| Edition | Headwords | Indexed spellings |
| --- | ---: | ---: |
| Romanian–Romanian | 140,742 | 1,211,996 |
| Romanian–English | 122,636 | 1,098,555 |

## Build and install

On Linux, install Rust 1.89 or later, the DuckDB CLI and curl. The build
was tested with DuckDB 1.5.4. From the checkout, run

```sh
cargo install --locked --version 0.46.3 kindling-mobi
cargo build --locked --release
target/release/kindledex build
target/release/kindledex kit
```

The first build downloads the sources into `build/sources/`. Later builds
reuse copies that match the pinned checksums. Keep this cache if you need to
rebuild the same edition. Kaikki replaces its downloads as Wiktionary changes.
[Source pins](catalog/sources.tsv)

Copy the two MOBI files from `dist/current/` to `documents/dictionaries/` on
the Kindle. Open a book with Romanian language metadata and select the edition
in the lookup window. For a first device test, unpack
`dist/kindledex-kindle-test.zip`. It includes both dictionaries and a short
Romanian book with expected lookups. Kindle 5th- and 6th-generation hardware
still needs a test. [USB installation and test passage](device-test/README.md)

## Catalog

Git records the source revisions, import rules, and per-edition editorial
decisions. A build normalizes the inputs, then replaces the dictionary tables
in `build/kindledex.duckdb` in one transaction. A failed import preserves
the previous catalog. Edit `catalog/reviews.tsv` to record an approval,
flag a word for review, or exclude it from one edition.

Open the catalog with `duckdb -readonly build/kindledex.duckdb`. The older
cedilla spelling also opens the modern headword.

```sql
SELECT form, word
FROM lookup_routes
WHERE edition = 'en' AND form IN ('copiii', 'şcolii')
ORDER BY form;

-- copiii  copil
-- şcolii  școală
```

`word_status` shows which words have content and their review state.
`lookup_routes` records the preferred headword for each indexed spelling.
If the surface word has a separate meaning, its entry retains that reading.
For example, *pot* opens the verb *putea* and also includes the noun.

## Lookup accuracy

The benchmark counts a token as a hit when its spelling resolves to the
treebank lemma, ignoring case in the comparison. Each occurrence counts.
The figures below cover nouns, verbs, adjectives, and adverbs with an
annotated lemma and at least one letter in the selected word.
Training splits rank ambiguous spellings. Development and test splits measure
lookup accuracy.

| Treebank and split | RO–RO | RO–EN |
| --- | ---: | ---: |
| RRT development | 7,202 / 7,951 (90.58%) | 7,213 / 7,951 (90.72%) |
| RRT test | 6,962 / 7,624 (91.32%) | 6,978 / 7,624 (91.53%) |
| Nonstandard test (historical) | 6,813 / 8,175 (83.34%) | 7,000 / 8,175 (85.63%) |
| SiMoNERo test (medical) | 6,543 / 7,915 (82.67%) | 6,609 / 7,915 (83.50%) |

The build requires 90% on RRT development and checks the recorded floors on
both RRT and historical Romanian. After compilation, it reads each indexed
spelling back from the MOBI and checks its popup heading against DuckDB.
Both dictionaries must pass before the build selects `dist/current/`.

On the same 7,624 RRT test tokens, Kindling’s Kindle 4 and Paperwhite 5
models agreed. Both opened the expected heading 6,960 times in RO–RO and
6,976 times in RO–EN.

```sh
target/release/kindledex score test
target/release/kindledex by-source
target/release/kindledex score medical-test
cargo test --locked
```

## License

The build code uses GPL-3.0-or-later. Each dictionary source has its own
terms. Dexonline offers its transcription under GPL-2.0-or-later and
flags uncertainty about rights to the original DEX ’96 and ’98 text. That
uncertainty also applies to redistribution of dictionaries containing it.
[Code license](LICENSE) · [Source credits and licenses](catalog/SOURCES.md)
