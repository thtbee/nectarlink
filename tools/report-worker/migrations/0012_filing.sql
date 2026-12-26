-- The reports being filed right now, so the same one sent to both of the service's
-- addresses at once isn't filed twice: its ID and when it came. Cleared after a day.
CREATE TABLE filing (
  rid TEXT PRIMARY KEY,
  at INTEGER NOT NULL
) WITHOUT ROWID;
