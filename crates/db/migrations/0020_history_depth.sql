-- A Yahoo listing marked done by the one-year backfill is asked for its older
-- chunks again: the backfill now reaches twenty years, ten years at a time, and
-- resumes from the oldest stored close. A listing the provider has no history
-- for is marked done again after one request that comes back empty. Only Yahoo
-- history is backfilled, so only its marks are cleared.

UPDATE instrument_listings SET history_done_at = NULL WHERE provider = 'yahoo';
