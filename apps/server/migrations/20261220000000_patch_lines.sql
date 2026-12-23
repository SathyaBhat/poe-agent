-- Every change line of every stored post, for searching the patch history ("when was X
-- buffed?"). Rows are rebuilt from the post whenever it is processed or skipped, so posts over the
-- extraction line limit are still searchable by their raw text; their classification columns
-- stay NULL until they are extracted.
CREATE TABLE patch_lines (
    post_id BIGINT NOT NULL REFERENCES patch_posts (id) ON DELETE CASCADE,
    -- Position among the post's change lines, as in the summary's [L<n>] references.
    line INTEGER NOT NULL,
    -- The content hash of the post these rows were built from.
    content_hash TEXT NOT NULL,
    section_path TEXT[] NOT NULL,
    parents TEXT[] NOT NULL,
    raw_line TEXT NOT NULL,
    -- From extraction. NULL when the line hasn't been classified.
    entities TEXT[],
    kind TEXT,
    direction TEXT,
    area TEXT,
    change_group TEXT,
    summary TEXT,
    -- Lowercase section path, parents, raw line, entities and summary, for substring search.
    search_text TEXT NOT NULL,
    PRIMARY KEY (post_id, line)
);

CREATE INDEX patch_lines_direction ON patch_lines (direction);

-- The content hash `patch_lines` was last built from, so runs backfill posts stored before this
-- table existed, or edited since, without calling the model.
ALTER TABLE patch_posts ADD COLUMN lines_hash TEXT;
