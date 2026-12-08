# Kindledex

Kindledex builds Romanian–Romanian and Romanian–English lookup dictionaries for
Kindle. It imports source records into DuckDB, resolves inflected forms to
headwords, and checks the index in each compiled MOBI.

This public repository contains the tools, tests, and checksums. A full build
requires local dictionary data. The unit tests use small fixtures and run
without those downloads.

## Run the tests

On Linux with Python 3.10 or later:

```sh
python3 -m venv build/venv
build/venv/bin/pip install -r requirements.txt
build/venv/bin/python -m unittest -v test_pipeline
```

## Build locally

Prepare the pinned inputs described in [the source inventory](catalog/SOURCES.md).
Install Kindling 0.46.3 and activate the Python environment above. From a fresh
checkout, run

```sh
source build/venv/bin/activate
cargo install --locked --version 0.46.3 kindling-mobi
python import_sources.py catalog/data > build/generated-manifest.json
diff catalog/manifest.json build/generated-manifest.json
python benchmark/freeze.py
python pipeline.py build
```

The manifest identifies the exact normalized records. Each ingestion replaces
the source tables in one transaction. A successful build writes both Kindle
dictionaries to `dist/current/`. See the [device test](device-test/README.md)
to build the reading sample and test lookup over USB.
