CREATE OR REPLACE TABLE scored AS
WITH keys AS MATERIALIZED (
    SELECT edition, word AS form, word AS target FROM dict.export_words
    UNION ALL
    SELECT edition, form, word FROM dict.export_forms
), observations_by_edition AS (
    SELECT o.*, unnest(['ro', 'en']) AS edition FROM observations o
), resolved AS (
    SELECT o.*, coalesce(k.target, l.target) AS target
    FROM observations_by_edition o
    LEFT JOIN keys k ON (k.edition, k.form) = (o.edition, o.form)
    LEFT JOIN keys l ON (l.edition, l.form) = (o.edition, lower(o.form))
), inventory AS (
    SELECT DISTINCT edition, lower(word) AS lemma FROM dict.export_words
), imported AS (
    SELECT lower(word) AS lemma FROM dict.lexemes UNION SELECT lower(id) FROM dict.english
)
SELECT r.*, i.lemma IS NOT NULL AS lemma_available, u.lemma IS NOT NULL AS lemma_imported,
       CASE WHEN lower(r.target) = lower(r.lemma) THEN 'matched'
            WHEN r.target IS NOT NULL THEN 'different_target'
            WHEN i.lemma IS NULL THEN 'lemma_missing'
            ELSE 'no_route' END AS outcome
FROM resolved r
LEFT JOIN inventory i ON i.edition=r.edition AND i.lemma=lower(r.lemma)
LEFT JOIN imported u ON u.lemma=lower(r.lemma);

CREATE OR REPLACE VIEW results AS
WITH scopes AS (
    SELECT *, 'all' AS scope FROM scored
    UNION ALL
    SELECT *, 'content' FROM scored WHERE pos IN ('ADJ','ADV','NOUN','VERB')
)
SELECT corpus, edition, scope, sum(n)::INT AS tokens,
       sum(CASE WHEN outcome='matched' THEN n ELSE 0 END)::INT AS matched,
       count(DISTINCT lower(lemma))::INT AS lemmas,
       count(DISTINCT lower(lemma)) FILTER (WHERE lemma_imported)::INT AS imported_lemmas,
       count(DISTINCT lower(lemma)) FILTER (WHERE lemma_available)::INT AS available_lemmas,
       sum(CASE WHEN outcome='different_target' THEN n ELSE 0 END)::INT AS different_target,
       sum(CASE WHEN outcome='lemma_missing' THEN n ELSE 0 END)::INT AS missing,
       sum(CASE WHEN outcome='no_route' THEN n ELSE 0 END)::INT AS no_route
FROM scopes GROUP BY corpus, edition, scope;
