-- Alert grades: how far an alert travels.
--
-- `info` stays in the inbox, `watch` also reaches the daily digest, and `act`
-- also pushes to the phone. The grade replaces the per-rule push flag.
--
-- A rule carries `grade`, and the two-grade kinds also carry `lower_grade`: a
-- news-impact rule grades an impact of 5 on a held instrument with `grade` and
-- anything less with `lower_grade`. An alert stores the grade it was raised
-- with, so re-grading a rule does not rewrite the inbox's history, and
-- `pushed_at` marks the alerts the phone received, which the daily push cap
-- counts.
--
-- Stored rules take their default grade. The market signals and the news rule
-- default to `act`; a rule of those kinds whose push was off becomes `watch`,
-- so nothing pushes that did not push before. Every other kind defaults to
-- `info` and stops pushing.
--
-- Every statement is an ALTER or an UPDATE, so the file runs inside the
-- migration transaction and is applied whole or not at all.

ALTER TABLE alert_rules ADD COLUMN grade TEXT NOT NULL DEFAULT 'info'
    CHECK (grade IN ('info', 'watch', 'act'));
ALTER TABLE alert_rules ADD COLUMN lower_grade TEXT
    CHECK (lower_grade IS NULL OR lower_grade IN ('info', 'watch', 'act'));

UPDATE alert_rules
SET grade = CASE
        WHEN kind IN ('market_fall', 'market_vix', 'news_impact')
            THEN CASE WHEN push = 1 THEN 'act' ELSE 'watch' END
        ELSE 'info'
    END,
    lower_grade = CASE WHEN kind = 'news_impact' THEN 'watch' END;

ALTER TABLE alert_rules DROP COLUMN push;

ALTER TABLE alerts ADD COLUMN grade TEXT NOT NULL DEFAULT 'info'
    CHECK (grade IN ('info', 'watch', 'act'));
ALTER TABLE alerts ADD COLUMN pushed_at TEXT;

-- A stored alert takes its rule's grade; a news alert below impact 5 takes the
-- lower one. Whether the instrument was held then is not known, so impact 5
-- keeps the upper grade.
UPDATE alerts
SET grade = (
    SELECT CASE
               WHEN r.lower_grade IS NOT NULL AND CAST(alerts.value AS INTEGER) < 5
                   THEN r.lower_grade
               ELSE r.grade
           END
    FROM alert_rules r
    WHERE r.id = alerts.rule_id
);

-- The push cap counts the day's pushed alerts.
CREATE INDEX alerts_pushed ON alerts (pushed_at) WHERE pushed_at IS NOT NULL;
