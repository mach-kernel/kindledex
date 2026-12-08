# Kindledex

Romanian-Romanian and Romanian-English lookup dictionaries for Kindle, built from dexonline, Wiktionary, and WordNet.

## Getting started

1. Download a dictionary from [Releases](https://github.com/mach-kernel/kindledex/releases/latest). Choose `kindledex-ro-ro.mobi` for Romanian definitions or `kindledex-ro-en.mobi` for English translations.
2. Connect the Kindle to your computer with a USB data cable. Drag the MOBI into `documents/dictionaries/` on the Kindle drive. If that folder is absent, use `documents/`.
3. Eject the Kindle. Open a Romanian-language book, select a word, and choose **Kindledex RO–RO** or **Kindledex RO–EN** in the lookup window.

The release ZIP includes both dictionaries and a Romanian test book. Physical testing on 5th- and 6th-generation Kindles is pending. [Device guide](device-test/README.md)

## Build from source

Clone the repository. This skips the 217 MiB catalog download.

```sh
GIT_LFS_SKIP_SMUDGE=1 git clone https://github.com/mach-kernel/kindledex.git
cd kindledex
```

### Download the catalog with Git LFS

Install Git LFS and the DuckDB CLI, then run these commands from the checkout.

```sh
git lfs install --local
git lfs pull --include="catalog/kindledex.duckdb"
duckdb -readonly catalog/kindledex.duckdb
```

### Build the Kindle dictionaries on Linux

The build fetches its own source data. Install curl, Rust 1.89 or later with Cargo, and the DuckDB CLI (tested with 1.5.4).

```sh
cargo install --locked --version 0.46.3 kindling-mobi
cargo run --locked --release -- build
```

The build writes both dictionaries to `dist/current/`.

| File | Lookup result | Headwords | Indexed spellings |
| --- | --- | ---: | ---: |
| `kindledex-ro-ro.mobi` | Romanian definitions | 140,742 | 1,211,996 |
| `kindledex-ro-en.mobi` | English translations | 122,636 | 1,098,555 |

Pushing a version tag such as `v0.1.0` builds both MOBIs from that tag's LFS catalog. The release workflow checks lookup accuracy, reads back both indexes, and tests the sample book before publishing the files and `SHA256SUMS`.

## Catalog

- `word_status` lists content availability and review state by headword and edition.
- `lookup_routes` maps each indexed spelling to its preferred headword.

Local builds write to `build/kindledex.duckdb` in one transaction. Git tracks the [source pins](catalog/sources.tsv) and [per-edition review decisions](catalog/reviews.tsv). Keep `build/sources/` to reproduce a build after upstream downloads change.

## Lookup accuracy

Percentage of noun, verb, adjective, and adverb tokens that resolve to the annotated headword, ignoring case. The build requires 90% on RRT development and checks every indexed spelling against the compiled MOBI.

| Romanian treebank | Tokens | RO–RO | RO–EN |
| --- | ---: | ---: | ---: |
| RRT development | 7,951 | 90.58% | 90.72% |
| RRT test | 7,624 | 91.32% | 91.53% |
| Nonstandard test (historical) | 8,175 | 83.34% | 85.63% |
| SiMoNERo test (medical) | 7,915 | 82.67% | 83.50% |

## License

The build tools use [GPL-3.0-or-later](LICENSE). Dictionary sources retain their own terms. Rights to redistribute the original DEX '96 and '98 text remain uncertain. [Source credits and licenses](catalog/SOURCES.md)
