-- Les conditions d'un livret (un actif de type « savings_book ») : de quoi estimer sa valeur entre deux saisies.
-- Facultatives : un livret sans conditions se valorise à la main, comme avant.
CREATE TABLE savings (
    asset_id          TEXT PRIMARY KEY REFERENCES assets (id),
    annual_rate       NUMERIC NOT NULL,   -- en pourcentage
    monthly_deposit   NUMERIC NOT NULL DEFAULT 0,
    deposit_day       INTEGER NOT NULL,
    ceiling           NUMERIC,
    source_account_id TEXT REFERENCES assets (id),
    pattern           TEXT
);
