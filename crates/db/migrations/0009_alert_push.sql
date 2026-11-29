-- Whether a rule pushes its alerts to the phone as well as writing the inbox.

ALTER TABLE alert_rules ADD COLUMN push INTEGER NOT NULL DEFAULT 1 CHECK (push IN (0, 1));
