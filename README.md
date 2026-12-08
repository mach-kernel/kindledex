# Kindledex

Look up Romanian words as you read on a Kindle. Choose Romanian definitions
or English translations. Select *copiii* in a book and the dictionary opens
*copil*. The entry for *lac* includes both *lake* and *varnish*.

## Build

On Linux, install Python 3.10 or later and Cargo. From a fresh checkout, run

```sh
python3 -m venv build/venv
source build/venv/bin/activate
pip install -r requirements.txt
cargo install --locked --version 0.46.3 kindling-mobi
python fetch_sources.py
python import_sources.py catalog/data
python benchmark/freeze.py
python pipeline.py build
```

Find both dictionaries in `dist/current/`. Copy them to the Kindle by USB
and open a Romanian book. [Device instructions](device-test/README.md)

The build imports the catalog into DuckDB and checks that each edition
opens the expected headword for at least 90% of content words in the
standard Romanian benchmark. To run the fixture tests, use
`python -m unittest -v test_pipeline`.

## License

The Kindledex build tools are licensed under GPL-3.0-or-later. The dictionary
sources retain their own licenses. [Code license](LICENSE) ·
[Dictionary sources and credits](catalog/SOURCES.md)
