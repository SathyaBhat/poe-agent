-- P2.10: patch-notes posts and the results of running the pipeline on them.
--
-- A post is processed again only when its content hash differs from `processed_hash` or its last
-- run left lines unclassified (`complete` is false).
CREATE TABLE patch_posts (
    id BIGINT PRIMARY KEY,
    title TEXT NOT NULL,
    url TEXT NOT NULL,
    author TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    content JSONB NOT NULL,
    content_hash TEXT NOT NULL,
    fetched_at TIMESTAMPTZ NOT NULL DEFAULT now(),

    -- Set by the pipeline. NULL until the post has been processed.
    processed_hash TEXT,
    processed_at TIMESTAMPTZ,
    line_count INTEGER,
    change_count INTEGER,
    complete BOOLEAN,
    changes JSONB,
    summary JSONB,
    summary_markdown TEXT,
    -- Why the post was not extracted, such as being over the line limit.
    skipped_reason TEXT
);

CREATE INDEX patch_posts_created_at ON patch_posts (created_at DESC);
