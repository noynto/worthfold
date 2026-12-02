-- Les projets financiers : un gain ou une dépense à une échéance, classés par priorité (rang 1 = le plus prioritaire).
CREATE TABLE projects (
    id        TEXT PRIMARY KEY,
    label     TEXT NOT NULL,
    amount    NUMERIC NOT NULL,         -- signé : négatif = dépense
    currency  TEXT NOT NULL,
    due_on    DATE NOT NULL,
    rank      INTEGER NOT NULL,
    status    TEXT NOT NULL,
    certainty TEXT NOT NULL
);
