"""Check source replacement, edition-specific reviews, and transaction rollback."""

from contextlib import redirect_stdout
import io
import json
from pathlib import Path
import shutil
import tempfile
import unittest
from unittest.mock import patch

import duckdb

from import_sources import manifest, write_rows
from import_rowikt import article
import pipeline


class IngestionTest(unittest.TestCase):
    def test_repeated_ingest_and_failed_refresh(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            data = root / "data"
            data.mkdir()
            shutil.copy(pipeline.CATALOG / "views.sql", root)
            write_rows(data, "definitions", [dict(id=1, source=1, contributor="Test", body="Test")])
            write_rows(data, "entries", [dict(id=2, label="om", defs=[1])])
            write_rows(data, "lexemes", [dict(id=3, word="om", entries=[2], forms=["oameni"])])
            write_rows(data, "english", [dict(id="om", senses=[dict(pos="noun",tags=[],gloss=["person"])],
                                              forms=["oameni"], targets=[])])
            write_rows(data, "rowikt", [dict(id="om", revision=1, senses=[], translations=[])])
            write_rows(data, "english_translations", [dict(id="om", translations=[])])
            shutil.copy(pipeline.CATALOG / "WORDNET-LICENSE.txt", root)
            write_rows(data, "usage", [dict(id="oameni", counts=[dict(lemma="om", modern=3, historical=1)])])
            write_rows(data, "synsets", [dict(id="fixture", pos="n", words=[], ro="", translations=[], en="")])
            (root / "manifest.json").write_text(json.dumps(manifest(data)))
            header = "edition\tword\tstate\tnote\n"
            reviews = root / "reviews.tsv"
            review = "en\tom\texcluded\tfixture\n"
            reviews.write_text(header + review)
            db_path = root / "test.duckdb"
            with patch.multiple(pipeline, CATALOG=root, DB=db_path), redirect_stdout(io.StringIO()):
                for _ in range(2):
                    pipeline.ingest()
                    with duckdb.connect(str(db_path), read_only=True) as db:
                        self.assertEqual(db.execute("FROM export_words").fetchall(), [("ro", "om")])
                        self.assertEqual(db.execute("FROM export_forms").fetchall(), [("ro","oameni","om")])
                reviews.write_text(header + review + review)
                with self.assertRaises(duckdb.Error):
                    pipeline.ingest()
                with duckdb.connect(str(db_path), read_only=True) as db:
                    self.assertEqual(db.execute("SELECT state FROM reviews").fetchall(), [("excluded",)])
                reviews.write_text(header)
                pipeline.ingest()
                with duckdb.connect(str(db_path), read_only=True) as db:
                    self.assertEqual(db.execute("SELECT count(*) FROM export_words").fetchone(), (2,))

                with duckdb.connect(str(db_path)) as db:
                    db.execute("""INSERT INTO english VALUES
                        ('putea',[{'pos':'verb','tags':[],'gloss':['can']}],['pot'],[]),
                        ('pot',[{'pos':'noun','tags':[],'gloss':['stake']}],[],[]),
                        ('lac',[{'pos':'noun','tags':[],'gloss':['lake']}],['lacuri'],[]),
                        ('Lac',[{'pos':'name','tags':[],'gloss':['a village']}],[],[]),
                        ('Lacuri',[{'pos':'name','tags':[],'gloss':['a river']}],[],[])""")
                    db.execute("""INSERT INTO rowikt VALUES ('lac', 2, [],
                        [{'pos':'substantiv','text':'lake'}, {'pos':'substantiv','text':'varnish'}], [])""")
                    db.execute("INSERT INTO usage VALUES ('pot',[{'lemma':'putea','modern':6,'historical':0,'medical':0}])")
                    db.execute((root / "views.sql").read_text())
                    self.assertEqual(db.execute("SELECT word FROM lookup_routes WHERE edition='en' AND form='pot'").fetchall(),
                                     [("putea",)])
                    pipeline.render(db, "en", root)
                    html = (root / "part-0000.html").read_text()
                    popup = html.split('<idx:orth value="pot">')[1].split('</idx:entry>')[0]
                    self.assertTrue(popup.startswith("<b>putea</b>"))
                    self.assertIn("can", popup)
                    self.assertIn("stake", popup)
                    lake = html.split('<idx:orth value="lac">')[1].split('</idx:entry>')[0]
                    self.assertEqual(lake.count("lake"), 1)
                    self.assertIn("varnish", lake)
                    self.assertNotIn("a village", lake)
                    for form, proper in (("Lac", "a village"), ("Lacuri", "a river")):
                        article = html.split(f'<idx:orth value="{form}">')[1].split("</idx:entry>")[0]
                        self.assertTrue(article.startswith(f"<b>{form}</b>"))
                        self.assertLess(article.index(proper), article.index("Lowercase reading"))
                        self.assertIn("varnish", article)
                        self.assertIn("lake", article)

    def test_romanian_wiktionary_sections(self):
        senses, translations, targets = article("""=={{limba|ron}}==
{{-substantiv-|ron}}
# ''forma de plural articulat pentru'' '''[[copil]]'''.
# un [[copil|băiat]].
{{-sin-}}
# prunc
{{-trans-}}
*{{eng}}: {{trad|en|boy}}
=={{limba|fra}}==
{{-substantiv-|fra}}
# unrelated sense""")
        self.assertEqual(senses, [dict(pos="substantiv", text="un băiat.")])
        self.assertEqual(translations, [dict(pos="substantiv", text="boy")])
        self.assertEqual(targets, ["copil"])
