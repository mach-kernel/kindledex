CREATE OR REPLACE TABLE ro_article AS
SELECT DISTINCT l.word, d.id, d.source, d.body
FROM lexemes l, unnest(l.entries) le(entry_id)
JOIN entries e ON le.entry_id = e.id, unnest(e.defs) ed(def_id)
JOIN definitions d ON ed.def_id = d.id;

CREATE OR REPLACE TABLE wn_articles AS
SELECT unnest(words) AS word, id, pos, ro, translations, en FROM synsets;

CREATE OR REPLACE VIEW word_status AS
WITH words AS (SELECT word FROM lexemes UNION SELECT id FROM english UNION SELECT word FROM wn_articles
               UNION SELECT id FROM rowikt UNION SELECT id FROM english_translations),
     covered AS (SELECT DISTINCT word FROM ro_article),
     wn AS (SELECT word, bool_or(ro <> '') AS has_ro, bool_or(en <> '') AS has_en
            FROM wn_articles GROUP BY word),
     editions AS (SELECT unnest(['ro','en']) AS edition)
SELECT word, edition,
       CASE WHEN edition='ro' THEN c.word IS NOT NULL OR coalesce(wn.has_ro, false) OR coalesce(len(rw.senses)>0, false)
            ELSE coalesce(len(e.senses)>0, false) OR coalesce(wn.has_en, false)
                 OR coalesce(len(rw.translations)>0, false) OR coalesce(len(et.translations)>0, false) END AS has_content,
       coalesce(r.state, 'unreviewed') AS review_state, coalesce(r.note, '') AS review_note
FROM words CROSS JOIN editions
LEFT JOIN covered c USING (word)
LEFT JOIN wn USING (word)
LEFT JOIN rowikt rw ON rw.id=word
LEFT JOIN english e ON e.id=word
LEFT JOIN english_translations et ON et.id=word
LEFT JOIN reviews r USING (word, edition);

CREATE OR REPLACE TABLE articles AS
SELECT edition, word FROM word_status WHERE has_content AND review_state <> 'excluded';

CREATE OR REPLACE TABLE form_candidates AS
SELECT DISTINCT l.word, unnest(l.forms) AS form FROM lexemes l
UNION
SELECT id, unnest(forms) FROM english
UNION
SELECT unnest(targets), id FROM rowikt;

CREATE OR REPLACE TABLE usage_pairs AS
SELECT id AS form, item.lemma AS word, item.modern AS modern, item.historical AS historical,
       coalesce(item.medical,0) AS medical
FROM usage, unnest(counts) u(item);

CREATE OR REPLACE VIEW lookup_candidates AS
SELECT a.edition, c.form, c.word FROM form_candidates c JOIN articles a USING (word)
WHERE c.form <> '' AND c.form <> c.word
  AND NOT regexp_matches(c.form, '[(){}\[\]/|]|[1-4](st|nd|rd|th) conjugation$')
UNION
SELECT a.edition, u.form, u.word FROM usage_pairs u JOIN articles a USING (word)
WHERE u.form <> u.word;

CREATE OR REPLACE TABLE lemma_frequency AS
SELECT lower(word) AS word, sum(modern) AS modern, sum(historical) AS historical, sum(medical) AS medical
FROM usage_pairs GROUP BY 1;

-- One primary reading per spelling. Direct observations precede whole-lemma
-- frequency. Preserve an independent headword unless its modern inflected
-- reading outnumbers all observations of the headword as a lemma five to one.
CREATE OR REPLACE TABLE primary_routes AS
WITH candidates AS (
    SELECT edition, form, word FROM lookup_candidates
    UNION ALL SELECT edition, word AS form, word FROM articles
), totals AS (
    SELECT form, sum(modern) AS modern_n, sum(medical) AS medical_n FROM usage_pairs GROUP BY form
), weights AS (
    SELECT c.*, coalesce(u.modern,0) AS modern, coalesce(u.historical,0) AS historical,
           coalesce(u.medical,0) AS medical, coalesce(p.medical,0) AS prior_medical,
           coalesce(p.modern,0) AS prior_m, coalesce(p.historical,0) AS prior_h
    FROM candidates c
    LEFT JOIN usage_pairs u USING (form, word)
    LEFT JOIN lemma_frequency p ON p.word=lower(c.word)
), ranked AS (
    SELECT *, count(*) OVER w AS candidates, bool_or(form=word) OVER w AS has_head,
           rank() OVER (PARTITION BY edition,form ORDER BY modern DESC,medical DESC,historical DESC,
                        (form=word) DESC, prior_m DESC,prior_medical DESC,prior_h DESC) AS priority
    FROM weights WINDOW w AS (PARTITION BY edition,form)
), winners AS (
    SELECT *, count(*) OVER (PARTITION BY edition,form) AS ties FROM ranked WHERE priority=1
)
SELECT DISTINCT edition, w.form,
       CASE WHEN has_head AND (ties>1 OR NOT coalesce(w.modern>=2 AND w.modern*2>t.modern_n
                AND (w.modern>5*(coalesce(p.modern,0)+coalesce(p.historical,0))
                     OR (w.modern>=10 AND w.medical>=10 AND w.modern*10>=t.modern_n*9
                         AND w.medical*10>=t.medical_n*9 AND m.word IS NOT NULL)), false))
            THEN w.form ELSE w.word END AS word
FROM winners w LEFT JOIN totals t USING(form)
LEFT JOIN lemma_frequency p ON p.word=lower(w.form)
LEFT JOIN form_candidates m ON m.word=w.word AND m.form=w.form
WHERE has_head OR candidates=1 OR (ties=1 AND w.modern+w.medical+w.historical+prior_m+prior_medical+prior_h>0);

-- Older Romanian ebooks use cedillas for the two comma-below letters.
-- A recorded key keeps its own reading when the source contains both spellings.
CREATE OR REPLACE TABLE lookup_routes AS
WITH spellings AS (
    SELECT edition, translate(form, 'ȘșȚț','ŞşŢţ') AS form, word FROM primary_routes
    WHERE regexp_matches(form, '[ȘșȚț]')
    UNION ALL
    SELECT edition, translate(form, 'ŞşŢţ','ȘșȚț'), word FROM primary_routes
    WHERE regexp_matches(form, '[ŞşŢţ]')
), aliases AS (
    SELECT edition, form, min(word) AS word FROM spellings GROUP BY edition,form
    HAVING count(DISTINCT word)=1
)
SELECT * FROM primary_routes
UNION ALL SELECT a.* FROM aliases a ANTI JOIN primary_routes p USING(edition,form);

CREATE OR REPLACE VIEW export_words AS
SELECT edition, word FROM lookup_routes WHERE form=word;

CREATE OR REPLACE VIEW export_forms AS
SELECT edition, form, word FROM lookup_routes WHERE form<>word;
