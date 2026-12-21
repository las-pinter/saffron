-- Whether an account's cash counts in the portfolio's value.
--
-- Off by default: a buy counts as money put in and a sale as money taken out,
-- so a portfolio whose deposits were never recorded is not shown as overdrawn.
-- An account that holds no securities (savings, cash) always counts its cash,
-- whatever this column says; the book reads that rule, not the column.

ALTER TABLE accounts ADD COLUMN tracks_cash INTEGER NOT NULL DEFAULT 0
    CHECK (tracks_cash IN (0, 1));
