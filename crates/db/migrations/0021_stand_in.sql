-- The stand-in index a person chose for an instrument, as a Yahoo symbol; null
-- means the default for its asset class and region.
ALTER TABLE instruments ADD COLUMN stand_in_symbol TEXT;
