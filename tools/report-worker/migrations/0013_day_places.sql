-- The day's places, shared more evenly.
--
-- Reports per day from a wider network than a sender's own (for IPv6 the first 48
-- bits, for IPv4 the first 24), and how many of them took a place in the queue. By a
-- hash with the same daily salt as senders, and deleted with it the next day. Only
-- numbers: nothing here or in the queue says which report came from where. One row
-- written per report, and one more when it has to wait.
CREATE TABLE day_networks (
  day TEXT NOT NULL,
  hash TEXT NOT NULL,
  reports INTEGER NOT NULL,
  waiting INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (day, hash)
) WITHOUT ROWID;

-- The detail comments a crash's issue got today, one per network. The hash is of the
-- salted one above together with the issue. Deleted the next day. One row written per
-- detail comment.
CREATE TABLE day_details (
  day TEXT NOT NULL,
  issue INTEGER NOT NULL,
  hash TEXT NOT NULL,
  PRIMARY KEY (day, issue, hash)
) WITHOUT ROWID;

-- How many details a crash's issue has from each version, as a JSON object, so a new
-- release's are still taken when older ones have had theirs. In the row that's
-- written for each repeat anyway.
ALTER TABLE sigs ADD COLUMN detail_versions TEXT NOT NULL DEFAULT '{}';
