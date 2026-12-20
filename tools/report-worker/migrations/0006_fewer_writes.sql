-- Fewer rows written per daily count, to stay inside D1's daily write limit.
--
-- How features did, per day and platform, as one row: a JSON object from
-- "feature/code" to its count, which each report adds to in a single write
-- instead of one row per feature and code. feature_day keeps the counts made
-- before this, and /stats adds the two together. 400 days, like usage.
CREATE TABLE feature_counts (
  day TEXT NOT NULL,
  platform TEXT NOT NULL,
  counts TEXT NOT NULL,
  PRIMARY KEY (day, platform)
);

-- installs' primary key already starts with the day, so this index only cost
-- a second row written for every install counted.
DROP INDEX IF EXISTS installs_by_day;
