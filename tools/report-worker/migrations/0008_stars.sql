-- How many stars the repository has, down to a hundred, for the website. One row.
CREATE TABLE stars (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  count INTEGER NOT NULL
);
