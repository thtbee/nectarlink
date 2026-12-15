-- 12-hex SHA-256 hashes of distinct crash detail blocks (frames, cause,
-- thread, memory) already recorded on an open crash issue, so a repeat report
-- carrying new details (such as a Nightly stack trace on an issue opened from
-- an older build without one) is posted as a comment instead of dropped (#1259).
-- Only hashes are kept, never report text.
ALTER TABLE sigs ADD COLUMN detail_hashes TEXT NOT NULL DEFAULT '[]';
