-- Distinct installs, from the daily count's `id` (0.1.7 and later): 128
-- random bits each install made only for the count. Only a keyed hash of it
-- is kept (HMAC-SHA256 with the COUNT_KEY secret), with the day, platform and
-- channel it came with and nothing else: no address, no version, nothing
-- from reports. Rows older than 30 days are deleted.
CREATE TABLE installs (
  day TEXT NOT NULL,
  platform TEXT NOT NULL,
  channel TEXT NOT NULL,
  hash TEXT NOT NULL,
  PRIMARY KEY (day, platform, channel, hash)
);

CREATE INDEX installs_by_day ON installs (day);
