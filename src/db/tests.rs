use super::*;
use crate::render;
use tempfile::TempDir;

#[test]
fn review_changes_commit_or_roll_back_together() -> Result<()> {
    let root = TempDir::new()?;
    let data = root.path().join("data");
    let reviews = root.path().join("reviews.tsv");
    let db = root.path().join("fixture.duckdb");
    // Older catalogs can omit medical counts and Romanian Wiktionary targets.
    let tables = [
        (
            "definitions",
            json!({"id":1,"source":1,"contributor":"test","body":"om"}),
        ),
        ("entries", json!({"id":2,"label":"om","defs":[1]})),
        (
            "lexemes",
            json!({"id":3,"word":"om","entries":[2],"forms":["oameni"]}),
        ),
        (
            "english",
            json!({"id":"om","senses":[{"pos":"noun","tags":[],"gloss":["person"]}],"forms":["oameni"],"targets":[]}),
        ),
        (
            "rowikt",
            json!({"id":"om","revision":1,"senses":[],"translations":[]}),
        ),
        ("english_translations", json!({"id":"om","translations":[]})),
        (
            "usage",
            json!({"id":"oameni","counts":[{"lemma":"om","modern":3,"historical":1}]}),
        ),
        (
            "synsets",
            json!({"id":"fixture","pos":"n","words":[],"ro":"","translations":[],"en":""}),
        ),
    ];
    for (table, row) in tables {
        fs::create_dir_all(data.join(table))?;
        fs::write(data.join(table).join("00.jsonl"), row.to_string())?;
    }
    report(&data.join("manifest.json"), &json!(manifest(&data)?))?;
    let header = "edition\tword\tstate\tnote\n";
    let exclude = "en\tom\texcluded\tfixture\n";
    fs::write(&reviews, format!("{header}{exclude}"))?;
    let routes = || -> Result<Vec<Value>> {
        let mut found = Vec::new();
        rows(
            &db,
            "SELECT edition, form, word FROM lookup_routes ORDER BY edition, form",
            |row| {
                found.push(row);
                Ok(())
            },
        )?;
        Ok(found)
    };
    for _ in 0..2 {
        ingest(&db, &data, &reviews)?;
        assert_eq!(
            routes()?,
            [
                json!({"edition":"ro","form":"oameni","word":"om"}),
                json!({"edition":"ro","form":"om","word":"om"}),
            ]
        );
    }
    let previous = routes()?;
    for invalid in [
        format!("{exclude}{exclude}"),
        "en\tabsent\tapproved\tfixture\n".to_owned(),
    ] {
        fs::write(&reviews, format!("{header}{invalid}"))?;
        assert!(ingest(&db, &data, &reviews).is_err());
        assert_eq!(routes()?, previous);
    }
    fs::write(&reviews, header)?;
    ingest(&db, &data, &reviews)?;
    assert_eq!(routes()?.len(), 4);
    let entry = data.join("entries/00.jsonl");
    fs::write(entry, r#"{"id":2,"label":"om","defs":[99]}"#)?;
    assert!(ingest(&db, &data, &reviews).is_err());
    report(&data.join("manifest.json"), &json!(manifest(&data)?))?;
    assert!(ingest(&db, &data, &reviews).is_err());
    assert_eq!(routes()?.len(), 4);

    sql(&db,&format!("
        INSERT INTO english VALUES
          ('putea',[{{'pos':'verb','tags':[],'gloss':['can']}}],['pot'],[]),
          ('pot',[{{'pos':'noun','tags':[],'gloss':['stake']}}],[],[]),
          ('lac',[{{'pos':'noun','tags':[],'gloss':['lake']}}],['lacuri'],[]),
          ('Lac',[{{'pos':'name','tags':[],'gloss':['a village']}}],[],[]),
          ('Lacuri',[{{'pos':'name','tags':[],'gloss':['a river']}}],[],[]);
        INSERT INTO rowikt VALUES ('lac',2,[],[{{'pos':'substantiv','text':'lake'}},{{'pos':'substantiv','text':'varnish'}}],[]);
        INSERT INTO usage VALUES ('pot',[{{'lemma':'putea','modern':6,'historical':0,'medical':0}}]);
        {VIEWS}"))?;
    render::render(&db, "en", root.path())?;
    let html = fs::read_to_string(root.path().join("part-0000.html"))?;
    let article = |form: &str| -> &str {
        html.split_once(&format!("<idx:orth value=\"{form}\">"))
            .unwrap()
            .1
            .split_once("</idx:entry>")
            .unwrap()
            .0
    };
    let pot = article("pot");
    assert!(pot.starts_with("<b>putea</b>") && pot.contains("can") && pot.contains("stake"));
    let lac = article("lac");
    assert_eq!(lac.matches("lake").count(), 1);
    assert!(lac.contains("varnish") && !lac.contains("village"));
    for (form, proper) in [("Lac", "a village"), ("Lacuri", "a river")] {
        let popup = article(form);
        assert!(popup.find(proper).unwrap() < popup.find("Lowercase reading").unwrap());
        assert!(popup.contains("lake") && popup.contains("varnish"));
    }
    Ok(())
}
