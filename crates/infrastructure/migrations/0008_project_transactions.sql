-- Les opérations que l'on a rattachées à un projet (par la personne, jamais devinées) : une opération ne sert qu'un projet.
-- Supprimer le projet ou l'opération défait le rattachement.
CREATE TABLE project_transactions (
    transaction_id TEXT PRIMARY KEY REFERENCES transactions (id) ON DELETE CASCADE,
    project_id     TEXT NOT NULL REFERENCES projects (id) ON DELETE CASCADE
);
CREATE INDEX project_transactions_project_id ON project_transactions (project_id);
