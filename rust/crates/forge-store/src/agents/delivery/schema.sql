-- A thread pins the native delivery protocol from its first admission onwards.
CREATE TABLE forge_hosted.threads (
    thread_id uuid PRIMARY KEY REFERENCES public.agent_threads(id) ON DELETE CASCADE,
    run_id uuid NOT NULL REFERENCES public.agent_runs(id) ON DELETE CASCADE,
    delivery_id uuid NOT NULL,
    epoch bigint NOT NULL CHECK (epoch > 0),
    stage text NOT NULL CHECK (stage IN ('starting','activating','active','draining','parked','idle')),
    lease_token uuid,
    lease_until timestamptz,
    start jsonb,
    deadline_ms bigint NOT NULL,
    plan jsonb,
    admission jsonb,
    boundary jsonb,
    final_cursor text CHECK (octet_length(final_cursor) <= 4096),
    prior_state text,
    prior_completed_at timestamptz,
    previous_delivery_id uuid,
    CHECK ((lease_token IS NULL) = (lease_until IS NULL)),
    CHECK (start IS NULL OR stage = 'starting'),
    CHECK (stage <> 'activating' OR (plan IS NOT NULL AND prior_state IS NOT NULL AND previous_delivery_id IS NOT NULL)),
    CHECK (stage NOT IN ('active','draining') OR admission IS NOT NULL),
    CHECK (stage <> 'parked' OR boundary IS NOT NULL)
);
-- Entries survive a newer delivery on the same run and bound subscribers to the
-- exact accepted operation. Only the unresolved Start needs attachment bytes.
CREATE TABLE forge_hosted.deliveries (
    id uuid PRIMARY KEY,
    thread_id uuid NOT NULL REFERENCES forge_hosted.threads(thread_id) ON DELETE CASCADE,
    run_id uuid NOT NULL REFERENCES public.agent_runs(id) ON DELETE CASCADE,
    position bigint GENERATED ALWAYS AS IDENTITY UNIQUE,
    approval_id uuid UNIQUE REFERENCES public.agent_approvals(id) ON DELETE CASCADE,
    request_id uuid,
    approved boolean,
    first_sequence integer NOT NULL CHECK (first_sequence > 0),
    final_sequence integer CHECK (final_sequence >= first_sequence),
    acknowledged boolean NOT NULL DEFAULT false CHECK (NOT acknowledged OR final_sequence IS NOT NULL),
    deadline_ms bigint NOT NULL,
    receipt jsonb,
    handoff_id uuid,
    invalidated boolean NOT NULL DEFAULT false,
    cancel_requested boolean NOT NULL DEFAULT false,
    cancel_acknowledged boolean NOT NULL DEFAULT false,
    CHECK (NOT cancel_acknowledged OR cancel_requested),
    CHECK (NOT cancel_requested OR approval_id IS NULL),
    CHECK ((approval_id IS NULL AND id = run_id AND request_id IS NULL AND approved IS NULL)
        OR (approval_id IS NOT NULL AND approval_id = id AND request_id IS NOT NULL AND approved IS NOT NULL)),
    UNIQUE(run_id, request_id)
);
CREATE INDEX outstanding_inputs ON forge_hosted.deliveries(thread_id, position)
    WHERE approval_id IS NOT NULL AND final_sequence IS NULL;
CREATE INDEX expired_start_payloads ON forge_hosted.threads(deadline_ms, thread_id)
    WHERE stage='starting' AND start IS NOT NULL;
