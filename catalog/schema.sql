CREATE OR REPLACE TABLE rowikt (
    id VARCHAR PRIMARY KEY,
    revision BIGINT,
    senses STRUCT(pos VARCHAR,text VARCHAR)[],
    translations STRUCT(pos VARCHAR,text VARCHAR)[],
    targets VARCHAR[]
);

CREATE OR REPLACE TABLE usage (
    id VARCHAR PRIMARY KEY,
    counts STRUCT(lemma VARCHAR,modern INT,historical INT,medical INT)[]
);

CREATE OR REPLACE TABLE synsets (
    id VARCHAR PRIMARY KEY,
    pos VARCHAR,
    words VARCHAR[],
    ro VARCHAR,
    translations VARCHAR[],
    en VARCHAR
);

CREATE OR REPLACE TABLE definitions (
    id INTEGER PRIMARY KEY,
    source INTEGER NOT NULL,
    contributor VARCHAR,
    body VARCHAR NOT NULL
);

CREATE OR REPLACE TABLE entries (
    id INTEGER PRIMARY KEY,
    label VARCHAR,
    defs INTEGER[] NOT NULL
);

CREATE OR REPLACE TABLE lexemes (
    id INTEGER PRIMARY KEY,
    word VARCHAR NOT NULL,
    entries INTEGER[],
    forms VARCHAR[]
);

CREATE OR REPLACE TABLE english (
    id VARCHAR PRIMARY KEY,
    senses STRUCT(pos VARCHAR,tags VARCHAR[],gloss VARCHAR[])[],
    forms VARCHAR[],
    targets STRUCT(word VARCHAR,pos VARCHAR)[]
);

CREATE OR REPLACE TABLE english_translations (
    id VARCHAR PRIMARY KEY,
    translations STRUCT(head VARCHAR,pos VARCHAR,sense VARCHAR,tags VARCHAR[])[]
);

CREATE OR REPLACE TABLE reviews (
    edition VARCHAR CHECK (edition IN ('ro', 'en')),
    word VARCHAR,
    state VARCHAR NOT NULL CHECK (state IN ('approved', 'needs_review', 'excluded')),
    note VARCHAR,
    PRIMARY KEY (word, edition)
);
