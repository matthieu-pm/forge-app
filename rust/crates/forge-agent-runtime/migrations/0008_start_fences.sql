CREATE TABLE forge_runtime.start_fences (
    run_id uuid NOT NULL,
    conversation_id uuid NOT NULL,
    workspace_id text NOT NULL,
    user_id text NOT NULL,
    deadline timestamptz NOT NULL,
    PRIMARY KEY(run_id,conversation_id,workspace_id,user_id,deadline)
);
CREATE INDEX runtime_start_fence_expiry ON forge_runtime.start_fences(deadline);
