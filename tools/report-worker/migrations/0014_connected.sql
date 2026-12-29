-- Whether an install's phone connected to a paired device on the day its report is
-- about (the day before the row's): 1 or 0, from the "connect" and "drop" counts the
-- report has always had. For counting the different phones that connected in a week.
-- NULL is not kept: a PC's row, one from before this, or one from while
-- COUNT_CONNECTED is off. It goes with its row, after 30 days.
--
-- A column in the row each report writes already, so it costs no rows written, and
-- adding it writes none of the old ones. The version before leaves it NULL.
ALTER TABLE day_installs ADD COLUMN connected INTEGER;
