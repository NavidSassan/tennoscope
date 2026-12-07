-- Manual completion is scoped to the activity's reset period, not the inventory snapshot.
CREATE TABLE reset_mark (
    period_start INTEGER NOT NULL,
    task TEXT NOT NULL,
    PRIMARY KEY (period_start, task)
) WITHOUT ROWID;
