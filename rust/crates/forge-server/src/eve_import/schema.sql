-- Receipts for the operator's EVE conversation import. The original EVE cursor
-- is the rollback authority; back this schema up with the application database.
CREATE TABLE forge_eve_import.threads (
    thread_id uuid PRIMARY KEY REFERENCES public.agent_threads(id) ON DELETE CASCADE,
    workspace_id text NOT NULL,
    user_id text NOT NULL,
    eve_cursor text NOT NULL CHECK (octet_length(eve_cursor) BETWEEN 1 AND 65536),
    head_run_id uuid NOT NULL,
    run_count integer NOT NULL CHECK (run_count > 0),
    native_cursor text NOT NULL CHECK (native_cursor LIKE 'native-v1.%' AND octet_length(native_cursor) <= 4096),
    fingerprint text NOT NULL CHECK (fingerprint ~ '^[a-f0-9]{64}$'),
    -- Every fingerprint ever prepared. Only runtime copies written by one of
    -- these attempts may be replaced by a later attempt.
    attempts text[] NOT NULL CHECK (fingerprint = ANY(attempts)),
    report jsonb NOT NULL CHECK (jsonb_typeof(report) = 'object'),
    state text NOT NULL CHECK (state IN ('prepared', 'imported', 'rolled-back')),
    prepared_at timestamptz NOT NULL,
    imported_at timestamptz,
    rolled_back_at timestamptz,
    CHECK (state <> 'imported' OR imported_at IS NOT NULL),
    CHECK (state <> 'rolled-back' OR rolled_back_at IS NOT NULL)
);
CREATE INDEX eve_import_state ON forge_eve_import.threads (state, thread_id);
