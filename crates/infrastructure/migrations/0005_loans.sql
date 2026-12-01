-- Les conditions d'un prêt (un actif de type « loan ») : de quoi calculer son tableau d'amortissement.
-- Facultatives : un prêt sans conditions se valorise à la main, comme avant.
CREATE TABLE loans (
    asset_id         TEXT PRIMARY KEY REFERENCES assets (id),
    principal        NUMERIC NOT NULL,   -- capital emprunté, positif
    annual_rate      NUMERIC NOT NULL,   -- en pourcentage
    months           INTEGER NOT NULL,
    first_payment_on DATE    NOT NULL,
    insurance        NUMERIC NOT NULL DEFAULT 0,
    debit_account_id TEXT REFERENCES assets (id),
    pattern          TEXT
);
