-- How features did, per day and phone maker: some makers close apps in the
-- background or cut connections far more than others, and the totals per
-- version can't show it. Nothing new is sent for it: a phone's report has said
-- its maker and model from the start. Only makers from a fixed list have a row
-- of their own, the rest are "other", never a model, and /stats shows a maker
-- only for days with 50 or more of its devices. One row written per phone's
-- report, as in version_counts (0009). 400 days.
CREATE TABLE maker_counts (
  day TEXT NOT NULL,
  maker TEXT NOT NULL,
  devices INTEGER NOT NULL,
  counts TEXT NOT NULL,
  PRIMARY KEY (day, maker)
) WITHOUT ROWID;
