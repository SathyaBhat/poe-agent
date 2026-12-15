-- P2.6: pipeline run history and the notification outbox.

-- One row per pipeline run. The scheduler reads the latest scheduled run to decide when the
-- next one is due, so restarts and redeploys don't cause extra checks.
CREATE TABLE patch_runs (
    id BIGSERIAL PRIMARY KEY,
    trigger TEXT NOT NULL CHECK (trigger IN ('scheduled', 'manual')),
    started_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    finished_at TIMESTAMPTZ,
    report JSONB,
    error TEXT
);

CREATE INDEX patch_runs_trigger_started ON patch_runs (trigger, started_at DESC);

-- One notification per post version: created when a post's summary is first complete for a
-- content hash. The notifier (P2.5) sends rows with no `delivered_at`. The unique key is what
-- keeps repeated runs from notifying twice.
CREATE TABLE patch_notifications (
    id BIGSERIAL PRIMARY KEY,
    post_id BIGINT NOT NULL REFERENCES patch_posts (id),
    content_hash TEXT NOT NULL,
    run_id BIGINT NOT NULL REFERENCES patch_runs (id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    delivered_at TIMESTAMPTZ,
    UNIQUE (post_id, content_hash)
);
