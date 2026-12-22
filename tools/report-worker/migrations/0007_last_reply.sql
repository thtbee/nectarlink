-- The last reply posted for a report, so the same one sent again within ten
-- minutes (the app didn't get the answer and tried the other address) isn't
-- posted twice: its SHA-256, when it came, and its comment once it's posted.
-- The reply itself is only on the issue.
ALTER TABLE reports ADD COLUMN last_reply TEXT;
ALTER TABLE reports ADD COLUMN last_reply_at INTEGER;
ALTER TABLE reports ADD COLUMN last_comment INTEGER;
