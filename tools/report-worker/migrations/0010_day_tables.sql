-- One row written per daily count in each of these, not two. D1's daily limit
-- counts rows written, and a table with a rowid writes its primary key's index
-- beside every new row. WITHOUT ROWID, the table is that index.
--
-- New tables, because copying the old rows would use up a day's writes. pingers
-- empties itself the day after; installs keeps the days before this until
-- they're 30 days old, and /stats counts both.
CREATE TABLE day_senders (
  day TEXT NOT NULL,
  hash TEXT NOT NULL,
  count INTEGER NOT NULL,
  PRIMARY KEY (day, hash)
) WITHOUT ROWID;

CREATE TABLE day_installs (
  day TEXT NOT NULL,
  platform TEXT NOT NULL,
  channel TEXT NOT NULL,
  hash TEXT NOT NULL,
  PRIMARY KEY (day, platform, channel, hash)
) WITHOUT ROWID;
