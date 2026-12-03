-- One news-impact rule per portfolio.
--
-- The runner may read several, but the API and the editor expect one. A
-- database written before this migration keeps a single rule for each
-- portfolio: an enabled rule first, then the lowest impact, so no alert the
-- old set could raise is lost. The dropped rules' alerts move to the survivor
-- before the rules go, so the inbox history survives the cascade. The unique
-- index then closes the window between the API's read and its insert.

CREATE TEMP TABLE news_impact_survivors (
    portfolio_id INTEGER PRIMARY KEY,
    rule_id      INTEGER NOT NULL
);

INSERT INTO news_impact_survivors (portfolio_id, rule_id)
SELECT portfolio_id, id
FROM (
    SELECT id,
           portfolio_id,
           ROW_NUMBER() OVER (
               PARTITION BY portfolio_id
               ORDER BY enabled DESC, CAST(threshold AS INTEGER) ASC, id ASC
           ) AS place
    FROM alert_rules
    WHERE kind = 'news_impact'
)
WHERE place = 1;

UPDATE alerts
SET rule_id = (
        SELECT rule_id
        FROM news_impact_survivors
        WHERE portfolio_id = alerts.portfolio_id
    )
WHERE rule_id IN (
    SELECT id
    FROM alert_rules
    WHERE kind = 'news_impact'
      AND id NOT IN (SELECT rule_id FROM news_impact_survivors)
);

DELETE FROM alert_rules
WHERE kind = 'news_impact'
  AND id NOT IN (SELECT rule_id FROM news_impact_survivors);

DROP TABLE news_impact_survivors;

CREATE UNIQUE INDEX alert_rules_one_news_impact
    ON alert_rules (portfolio_id) WHERE kind = 'news_impact';
