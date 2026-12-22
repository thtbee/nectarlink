-- How features did, per day, platform and app version, so a release can be
-- compared with the one before it. Nothing new is sent for it: every report
-- says its version. One JSON object per row, from "feature/code" to its
-- count, as in feature_counts, and each report still adds to one row: D1's
-- daily limit counts rows written (0006). WITHOUT ROWID, so a day's first
-- report of a version doesn't write an index entry too. 400 days.
--
-- feature_counts and feature_day keep the totals from before this and get no
-- new ones; /stats adds up all three.
CREATE TABLE version_counts (
  day TEXT NOT NULL,
  platform TEXT NOT NULL,
  app TEXT NOT NULL,
  counts TEXT NOT NULL,
  PRIMARY KEY (day, platform, app)
) WITHOUT ROWID;
